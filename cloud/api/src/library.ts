// One Durable Object per library (docs/design/cloud-sync.md §5.1): its
// head, moved only by compare-and-swap (one at a time, as calls to one
// object are), its commit log, and the devices listening for changes on
// hibernating WebSockets.

import { DurableObject } from "cloudflare:workers";
import { P, type Head, type Live, type LogEntry } from "../../shared/api";
import type { Env } from "./env";
import type { PathChange } from "./account";

export type Moved =
  | { ok: true; head: Head; entry: LogEntry; changes: PathChange[] }
  | { ok: false; code: "head_moved" | "missing_objects" | "bad_object" | "upgrade_required" | "rate_limited"; message: string; head?: Head; missing?: string[]; retry_after?: number };

export class Library extends DurableObject<Env> {
  sql: SqlStorage;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS log (
        seq INTEGER PRIMARY KEY, commit_sha TEXT NOT NULL, parent TEXT, time INTEGER NOT NULL,
        device_name TEXT NOT NULL, message TEXT NOT NULL, device TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v);`);
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair(JSON.stringify({ type: "ping" }), JSON.stringify({ type: "pong" })));
  }

  private get(k: string): any { return this.sql.exec("SELECT v FROM meta WHERE k = ?", k).toArray()[0]?.v ?? null; }
  private set(k: string, v: unknown) { this.sql.exec("INSERT OR REPLACE INTO meta (k, v) VALUES (?, ?)", k, v); }

  head(): Head {
    const r = this.sql.exec("SELECT seq, commit_sha FROM log ORDER BY seq DESC LIMIT 1").toArray()[0];
    return r ? { commit: r.commit_sha as string, seq: r.seq as number } : { commit: null, seq: 0 };
  }

  /** Moves the head from `expect` to `commit` once the account confirms the commit is whole. */
  async move(user: string, expect: string | null, commit: string, device: string): Promise<Moved> {
    const owner = this.get("user");
    if (owner === null) this.set("user", user);
    else if (owner !== user) return { ok: false, code: "bad_object", message: "not this account's library" };
    const head = this.head();
    if (head.commit !== expect) return { ok: false, code: "head_moved", message: "another device synced first", head };
    // At most COMMITS_PER_WINDOW head moves per window.
    const since = Date.now() - P.commit_window_seconds * 1000;
    const recent = this.sql.exec("SELECT COUNT(*) AS n, MIN(at) AS first FROM log WHERE at > ?", since).one();
    if ((recent.n as number) >= P.commits_per_window) {
      const wait = Math.max(1, Math.ceil(((recent.first as number) - since) / 1000));
      return { ok: false, code: "rate_limited", message: "too many changes at once", retry_after: wait };
    }
    const account = this.env.ACCOUNT.get(this.env.ACCOUNT.idFromName(user));
    const v = await account.verify(commit, expect);
    if (!v.ok) return { ok: false, code: v.code, message: v.message, missing: v.missing };
    // The head may have moved while the account was checking (calls interleave at awaits).
    const now = this.head();
    if (now.commit !== expect) return { ok: false, code: "head_moved", message: "another device synced first", head: now };
    const seq = now.seq + 1;
    this.sql.exec("INSERT INTO log (seq, commit_sha, parent, time, device_name, message, device, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
      seq, commit, v.parent, v.time, v.device_name, v.message, device, Date.now());
    const moved: Head = { commit, seq };
    const msg: Live = { type: "head", ...moved };
    for (const ws of this.ctx.getWebSockets()) {
      if (this.ctx.getTags(ws).includes(`device:${device}`)) continue;
      try { ws.send(JSON.stringify(msg)); } catch { /* closing */ }
    }
    return { ok: true, head: moved, entry: { seq, commit, parent: v.parent, time: v.time, device_name: v.device_name, message: v.message }, changes: v.changes };
  }

  log(before: number, limit: number): LogEntry[] {
    return this.sql.exec("SELECT seq, commit_sha, parent, time, device_name, message FROM log WHERE seq < ? ORDER BY seq DESC LIMIT ?", before, limit)
      .toArray().map((r) => ({ seq: r.seq as number, commit: r.commit_sha as string, parent: r.parent as string | null, time: r.time as number, device_name: r.device_name as string, message: r.message as string }));
  }

  /** The live feed: a WebSocket tagged with the device, so its own moves aren't echoed back. */
  async fetch(req: Request): Promise<Response> {
    if (req.headers.get("Upgrade") !== "websocket") return new Response("expected a WebSocket", { status: 426 });
    const device = new URL(req.url).searchParams.get("device") ?? "";
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [`device:${device}`]);
    server.send(JSON.stringify({ type: "head", ...this.head() } satisfies Live));
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, m: string | ArrayBuffer) {
    if (m === JSON.stringify({ type: "ping" })) ws.send(JSON.stringify({ type: "pong" }));
  }

  async webSocketClose(ws: WebSocket, code: number) { try { ws.close(code, "bye"); } catch { /* already */ } }
}
