//! The web build (wasm32), two ways. The site's live demo: a sample library
//! is fetched as one bundle and kept in memory (`fdl_core::vfs`), so edits
//! last until the page reloads. The web client (app.quiet.md, the page
//! sets `QUIET_CLOUD`): the account's cloud libraries, synced by a worker and
//! kept in the browser (`crate::cloud::web`). The browser has no system fonts:
//! the UI font and the monospace font are fetched too, and CJK text falls
//! back to the browser's canvas text (gpui_web).

use crate::*;
use std::borrow::Cow;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

/// Fonts next to the page, in `fonts/`: what the first screen draws with
/// (web/index.html and web/cloud.html preload these, alongside the wasm)…
/// (JetBrains Mono too: GPUI won't lay out code without the code font.)
const FONTS: &[&str] = &["Inter-Regular.ttf", "Inter-Medium.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf", "JetBrainsMono-Regular.ttf"];
/// …and the rest, fetched once the window is up (text in them is laid out again as they arrive).
const LATER_FONTS: &[&str] = &["Inter-Italic.ttf", "Inter-MediumItalic.ttf", "Inter-SemiBoldItalic.ttf", "Inter-BoldItalic.ttf", "JetBrainsMono-Italic.ttf", "JetBrainsMono-Bold.ttf"];

/// Where a file the build puts beside the page is: the web client's are renamed by content
/// (web/build-cloud.sh lists them in `window.QUIET_ASSETS`, from its boot script), the
/// demo's keep their names.
fn asset_url(name: &str) -> String {
    web_sys::window().and_then(|w| js_sys::Reflect::get(&w, &"QUIET_ASSETS".into()).ok()).filter(|m| m.is_object())
        .and_then(|m| js_sys::Reflect::get(&m, &name.into()).ok()).and_then(|v| v.as_string()).unwrap_or_else(|| name.to_string())
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str(url)).await
        .map_err(|e| format!("{url}: {e:?}"))?.dyn_into().map_err(|_| format!("{url}: not a response"))?;
    if !resp.ok() { return Err(format!("{url}: HTTP {}", resp.status())) }
    let buf = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?).await.map_err(|e| format!("{url}: {e:?}"))?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// `?lib=<name>` picks `libraries/<name>.qmdb`; the page can also set
/// `window.QUIET_MD_LIBRARY`.
fn library_url() -> String {
    let window = web_sys::window();
    let from_global = window.as_ref().and_then(|w| js_sys::Reflect::get(w, &"QUIET_MD_LIBRARY".into()).ok()).and_then(|v| v.as_string());
    let from_query = window.and_then(|w| w.location().search().ok())
        .and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok()).and_then(|p| p.get("lib"))
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    let name = from_query.or(from_global).unwrap_or_else(|| "han-meimei".into());
    format!("libraries/{name}.qmdb")
}

/// A bundle is a run of `[u32 LE path length][path][u32 LE data length][data]`,
/// paths relative to the library folder (see web/bundle.py); `QMZ1` and a zlib
/// stream of that run when it is packed (static hosts don't compress it).
fn unpack(bytes: &[u8], root: &std::path::Path) -> Result<usize, String> {
    let inflated;
    let bytes = match bytes.strip_prefix(b"QMZ1") {
        Some(z) => { inflated = miniz_oxide::inflate::decompress_to_vec_zlib(z).map_err(|e| format!("bundle: {e:?}"))?; &inflated[..] }
        None => bytes,
    };
    let (mut at, mut n) = (0usize, 0usize);
    let take = |len: usize, at: &mut usize| -> Result<std::ops::Range<usize>, String> {
        let r = *at..*at + len;
        if r.end > bytes.len() { return Err("truncated bundle".into()) }
        *at = r.end;
        Ok(r)
    };
    while at < bytes.len() {
        let len = |r: std::ops::Range<usize>| u32::from_le_bytes(bytes[r].try_into().unwrap()) as usize;
        let l = len(take(4, &mut at)?);
        let path = std::str::from_utf8(&bytes[take(l, &mut at)?]).map_err(|_| "bad path")?.to_string();
        let l = len(take(4, &mut at)?);
        let data = bytes[take(l, &mut at)?].to_vec();
        if path.split('/').any(|c| c == "..") { continue }
        fdl_core::vfs::seed(&root.join(&path), data);
        n += 1;
    }
    Ok(n)
}

/// Pictures stay on the server until shown (`vfs::add_lazy`): the bundle
/// lists them in `.web/lazy`, one library-relative path a line, served next to
/// the bundle under `libraries/<name>/`.
fn register_lazy(root: &std::path::Path, base: &str) {
    let Ok(list) = fdl_core::vfs::read_to_string(root.join(".web/lazy")) else { return };
    for rel in list.lines().filter(|l| !l.is_empty()) {
        let url = format!("{base}/{}", rel.split('/').map(|c| String::from(js_sys::encode_uri_component(c))).collect::<Vec<_>>().join("/"));
        fdl_core::vfs::add_lazy(&root.join(rel), url);
    }
    fdl_core::vfs::set_fetcher(|path, url| wasm_bindgen_futures::spawn_local(async move {
        match fetch(&url).await {
            Ok(bytes) => { fdl_core::vfs::seed(&path, bytes); ARRIVED.store(true, std::sync::atomic::Ordering::Relaxed); }
            Err(e) => log::warn!("{e}"),
        }
    }));
}

