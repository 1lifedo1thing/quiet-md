//! Cloud sync on a phone or tablet (iOS): nothing works without it, as in the web client. Signed
//! out, [`Workspace::render_sign_in`] fills the screen (the app's mark, one sentence, a button per
//! provider: Google now, Sign in with Apple later, [`PROVIDERS`]); signed in, the app opens on
//! [`Workspace::render_cloud_home`], the account's folders: those on this device first (tap: its
//! page), then those still only in the cloud (tap: downloaded into the app's own storage, synced
//! from then on, and opened once they're here). The account sits at the top of that page and as
//! the bar's avatar; both open 设置 › 同步 (space, sign out, delete the account).
//!
//! The words follow docs/design/cloud-sync.md §0.3; states and reasons are `ui::state_line` /
//! `ui::attention`, the desktop's.

use super::*;
use crate::design::{Avatar, Progress, Spinner, color, icon};
use crate::phone::{Haptic, haptic, text};
use crate::theme::Theme;
use crate::ui::ui_text;
use fdl_core::remote::cloud::api::Library;
use gpui::prelude::FluentBuilder;
use std::cell::RefCell;

/// A way to sign in, shown as one button on the sign-in page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider { Google }

/// The providers offered, in order. Sign in with Apple joins here (with its sheet in
/// `ios_auth`, its id token to the service's `/v1/auth/apple`); the page lays out any number.
pub const PROVIDERS: &[Provider] = &[Provider::Google];

impl Provider {
    fn label(self) -> &'static str { match self { Provider::Google => tr("用 Google 登录", "Sign in with Google") } }
    fn id(self) -> &'static str { match self { Provider::Google => "sign-in-google" } }
    /// Its mark, in its own colours (the providers' branding asks for them).
    fn mark(self) -> AnyElement { match self { Provider::Google => img("branding/google-g.svg").size(px(20.)).flex_none().into_any_element() } }
    fn start(self, cx: &mut App) { match self { Provider::Google => Cloud::sign_in(cx) } }
}

thread_local! {
    /// The cloud folder asked for while it downloads: opened once it is listed here, and kept in
    /// 只在云端 with a spinner until then (the status lists it nowhere while it joins).
    static OPENING: RefCell<Option<Library>> = const { RefCell::new(None) };
    static HOME_SCROLL: ScrollHandle = ScrollHandle::new();
}

const ROW_H: f32 = 64.;

/// The page's column on a tablet: an iOS inset list's readable width.
const WIDE: f32 = 640.;

impl Workspace {
    /// Whether the sign-in page covers the app: on iOS, signed out or signing in, once the runtime
    /// has read the keychain (until then the window shows only its background, not a flash of it).
    pub(crate) fn sign_in_gate(&self, cx: &App) -> Option<bool> {
        if !super::super::sync_first() { return None }
        if !Cloud::ready(cx) { return Some(false) }
        matches!(Cloud::status(cx).account, AccountState::SignedOut | AccountState::SigningIn).then_some(true)
    }

