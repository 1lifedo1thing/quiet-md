// Worker "web" (app.quiet.md), lane L2 of docs/design/cloud-sync.md §14.
// The skeleton: the page the desktop sign-in shows when it is done, and
// placeholders for the rest. Sign-in for the web (authorization code with
// PKCE, a __Host- cookie), the account page, privacy, terms and status come
// next.

interface Env { ENVIRONMENT: string; API: string; DB: D1Database }

const page = (title: string, body: string) => new Response(
  `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">` +
  `<title>${title}</title><style>body{font:15px/1.5 system-ui,sans-serif;max-width:32rem;margin:20vh auto;padding:0 16px;color:#111}` +
  `@media(prefers-color-scheme:dark){body{background:#111;color:#eee}}</style><h1>${title}</h1>${body}</html>`,
  { headers: { "Content-Type": "text/html; charset=utf-8", "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'", "X-Frame-Options": "DENY" } });

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(req.url);
    if (pathname === "/signed-in") return page("Signed in", "<p>You can go back to Quiet now.</p>");
    if (pathname === "/") return page("Quiet", "<p>Your folders on all your computers. Sign in from the Quiet app.</p>");
    return new Response("Not found", { status: 404 });
  },
} satisfies ExportedHandler<Env>;
