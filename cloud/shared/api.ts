// The service's HTTP API (docs/design/cloud-sync.md §3): limits, bodies and
// errors, the same as crates/core/src/remote/cloud/api.rs (both checked
// against protocol.json).

import protocol from "./protocol.json";
import type { Kind } from "./objects";

export const P = protocol;
export type ErrorCode = keyof typeof protocol.errors;
export const H = protocol.headers;

export interface ErrorBody { error: { code: ErrorCode; message: string; retry_after?: number; missing?: string[] } }

export interface GoogleSignIn { id_token: string; device_id: string; device_name: string; platform: string }
export interface User { id: string; email: string; name: string; picture: string | null; plan: string }
export interface SignedIn { token: string; user: User }
export interface Usage { current: number; history: number; quota: number }
export interface Limits { max_file_bytes: number; max_files_per_library: number; upload_bytes_per_hour: number }
export interface Me { user: User; usage: Usage; limits: Limits }
export interface Library { id: string; name: string; format: number; head: string | null; created: number; updated: number; bytes: number; files: number }
export interface NewLibrary { name: string; format: number }
export interface RenameLibrary { name: string }
export interface Libraries { libraries: Library[] }
export interface Head { commit: string | null; seq: number }
export interface MoveHead { expect: string | null; commit: string }
export interface LogEntry { seq: number; commit: string; parent: string | null; time: number; device_name: string; message: string }
export interface Log { commits: LogEntry[] }
export interface FileVersion { commit: string; sha: string | null; size: number; time: number; device_name: string }
export interface History { versions: FileVersion[] }
export interface Restore { commit: string }
export interface Shas { shas: string[] }
export interface Missing { missing: string[] }
export interface Status { ok: boolean; protocol: number; min_protocol: number; min_app: string | null; message: string | null }
export type Live = { type: "head"; commit: string | null; seq: number } | { type: "ping" } | { type: "pong" };

/** `/objects/batch`: each object as `<sha> <kind> <length>\n` and its bytes. */
export function encodeBatch(objects: [string, Kind, Uint8Array][]): Uint8Array {
  const enc = new TextEncoder();
  const parts = objects.flatMap(([sha, kind, b]) => [enc.encode(`${sha} ${kind} ${b.length}\n`), b]);
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}

export function decodeBatch(b: Uint8Array): [string, Kind, Uint8Array][] {
  const dec = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false });
  const out: [string, Kind, Uint8Array][] = [];
  let at = 0;
  while (at < b.length) {
    const nl = b.indexOf(10, at);
    if (nl < 0) throw new Error("bad framing");
    const [sha, kind, len, extra] = dec.decode(b.subarray(at, nl)).split(" ");
    const n = Number(len);
    if (extra !== undefined || !["blob", "tree", "commit", "chunks"].includes(kind) || !Number.isSafeInteger(n) || n < 0 || nl + 1 + n > b.length) throw new Error("bad framing");
    out.push([sha, kind as Kind, b.subarray(nl + 1, nl + 1 + n)]);
    at = nl + 1 + n;
  }
  return out;
}