    /// The whole window, signed out: the mark and name, one sentence, then the providers' buttons
    /// low on the screen under the thumb, and the terms under them.
    pub(crate) fn render_sign_in(&mut self, ready: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let vp = window.viewport_size();
        let insets = window.insets();
        let (top, bottom) = (f32::from(insets.safe_area.top), f32::from(insets.safe_area.bottom));
        let page = div().id("sign-in-page").w(px(f32::from(vp.width))).h(px(f32::from(vp.height))).bg(color::background()).font_family(crate::theme::ui_family())
            .occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if !ready { return page.into_any_element() }
        let signing = matches!(Cloud::status(cx).account, AccountState::SigningIn);
        let error = Cloud::sign_in_error(cx).filter(|e| !e.contains("cancelled"));
        let col = (f32::from(vp.width) - 48.).min(380.);
        // A phone keeps the buttons under the thumb; a tablet's tall screen keeps them with the words, the whole centred.
        let phone = self.phone(window);
        // Chinese and Japanese run the links into the sentence; other languages space them.
        let spaced = !matches!(crate::settings::lang(), crate::settings::Lang::Zh | crate::settings::Lang::ZhTw | crate::settings::Lang::Ja);
        let button = |p: Provider, cx: &mut Context<Self>| div().id(p.id()).w(px(col)).h(px(52.)).flex_none().rounded(px(14.)).flex().items_center().justify_center().gap(px(10.))
            .bg(color::background()).border_1().border_color(color::border()).shadow(crate::design::shadow::frame())
            .text_size(px(text(17.))).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground())
            .when(!signing, |d| d.cursor_pointer().active(|s| s.opacity(0.6)).on_click(cx.listener(move |_, _, _, cx| { haptic(Haptic::Light); p.start(cx); cx.notify(); })))
            .when(signing, |d| d.opacity(0.5))
            .child(p.mark()).child(p.label());
        let mut buttons = div().flex().flex_col().items_center().gap(px(12.));
        for &p in PROVIDERS { buttons = buttons.child(button(p, cx)); }
        let base = fdl_core::remote::cloud::local::web_base(&fdl_core::remote::cloud::local::api_base());
        let link = |id: &'static str, label: &'static str, url: String, cx: &mut Context<Self>| div().id(id).text_color(color::foreground()).cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| { crate::editor::open_link(cx, &url); })).child(label);
        page.pt(px(top)).pb(px(bottom.max(16.) + 8.)).px(px(24.)).flex().flex_col().items_center()
            .child(div().flex_1().min_h(px(24.)))
            .child(img(crate::settings::about_icon()).size(px(88.)).flex_none())
            .child(div().pt(px(20.)).text_size(px(34.)).line_height(px(41.)).font_weight(FontWeight::BOLD).text_color(color::foreground()).child("Quiet"))
            .child(div().pt(px(8.)).max_w(px(col)).text_center().text_size(px(text(17.))).line_height(px(text(24.))).text_color(color::muted_foreground())
                .child(tr("登录后，你在电脑上同步的文件夹都在这里，改动随写随存，回到电脑上接着写。", "Sign in and the folders you sync on your computer are here. What you write saves as you go and is waiting back on your computer.")))
            .child(if phone { div().flex_1().min_h(px(32.)) } else { div().h(px(40.)).flex_none() })
            .when(signing, |d| d.child(div().pb(px(16.)).flex().items_center().gap(px(8.)).text_size(px(text(15.))).text_color(color::muted_foreground())
                .child(Spinner::new(16.).id("sign-in-spin")).child(tr("请在弹出的页面中完成登录", "Finish signing in on the page that opened"))))
            .children(error.map(|e| div().pb(px(16.)).max_w(px(col)).text_center().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::destructive())
                .child(crate::localized_format!("没能登录：{}", "Couldn’t sign in: {}", e))))
            .child(buttons)
            .when(signing, |d| d.child(div().id("sign-in-cancel").mt(px(12.)).h(px(44.)).px(px(16.)).flex().items_center().cursor_pointer().active(|s| s.opacity(0.5))
                .text_size(px(text(17.))).text_color(color::foreground()).child(tr("取消", "Cancel"))
                .on_click(cx.listener(|_, _, _, cx| { Cloud::cancel_sign_in(cx); cx.notify(); }))))
            .child(div().pt(px(20.)).max_w(px(col)).flex().flex_wrap().justify_center().when(spaced, |d| d.gap_x(px(4.))).text_size(px(text(12.))).line_height(px(text(17.))).text_color(color::muted_foreground())
                .child(tr("继续即表示你同意", "By continuing you agree to the"))
                .child(link("sign-in-terms", tr("服务条款", "Terms of Service"), format!("{base}/terms"), cx))
                .child(tr("和", "and"))
                .child(link("sign-in-privacy", tr("隐私政策", "Privacy Policy"), format!("{base}/privacy"), cx)))
            .when(!phone, |d| d.child(div().flex_1().min_h(px(24.))))
            .into_any_element()
    }

    /// Opens a cloud folder: its page when it is on this device, else brings it here first.
    fn open_cloud(&mut self, library: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        haptic(Haptic::Light);
        let s = Cloud::status(cx);
        let here = s.folders.iter().find(|f| f.library.as_deref() == Some(library)).map(|f| f.key.clone());
        let asked = s.elsewhere.iter().find(|l| l.id == library).cloned();
        match here {
            Some(key) => { OPENING.with_borrow_mut(|o| *o = None); self.open_folder(&crate::shared_store::top_row(&key), window, cx); }
            None => {
                let Some(asked) = asked else { return };
                OPENING.with_borrow_mut(|o| *o = Some(asked));
                Cloud::download(library, super::super::default_place(name), cx);
            }
        }
        cx.notify();
    }

    /// A folder asked for has arrived (listed, linked): its page opens.
    fn follow_opening(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lib) = OPENING.with_borrow(|o| o.as_ref().map(|l| l.id.clone())) else { return };
        let Some(key) = Cloud::status(cx).folders.iter().find(|f| f.library.as_deref() == Some(lib.as_str())).map(|f| f.key.clone()) else { return };
        let row = crate::shared_store::top_row(&key);
        if !self.entries.iter().any(|e| e.id == row) { return }
        OPENING.with_borrow_mut(|o| *o = None);
        let id = row.clone();
        cx.defer_in(window, move |w, window, cx| { w.open_folder(&id, window, cx); });
    }

    /// The account's folders (the app's first page on iOS): who is signed in, then the folders
    /// on this device, then the ones still only in the cloud.
    pub(crate) fn render_cloud_home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.follow_opening(window, cx);
        let s = Cloud::status(cx).clone();
        let phone = self.phone(window);
        let vw = f32::from(window.viewport_size().width);
        let insets = window.insets();
        let bottom = f32::from(insets.safe_area.bottom);
        let opening = OPENING.with_borrow(|o| o.clone());
        let (name, email, picture) = match &s.account {
            AccountState::SignedIn { email, name, picture } => (name.clone(), email.clone(), picture.clone()),
            AccountState::Expired { email } => (String::new(), email.clone(), None),
            _ => (String::new(), String::new(), None),
        };
        let who = if name.is_empty() { email.clone() } else { name.clone() };
        let open_account = cx.listener(|w, _, _, cx| { haptic(Haptic::Light); w.open_settings(crate::settings::Page::Sync, cx); });

        // the account: avatar, name, email, the space; tap for 设置 › 同步
        let usage = s.usage.map(|u| (u.current + u.history, u.quota));
        let account = div().id("cloud-account").mx(px(16.)).px(px(16.)).py(px(14.)).rounded(px(14.)).bg(color::muted()).flex().items_center().gap(px(12.)).cursor_pointer().active(|s| s.opacity(0.6))
            .on_click(open_account)
            .child(Avatar::new(&who).picture(picture.clone()).sized(48.).bg(color::background()))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                .when(!name.is_empty(), |d| d.child(div().text_size(px(text(17.))).line_height(px(text(22.))).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).truncate().child(name.clone())))
                .child(div().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::muted_foreground()).truncate().child(email.clone()))
                .children(usage.map(|(used, quota)| div().pt(px(6.)).flex().flex_col().gap(px(4.))
                    .child(Progress::new(used as f32 / quota.max(1) as f32))
                    .child(div().text_size(px(text(12.))).text_color(color::muted_foreground()).child(crate::localized_format!("已用 {} / {}", "{} of {} used", size(used), size(quota)))))))
            .child(icon("chevron-right", 18., color::muted_foreground()).flex_none());
        let expired = matches!(s.account, AccountState::Expired { .. }).then(|| div().id("cloud-expired").mx(px(16.)).mt(px(12.)).px(px(16.)).py(px(12.)).rounded(px(14.)).bg(color::muted())
            .flex().items_center().gap(px(12.))
            .child(div().flex_1().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::foreground())
                .child(tr("登录已过期。改动先保存在这里，重新登录后自动补传。", "Your sign-in has expired. Changes are kept here and upload once you sign in again.")))
            .child(crate::design::Button::primary("cloud-sign-in-again").label(tr("重新登录", "Sign in again")).on_click(cx.listener(|_, _, _, cx| Cloud::sign_in(cx)))));

        let header = |label: &'static str| div().px(px(32.)).pt(px(24.)).pb(px(6.)).text_size(px(text(13.))).text_color(color::muted_foreground()).child(label);
        let group = |rows: Vec<AnyElement>| div().mx(px(16.)).rounded(px(14.)).bg(color::muted()).overflow_hidden().flex().flex_col().children(rows);
        let line = || div().absolute().left(px(60.)).right_0().bottom_0().h(px(0.5)).bg(crate::ui::list_line());

        // on this device
        let here: Vec<FolderSync> = s.folders.iter().filter(|f| f.library.as_deref().is_some_and(|l| !l.is_empty())).cloned().collect();
        let n_here = here.len();
        let here_rows: Vec<AnyElement> = here.iter().enumerate().map(|(i, f)| {
            let (lib, name) = (f.library.clone().unwrap_or_default(), f.name.clone());
            let attention = attention(f, s.usage.map(|u| u.quota));
            let sub = match &attention { Some((m, _)) => m.clone(), None => state_line(f) };
            let lead = match &f.state {
                SyncState::Syncing { phase, .. } if *phase != Phase::Checking => Some(Spinner::new(16.).id(SharedString::from(format!("cloud-spin-{}", f.key))).into_any_element()),
                SyncState::Offline => Some(icon("cloud-slash", 16., color::muted_foreground()).into_any_element()),
                SyncState::Attention(_) => Some(crate::design::StatusDot::new().into_any_element()),
                _ => None,
            };
            let progress = progress(&f.state);
            div().id(SharedString::from(format!("cloud-here-{}", f.key))).relative().min_h(px(ROW_H)).pl(px(16.)).pr(px(12.)).py(px(10.)).flex().items_center().gap(px(12.)).cursor_pointer().active(|s| s.bg(color::accent()))
                .on_click(cx.listener(move |w, _, window, cx| w.open_cloud(&lib, &name, window, cx)))
                .child(icon("folder", 24., color::foreground()).flex_none())
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                    .child(div().text_size(px(text(17.))).line_height(px(text(22.))).text_color(color::foreground()).truncate().child(ui_text(f.name.clone())))
                    .child(div().flex().items_center().gap(px(6.)).text_size(px(text(13.))).line_height(px(text(18.))).text_color(if attention.is_some() { color::foreground() } else { color::muted_foreground() })
                        .children(lead).child(div().flex_1().min_w_0().truncate().child(sub)))
                    .children(progress.map(|p| div().pt(px(4.)).child(Progress::new(p)))))
                .child(icon("chevron-right", 18., color::muted_foreground()).flex_none())
                .when(i + 1 < n_here, |d| d.child(line()))
                .into_any_element()
        }).collect();

        // only in the cloud
        let mut elsewhere: Vec<Library> = s.elsewhere.clone();
        if let Some(l) = &opening && !elsewhere.iter().any(|e| e.id == l.id) && !here.iter().any(|f| f.library.as_deref() == Some(l.id.as_str())) { elsewhere.insert(0, l.clone()) }
        let opening = opening.map(|l| l.id);
        let n_else = elsewhere.len();
        let else_rows: Vec<AnyElement> = elsewhere.iter().enumerate().map(|(i, l)| {
            let (lib, name) = (l.id.clone(), l.name.clone());
            let busy = opening.as_deref() == Some(l.id.as_str());
            let files = crate::localized_count!(l.files as usize, "{} 个文件", "{} file", "{} files", l.files);
            let desc = format!("{} · {files} · {}", size(l.bytes), crate::localized_format!("更新于 {}", "Changed {}", ago(l.updated)));
            div().id(SharedString::from(format!("cloud-else-{}", l.id))).relative().min_h(px(ROW_H)).pl(px(16.)).pr(px(12.)).py(px(10.)).flex().items_center().gap(px(12.)).cursor_pointer().active(|s| s.bg(color::accent()))
                .on_click(cx.listener(move |w, _, window, cx| w.open_cloud(&lib, &name, window, cx)))
                .child(icon("cloud", 24., color::muted_foreground()).flex_none())
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                    .child(div().text_size(px(text(17.))).line_height(px(text(22.))).text_color(color::foreground()).truncate().child(ui_text(l.name.clone())))
                    .child(div().text_size(px(text(13.))).line_height(px(text(18.))).text_color(color::muted_foreground()).truncate().child(desc)))
                .child(if busy { Spinner::new(18.).id(SharedString::from(format!("cloud-get-{}", l.id))).into_any_element() } else {
                    div().h(px(30.)).px(px(14.)).rounded_full().bg(color::background()).flex().items_center().gap(px(4.)).text_size(px(text(15.))).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground())
                        .child(icon("cloud-download", 15., color::foreground())).child(tr("下载", "Get")).into_any_element()
                })
                .when(i + 1 < n_else, |d| d.child(line()))
                .into_any_element()
        }).collect();

        // Before the account's first answer (its space comes with the list), a spinner, not 还没有文件夹.
        let listing = n_here == 0 && n_else == 0 && s.usage.is_none() && matches!(s.account, AccountState::SignedIn { .. });
        let loading = listing.then(|| div().pt(px(64.)).flex().justify_center().child(Spinner::new(20.).id("cloud-home-loading")));
        let empty = (n_here == 0 && n_else == 0 && !listing && matches!(s.account, AccountState::SignedIn { .. })).then(|| div().mx(px(32.)).pt(px(48.)).flex().flex_col().items_center().gap(px(10.))
            .child(icon("cloud", 40., color::muted_foreground()))
            .child(div().text_size(px(text(17.))).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(tr("云端还没有文件夹", "No folders in the cloud yet")))
            .child(div().text_center().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::muted_foreground())
                .child(tr("在电脑上的 Quiet 里，给文件夹打开同步（文件夹的「…」› 同步到云端），它就会出现在这里。", "In Quiet on your computer, turn on sync for a folder (its “…” › Sync to Cloud) and it shows up here."))));

        let title = tr("文件夹", "Folders");
        let column = div().id("cloud-home-rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(&HOME_SCROLL.with(|s| s.clone()))
            .child(div().w_full().flex().flex_col().when(!phone, |d| d.max_w(px(WIDE)).mx_auto().pt(px(24.)))
                .child(div().h(px(49.)).px(px(16.)).text_size(px(34.)).line_height(px(41.)).font_weight(FontWeight::BOLD).text_color(color::foreground()).child(title))
                .child(account)
                .children(expired)
                .when(n_here > 0, |d| d.child(header(if cfg!(target_os = "ios") && phone { tr("在这台 iPhone 上", "On this iPhone") } else { tr("在这台设备上", "On this device") })).child(group(here_rows)))
                .when(n_else > 0, |d| d.child(header(tr("只在云端", "Only in the cloud"))).child(group(else_rows))
                    .child(div().px(px(32.)).pt(px(8.)).text_size(px(text(13.))).line_height(px(text(18.))).text_color(color::muted_foreground())
                        .child(tr("轻点即可下载到这台设备，之后自动保持同步。", "Tap one to download it to this device; it stays in sync from then on."))))
                .children(loading)
                .children(empty)
                .child(div().h(px(bottom + 32.))));

        // The bar: the drawer's button, the avatar at the right (the account, always in reach).
        let avatar = div().id("cloud-avatar").size(px(44.)).flex().items_center().justify_center().cursor_pointer().active(|s| s.opacity(0.6))
            .on_click(cx.listener(|w, _, _, cx| { haptic(Haptic::Light); w.open_settings(crate::settings::Page::Sync, cx); }))
            .child(Avatar::new(&who).picture(picture).sized(30.));
        // A phone's drawer opens for the moment; a tablet's sidebar, hidden by hand, comes back the same way (and stays).
        let lead = crate::design::Button::ghost("open-sidebar").icon(crate::sidebar::toggle_glyph(false))
            .on_click(cx.listener(move |w, _, _, cx| if phone { w.sidebar_open = true; cx.notify(); } else { w.set_sidebar(true, cx) })).into_any_element();
        let bar = div().h(px(crate::phone::BAR_H)).flex_none().flex().items_center().pl(px(crate::sidebar::TOUCH_BUTTON_X)).pr(px(12.))
            .when(phone || !self.sidebar_open, |d| d.child(lead)).child(div().flex_1()).child(avatar);
        let _ = vw;
        div().relative().flex_1().min_w_0().h_full().flex().flex_col().bg(Theme::bg_body()).font_family(crate::theme::ui_family())
            .child(bar).child(column).into_any_element()
    }
}
