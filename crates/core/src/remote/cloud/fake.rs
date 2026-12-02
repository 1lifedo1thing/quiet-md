//! [`FakeCloud`]: the service's API in memory, as an [`Http`], so the client,
//! the desktop runtime and the interface can be built and tested without
//! Cloudflare (cloud-sync.md §14, L7). It keeps the service's rules that
//! sync depends on — sign-in, per-account objects checked against their ids,
//! the head moved only from where the mover expects and only once what it
//! needs is stored, the space limit — and can play the network going away,
//! errors, and another device moving the head first.
//!
//! Sign in with `id_token` `fake:<email>`.

use super::api::{self, ErrorBody, Head, Libraries, Library, Log, LogEntry, Me, MoveHead, NewLibrary, RenameLibrary, Shas, SignedIn, User};
use super::object::{self, Commit, Item, Kind};
use super::super::{Error, Http, Request, Response, Result, Sha};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

type Hook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub struct FakeCloud {
    inner: Mutex<Inner>,
    /// Run (outside the lock) just before the next head move is handled.
    before_move: Mutex<Option<Hook>>,
}

#[derive(Default)]
struct Inner {
    /// Session token → user id.
    sessions: HashMap<String, String>,
    users: BTreeMap<String, User>,
    libraries: BTreeMap<String, Lib>,
    /// Objects by (user id, sha).
    objects: HashMap<(String, Sha), (Kind, Vec<u8>)>,
    quota: u64,
    offline: bool,
    /// Responses given instead of the next requests' (status, error code).
    fail: Vec<(u16, String)>,
    requests: Vec<(String, String)>,
    next_id: u64,
}

struct Lib {
    user: String,
    name: String,
    format: u32,
    head: Option<Sha>,
    seq: u64,
    log: Vec<LogEntry>,
    created: u64,
    updated: u64,
    deleted: bool,
}

impl FakeCloud {
    pub fn new() -> Self { let f = FakeCloud::default(); f.inner.lock().unwrap().quota = api::QUOTA_BYTES; f }

    /// Every request fails as offline until set back.
    pub fn set_offline(&self, offline: bool) { self.inner.lock().unwrap().offline = offline }

    /// Each account's space.
    pub fn set_quota(&self, bytes: u64) { self.inner.lock().unwrap().quota = bytes }

    /// The next request is answered with this error.
    pub fn fail_next(&self, code: &str) {
        let status = ErrorBody::new(code, "").status();
        self.inner.lock().unwrap().fail.push((status, code.into()))
    }

