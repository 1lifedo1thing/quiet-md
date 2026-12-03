// Signing in (docs/design/cloud-sync.md §4): the app sends Google's
// id_token, we check it against Google's keys and our client ids, find or
// make the account, and hand back a session token of our own. Only the
// token's SHA-256 is stored. The web Worker signs in through the same code
// (Internal.signIn), with the nonce it sent Google.

import { createRemoteJWKSet, jwtVerify } from "jose";
import { P, type GoogleSignIn, type SignedIn, type User } from "../../shared/api";
import type { Env } from "./env";
import { ApiError, body, fail, newId, now, sha256hex } from "./http";
import { clientIp, ipHash, limitSignIn } from "./limiter";

const GOOGLE_KEYS = createRemoteJWKSet(new URL("https://www.googleapis.com/oauth2/v3/certs"));
const DAY = 86_400_000;
/** How long a session lasts since last used, by kind (§4.2). */
/** Where the `test:` sign-in may work (with TEST_AUTH_SECRET set); never prod. */
export const TEST_ENVIRONMENTS = new Set(["staging", "dev"]);

export const LIFETIME: Record<string, number> = { app: 365 * DAY, cli: 90 * DAY, web: 30 * DAY };

/** `web`: the request came with app.quiet.md's cookie, not a bearer token. */
export interface Who { user: string; session: string; device: string; device_name: string; web: boolean }

interface Identity { subject: string; email: string; name: string; picture: string | null; quota?: number }

async function google(env: Env, token: string, nonce?: string): Promise<Identity> {
  if (env.DEV_AUTH === "1" && env.ENVIRONMENT === "dev" && token.startsWith("dev:")) {
    const email = token.slice(4);
    return { subject: `dev-${email}`, email, name: email.split("@")[0], picture: null };
  }
  const secret = env.TEST_AUTH_SECRET;
  // Only where named: an environment without ENVIRONMENT set, or with a typo in it, never takes it.
  if (secret && secret.length >= 32 && TEST_ENVIRONMENTS.has(env.ENVIRONMENT) && token.startsWith("test:")) {
    const [, given, email] = token.split(":");
    if (email && /^[^@\s]+@[^@\s]+$/.test(email) && (await sha256hex(given ?? "")) === (await sha256hex(secret)))
      // `quota-<bytes>@…` gets that much space, for testing a full account.
      return { subject: `test-${email}`, email, name: email.split("@")[0], picture: null, quota: Number(email.match(/^quota-(\d+)@/)?.[1] ?? NaN) || undefined };
    return fail("unauthorized", "bad test sign-in");
  }
  const audience = env.GOOGLE_CLIENT_IDS.split(",").map((s) => s.trim()).filter(Boolean);
  if (!audience.length) fail("unavailable", "sign-in isn't set up");
  try {
    const { payload: p } = await jwtVerify(token, GOOGLE_KEYS, { issuer: ["https://accounts.google.com", "accounts.google.com"], audience });
    if (p.email_verified !== true || typeof p.email !== "string" || typeof p.sub !== "string") fail("unauthorized", "the Google account's email isn't verified");
    if (nonce !== undefined && p.nonce !== nonce) fail("unauthorized", "the Google sign-in doesn't match this request");
    return { subject: p.sub!, email: p.email as string, name: typeof p.name === "string" ? p.name : "", picture: typeof p.picture === "string" ? p.picture : null };
  } catch (e) {
    if (e instanceof ApiError) throw e;
    return fail("unauthorized", "the Google sign-in couldn't be verified");
  }
}

/** What every client says when the closed beta turns a sign-in away (each in its own words and languages, the same sentence). */
export const CLOSED_BETA = "Quiet sync is in a closed beta, and this Google account isn't on the list yet.";

/** Whether `email` (Google's, verified) is on the closed beta's list, itself or by its domain. */
async function invited(env: Env, email: string): Promise<boolean> {
  const e = email.trim().toLowerCase(), domain = e.slice(e.lastIndexOf("@"));
  return !!(await env.DB.prepare("SELECT 1 FROM allowlist WHERE entry IN (?, ?) LIMIT 1").bind(e, domain).first());
}

export async function signIn(env: Env, req: Request): Promise<SignedIn> {
  const ip = clientIp(req);
  await limitSignIn(env, ip);
  const b = await body<GoogleSignIn>(req);
  if (typeof b.id_token !== "string") fail("bad_request", "id_token");
  return signInWith(env, b, req.headers.get(P.headers.app) ?? "", undefined, ip);
}

