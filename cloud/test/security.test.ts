// The pre-launch security review (docs/design/cloud-security-review.md): what it found,
// kept from coming back.
import { SELF } from "cloudflare:test";
import { describe, expect, it } from "vitest";
import { internalApi } from "../api/src/ops";
import api from "../api/src/index";
import web, { type Env as WebEnv } from "../web/src/index";
import { E, call, newLibrary, put, signIn } from "./helpers";

const WEB = "http://localhost:8788"; // PUBLIC_WEB in dev
const SECRET = "s".repeat(40);

function webEnv(over: Partial<WebEnv> = {}): WebEnv {
  return { ENVIRONMENT: "dev", API: "http://localhost:8787", DB: E.DB, INTERNAL: internalApi(E), GOOGLE_WEB_CLIENT_ID: "", API_WORKER: { fetch: (r: Request) => SELF.fetch(r) }, ASSETS: { fetch: async () => new Response("", { status: 404 }) }, ...over } as WebEnv;
}

async function webSignIn(email: string): Promise<string> {
  const r = await web.fetch(new Request(`${WEB}/auth/test`, { method: "POST", headers: { Origin: WEB, "Content-Type": "application/x-www-form-urlencoded" }, body: new URLSearchParams({ id_token: `dev:${email}` }), redirect: "manual" }), webEnv());
  return r.headers.get("Set-Cookie")!.split(";")[0];
}

const ctx = () => ({ waitUntil() {}, passThroughOnException() {}, props: {} }) as unknown as ExecutionContext;
const signInAs = (env: any, token: string) => api.fetch(new Request("https://api.test/v1/auth/google", { method: "POST", headers: { "Quiet-Protocol": "1", "Content-Type": "application/json" }, body: JSON.stringify({ id_token: token, platform: "cli" }) }), env, ctx());

