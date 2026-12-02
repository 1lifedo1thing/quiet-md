// Worker "api" (api.quiet.md): the routes of docs/design/cloud-sync.md §3.
// Every route but /v1/status and sign-in needs a session; libraries and
// objects are always looked up under the session's account, and blobs are
// kept under `u/<user id>/` in R2, so one account can never reach another's.

import { P, encodeBatch, type Libraries, type Library as LibraryBody, type Me, type MoveHead, type NewLibrary, type RenameLibrary, type Shas, type Status } from "../../shared/api";
import { isKind, isSha, objectSha, type Kind } from "../../shared/objects";
import { decodeBatch } from "../../shared/api";
import { authenticate, signIn, signOut, type Who } from "./auth";
import type { Env } from "./env";
import { ApiError, body, errorResponse, fail, json, newId, now } from "./http";

export { Account } from "./account";
export { Library } from "./library";

const blobKey = (user: string, sha: string) => `u/${user}/o/${sha}`;

export default {
  async fetch(req: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
    try {
      return await route(req, env, ctx);
    } catch (e) {
      if (e instanceof ApiError) return errorResponse(e);
      console.error(e);
      return errorResponse(new ApiError("internal", "something went wrong on our side"));
    }
  },
} satisfies ExportedHandler<Env>;

async function route(req: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
  const url = new URL(req.url);
  const parts = url.pathname.split("/").filter(Boolean);
  const m = req.method;
  const is = (method: string, ...path: string[]) => m === method && parts.length === path.length && path.every((p, i) => p === "*" || p === parts[i]);

  if (is("GET", "v1", "status")) {
    const s: Status = { ok: true, protocol: P.protocol, min_protocol: 1, min_app: env.MIN_APP ?? null, message: null };
    return json(s);
  }
  const protocol = Number(req.headers.get(P.headers.protocol));
  if (!(protocol >= 1)) fail("upgrade_required", "update Quiet to keep syncing");

  if (is("POST", "v1", "auth", "google")) return json(await signIn(env, req));

  const who = await authenticate(env, req, ctx);
  const account = env.ACCOUNT.get(env.ACCOUNT.idFromName(who.user));
  if (!(await account.take("requests", 1, P.requests_per_minute, 60_000))) fail("rate_limited", "too many requests", { retry_after: 10 });

  if (is("POST", "v1", "auth", "logout")) { await signOut(env, who); return json({}); }
  if (is("GET", "v1", "me")) return json(await me(env, who, account));

  if (is("GET", "v1", "libraries")) {
    const rows = await env.DB.prepare("SELECT * FROM libraries WHERE user_id = ? AND deleted_at IS NULL ORDER BY created_at").bind(who.user).all<any>();
    return json({ libraries: rows.results.map(library) } satisfies Libraries);
  }
  if (is("POST", "v1", "libraries")) {
    const b = await body<NewLibrary>(req);
    const name = typeof b.name === "string" ? b.name.trim().slice(0, 255) : "";
    if (!name || !Number.isSafeInteger(b.format)) fail("bad_request", "name and format");
    if (b.format > P.format) fail("upgrade_required", "the folder's format is newer than the service's");
    const id = newId("l_"), t = now();
    await env.DB.prepare("INSERT INTO libraries (id, user_id, name, format, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)").bind(id, who.user, name, b.format, t, t).run();
    return json(library({ id, name, format: b.format, head: null, created_at: t, updated_at: t, bytes: 0, files: 0 }), 201);
  }
  if (parts[0] === "v1" && parts[1] === "libraries" && parts[2]) return inLibrary(req, env, ctx, who, parts[2], parts.slice(3), url);

  if (is("POST", "v1", "objects", "missing")) {
    const b = await body<Shas>(req);
    const shas = checkShas(b.shas);
    return json({ missing: await account.missing(shas) });
  }
  if (is("POST", "v1", "objects", "upload")) return upload(req, env, who, account);
  if (is("POST", "v1", "objects", "batch")) return batch(env, who, account, checkShas((await body<Shas>(req)).shas));
  if (is("PUT", "v1", "objects", "*")) return putObject(req, env, who, account, parts[2]);
  if (is("GET", "v1", "objects", "*")) return getObject(req, env, who, account, parts[2]);

  return fail("not_found", `no route ${m} ${url.pathname}`);
}

function checkShas(shas: unknown): string[] {
  if (!Array.isArray(shas) || shas.length > P.max_shas_per_request || !shas.every(isSha)) fail("bad_request", `shas: up to ${P.max_shas_per_request} ids`);
  return shas as string[];
}

function library(r: any): LibraryBody {
  return { id: r.id, name: r.name, format: r.format, head: r.head ?? null, created: r.created_at, updated: r.updated_at, bytes: r.bytes ?? 0, files: r.files ?? 0 };
}