/** Finds or makes the account behind a Google id_token and opens a session of the platform's kind. */
export async function signInWith(env: Env, b: GoogleSignIn, appVersion: string, nonce?: string, ip: string | null = null): Promise<SignedIn> {
  const id = await google(env, b.id_token, nonce);
  const t = now();
  let row = await env.DB.prepare("SELECT u.* FROM identities i JOIN users u ON u.id = i.user_id WHERE i.provider = 'google' AND i.subject = ?").bind(id.subject).first<any>();
  if (row?.deleted_at) fail("forbidden", "this account is being deleted");
  if (!row) {
    // The closed beta: a new account only for someone on the list (existing ones keep working).
    if (env.SIGNUP !== "open" && !(await invited(env, id.email))) fail("closed_beta", CLOSED_BETA);
    const uid = newId("u_");
    const quota = id.quota ?? P.quota_bytes;
    if (quota !== P.quota_bytes) await env.ACCOUNT.get(env.ACCOUNT.idFromName(uid)).setQuota(quota);
    await env.DB.batch([
      env.DB.prepare("INSERT INTO users (id, email, name, picture, quota_bytes, created_at) VALUES (?, ?, ?, ?, ?, ?)").bind(uid, id.email, id.name, id.picture, quota, t),
      env.DB.prepare("INSERT INTO identities (provider, subject, user_id, email, created_at) VALUES ('google', ?, ?, ?, ?)").bind(id.subject, uid, id.email, t),
    ]);
    row = { id: uid, email: id.email, name: id.name, picture: id.picture, plan: "beta" };
  } else if (row.email !== id.email || row.name !== id.name || row.picture !== id.picture) {
    await env.DB.prepare("UPDATE users SET email = ?, name = ?, picture = ? WHERE id = ?").bind(id.email, id.name, id.picture, row.id).run();
  }
  const kind = b.platform === "cli" ? "cli" : b.platform === "web" ? "web" : "app";
  const token = `qs_${newId("")}${newId("")}`;
  await env.DB.batch([
    env.DB.prepare("INSERT INTO sessions (token_hash, user_id, kind, device_id, device_name, platform, app_version, created_at, last_seen, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
      .bind(await sha256hex(token), row.id, kind, String(b.device_id ?? ""), String(b.device_name ?? "").slice(0, 200), String(b.platform ?? ""), appVersion.slice(0, 100), t, t, t + LIFETIME[kind]),
    env.DB.prepare("INSERT INTO audit (user_id, kind, detail, ip_hash, time) VALUES (?, 'sign_in', ?, ?, ?)").bind(row.id, kind, ip ? await ipHash(ip) : null, t),
  ]);
  const user: User = { id: row.id, email: id.email, name: id.name, picture: id.picture, plan: row.plan ?? "beta" };
  return { token, user };
}

/** app.quiet.md's session cookie (cloud/web), which the web client's requests carry. */
export const WEB_COOKIE = "__Host-quiet_session";

/**
 * The web client's session (docs/design/cloud-sync.md §12): app.quiet.md
 * passes its own `/v1/*` requests here unchanged (a service binding), so
 * they keep app.quiet.md's address and its HttpOnly cookie. Only for those,
 * and only when they come from a page of that site: a change (and a
 * WebSocket, which browsers open with an Origin) must name it as its Origin;
 * a plain read may go without one (SameSite=Lax keeps other sites' requests
 * from carrying the cookie, and none of them can set the protocol header).
 */
function webToken(env: Env, req: Request): string | null {
  if (!env.PUBLIC_WEB) return null;
  const url = new URL(req.url);
  if (url.origin !== env.PUBLIC_WEB) return null;
  const origin = req.headers.get("Origin");
  const read = (req.method === "GET" || req.method === "HEAD") && req.headers.get("Upgrade")?.toLowerCase() !== "websocket";
  // A read without an Origin (a same-origin GET carries none) is taken only when the browser
  // doesn't say it came from elsewhere: a link or a form on another site is Sec-Fetch-Site cross-site.
  const site = req.headers.get("Sec-Fetch-Site");
  if (origin ? origin !== env.PUBLIC_WEB : read ? site !== null && site !== "same-origin" && site !== "none" : site !== "same-origin") return null;
  for (const part of (req.headers.get("Cookie") ?? "").split(";")) {
    const i = part.indexOf("=");
    if (i > 0 && part.slice(0, i).trim() === WEB_COOKIE) return part.slice(i + 1).trim().match(/^qs_[a-z2-7]{20,80}$/)?.[0] ?? null;
  }
  return null;
}

/** Which browser a web session's request comes from: one web session may sync in several tabs over time, each browser a device of its own. */
function webDevice(req: Request): string {
  const d = req.headers.get("Quiet-Device") ?? new URL(req.url).searchParams.get("device") ?? "";
  return /^[A-Za-z0-9-]{8,64}$/.test(d) ? d : "web";
}

/** The session behind `Authorization: Bearer` (or the web client's cookie), its expiry slid forward (at most once an hour). */
export async function authenticate(env: Env, req: Request, ctx: ExecutionContext): Promise<Who> {
  const bearer = req.headers.get("Authorization")?.match(/^Bearer (qs_[a-z2-7]+)$/)?.[1];
  const web = bearer ? null : webToken(env, req);
  const token = bearer ?? web;
  if (!token) return fail("unauthorized", "sign in");
  const hash = await sha256hex(token);
  const s = await env.DB.prepare("SELECT s.user_id, s.kind, s.device_id, s.device_name, s.last_seen, s.expires_at, s.revoked_at, u.deleted_at FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?").bind(hash).first<any>();
  const t = now();
  if (!s || s.revoked_at || s.deleted_at || s.expires_at < t || (web && s.kind !== "web")) return fail("unauthorized", "the sign-in ran out; sign in again");
  if (t - s.last_seen > 3_600_000) {
    ctx.waitUntil(env.DB.prepare("UPDATE sessions SET last_seen = ?, expires_at = ? WHERE token_hash = ?").bind(t, t + LIFETIME[s.kind as string], hash).run());
  }
  return { user: s.user_id, session: hash, device: web ? webDevice(req) : s.device_id, device_name: s.device_name ?? "", web: !!web };
}

export async function signOut(env: Env, who: Who) {
  await env.DB.prepare("UPDATE sessions SET revoked_at = ? WHERE token_hash = ?").bind(now(), who.session).run();
}
