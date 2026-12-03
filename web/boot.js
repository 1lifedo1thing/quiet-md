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
  keepPictures();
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

/** The sidebar's picture for the next visit's skeleton, when src/web.rs `snap_tick` asks: read off the
 * canvas inside the task that drew the frame, the only time a GPU canvas still holds it. */
function keepPictures() {
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => raf((t) => { cb(t); if (window.quietSnapWanted) picture(); });
}
function picture() {
  const want = window.quietSnapWanted, c = document.querySelector("canvas");
  if (!c?.clientWidth) return;
  window.quietSnapWanted = null;
  const k = c.width / c.clientWidth, w = Math.round(want.side * k), h = c.height;
  const snap = { v: 1, side: want.side, foot: want.foot, dark: want.dark, dpr: k, vh: c.clientHeight };
  try {
    if (w) {
      const o = document.createElement("canvas"); o.width = w; o.height = h;
      const g = o.getContext("2d", { willReadFrequently: true });
      g.drawImage(c, 0, 0, w, h, 0, 0, w, h);
      // A frame the editor didn't draw reads empty: wait for one it does.
      const px = g.getImageData(0, 0, w, h).data;
      let ink = false; for (let i = 3; i < px.length; i += 4) if (px[i]) { ink = true; break; }
      if (!ink) { window.quietSnapWanted = want; return; }
      snap.url = o.toDataURL("image/webp", 0.92);
    }
    localStorage.setItem("quiet.snap", JSON.stringify(snap));
  } catch (e) { console.warn("sidebar picture", e); }
}

/** The window as the editor will draw it, until it does (src/web.rs calls `quietDrawn`): the sidebar as
 * it was last time (its picture, `picture`) when the window is as it was, else drawn like src/sidebar.rs
 * lays it out with the folders and the account of the last visit (grey rows on a first); the note's
 * lines in grey under a drifting light, and the download's bar. */
function skeleton() {
  let shell = {}, snap = null;
  try { shell = JSON.parse(localStorage.getItem("quiet.shell") || "{}"); snap = JSON.parse(localStorage.getItem("quiet.snap") || "null"); } catch {}
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
  // Inter as the editor draws in it (src/web.rs FONTS); CJK falls back to the browser's, as the editor's does.
  for (const [f, wt] of [["Regular", 400], ["Medium", 500], ["SemiBold", 600]]) if (A[`fonts/Inter-${f}.ttf`]) {
    const face = new FontFace("QuietInter", `url(${A[`fonts/Inter-${f}.ttf`]})`, { weight: String(wt) }); document.fonts.add(face); face.load().catch(() => {});
  }
  const root = el("div", "sk"); root.id = "skeleton";
  const side = el("div", "side");
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;
  // The sidebar's width as src/sidebar.rs `sidebar_w` clamps it in this window.
  const fits = snap?.v === 1 && snap.dark === dark && Math.abs(snap.dpr - devicePixelRatio) < 0.01 && innerWidth > 640
    && Math.min(800, Math.max(240, innerWidth - 540)) >= snap.side;
  if (fits && !snap.side) side.style.display = "none";
  else if (fits && snap.url) {
    side.classList.add("pic"); side.style.width = `${snap.side}px`;
    // The rows from the top, the account row at the bottom, whatever the window's height.
    const top = el("div"), bottom = el("div");
    for (const [d, pos] of [[top, "top"], [bottom, "bottom"]]) Object.assign(d.style, { backgroundImage: `url(${snap.url})`, backgroundSize: `${snap.side}px ${snap.vh}px`, backgroundPosition: `left ${pos}` });
    top.style.height = `calc(100% - ${snap.foot}px)`; top.style.maxHeight = `${snap.vh - snap.foot}px`; bottom.style.height = `${snap.foot}px`; bottom.style.marginTop = "auto";
    side.append(top, bottom);
  } else {
    const head = el("div", "head"); head.append(el("span"), el("span")); side.append(head);
    const folders = (shell.folders || []).slice(0, 30);
    if (folders.length) for (const f of folders) { const r = el("div", "folder"); r.append(el("span", "name", String(f)), el("i")); side.append(r); }
    else for (const w of [62, 48, 70, 55, 40]) { const g = el("div", "row"); g.append(el("span")); g.lastChild.style.width = `${w}%`; side.append(g); }
    // The account row as src/sidebar.rs draws it: the avatar, the name over the email; 登录 signed out.
    const u = shell.user, who = u?.name || u?.email;
    const foot = el("div", "foot");
    if (who) {
      const av = el("span", "avatar", who.trim().charAt(0).toUpperCase());
      if (typeof u.picture === "string" && u.picture.startsWith("https://")) { const i = el("img"); i.alt = ""; i.src = u.picture; i.onerror = () => i.remove(); av.append(i); }
      const text = el("span", "who"); text.append(el("span", "name", who));
      if (u.name && u.email && u.name !== u.email) text.append(el("span", "email", u.email));
      foot.append(av, text, el("span", "ud"));
    } else if (shell.signin) foot.append(el("span", "person"), el("span", "name", String(shell.signin)));
    else foot.append(el("span", "avatar blank"), el("span", "bar"));
    side.append(foot);
  }
  const note = el("div", "note");
  const page = el("div", "page");
  page.append(el("span", "title"));
  for (const w of [92, 86, 95, 60, 0, 88, 91, 74]) { const l = el("span", w ? "line" : "gap"); if (w) l.style.width = `${w}%`; page.append(l); }
  const track = el("div", "track"), bar = el("i");
  track.append(bar);
  note.append(track, page);
  root.append(side, note);
  document.body.prepend(root);
  // Once the editor has drawn its window under it: the sidebar goes at once (its names
  // and the account row over the same ones drawn by the editor would read doubled while
  // fading), the note's grey lines fade off the note.
  window.quietDrawn = () => {
    window.quietDrawn = null;
    side.style.visibility = "hidden";
    root.id = "skeleton-out";
    root.classList.add("out");
    setTimeout(() => root.remove(), 320);
  };
  return bar;
}
