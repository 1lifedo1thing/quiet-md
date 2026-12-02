// The pages' frame: one stylesheet in the product site's colours and type
// (site/public/index.html), light and dark, phone width up. No scripts at
// all: forms post, the server redirects.

export const h = (s: unknown) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);

const CSS = `
:root {
  color-scheme: light dark;
  --bg: #eef2f0; --bg-wash: #e3ebe6; --card: #ffffff; --line: rgba(29, 33, 31, .1);
  --ink: #1d211f; --ink-2: #4a514d; --ink-3: #6d7570;
  --accent: #23663d; --accent-2: #2f7d4f; --accent-soft: #cfe5d6; --on-accent: #ffffff;
  --danger: #b42318; --danger-soft: #fdecea; --warn-soft: #fff4d6; --ok-soft: #e3f2e8;
  --shadow: 0 0 0 .5px rgba(0, 0, 0, .08), 0 8px 28px -12px rgba(20, 40, 30, .22);
  --font: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Hiragino Sans GB", "Segoe UI", "Microsoft YaHei", Inter, Helvetica, Arial, sans-serif;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #121413; --bg-wash: #17201b; --card: #1c1f1d; --line: rgba(255, 255, 255, .09);
    --ink: #eceeed; --ink-2: #b9c0bc; --ink-3: #8b938e;
    --accent: #5fbf85; --accent-2: #4caa72; --accent-soft: #24432f; --on-accent: #0d1a12;
    --danger: #ff8a80; --danger-soft: #3a1f1d; --warn-soft: #3a3220; --ok-soft: #1f3326;
    --shadow: 0 0 0 .5px rgba(255, 255, 255, .08), 0 8px 28px -12px rgba(0, 0, 0, .6);
  }
}
* { box-sizing: border-box; }
html, body { margin: 0; }
body {
  font: 15px/1.55 var(--font); color: var(--ink); -webkit-font-smoothing: antialiased;
  background: radial-gradient(ellipse 80% 50% at 50% -10%, var(--bg-wash), var(--bg) 70%) fixed, var(--bg);
  min-height: 100svh; display: flex; flex-direction: column;
}
a { color: var(--accent); text-underline-offset: 3px; }
nav { display: flex; align-items: center; justify-content: space-between; gap: 12px; height: 64px; padding: 0 max(16px, 3vw); }
.brand { display: flex; align-items: center; gap: 10px; color: var(--ink); text-decoration: none; font-weight: 650; font-size: 17px; letter-spacing: -.01em; }
.brand img { width: 28px; height: 28px; border-radius: 7px; }
nav .links { display: flex; gap: 6px; align-items: center; }
main { width: min(720px, 100%); margin: 0 auto; padding: 8px 16px 48px; flex: 1; }
main.narrow { width: min(480px, 100%); }
h1 { font-size: clamp(28px, 6vw, 40px); line-height: 1.15; letter-spacing: -.025em; font-weight: 650; margin: 24px 0 8px; }
h2 { font-size: 17px; letter-spacing: -.01em; font-weight: 650; margin: 0 0 4px; }
p { margin: 8px 0; }
.lede { color: var(--ink-2); font-size: 16px; }
.muted { color: var(--ink-3); font-size: 13.5px; }
.card { background: var(--card); border-radius: 14px; box-shadow: var(--shadow); padding: 20px; margin: 16px 0; }
.card > :first-child { margin-top: 0; }
.row { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.row.between { justify-content: space-between; }
.grow { flex: 1; min-width: 0; }
.btn {
  display: inline-flex; align-items: center; justify-content: center; gap: 8px; height: 36px; padding: 0 14px; border-radius: 9px;
  font: 550 14px/1 var(--font); text-decoration: none; cursor: pointer; white-space: nowrap;
  color: var(--ink); background: transparent; border: 1px solid var(--line);
}
.btn:hover { background: var(--bg); }
.btn.primary { background: var(--ink); color: var(--card); border-color: transparent; }
.btn.primary:hover { opacity: .88; }
.btn.danger { color: var(--danger); }
.btn.danger.solid { background: var(--danger); color: #fff; border-color: transparent; }
.btn.big { height: 46px; padding: 0 20px; font-size: 15.5px; border-radius: 12px; }
.btn[disabled], .btn.disabled { opacity: .45; pointer-events: none; }
.btn svg { width: 18px; height: 18px; }
form { margin: 0; }
form.inline { display: inline; }
input[type=text], input[type=email] {
  height: 38px; padding: 0 12px; border-radius: 9px; border: 1px solid var(--line); background: var(--bg); color: var(--ink);
  font: 15px var(--font); width: 100%;
}
label.check { display: inline-flex; gap: 8px; align-items: center; font-size: 14px; color: var(--ink-2); }
.avatar { width: 44px; height: 44px; border-radius: 50%; background: var(--accent-soft); color: var(--accent); display: grid; place-items: center; font-weight: 650; font-size: 18px; overflow: hidden; flex: none; }
.avatar img { width: 100%; height: 100%; object-fit: cover; }
.bar { display: flex; height: 10px; border-radius: 99px; overflow: hidden; background: var(--bg); box-shadow: inset 0 0 0 1px var(--line); margin: 12px 0 8px; }
.bar i { display: block; height: 100%; }
.bar .cur { background: var(--accent-2); }
.bar .his { background: var(--accent-soft); }
.legend { display: flex; flex-wrap: wrap; gap: 4px 16px; font-size: 13.5px; color: var(--ink-2); }
.legend b { display: inline-block; width: 9px; height: 9px; border-radius: 3px; margin-right: 6px; vertical-align: 0; }
ul.list { list-style: none; padding: 0; margin: 8px 0 0; }
ul.list li { display: flex; align-items: center; gap: 12px; padding: 12px 0; border-top: 1px solid var(--line); flex-wrap: wrap; }
ul.list li:first-child { border-top: 0; }
.name { font-weight: 600; overflow-wrap: anywhere; }
.note { border-radius: 10px; padding: 10px 14px; margin: 16px 0; font-size: 14px; }
.note.ok { background: var(--ok-soft); }
.note.warn { background: var(--warn-soft); }
.note.err { background: var(--danger-soft); color: var(--danger); }
.danger-zone { box-shadow: var(--shadow), inset 0 0 0 1px var(--danger-soft); }
.center { text-align: center; }
.big-icon { width: 56px; height: 56px; margin: 12vh auto 0; color: var(--accent); }
.prose h2 { margin: 28px 0 6px; }
.prose ul { padding-left: 20px; }
.prose li { margin: 4px 0; }
.badge { display: inline-block; padding: 1px 8px; border-radius: 99px; font-size: 12px; font-weight: 600; background: var(--accent-soft); color: var(--accent); vertical-align: 2px; }
.badge.warn { background: var(--warn-soft); color: var(--ink-2); }
footer { display: flex; justify-content: center; flex-wrap: wrap; gap: 6px 18px; padding: 24px 16px 32px; font-size: 13px; color: var(--ink-3); }
footer a { color: var(--ink-3); }
@media (max-width: 520px) { .card { padding: 16px; } ul.list li .btn { height: 32px; } }
`;

