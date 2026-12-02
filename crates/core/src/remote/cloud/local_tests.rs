//! The runtime's shared part against [`FakeCloud`]: two devices, each with
//! its own home (as two computers), syncing temporary folders.

use super::*;
use crate::remote::cloud::FakeCloud;
use crate::remote::cloud::status::{Phase, Reason, SyncState};
use crate::vfs;
use std::cell::RefCell;
use std::collections::BTreeMap;

const BASE: &str = "https://api.fake.test";

fn temp(what: &str) -> PathBuf {
    let p = vfs::temp_dir().join(format!("quiet-cloud-local-{what}-{}", uuid::Uuid::new_v4()));
    vfs::create_dir_all(&p).unwrap();
    p
}

/// One computer: its home, its folder, signed in to the fake service.
struct Pc { home: Home, cloud: Arc<FakeCloud>, root: PathBuf, name: String }

impl Pc {
    fn new(cloud: &Arc<FakeCloud>, name: &str) -> Pc {
        let pc = Pc { home: Home::at(&temp(&format!("{name}-home")), BASE), cloud: cloud.clone(), root: temp(name), name: name.into() };
        sign_in(&pc.home, cloud.clone(), "fake:a@example.com", "macos").unwrap();
        pc
    }
    fn run(&self) -> Run<'_> {
        let c = self.home.load();
        Run { home: &self.home, http: self.cloud.clone(), token: self.home.token().unwrap(), user: c.user.unwrap().id, device: Device { id: format!("id-{}", self.name), name: self.name.clone() }, app: app_header("test") }
    }
    fn api(&self) -> Api { self.home.api(self.cloud.clone(), "macos") }
    fn link(&self) -> Link { self.home.load().link("k").cloned().unwrap() }
    fn on(&self, join: Option<&str>) -> Link { turn_on(&self.home, &self.api(), "k", &self.root, "Notes", join).unwrap() }
    fn sync(&self) -> Result<(Done, Outcome)> { sync_folder(&self.run(), &self.link(), &|| false, &|_, _, _| {}) }
    fn edit(&self) -> Result<(Done, Outcome)> { sync_edit(&self.run(), &self.link(), &|| false, &|_, _, _| {}) }
    fn state(&self) -> SyncState { folder_state(&SyncState::Off, &self.sync()) }
    fn write(&self, p: &str, s: &str) { Dir(self.root.clone()).write(p, s.as_bytes()).unwrap() }
    fn files(&self) -> BTreeMap<String, String> {
        let f = Dir(self.root.clone());
        f.list().unwrap().into_iter().map(|l| (l.path.clone(), String::from_utf8(f.read(&l.path).unwrap()).unwrap())).collect()
    }
}

fn synced(s: &SyncState) -> bool { matches!(s, SyncState::Synced { .. }) }

#[test]
fn signing_in_and_out_keeps_the_session_here() {
    let cloud = Arc::new(FakeCloud::new());
    let pc = Pc::new(&cloud, "Mac");
    let c = pc.home.load();
    assert_eq!(c.user.as_ref().unwrap().email, "a@example.com");
    assert!(!c.device_id.is_empty() && pc.home.token().is_some());
    assert_eq!(pc.api().me().unwrap().user.email, "a@example.com");
    pc.on(None);
    let token = pc.home.token().unwrap();
    sign_out(&pc.home, cloud.clone(), "macos").unwrap();
    assert!(pc.home.token().is_none() && pc.home.load().user.is_none() && pc.home.load().folders.is_empty());
    // The session ended at the service too.
    let gone = Api { http: cloud.clone(), base: BASE.into(), token: Some(token), app: "x".into() };
    assert!(matches!(gone.me(), Err(Error::Auth(_))));
}

#[test]
fn two_devices_offline_and_back() {
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    a.write("周报.md", "a1");
    a.write(".assets/图.png", "png");
    let lib = a.on(None).library;
    assert!(synced(&a.state()));
    b.on(Some(&lib));
    assert!(synced(&b.state()));
    assert_eq!(a.files(), b.files());
    // B edits offline: the folder says so, the edit waits on disk.
    b.write("新.md", "n");
    cloud.set_offline(true);
    let r = b.sync();
    assert_eq!(folder_state(&SyncState::Synced { at: 1 }, &r), SyncState::Offline);
    assert!(retry_at(&r.unwrap_err(), 0).is_some());
    cloud.set_offline(false);
    assert!(synced(&b.state()));
    assert!(synced(&a.state()));
    assert_eq!(a.files()["新.md"], "n");
    // Turning sync off keeps the files and forgets the library here.
    let l = turn_off(&b.home, "k").unwrap().unwrap();
    assert_eq!(l.library, lib);
    assert!(b.home.load().link("k").is_none() && !b.home.state_dir("k").exists() && b.root.join("新.md").exists());
}

