//! Cloud sync on the desktop (docs/design/cloud-sync.md §6.3, §7, §8): one
//! [`Cloud`] global that the interface reads and asks things of. The runtime
//! behind it (sign-in, the keychain, a sync loop per folder, file watching,
//! the live feed) lives in [`auth`] and [`runtime`]; the interface in [`ui`].
//!
//! The interface never talks to the service: it reads [`Cloud::status`]
//! (re-rendering on `cx.observe_global::<Cloud>`) and calls the actions
//! below, which return at once and report through the status.
//!
//! `QUIET_CLOUD_FAKE=<state>` fills the status with a made-up one and makes
//! the actions play along without a network, for building and checking the
//! interface: `signed-out`, `signing-in`, `synced`, `syncing`, `attention`,
//! `offline`, `full`.

#![allow(dead_code)] // Until the runtime and the interface are wired in (feat/cloud-sync).

pub mod ui;

use fdl_core::remote::cloud::api::{FileVersion, Library, Usage};
use fdl_core::remote::cloud::conflict::Conflict;
use fdl_core::remote::cloud::status::*;
use gpui::{App, AppContext as _, BorrowAppContext as _, Global, Task};
use std::path::{Path, PathBuf};

/// Which side a conflict bar's button keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep { Mine, Theirs, Both }

pub struct Cloud {
    status: CloudStatus,
    fake: bool,
}

impl Global for Cloud {}

pub fn init(cx: &mut App) {
    let fake = std::env::var("QUIET_CLOUD_FAKE").ok();
    let status = fake.as_deref().map(fake_status).unwrap_or_default();
    cx.set_global(Cloud { status, fake: fake.is_some() });
}

impl Cloud {
    pub fn status(cx: &App) -> &CloudStatus { &cx.global::<Cloud>().status }

    /// The folder's sync, if sync is on for it.
    pub fn folder<'a>(key: &str, cx: &'a App) -> Option<&'a FolderSync> { Self::status(cx).folders.iter().find(|f| f.key == key && f.library.is_some()) }

    fn set(cx: &mut App, f: impl FnOnce(&mut CloudStatus)) { cx.update_global::<Cloud, _>(|c, _| f(&mut c.status)) }

    /// Opens Google's page in the browser; the status goes SigningIn, then SignedIn.
    pub fn sign_in(cx: &mut App) {
        if cx.global::<Cloud>().fake { Self::set(cx, |s| *s = fake_status("synced")); return }
        Self::set(cx, |s| s.account = AccountState::SigningIn);
    }
    pub fn cancel_sign_in(cx: &mut App) { Self::set(cx, |s| s.account = AccountState::SignedOut) }
    /// Forgets the session here; folders stay as they are on disk.
    pub fn sign_out(cx: &mut App) { Self::set(cx, |s| { *s = CloudStatus { folders: s.folders.iter().cloned().map(|mut f| { f.library = None; f.state = SyncState::Off; f }).collect(), ..Default::default() } }) }

    /// Turns sync on (a first upload, or joining the library of the same name) or off (files stay).
    pub fn set_folder(key: &str, on: bool, cx: &mut App) {
        let key = key.to_string();
        Self::set(cx, |s| if let Some(f) = s.folders.iter_mut().find(|f| f.key == key) {
            f.library = on.then(|| format!("fake-{key}"));
            f.state = if on { SyncState::Syncing { phase: Phase::FirstUpload, done: 0, total: 1, bytes: None } } else { SyncState::Off };
        });
    }
    /// Syncs now (one folder, or all).
    pub fn sync_now(_key: Option<&str>, _cx: &mut App) {}
    /// Pauses or resumes a first upload or download.
    pub fn pause(_key: &str, _paused: bool, _cx: &mut App) {}
    /// A library from the cloud into a new folder at `into`, added as a top-level folder.
    pub fn download(_library: &str, _into: PathBuf, _cx: &mut App) {}
    /// Removes the folder's library from the cloud (restorable for 30 days from the account page); the folder stays here.
    pub fn remove_from_cloud(key: &str, cx: &mut App) { Self::set_folder(key, false, cx) }
    /// For a folder in `Attention(FirstChoice)`: put the two together.
    pub fn merge_first(_key: &str, _cx: &mut App) {}

    /// A document's conflict records, oldest first.
    pub fn conflicts(_key: &str, _doc_id: &str) -> Vec<(PathBuf, Conflict)> { vec![] }
    /// The person picked on a conflict bar.
    pub fn resolve(_record: &Path, _keep: Keep, _cx: &mut App) {}

    /// A file's versions in the cloud, newest first.
    pub fn history(_key: &str, _path: &str, cx: &mut App) -> Task<anyhow::Result<Vec<FileVersion>>> { cx.background_spawn(async { Ok(vec![]) }) }
    /// A version's contents, for previewing.
    pub fn version(_key: &str, _sha: &str, cx: &mut App) -> Task<anyhow::Result<Vec<u8>>> { cx.background_spawn(async { Ok(vec![]) }) }

    /// `https://app.quiet.md/account` (staging when the runtime points there).
    pub fn account_url() -> String { "https://app.quiet.md/account".into() }

    /// One of `QUIET_CLOUD_FAKE`'s made-up states, for the 组件库 panel.
    pub fn sample(state: &str) -> CloudStatus { fake_status(state) }
}

fn fake_status(state: &str) -> CloudStatus {
    let account = AccountState::SignedIn { email: "han.meimei@example.com".into(), name: "Han Meimei".into(), picture: None };
    let usage = Some(Usage { current: 312 << 20, history: 41 << 20, quota: 2 << 30 });
    let folder = |key: &str, name: &str, state: SyncState, on: bool| FolderSync { key: key.into(), name: name.into(), library: on.then(|| format!("lib-{key}")), state, conflicts: 0 };
    let now = fdl_core::remote::cloud::now();
    let elsewhere = vec![Library { id: "lib-x".into(), name: "Work".into(), format: 6, head: None, created: now, updated: now - 3_600_000, bytes: 120 << 20, files: 860 }];
    match state {
        "signed-out" => CloudStatus::default(),
        "signing-in" => CloudStatus { account: AccountState::SigningIn, ..Default::default() },
        "syncing" => CloudStatus { account, usage, folders: vec![
            folder("k1", "Quiet.md", SyncState::Syncing { phase: Phase::FirstUpload, done: 312, total: 2048, bytes: None }, true),
            folder("k2", "Notes", SyncState::Synced { at: now - 120_000 }, true),
        ], elsewhere },
        "attention" => CloudStatus { account, usage, folders: vec![
            folder("k1", "Quiet.md", SyncState::Attention(Reason::TooLarge { files: vec![("videos/demo.mov".into(), 3 << 30)] }), true),
            folder("k2", "Notes", SyncState::Attention(Reason::FirstChoice), true),
            folder("k3", "Archive", SyncState::Off, false),
        ], elsewhere },
        "offline" => CloudStatus { account, usage, folders: vec![folder("k1", "Quiet.md", SyncState::Offline, true)], elsewhere: vec![] },
        "full" => CloudStatus { account, usage: Some(Usage { current: 1900 << 20, history: 148 << 20, quota: 2 << 30 }), folders: vec![folder("k1", "Quiet.md", SyncState::Attention(Reason::QuotaFull), true)], elsewhere: vec![] },
        _ => CloudStatus { account, usage, folders: vec![
            folder("k1", "Quiet.md", SyncState::Synced { at: now - 120_000 }, true),
            folder("k2", "Notes", SyncState::Off, false),
        ], elsewhere },
    }
}