type Late = futures::future::Shared<futures::future::LocalBoxFuture<'static, Result<(), String>>>;
thread_local! { static LATE: std::cell::RefCell<Option<Late>> = const { std::cell::RefCell::new(None) }; }

/// `assets-late.bin` (build.rs `LATE`: boards' and math's fonts, cover pictures, the guides),
/// fetched once and taken in (`assets::set_late`): after the first frame, or before it when
/// a first visit opens on the guides.
fn late_assets() -> Late {
    use futures::FutureExt as _;
    LATE.with(|l| l.borrow_mut().get_or_insert_with(|| async {
        let url = asset_url("assets-late.bin");
        if crate::assets::set_late(fetch(&url).await?) { Ok(()) } else { Err(format!("{url}: malformed")) }
    }.boxed_local().shared()).clone())
}

/// A window has drawn a frame (src/app.rs `render`): the skeleton can go without a blank between.
pub static DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The first time: the skeleton goes right after this frame's task (by then the canvas holds the frame),
/// not at the next tick.
pub fn drawn() {
    if DRAWN.swap(true, std::sync::atomic::Ordering::Relaxed) { return }
    let Some(w) = web_sys::window() else { return };
    let f = wasm_bindgen::closure::Closure::once_into_js(skeleton_off);
    let _ = w.set_timeout_with_callback(f.unchecked_ref());
}
/// Pictures for the next visit (web/boot.js `picture`): the sidebar's, from what the sidebar showed at
/// the last picture and what it shows now (`Workspace::note_snap`, every frame) with since when; and the
/// whole window's, every few seconds at rest (boot.js skips one that looks as the last did).
struct Snap { taken: u64, taken_at: f64, full_at: f64, sig: u64, since: f64, rest: bool, side: f32, foot: f32 }
thread_local! { static SNAP: std::cell::RefCell<Snap> = const { std::cell::RefCell::new(Snap { taken: 0, taken_at: f64::MIN, full_at: f64::MIN, sig: 0, since: 0., rest: false, side: 0., foot: 0. }) }; }
fn now_ms() -> f64 { web_sys::window().and_then(|w| w.performance()).map_or(0., |p| p.now()) }
pub fn note_snap(sig: u64, rest: bool, side: f32, foot: f32) {
    SNAP.with(|s| { let mut s = s.borrow_mut(); if s.sig != sig || !rest { s.since = now_ms() } s.sig = sig; s.rest = rest; s.side = side; s.foot = foot; });
}
/// The sidebar a second after it last changed and while it is at rest, or a minute after its last
/// picture; the whole window every 3 s at rest: the next frame is taken (boot.js reads the canvas in
/// the frame's own task, the only time it holds the picture).
fn snap_tick(cx: &mut App) {
    let t = now_ms();
    let want = SNAP.with(|s| { let mut s = s.borrow_mut();
        // not in the first seconds: the account's picture comes from Google after the first frames
        let ok = t > 3000. && s.rest && t - s.since > 1000.;
        let side = ok && (s.sig != s.taken || t - s.taken_at > 60_000.);
        let full = ok && t - s.full_at > 3000.;
        if side { s.taken = s.sig; s.taken_at = t; }
        if full { s.full_at = t; }
        (side || full).then(|| (s.side, s.foot, side, full)) });
    let Some((side, foot, side_too, full)) = want else { return };
    let Some(w) = web_sys::window() else { return };
    let o = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&o, &"side".into(), &side.into());
    let _ = js_sys::Reflect::set(&o, &"foot".into(), &foot.into());
    let _ = js_sys::Reflect::set(&o, &"dark".into(), &theme::dark().into());
    let _ = js_sys::Reflect::set(&o, &"side_too".into(), &side_too.into());
    let _ = js_sys::Reflect::set(&o, &"full".into(), &full.into());
    let _ = js_sys::Reflect::set(&w, &"quietSnapWanted".into(), &o);
    cx.refresh_windows();
}
/// Set when a lazy file arrived: the windows redraw to show it.
static ARRIVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn status(text: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("status")) { el.set_text_content(Some(text)); }
}

/// The page's own picture of the window (web/boot.js) gives way: to ours, or to a message.
fn skeleton_off() {
    let Some(w) = web_sys::window() else { return };
    if let Some(el) = w.document().and_then(|d| d.get_element_by_id("skeleton")) {
        // web/boot.js fades it out; without that, it just goes.
        let fade = js_sys::Reflect::get(&w, &"quietDrawn".into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok());
        match fade { Some(f) => { let _ = f.call0(&w); } None => el.remove() }
        // When the window took over, for measuring (`performance.getEntriesByName("quiet-drawn")`).
        if let Some(p) = w.performance() { let _ = p.mark("quiet-drawn"); }
    }
}