async function me(env: Env, who: Who, account: DurableObjectStub<import("./account").Account>): Promise<Me> {
  const u = await env.DB.prepare("SELECT id, email, name, picture, plan FROM users WHERE id = ?").bind(who.user).first<any>();
  return {
    user: { id: u.id, email: u.email, name: u.name, picture: u.picture ?? null, plan: u.plan },
    usage: await account.usage(),
    limits: { max_file_bytes: P.max_file_bytes, max_files_per_library: P.max_files_per_library, upload_bytes_per_hour: P.upload_bytes_per_hour },
  };
}

async function inLibrary(req: Request, env: Env, ctx: ExecutionContext, who: Who, id: string, rest: string[], url: URL): Promise<Response> {
  const row = await env.DB.prepare("SELECT * FROM libraries WHERE id = ? AND user_id = ? AND deleted_at IS NULL").bind(id, who.user).first<any>();
  if (!row) fail("not_found", "no such library");
  const lib = env.LIBRARY.get(env.LIBRARY.idFromName(id));
  const m = req.method, r = rest.join("/");
  if (m === "GET" && r === "") return json(library(row));
  if (m === "PATCH" && r === "") {
    const b = await body<RenameLibrary>(req);
    const name = typeof b.name === "string" ? b.name.trim().slice(0, 255) : "";
    if (!name) fail("bad_request", "name");
    await env.DB.prepare("UPDATE libraries SET name = ?, updated_at = ? WHERE id = ?").bind(name, now(), id).run();
    return json(library({ ...row, name }));
  }
  if (m === "DELETE" && r === "") {
    // Restorable for 30 days from the account page; removed for good by the deletion queue after that.
    await env.DB.prepare("UPDATE libraries SET deleted_at = ? WHERE id = ?").bind(now(), id).run();
    return json({});
  }
  if (m === "GET" && r === "head") return json(await lib.head());
  if (m === "POST" && r === "head") {
    const b = await body<MoveHead>(req);
    if (!isSha(b.commit) || !(b.expect === null || isSha(b.expect))) fail("bad_request", "expect and commit");
    const moved = await lib.move(who.user, b.expect, b.commit, who.device);
    if (!moved.ok) fail(moved.code, moved.message, { ...(moved.missing ? { missing: moved.missing } : {}), ...(moved.retry_after ? { retry_after: moved.retry_after } : {}) });
    const ok = moved as Extract<typeof moved, { ok: true }>;
    // The indexes catch up after answering: the head is what counts.
    ctx.waitUntil(index(env, id, ok.head.commit!, ok.head.seq, ok.entry.time, ok.entry.device_name, ok.changes));
    return json(ok.head);
  }
  if (m === "GET" && r === "log") {
    const before = Number(url.searchParams.get("before") ?? Number.MAX_SAFE_INTEGER);
    const limit = Math.min(500, Math.max(1, Number(url.searchParams.get("limit") ?? 100)));
    return json({ commits: await lib.log(before, limit) });
  }
  if (m === "GET" && r === "history") {
    const path = url.searchParams.get("path");
    if (!path) fail("bad_request", "path");
    const rows = await env.DB.prepare("SELECT commit_sha, sha, size, time, device_name FROM file_versions WHERE library_id = ? AND path = ? ORDER BY seq DESC LIMIT 500").bind(id, path).all<any>();
    return json({ versions: rows.results.map((v) => ({ commit: v.commit_sha, sha: v.sha, size: v.size, time: v.time, device_name: v.device_name })) });
  }
  if (m === "GET" && r === "live") {
    if (req.headers.get("Upgrade") !== "websocket") fail("bad_request", "expected a WebSocket");
    const u = new URL(req.url);
    u.searchParams.set("device", who.device);
    return lib.fetch(new Request(u, req));
  }
  return fail("not_found", `no route ${m} ${url.pathname}`);
}

async function index(env: Env, lib: string, commit: string, seq: number, time: number, device: string, changes: { path: string; sha: string | null; size: number }[]) {
  const ins = env.DB.prepare("INSERT OR IGNORE INTO file_versions (library_id, path, seq, commit_sha, sha, size, time, device_name) VALUES (?, ?, ?, ?, ?, ?, ?, ?)");
  const stmts = changes.map((c) => ins.bind(lib, c.path, seq, commit, c.sha, c.size, time, device));
  stmts.push(env.DB.prepare("UPDATE libraries SET head = ?, updated_at = ? WHERE id = ?").bind(commit, now(), lib));
  for (let i = 0; i < stmts.length; i += 100) await env.DB.batch(stmts.slice(i, i + 100));
}