    /// `f` runs just before the next head move is handled: another device committing first.
    pub fn before_next_move(&self, f: impl FnOnce() + Send + 'static) { *self.before_move.lock().unwrap() = Some(Box::new(f)) }

    /// The requests so far, as (method, path).
    pub fn requests(&self) -> Vec<(String, String)> { self.inner.lock().unwrap().requests.clone() }

    /// A session for `email` without the round trip; returns the token.
    pub fn sign_in(&self, email: &str) -> String { self.inner.lock().unwrap().sign_in(email).0 }

    /// A library for the account of `token`; returns its id.
    pub fn create_library(&self, token: &str, name: &str) -> String {
        let mut i = self.inner.lock().unwrap();
        let user = i.sessions[token].clone();
        i.new_library(&user, name, api::FORMAT).id
    }

    /// Bytes stored for the account of `token`.
    pub fn used(&self, token: &str) -> u64 { let i = self.inner.lock().unwrap(); let u = i.sessions[token].clone(); i.used(&u) }
}

impl Http for FakeCloud {
    fn send(&self, req: Request) -> Result<Response> {
        let path = req.url.split_once("://").map_or(req.url.as_str(), |(_, r)| r.find('/').map_or("/", |i| &r[i..])).to_string();
        if req.method == "POST" && path.ends_with("/head") {
            let hook = self.before_move.lock().unwrap().take();
            if let Some(f) = hook { f() }
        }
        let mut i = self.inner.lock().unwrap();
        if i.offline { return Err(Error::Offline("fake cloud is offline".into())) }
        i.requests.push((req.method.clone(), path.clone()));
        if !i.fail.is_empty() {
            let (status, code) = i.fail.remove(0);
            return Ok(err(status, &code, "injected"));
        }
        Ok(i.route(&req, &path).unwrap_or_else(|(status, code, msg)| err(status, code, &msg)))
    }
}

type Answer = std::result::Result<Response, (u16, &'static str, String)>;

fn err(status: u16, code: &str, msg: &str) -> Response {
    let mut b = ErrorBody::new(code, msg);
    if status == 429 { b.error.retry_after = Some(1) }
    Response { status, headers: vec![], body: serde_json::to_vec(&b).unwrap() }
}

fn ok(v: &impl serde::Serialize) -> Answer { Ok(Response { status: 200, headers: vec![], body: serde_json::to_vec(v).unwrap() }) }

fn body<T: serde::de::DeserializeOwned>(req: &Request) -> std::result::Result<T, (u16, &'static str, String)> {
    serde_json::from_slice(req.body.as_deref().unwrap_or(b"")).map_err(|e| (400, "bad_request", e.to_string()))
}

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> { req.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()) }

impl Inner {
    fn sign_in(&mut self, email: &str) -> (String, User) {
        let user = match self.users.values().find(|u| u.email == email) {
            Some(u) => u.clone(),
            None => {
                let u = User { id: format!("u{}", self.users.len() + 1), email: email.into(), name: email.split('@').next().unwrap_or(email).into(), picture: None, plan: "beta".into() };
                self.users.insert(u.id.clone(), u.clone());
                u
            }
        };
        self.next_id += 1;
        let token = format!("qs_fake_{}_{}", user.id, self.next_id);
        self.sessions.insert(token.clone(), user.id.clone());
        (token, user)
    }

    fn new_library(&mut self, user: &str, name: &str, format: u32) -> Library {
        self.next_id += 1;
        let id = format!("lib{}", self.next_id);
        let t = super::client::now();
        self.libraries.insert(id.clone(), Lib { user: user.into(), name: name.into(), format, head: None, seq: 0, log: vec![], created: t, updated: t, deleted: false });
        self.library(&id)
    }

    fn library(&self, id: &str) -> Library {
        let l = &self.libraries[id];
        Library { id: id.into(), name: l.name.clone(), format: l.format, head: l.head.clone(), created: l.created, updated: l.updated, bytes: 0, files: 0 }
    }

    fn used(&self, user: &str) -> u64 { self.objects.iter().filter(|((u, _), _)| u == user).map(|(_, (_, b))| b.len() as u64).sum() }