#[test]
fn an_empty_folder_turned_on_joins_the_cloud_folder_of_its_name() {
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    a.write("周报.md", "a1");
    let lib = turn_on(&a.home, &a.api(), "k", &a.root, "Notes", None).unwrap().library;
    assert!(synced(&a.state()));
    // B has only Quiet's own `.quiet/` in an empty folder of that name: on joins A's, and brings its files.
    b.write(".quiet/format.json", "{}");
    let l = turn_on(&b.home, &b.api(), "k", &b.root, "Notes", None).unwrap();
    assert_eq!((l.library.as_str(), l.merge), (lib.as_str(), true));
    assert!(synced(&b.state()), "{:?}", b.state());
    assert_eq!(b.files()["周报.md"], "a1");
    assert_eq!(b.api().libraries().unwrap().len(), 1);
    // A folder with files of its own is uploaded as a folder of its own, even with the same name.
    let c = Pc::new(&cloud, "Air");
    c.write("别的.md", "c");
    assert_ne!(turn_on(&c.home, &c.api(), "k", &c.root, "Notes", None).unwrap().library, lib);
}

#[test]
fn turning_sync_off_and_on_again_joins_the_same_library() {
    let cloud = Arc::new(FakeCloud::new());
    let a = Pc::new(&cloud, "Mac");
    a.write("周报.md", "a1");
    let lib = a.on(None).library;
    assert!(synced(&a.state()));
    turn_off(&a.home, "k").unwrap();
    // Edited while off: on again, the folder goes back into its library, put together, no second one.
    a.write("周报.md", "a2");
    a.write("新.md", "n");
    let l = a.on(None);
    assert_eq!((l.library.as_str(), l.merge), (lib.as_str(), true));
    assert!(synced(&a.state()), "{:?}", a.state());
    assert_eq!(a.api().libraries().unwrap().len(), 1);
    assert_eq!(a.files()["周报.md"], "a2");
    // Once that library is gone from the cloud, on again makes a new one.
    turn_off(&a.home, "k").unwrap();
    a.api().remove(&lib).unwrap();
    assert_ne!(a.on(None).library, lib);
    // Signing out forgets what this device linked.
    turn_off(&a.home, "k").unwrap();
    assert!(!a.home.load().former.is_empty());
    sign_out(&a.home, cloud.clone(), "macos").unwrap();
    assert!(a.home.load().former.is_empty());
}

#[test]
fn both_changing_one_paragraph_leaves_a_record_not_a_copy() {
    let xml = |ps: &[&str]| format!("<title>t</title>\n{}", ps.iter().map(|p| format!("<p>{p}</p>\n")).collect::<String>());
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    a.write("周报.xml", &xml(&["one", "two"]));
    let lib = a.on(None).library;
    a.sync().unwrap();
    b.on(Some(&lib));
    b.sync().unwrap();
    a.write("周报.xml", &xml(&["one", "two (Mac)"]));
    b.write("周报.xml", &xml(&["one", "two (PC)"]));
    a.sync().unwrap();
    let (_, out) = b.sync().unwrap();
    assert_eq!(out.conflicts.len(), 1);
    assert_eq!(b.files().len(), 1, "no copy in the folder");
    assert_eq!(b.home.conflicts("k"), 1);
    let recs = conflict::load(&b.home.data, "k", "周报.xml");
    assert_eq!(recs[0].1.theirs_device, "Mac");
    assert!(b.files()["周报.xml"].contains("two (PC)"));
    // A takes B's version and is told its paragraph lost: a reversed record, by PC.
    a.sync().unwrap();
    assert_eq!(a.files(), b.files());
    assert_eq!(a.home.conflicts("k"), 1);
    let recs = conflict::load(&a.home.data, "k", "周报.xml");
    assert!(recs[0].1.reverse && recs[0].1.theirs_device == "PC", "{:?}", recs[0].1);
}

#[test]
fn a_first_sync_with_files_on_both_sides_asks() {
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    a.write("a.md", "from a");
    let lib = a.on(None).library;
    a.sync().unwrap();
    b.write("b.md", "from b");
    b.on(Some(&lib));
    let r = b.sync();
    assert_eq!(folder_state(&SyncState::Off, &r), SyncState::Attention(Reason::FirstChoice));
    assert_eq!(b.files().len(), 1, "nothing done before the person picks");
    b.home.update(|c| c.link_mut("k").unwrap().merge = true).unwrap();
    assert!(synced(&b.state()));
    a.sync().unwrap();
    assert_eq!(a.files(), b.files());
    assert_eq!(a.files().len(), 2);
}