pub fn main() {
    gpui_platform::web_init();
    // The web client's page has its skeleton (web/boot.js) and says nothing over it.
    if crate::cloud::web_client() { return cloud_main() }
    status("Loading…");
    wasm_bindgen_futures::spawn_local(async {
        let root = store::Store::active_dir();
        let url = library_url();
        let (library, fonts) = futures::join!(fetch(&url), futures::future::join_all(FONTS.iter().map(|f| fetch_font(f))));
        match library.and_then(|b| unpack(&b, &root)) {
            Ok(n) => log::info!("{n} files from {url}"),
            Err(e) => { status(&e); log::error!("{e}"); return }
        }
        register_lazy(&root, url.trim_end_matches(".qmdb"));
        let fonts: Vec<Cow<'static, [u8]>> = fonts.into_iter().flatten().map(Cow::Owned).collect();
        status("");
        run(fonts);
    });
}

/// The web client: the worker brings the libraries (from this browser's copy, or the
/// cloud), then the app opens on them; the editor's writes are noted from then on.
fn cloud_main() {
    // 偏好设置 and the window as this browser last had them, before anything reads them.
    crate::web_state::restore();
    wasm_bindgen_futures::spawn_local(async {
        // Under way meanwhile: a first visit opens on the guides, which are in it.
        let late = late_assets();
        wasm_bindgen_futures::spawn_local({ let late = late.clone(); async move { let _ = late.await; } });
        let (booted, fonts) = futures::join!(crate::cloud::web::boot(), futures::future::join_all(FONTS.iter().map(|f| fetch_font(f))));
        let (empty, signed_in) = match booted {
            Ok(b) => (b.folders == 0, b.signed_in),
            Err(e) => { skeleton_off(); status(&e); log::error!("{e}"); return }
        };
        fdl_core::vfs::journal(true);
        crate::cloud::web::editing();
        // Nothing here yet and signed out: the guides, as a folder of this browser, so the app
        // opens on something to read and try (signed in, the account's folders are the start).
        if !signed_in && (empty || crate::cloud::web::guides_partial()) {
            if let Err(e) = late.await { log::warn!("{e}") }
            if let Err(e) = crate::cloud::web::seed_guides(settings::prefs().lang() == settings::Lang::Zh) { log::warn!("guides: {e}") }
        }
        let fonts: Vec<Cow<'static, [u8]>> = fonts.into_iter().flatten().map(Cow::Owned).collect();
        status("");
        run(fonts);
    });
}

async fn fetch_font(name: &str) -> Option<Vec<u8>> {
    fetch(&asset_url(&format!("fonts/{name}"))).await.map_err(|e| log::warn!("{e}")).ok()
}

fn run(fonts: Vec<Cow<'static, [u8]>>) {
    // Single-threaded: no cross-origin isolation needed on the site. CJK
    // text borrows the browser's fonts through canvas.
    let platform = gpui_web::WebPlatform::new_with_system_font(false, gpui_web::WebBackendPreference::Auto, gpui_web::CanvasFontFallback::EmojiAndCjk, theme::SYSTEM_FONT);
    // pictures from elsewhere (the account's avatar) go through the browser's fetch
    let http = std::sync::Arc::new(platform.fetch_http_client());
    let app = Application::with_platform(std::rc::Rc::new(platform)).with_assets(assets::Assets);
    app.run(move |cx: &mut App| {
        if let Err(e) = cx.text_system().add_fonts(fonts) { log::warn!("fonts: {e}") }
        cx.set_http_client(http);
        init_app(cx);
        start(true, false, fdl_core::top_folders::TopFolders::load, local_files::Incoming::default(), cx);
        cx.spawn(async |cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            if DRAWN.load(std::sync::atomic::Ordering::Relaxed) { skeleton_off() }
            if ARRIVED.swap(false, std::sync::atomic::Ordering::Relaxed) { cx.update(|cx| cx.refresh_windows()) }
            if crate::cloud::web_client() { cx.update(crate::cloud::web::pump); cx.update(snap_tick); cx.update(crate::web_state::tick); }
        }).detach();
        // italics and the rest of the monospace family: after the first frame
        cx.spawn(async |cx| {
            let fonts: Vec<Cow<'static, [u8]>> = futures::future::join_all(LATER_FONTS.iter().map(|f| fetch_font(f))).await.into_iter().flatten().map(Cow::Owned).collect();
            cx.update(|cx| { if let Err(e) = cx.text_system().add_fonts(fonts) { log::warn!("fonts: {e}") } cx.refresh_windows(); });
        }).detach();
        // Boards' and math's fonts, cover pictures (build.rs `LATE`): after the first frame too.
        cx.spawn(async |cx| match late_assets().await {
            Ok(()) => cx.update(|cx| { editor::math::load_fonts(cx); board::fonts::load(cx); cx.refresh_windows(); }),
            Err(e) => log::warn!("{e}"),
        }).detach();
    });
}