    fn route(&mut self, req: &Request, path: &str) -> Answer {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let m = req.method.as_str();
        if parts == ["v1", "status"] {
            return ok(&api::Status { ok: true, protocol: api::PROTOCOL, min_protocol: 1, min_app: None, message: None });
        }
        match header(req, api::H_PROTOCOL).and_then(|v| v.parse::<u32>().ok()) {
            Some(p) if p >= 1 => {}
            _ => return Err((426, "upgrade_required", "send Quiet-Protocol".into())),
        }
        if m == "POST" && parts == ["v1", "auth", "google"] {
            let b: api::GoogleSignIn = body(req)?;
            let Some(email) = b.id_token.strip_prefix("fake:") else { return Err((401, "unauthorized", "bad id_token".into())) };
            let (token, user) = self.sign_in(email);
            return ok(&SignedIn { token, user });
        }
        let token = header(req, "Authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
        let Some(user) = self.sessions.get(token).cloned() else { return Err((401, "unauthorized", "sign in".into())) };
        match (m, parts.as_slice()) {
            ("POST", ["v1", "auth", "logout"]) => { self.sessions.remove(token); ok(&serde_json::json!({})) }
            ("GET", ["v1", "me"]) => {
                let used = self.used(&user);
                ok(&Me {
                    user: self.users[&user].clone(),
                    usage: api::Usage { current: used, history: 0, quota: self.quota },
                    limits: api::Limits { max_file_bytes: api::MAX_FILE_BYTES, max_files_per_library: api::MAX_FILES_PER_LIBRARY, upload_bytes_per_hour: api::UPLOAD_BYTES_PER_HOUR },
                })
            }
            ("GET", ["v1", "libraries"]) => {
                let ids: Vec<String> = self.libraries.iter().filter(|(_, l)| l.user == user && !l.deleted).map(|(k, _)| k.clone()).collect();
                ok(&Libraries { libraries: ids.iter().map(|id| self.library(id)).collect() })
            }
            ("POST", ["v1", "libraries"]) => { let b: NewLibrary = body(req)?; ok(&self.new_library(&user, &b.name, b.format)) }
            (_, ["v1", "libraries", id, rest @ ..]) => {
                let id = id.to_string();
                match self.libraries.get(&id) { Some(l) if l.user == user && !l.deleted => {} _ => return Err((404, "not_found", "no such library".into())) }
                self.in_library(req, &user, &id, rest, query)
            }
            ("POST", ["v1", "objects", "missing"]) => {
                let b: Shas = body(req)?;
                if b.shas.len() > api::MAX_SHAS_PER_REQUEST { return Err((400, "bad_request", "too many ids".into())) }
                ok(&api::Missing { missing: b.shas.into_iter().filter(|s| !self.objects.contains_key(&(user.clone(), s.clone()))).collect() })
            }
            ("POST", ["v1", "objects", "batch"]) => {
                let b: Shas = body(req)?;
                let mut out: Vec<(&str, Kind, &[u8])> = vec![];
                let mut size = 0;
                for s in &b.shas {
                    let Some((k, bytes)) = self.objects.get(&(user.clone(), s.clone())) else { continue };
                    if size > 0 && size + bytes.len() as u64 > api::MAX_BATCH_BYTES { break }
                    size += bytes.len() as u64;
                    out.push((s, *k, bytes));
                }
                Ok(Response { status: 200, headers: vec![], body: api::encode_batch(&out) })
            }
            ("POST", ["v1", "objects", "upload"]) => {
                let objs = api::decode_batch(req.body.as_deref().unwrap_or(b"")).map_err(|e| (400, "bad_request", e.to_string()))?;
                if objs.len() > api::MAX_UPLOAD_OBJECTS { return Err((400, "bad_request", "too many objects".into())) }
                if objs.iter().any(|(s, k, b)| object::object_sha(*k, b) != *s) { return Err((400, "bad_object", "id doesn't match".into())) }
                let adding: u64 = objs.iter().filter(|(s, _, _)| !self.objects.contains_key(&(user.clone(), s.clone()))).map(|(_, _, b)| b.len() as u64).sum();
                if self.used(&user) + adding > self.quota { return Err((413, "quota_exceeded", "the account's space is full".into())) }
                for (s, k, b) in objs { self.objects.entry((user.clone(), s)).or_insert((k, b)); }
                ok(&serde_json::json!({}))
            }
            ("PUT", ["v1", "objects", sha]) => {
                let kind = header(req, api::H_OBJECT).and_then(Kind::parse).ok_or((400, "bad_request", "Quiet-Object".into()))?;
                let bytes = req.body.clone().unwrap_or_default();
                if bytes.len() as u64 > api::MAX_REQUEST_BYTES { return Err((413, "too_large", "object too large".into())) }
                if object::object_sha(kind, &bytes) != *sha { return Err((400, "bad_object", "id doesn't match".into())) }
                let key = (user.clone(), sha.to_string());
                if !self.objects.contains_key(&key) {
                    if self.used(&user) + bytes.len() as u64 > self.quota { return Err((413, "quota_exceeded", "the account's space is full".into())) }
                    self.objects.insert(key, (kind, bytes));
                }
                ok(&serde_json::json!({}))
            }
            ("GET", ["v1", "objects", sha]) => match self.objects.get(&(user.clone(), sha.to_string())) {
                Some((k, b)) => Ok(Response { status: 200, headers: vec![(api::H_OBJECT.into(), k.name().into())], body: b.clone() }),
                None => Err((404, "not_found", "no such object".into())),
            },
            _ => Err((404, "not_found", format!("{m} {path}"))),
        }
    }

    fn in_library(&mut self, req: &Request, user: &str, id: &str, rest: &[&str], query: &str) -> Answer {
        let head = |l: &Lib| Head { commit: l.head.clone(), seq: l.seq };
        match (req.method.as_str(), rest) {
            ("GET", []) => ok(&self.library(id)),
            ("PATCH", []) => { let b: RenameLibrary = body(req)?; self.libraries.get_mut(id).unwrap().name = b.name; ok(&self.library(id)) }
            ("DELETE", []) => { self.libraries.get_mut(id).unwrap().deleted = true; ok(&serde_json::json!({})) }
            ("GET", ["head"]) => ok(&head(&self.libraries[id])),
            ("POST", ["head"]) => {
                let b: MoveHead = body(req)?;
                let l = &self.libraries[id];
                if l.head != b.expect { return Err((409, "head_moved", serde_json::to_string(&head(l)).unwrap())) }
                let get = |s: &str, k: Kind| self.objects.get(&(user.to_string(), s.to_string())).filter(|(kk, _)| *kk == k).map(|(_, b)| b.clone());
                let c = get(&b.commit, Kind::Commit).ok_or((409, "missing_objects", "commit".into()))?;
                let c = Commit::decode(&c).map_err(|e| (400, "bad_object", e.to_string()))?;
                if c.parent != b.expect { return Err((400, "bad_object", "the commit's parent isn't the expected head".into())) }
                if c.format > api::FORMAT { return Err((426, "upgrade_required", "folder format".into())) }
                let old_tree = c.parent.as_ref().and_then(|p| get(p, Kind::Commit)).and_then(|b| Commit::decode(&b).ok()).map(|p| p.tree);
                let fetch = |s: &str| -> Result<Vec<Item>> { object::decode_tree(&get(s, Kind::Tree).ok_or_else(|| Error::NotFound(s.into()))?) };
                let mut need = vec![];
                if let Err(e) = object::introduced(&c.tree, old_tree.as_deref(), &fetch, &mut need) {
                    return Err((409, "missing_objects", e.to_string()));
                }
                let missing: Vec<Sha> = need.into_iter().filter(|(s, k)| get(s, *k).is_none()).map(|(s, _)| s).collect();
                if !missing.is_empty() { return Err((409, "missing_objects", missing.join(","))) }
                let l = self.libraries.get_mut(id).unwrap();
                l.seq += 1;
                l.head = Some(b.commit.clone());
                l.updated = super::client::now();
                l.log.push(LogEntry { seq: l.seq, commit: b.commit, parent: c.parent, time: c.time, device_name: c.device_name, message: c.message });
                ok(&head(l))
            }
            ("GET", ["log"]) => {
                let q: HashMap<&str, &str> = query.split('&').filter_map(|kv| kv.split_once('=')).collect();
                let before: u64 = q.get("before").and_then(|v| v.parse().ok()).unwrap_or(u64::MAX);
                let limit: usize = q.get("limit").and_then(|v| v.parse().ok()).unwrap_or(100);
                let l = &self.libraries[id];
                ok(&Log { commits: l.log.iter().rev().filter(|e| e.seq < before).take(limit).cloned().collect() })
            }
            _ => Err((404, "not_found", "no such route".into())),
        }
    }
}