describe("security review", () => {
  it("takes the test sign-in only in staging and dev, never in prod or an environment without a name", async () => {
    for (const ENVIRONMENT of ["prod", "", "production", "Staging"]) {
      const r = await signInAs({ ...E, ENVIRONMENT, DEV_AUTH: undefined, TEST_AUTH_SECRET: SECRET, GOOGLE_CLIENT_IDS: "x" }, `test:${SECRET}:t@example.com`);
      expect(r.status, ENVIRONMENT).toBe(401);
    }
    expect((await signInAs({ ...E, ENVIRONMENT: "staging", DEV_AUTH: undefined, TEST_AUTH_SECRET: SECRET }, `test:${SECRET}:t@example.com`)).status).toBe(200);
    // The web Worker's /auth/test is not a route in prod at all.
    for (const ENVIRONMENT of ["prod", ""]) {
      const r = await web.fetch(new Request(`${WEB}/auth/test`, { method: "POST", headers: { Origin: WEB, "Content-Type": "application/x-www-form-urlencoded" }, body: new URLSearchParams({ id_token: `test:${SECRET}:t@example.com` }), redirect: "manual" }), webEnv({ ENVIRONMENT }));
      expect(r.headers.get("Set-Cookie") ?? "", ENVIRONMENT).not.toContain("quiet_session=qs_");
      expect(r.status, ENVIRONMENT).toBe(404);
    }
  });

  it("refuses the cookie on a request another site started (a link, a form), even a read", async () => {
    const cookie = await webSignIn("csrf@example.com");
    const v1 = (path: string, h: Record<string, string>, method = "GET") => SELF.fetch(`${WEB}${path}`, { method, headers: { Cookie: cookie, ...h } });
    // The page's own reads: same-origin, no Origin header.
    expect((await v1("/v1/me", { "Quiet-Protocol": "1", "Sec-Fetch-Site": "same-origin" })).status).toBe(200);
    // A link from another site: the protocol only in the query, no Origin, cross-site.
    expect((await v1("/v1/me?protocol=1", { "Sec-Fetch-Site": "cross-site", "Sec-Fetch-Mode": "navigate" })).status).toBe(426);
    // Even with the header (not something a link can send), a cross-site or same-site read is refused.
    expect((await v1("/v1/me", { "Quiet-Protocol": "1", "Sec-Fetch-Site": "cross-site" })).status).toBe(401);
    expect((await v1("/v1/me", { "Quiet-Protocol": "1", "Sec-Fetch-Site": "same-site" })).status).toBe(401);
    // A same-site form POST (no Origin) is refused.
    expect((await v1("/v1/libraries", { "Quiet-Protocol": "1", "Sec-Fetch-Site": "same-site", "Content-Type": "text/plain" }, "POST")).status).toBe(401);
  });

  it("doesn't delete the account with the web cookie alone (the account page wants a recent sign-in)", async () => {
    const email = "nodelete@example.com";
    const cookie = await webSignIn(email);
    const r = await SELF.fetch(`${WEB}/v1/me`, { method: "DELETE", headers: { Cookie: cookie, Origin: WEB, "Quiet-Protocol": "1", "Content-Type": "application/json" }, body: JSON.stringify({ confirm: email }) });
    expect(r.status).toBe(403);
    expect((await SELF.fetch(`${WEB}/v1/me`, { headers: { Cookie: cookie, "Quiet-Protocol": "1" } })).status).toBe(200);
  });

  it("serves every answer as data: not sniffed, not run as a page under the site's origin", async () => {
    const t = await signIn("headers@example.com");
    const sha = await put(t, "blob", new TextEncoder().encode("<script>alert(1)</script>"));
    for (const r of [await call(t, "GET", `/v1/objects/${sha}`), await call(t, "GET", "/v1/me"), await call(null, "GET", "/v1/status"), await call(t, "GET", "/v1/nowhere")]) {
      expect(r.headers.get("X-Content-Type-Options")).toBe("nosniff");
      expect(r.headers.get("Content-Security-Policy")).toContain("sandbox");
    }
  });

  it("leaves nothing of the account in the browser after signing out", async () => {
    const cookie = await webSignIn("signout@example.com");
    const r = await web.fetch(new Request(`${WEB}/auth/sign-out`, { method: "POST", headers: { Cookie: cookie, Origin: WEB }, redirect: "manual" }), webEnv());
    expect(r.status).toBe(303);
    expect(r.headers.get("Clear-Site-Data")).toBe('"cache", "storage"');
    expect((await SELF.fetch(`${WEB}/v1/me`, { headers: { Cookie: cookie, "Quiet-Protocol": "1" } })).status).toBe(401);
  });

  it("keeps one account out of another's libraries and objects", async () => {
    const a = await signIn("tenant-a@example.com"), b = await signIn("tenant-b@example.com");
    const lib = await newLibrary(a, "A's");
    const sha = await put(a, "blob", new TextEncoder().encode("A's secret"));
    expect((await call(b, "GET", `/v1/objects/${sha}`)).status).toBe(404);
    expect((await call(b, "GET", `/v1/objects/${sha}`, undefined, { "Quiet-Object": "blob" })).status).toBe(404);
    for (const [m, p] of [["GET", ""], ["GET", "/head"], ["GET", "/log"], ["POST", "/history"], ["PATCH", ""], ["DELETE", ""], ["POST", "/changes"], ["POST", "/restore"], ["GET", "/live"]] as const)
      expect((await call(b, m, `/v1/libraries/${lib}${p}`, m === "GET" || m === "DELETE" ? undefined : { name: "x", from: null, commit: sha, path: "a.md" })).status, `${m} ${p}`).toBe(404);
    expect((await call(b, "POST", `/v1/libraries/${lib}/undelete`)).status).toBe(404);
  });
});

describe("logs", () => {
  it("asks for a file's history with the path in the body, never in the address", async () => {
    const t = await signIn("history-body@example.com");
    const lib = await newLibrary(t, "H");
    const r = await call(t, "POST", `/v1/libraries/${lib}/history`, { path: "工作/周报.xml" });
    expect(r.status).toBe(200);
    expect(await r.json()).toEqual({ versions: [] });
    expect((await call(t, "POST", `/v1/libraries/${lib}/history`, {})).status).toBe(400);
    // The old address is gone, so no client can keep putting names in it.
    expect((await call(t, "GET", `/v1/libraries/${lib}/history?path=a.md`)).status).toBe(404);
  });
});