export interface PageOpts { title: string; signedIn?: boolean; narrow?: boolean; refresh?: number; status?: number; noindex?: boolean }

export const ICON = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">`;
export const GOOGLE = `<svg viewBox="0 0 48 48" aria-hidden="true"><path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z"/><path fill="#FF3D00" d="m6.3 14.7 6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z"/><path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-8l-6.5 5C9.5 39.6 16.2 44 24 44z"/><path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z"/></svg>`;

export function page(o: PageOpts, body: string, headers: Record<string, string> = {}): Response {
  const nav = o.signedIn
    ? `<div class="links"><a class="btn" href="/account">Account</a><form class="inline" method="post" action="/auth/sign-out"><button class="btn">Sign out</button></form></div>`
    : `<div class="links"><a class="btn" href="https://quiet.md">quiet.md</a></div>`;
  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">` +
    `<title>${h(o.title)}</title><meta name="color-scheme" content="light dark"><link rel="icon" href="https://quiet.md/icon.png">` +
    (o.refresh ? `<meta http-equiv="refresh" content="${o.refresh}">` : "") + (o.noindex ? `<meta name="robots" content="noindex">` : "") +
    `<style>${CSS}</style></head><body>` +
    `<nav><a class="brand" href="/"><img src="https://quiet.md/icon.png" alt="">Quiet</a>${nav}</nav>` +
    `<main${o.narrow ? ` class="narrow"` : ""}>${body}</main>` +
    `<footer><a href="/privacy">Privacy</a><a href="/terms">Terms</a><a href="/status">Status</a><a href="https://quiet.md">quiet.md</a></footer></body></html>`;
  return new Response(html, { status: o.status ?? 200, headers: { "Content-Type": "text/html; charset=utf-8", ...SECURITY, ...headers } });
}

export const SECURITY: Record<string, string> = {
  "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; img-src https://quiet.md https://*.googleusercontent.com data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
  "X-Frame-Options": "DENY",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  "Strict-Transport-Security": "max-age=31536000",
};

export function bytes(n: number): string {
  // Binary multiples, so the 2 GiB quota reads "2 GB" as the product says.
  if (n < 1024) return `${n} B`;
  const u = ["KB", "MB", "GB", "TB"];
  let v = n, i = -1;
  do { v /= 1024; i++; } while (v >= 1024 && i < u.length - 1);
  return `${v >= 100 ? Math.round(v) : v.toFixed(1).replace(/\.0$/, "")} ${u[i]}`;
}

export function ago(ms: number, t = Date.now()): string {
  const s = Math.max(0, Math.round((t - ms) / 1000));
  if (s < 60) return "just now";
  const m = Math.round(s / 60); if (m < 60) return `${m} minute${m === 1 ? "" : "s"} ago`;
  const hr = Math.round(m / 60); if (hr < 24) return `${hr} hour${hr === 1 ? "" : "s"} ago`;
  const d = Math.round(hr / 24); if (d < 60) return `${d} day${d === 1 ? "" : "s"} ago`;
  return date(ms);
}

export const date = (ms: number) => new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
export const time = (ms: number) => `${date(ms)}, ${new Date(ms).toISOString().slice(11, 16)} UTC`;
