// One Durable Object per account (docs/design/cloud-sync.md §5.1): the
// account's object index and its small objects. Blobs live in R2; trees,
// commits and chunk lists live here, in the object's SQLite, so checking a
// commit before its head moves and comparing two trees read no network.
// Usage and the space limit are counted here too, in one place.

import { DurableObject } from "cloudflare:workers";
import { P } from "../../shared/api";
import { BadObject, decodeCommit, decodeTree, diff, introduced, type Item, type Kind } from "../../shared/objects";
import type { Env } from "./env";

export interface Small { sha: string; kind: Kind; bytes: ArrayBuffer }

/** A change between two commits' trees, for the file history index. */
export interface PathChange { path: string; sha: string | null; size: number }

export type Verified =
  | { ok: true; time: number; device_name: string; message: string; parent: string | null; changes: PathChange[] }
  | { ok: false; code: "missing_objects" | "bad_object" | "upgrade_required"; message: string; missing?: string[] };

export class Account extends DurableObject<Env> {
  sql: SqlStorage;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS objects (
        sha TEXT PRIMARY KEY, kind TEXT NOT NULL, size INTEGER NOT NULL,
        state INTEGER NOT NULL,          -- 0 being uploaded, 1 stored
        bytes BLOB,                      -- trees, commits and chunk lists
        created INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v);`);
  }

  private get(k: string): any { return this.sql.exec("SELECT v FROM meta WHERE k = ?", k).toArray()[0]?.v ?? null; }
  private set(k: string, v: unknown) { this.sql.exec("INSERT OR REPLACE INTO meta (k, v) VALUES (?, ?)", k, v); }

  quota(): number { return this.get("quota") ?? P.quota_bytes; }
  setQuota(bytes: number) { this.set("quota", bytes); }

  used(): number { return this.sql.exec("SELECT COALESCE(SUM(size), 0) AS n FROM objects").one().n as number; }

  usage() {
    // Telling current files from history needs the reachability walk GC does; until then all of it is current.
    return { current: this.used(), history: 0, quota: this.quota() };
  }

  /** Which of `shas` aren't stored. */
  missing(shas: string[]): string[] {
    const have = new Set<string>();
    for (let i = 0; i < shas.length; i += 100) {
      const part = shas.slice(i, i + 100);
      for (const r of this.sql.exec(`SELECT sha FROM objects WHERE state = 1 AND sha IN (${part.map(() => "?").join(",")})`, ...part)) have.add(r.sha as string);
    }
    return shas.filter((s) => !have.has(s));
  }

  /** Room for a blob about to go to R2; false when the space is full. Stored already: true. */
  reserve(sha: string, size: number): boolean {
    const row = this.sql.exec("SELECT state FROM objects WHERE sha = ?", sha).toArray()[0];
    if (row) return true;
    if (this.used() + size > this.quota()) return false;
    this.sql.exec("INSERT INTO objects (sha, kind, size, state, created) VALUES (?, 'blob', ?, 0, ?)", sha, size, Date.now());
    return true;
  }

  stored(sha: string) { this.sql.exec("UPDATE objects SET state = 1 WHERE sha = ?", sha); }
  release(sha: string) { this.sql.exec("DELETE FROM objects WHERE sha = ? AND state = 0", sha); }

  /** A tree, commit or chunk list, already checked against its id. False when the space is full. */
  putSmall(sha: string, kind: Kind, bytes: ArrayBuffer): boolean {
    if (this.sql.exec("SELECT 1 FROM objects WHERE sha = ? AND state = 1", sha).toArray().length) return true;
    if (this.used() + bytes.byteLength > this.quota()) return false;
    this.sql.exec("INSERT OR REPLACE INTO objects (sha, kind, size, state, bytes, created) VALUES (?, ?, ?, 1, ?, ?)", sha, kind, bytes.byteLength, bytes, Date.now());
    return true;
  }

  /**
   * Many objects at once (`/objects/upload`), all or none against the space:
   * small ones are stored here, blobs are reserved. Returns the blobs the
   * caller must now put in R2 and confirm with `storedMany`.
   */
  accept(objs: { sha: string; kind: Kind; size: number; bytes?: ArrayBuffer }[]): { ok: boolean; put: string[] } {
    const have = new Map<string, number>();
    for (let i = 0; i < objs.length; i += 100) {
      const part = objs.slice(i, i + 100).map((o) => o.sha);
      for (const r of this.sql.exec(`SELECT sha, state FROM objects WHERE sha IN (${part.map(() => "?").join(",")})`, ...part)) have.set(r.sha as string, r.state as number);
    }
    const fresh = objs.filter((o) => !have.has(o.sha));
    const adding = fresh.reduce((n, o) => n + o.size, 0);
    if (adding && this.used() + adding > this.quota()) return { ok: false, put: [] };
    const t = Date.now();
    for (const o of fresh) {
      if (o.kind === "blob") this.sql.exec("INSERT INTO objects (sha, kind, size, state, created) VALUES (?, 'blob', ?, 0, ?)", o.sha, o.size, t);
      else this.sql.exec("INSERT INTO objects (sha, kind, size, state, bytes, created) VALUES (?, ?, ?, 1, ?, ?)", o.sha, o.kind, o.size, o.bytes!, t);
    }
    // Blobs reserved before but never confirmed (an upload cut short) are put again.
    return { ok: true, put: objs.filter((o) => o.kind === "blob" && have.get(o.sha) !== 1).map((o) => o.sha) };
  }

  storedMany(shas: string[]) { for (const s of shas) this.stored(s); }

  /** Small objects by id (those it has). */
  getSmall(shas: string[]): Small[] {
    const out: Small[] = [];
    for (let i = 0; i < shas.length; i += 100) {
      const part = shas.slice(i, i + 100);
      for (const r of this.sql.exec(`SELECT sha, kind, bytes FROM objects WHERE state = 1 AND bytes IS NOT NULL AND sha IN (${part.map(() => "?").join(",")})`, ...part))
        out.push({ sha: r.sha as string, kind: r.kind as Kind, bytes: r.bytes as ArrayBuffer });
    }
    return out;
  }

  /** How each id is stored: `small`, `blob`, or absent. */
  kinds(shas: string[]): Record<string, Kind> {
    const out: Record<string, Kind> = {};
    for (let i = 0; i < shas.length; i += 100) {
      const part = shas.slice(i, i + 100);
      for (const r of this.sql.exec(`SELECT sha, kind FROM objects WHERE state = 1 AND sha IN (${part.map(() => "?").join(",")})`, ...part)) out[r.sha as string] = r.kind as Kind;
    }
    return out;
  }

  private small(sha: string, kind: Kind): Uint8Array | null {
    const r = this.sql.exec("SELECT bytes FROM objects WHERE sha = ? AND kind = ? AND state = 1", sha, kind).toArray()[0];
    return r ? new Uint8Array(r.bytes as ArrayBuffer) : null;
  }

  /**
   * Whether a head may move from commit `expect` to commit `sha`: the commit
   * is here, its parent is `expect`, its format is one we read, and every
   * object it adds over its parent is stored. With the paths it changed.
   */
  async verify(sha: string, expect: string | null): Promise<Verified> {
    const fetchTree = async (t: string): Promise<Item[]> => {
      const b = this.small(t, "tree");
      if (!b) throw new Missing(t);
      return decodeTree(b);
    };
    try {
      const cb = this.small(sha, "commit");
      if (!cb) return { ok: false, code: "missing_objects", message: "the commit isn't stored", missing: [sha] };
      const c = decodeCommit(cb);
      if (c.parent !== expect) return { ok: false, code: "bad_object", message: "the commit's parent isn't the expected head" };
      if (c.format > P.format) return { ok: false, code: "upgrade_required", message: "the folder's format is newer than the service's" };
      const pb = c.parent ? this.small(c.parent, "commit") : null;
      if (c.parent && !pb) return { ok: false, code: "bad_object", message: "the parent commit isn't stored" };
      const oldTree = pb ? decodeCommit(pb).tree : null;
      let need: [string, Kind][];
      try { need = await introduced(c.tree, oldTree, fetchTree); }
      catch (e) { if (e instanceof Missing) return { ok: false, code: "missing_objects", message: "a tree isn't stored", missing: [e.sha] }; throw e; }
      const missing = this.missing([...new Set(need.map(([s]) => s))]);
      if (missing.length) return { ok: false, code: "missing_objects", message: `${missing.length} objects aren't stored`, missing: missing.slice(0, 100) };
      const d = await diff(oldTree, c.tree, fetchTree);
      const changes = d.map(([path, , after]) => ({ path, sha: after?.sha ?? null, size: after?.size ?? 0 }));
      return { ok: true, time: c.time, device_name: c.device_name, message: c.message, parent: c.parent, changes };
    } catch (e) {
      if (e instanceof BadObject) return { ok: false, code: "bad_object", message: e.message };
      throw e;
    }
  }

  /**
   * A token bucket per account: holds `capacity`, refills `capacity` every
   * `periodMs`. False when `name` is spent for now.
   */
  take(name: string, cost: number, capacity: number, periodMs: number): boolean {
    const t = Date.now();
    const b = (this.get(`bucket:${name}`) as string | null)?.split(":").map(Number) ?? [capacity, t];
    let [tokens, at] = b;
    tokens = Math.min(capacity, tokens + ((t - at) / periodMs) * capacity);
    if (tokens < cost) { this.set(`bucket:${name}`, `${tokens}:${t}`); return false; }
    this.set(`bucket:${name}`, `${tokens - cost}:${t}`);
    return true;
  }
}

class Missing extends Error { constructor(public sha: string) { super(sha); } }
