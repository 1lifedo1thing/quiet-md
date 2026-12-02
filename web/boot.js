// Starts the web client (cloud.html). web/build-cloud.sh fills in where each file is (their
// names change with their content: they are kept a year, and only the page is asked for
// again), and the wasm's size, for the bar.
window.QUIET_ASSETS = {/*ASSETS*/};
// Says to src/web.rs that this page is the cloud client, not the site's demo, and keeps
// this load's errors for debugging.
window.QUIET_CLOUD = true;
window.quietErrors = [];
const err = console.error.bind(console);
console.error = (...a) => { window.quietErrors.push(a.map(String).join(" ").slice(0, 600)); err(...a); };

const A = window.QUIET_ASSETS;
const status = (t) => { document.getElementById("status").textContent = t; };
if (!("Worker" in window) || !navigator.storage?.getDirectory) status("This browser can't run Quiet. Please use a recent Chrome, Edge, Firefox or Safari.");
else start();

function start() {
  // The editor downloads; meanwhile the sync worker reads this browser's copies and asks who is
  // signed in. src/cloud/web.rs takes the worker over and hears what it said in the meantime.
  const worker = new Worker(A["sync-worker.js"], { type: "module" });
  const early = [];
  worker.onmessage = (e) => early.push(e.data);
  worker.postMessage({ t: "hello", library: new URLSearchParams(location.search).get("library") });
  window.quietSync = { worker, early };
  const bar = skeleton();
  const wasm = download(bar);
  import(A["quiet_md.js"])
    .then(({ default: init }) => init({ module_or_path: wasm }))
    .then(() => navigator.serviceWorker?.register("/sw.js").catch((e) => console.warn("service worker", e)))
    .catch((e) => { document.getElementById("skeleton")?.remove(); status(`This browser could not start Quiet (${e}).`); console.error(e); });
}

/** The wasm, compiled as it comes (application/wasm), with how much has come on the bar. */
async function download(bar) {
  const r = await fetch(A["quiet_md_bg.wasm"]);
  if (!r.ok || !r.body) throw new Error(`the editor didn't download (HTTP ${r.status})`);
  let got = 0;
  const counted = r.body.pipeThrough(new TransformStream({
    transform(chunk, c) { got += chunk.byteLength; bar.style.transform = `scaleX(${Math.min(1, got / A.wasmSize)})`; c.enqueue(chunk); },
    // Downloaded: the bar turns to a light running along it while the editor compiles and starts.
    flush() { bar.parentElement.classList.add("starting"); performance.mark("quiet-wasm"); },
  }));
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

/** The window as the editor will draw it, until it does (src/web.rs calls `quietDrawn`):
 * the sidebar with the folders and the account of the last visit (grey rows on a first),
 * the note's lines in grey under a drifting light, and the download's bar. */
function skeleton() {
  let shell = {};
  try { shell = JSON.parse(localStorage.getItem("quiet.shell") || "{}"); } catch {}
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
  const root = el("div", "sk"); root.id = "skeleton";
  const side = el("div", "side");
  const folders = (shell.folders || []).slice(0, 30);
  if (folders.length) for (const f of folders) side.append(el("div", "folder", String(f)));
  else for (const w of [62, 48, 70, 55, 40]) { const g = el("div", "row"); g.append(el("span")); g.lastChild.style.width = `${w}%`; side.append(g); }
  // The account row as src/sidebar.rs draws it: the avatar, the name over the email; 登录 signed out.
  const u = shell.user, who = u?.name || u?.email;
  const foot = el("div", "foot");
  if (who) {
    const av = el("span", "avatar", who.trim().charAt(0).toUpperCase());
    if (typeof u.picture === "string" && u.picture.startsWith("https://")) { const i = el("img"); i.alt = ""; i.src = u.picture; i.onerror = () => i.remove(); av.append(i); }
    const text = el("span", "who"); text.append(el("span", "name", who));
    if (u.name && u.email && u.name !== u.email) text.append(el("span", "email", u.email));
    foot.append(av, text);
  } else if (shell.signin) foot.append(el("span", "person"), el("span", "name", String(shell.signin)));
  else foot.append(el("span", "avatar blank"), el("span", "bar"));
  side.append(foot);
  const note = el("div", "note");
  const page = el("div", "page");
  page.append(el("span", "title"));
  for (const w of [92, 86, 95, 60, 0, 88, 91, 74]) { const l = el("span", w ? "line" : "gap"); if (w) l.style.width = `${w}%`; page.append(l); }
  const track = el("div", "track"), bar = el("i");
  track.append(bar);
  note.append(track, page);
  root.append(side, note);
  document.body.prepend(root);
  // Once the editor has drawn its window over it: a short fade.
  window.quietDrawn = () => {
    window.quietDrawn = null;
    root.id = "skeleton-out";
    root.classList.add("out");
    setTimeout(() => root.remove(), 320);
  };
  return bar;
}