#[test]
fn a_full_account_and_a_lapsed_sign_in_say_so() {
    let cloud = Arc::new(FakeCloud::new());
    let a = Pc::new(&cloud, "Mac");
    a.on(None);
    a.write("small.md", "fits");
    assert!(synced(&a.state()));
    cloud.set_quota(cloud.used(&a.home.token().unwrap()) + 10);
    a.write("large.md", &"x".repeat(5000));
    assert_eq!(a.state(), SyncState::Attention(Reason::QuotaFull));
    cloud.set_quota(api::QUOTA_BYTES);
    cloud.fail_next("unauthorized");
    let r = a.sync();
    assert_eq!(folder_state(&SyncState::Off, &r), SyncState::Attention(Reason::SignIn));
    assert_eq!(retry_at(&r.unwrap_err(), 0), None);
    assert!(synced(&a.state()));
    // Rate limited: tried again when the service says, the folder's state kept meanwhile.
    cloud.fail_next("rate_limited");
    let r = a.sync();
    let prev = SyncState::Synced { at: 5 };
    assert_eq!(folder_state(&prev, &r), prev);
    assert!(retry_at(&r.unwrap_err(), 0).unwrap() > now());
}

#[test]
fn a_big_first_upload_goes_in_batches_and_pauses() {
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    for i in 0..120 { a.write(&format!("d{}/f{i:04}.md", i / 10), &format!("{i}")); }
    let lib = a.on(None).library;
    let seen = RefCell::new(vec![]);
    let stop = std::cell::Cell::new(false);
    let r = sync_folder(&a.run(), &a.link(), &|| stop.get(), &|p, d, t| { if p == Phase::FirstUpload { seen.borrow_mut().push((d, t)); if d >= 50 { stop.set(true) } } });
    assert_eq!(folder_state(&SyncState::Off, &r), SyncState::Paused { done: 50, total: 120 });
    assert_eq!(seen.borrow()[..2], [(0, 120), (50, 120)]);
    // Resumed later: only what is left goes up, in batches.
    seen.borrow_mut().clear();
    let r = sync_folder(&a.run(), &a.link(), &|| false, &|p, d, t| if p == Phase::FirstUpload { seen.borrow_mut().push((d, t)) });
    assert!(synced(&folder_state(&SyncState::Off, &r)));
    assert_eq!(*seen.borrow(), [(0, 70), (50, 70), (70, 70)]);
    b.on(Some(&lib));
    b.sync().unwrap();
    assert_eq!(b.files().len(), 120);
}

#[test]
fn github_and_cloud_sync_do_not_mix() {
    let cloud = Arc::new(FakeCloud::new());
    let a = Pc::new(&cloud, "Mac");
    vfs::create_dir_all(a.home.data.join("sync/k")).unwrap();
    vfs::write(a.home.data.join("sync/k/github.json"), b"{}").unwrap();
    assert!(a.home.other_sync("k"));
    assert!(matches!(turn_on(&a.home, &a.api(), "k", &a.root, "Notes", None), Err(Error::Local(_))));
}

#[test]
fn names_and_addresses() {
    assert_eq!(host("https://staging.api.quiet.md"), "staging.api.quiet.md");
    assert_eq!(host("http://127.0.0.1:8787/"), "127.0.0.1_8787");
    assert_eq!(web_base("https://api.quiet.md"), "https://app.quiet.md");
    assert_eq!(web_base("https://staging.api.quiet.md"), "https://staging.app.quiet.md");
    assert_eq!(query("周 a/b?c"), "%E5%91%A8%20a/b%3Fc");
}

/// After an edit the head is taken to be where it was: one request when it
/// is, and nothing missed when it isn't (pushed or not).
#[test]
fn an_edit_assumes_the_head_and_is_corrected() {
    let cloud = Arc::new(FakeCloud::new());
    let (a, b) = (Pc::new(&cloud, "Mac"), Pc::new(&cloud, "PC"));
    a.write("x.md", "1");
    let lib = a.on(None).library;
    a.sync().unwrap();
    b.on(Some(&lib));
    b.sync().unwrap();
    a.write("x.md", "2");
    let n = cloud.requests().len();
    a.edit().unwrap();
    assert_eq!(cloud.requests()[n..].iter().map(|(_, p)| p.as_str()).collect::<Vec<_>>(), [format!("/v1/libraries/{lib}/commit")]);
    // B moved meanwhile, A has nothing to push: A still takes B's edit.
    b.sync().unwrap();
    b.write("y.md", "from b");
    b.edit().unwrap();
    assert_eq!(a.edit().unwrap().1.downloaded, ["y.md"]);
    // B moved, A pushes: refused, merged, pushed.
    b.write("z.md", "from b");
    b.edit().unwrap();
    a.write("w.md", "from a");
    let out = a.edit().unwrap().1;
    assert_eq!((out.downloaded, out.uploaded), (vec!["z.md".to_string()], vec!["w.md".to_string()]));
    b.sync().unwrap();
    assert_eq!(a.files(), b.files());
    assert_eq!(a.files().len(), 4);
}
