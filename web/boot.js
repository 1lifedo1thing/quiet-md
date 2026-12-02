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
    flush() { bar.parentElement.classList.add("done"); performance.mark("quiet-wasm"); },
  }));
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

/** The window as the editor will draw it, until it does (src/web.rs removes this): the
 * sidebar with the folders of the last visit, and the note with the download's bar. */
function skeleton() {
  let folders = [];
  try { folders = JSON.parse(localStorage.getItem("quiet.shell") || "{}").folders || []; } catch {}
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
  const root = el("div"); root.id = "skeleton";
  const side = el("div", "side");
  for (const f of folders.slice(0, 30)) side.append(el("div", "folder", String(f)));
  const note = el("div", "note");
  const track = el("div", "track"), bar = el("i");
  track.append(bar); note.append(track);
  root.append(side, note);
  document.body.prepend(root);
  return bar;
}