async function putObject(req: Request, env: Env, who: Who, account: DurableObjectStub<import("./account").Account>, sha: string): Promise<Response> {
  const kind = req.headers.get(P.headers.object);
  if (!isSha(sha) || !isKind(kind)) fail("bad_request", `an object id and ${P.headers.object}`);
  const len = Number(req.headers.get("Content-Length") ?? 0);
  if (len > P.max_request_bytes) fail("too_large", "an object is at most 32 MB");
  const bytes = new Uint8Array(await req.arrayBuffer());
  if (bytes.length > P.max_request_bytes) fail("too_large", "an object is at most 32 MB");
  if ((await objectSha(kind as Kind, bytes)) !== sha) fail("bad_object", "the object doesn't match its id");
  if (!(await account.take("upload", bytes.length, P.upload_bytes_per_hour, 3_600_000))) fail("rate_limited", "uploading too much at once", { retry_after: 60 });
  if (kind === "blob") {
    if (!(await account.reserve(sha, bytes.length))) fail("quota_exceeded", "the account's space is full");
    try { await env.OBJECTS.put(blobKey(who.user, sha), bytes); }
    catch (e) { await account.release(sha); throw e; }
    await account.stored(sha);
  } else if (bytes.length > 4 * 1024 * 1024) {
    fail("too_large", "a tree, commit or chunk list is at most 4 MB");
  } else if (!(await account.putSmall(sha, kind as Kind, bytes.buffer as ArrayBuffer))) {
    fail("quota_exceeded", "the account's space is full");
  }
  return json({});
}

async function getObject(req: Request, env: Env, who: Who, account: DurableObjectStub<import("./account").Account>, sha: string): Promise<Response> {
  if (!isSha(sha)) fail("bad_request", "an object id");
  const hint = req.headers.get(P.headers.object);
  if (hint !== "blob") {
    const [hit] = await account.getSmall([sha]);
    if (hit) return new Response(hit.bytes, { headers: { [P.headers.object]: hit.kind, "Content-Type": "application/octet-stream", "Cache-Control": "private, max-age=31536000, immutable" } });
  }
  const o = await env.OBJECTS.get(blobKey(who.user, sha));
  if (!o) fail("not_found", "no such object");
  return new Response(o!.body, { headers: { [P.headers.object]: "blob", "Content-Type": "application/octet-stream", "Cache-Control": "private, max-age=31536000, immutable" } });
}

/** Many objects in one response, up to MAX_BATCH_BYTES; what's left out is asked for again. */
async function batch(env: Env, who: Who, account: DurableObjectStub<import("./account").Account>, shas: string[]): Promise<Response> {
  const small = new Map((await account.getSmall(shas)).map((o) => [o.sha, [o.kind, new Uint8Array(o.bytes)] as const]));
  const out: [string, Kind, Uint8Array][] = [];
  let size = 0;
  // Each blob is one R2 read; stay well inside a request's subrequest budget.
  let reads = 0;
  for (const s of shas) {
    let got = small.get(s);
    if (!got) {
      if (++reads > 32) break;
      const o = await env.OBJECTS.get(blobKey(who.user, s));
      if (!o) continue;
      if (size > 0 && size + o.size > P.max_batch_bytes) break;
      got = ["blob", new Uint8Array(await o.arrayBuffer())];
    }
    if (size > 0 && size + got[1].length > P.max_batch_bytes) break;
    size += got[1].length;
    out.push([s, got[0], got[1]]);
  }
  return new Response(encodeBatch(out), { headers: { "Content-Type": "application/octet-stream" } });
}

/** Many objects in one request, framed as `/objects/batch` answers. */
async function upload(req: Request, env: Env, who: Who, account: DurableObjectStub<import("./account").Account>): Promise<Response> {
  if (Number(req.headers.get("Content-Length") ?? 0) > P.max_request_bytes) fail("too_large", "an upload is at most 32 MB");
  const bytes = new Uint8Array(await req.arrayBuffer());
  if (bytes.length > P.max_request_bytes) fail("too_large", "an upload is at most 32 MB");
  let objs: [string, Kind, Uint8Array][];
  try { objs = decodeBatch(bytes); } catch { return fail("bad_request", "bad framing"); }
  if (objs.length > P.max_upload_objects) fail("bad_request", `at most ${P.max_upload_objects} objects`);
  for (const [sha, kind, b] of objs) {
    if (!isSha(sha)) fail("bad_request", "an object id");
    if (kind !== "blob" && b.length > 4 * 1024 * 1024) fail("too_large", "a tree, commit or chunk list is at most 4 MB");
    if ((await objectSha(kind, b)) !== sha) fail("bad_object", `object ${sha} doesn't match its id`);
  }
  if (!(await account.take("upload", bytes.length, P.upload_bytes_per_hour, 3_600_000))) fail("rate_limited", "uploading too much at once", { retry_after: 60 });
  const r = await account.accept(objs.map(([sha, kind, b]) => ({ sha, kind, size: b.length, ...(kind === "blob" ? {} : { bytes: b.slice().buffer as ArrayBuffer }) })));
  if (!r.ok) fail("quota_exceeded", "the account's space is full");
  const blobs = new Map(objs.map(([s, , b]) => [s, b]));
  await Promise.all(r.put.map((s) => env.OBJECTS.put(blobKey(who.user, s), blobs.get(s)!)));
  if (r.put.length) await account.storedMany(r.put);
  return json({});
}
