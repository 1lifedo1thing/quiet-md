//! Signing in from the app (cloud-sync.md §4.2): Google's page in the system
//! browser, the answer on a loopback port, the session into the keychain
//! (`fdl_core::remote::cloud::{signin, local}` do the work, shared with
//! `quiet sync login`). With `QUIET_CLOUD_TEST_SECRET` and
//! `QUIET_CLOUD_TEST_EMAIL` set, the service's test sign-in instead (staging
//! only), which is how automated runs sign in.

use super::runtime::{Event, background};
use fdl_core::remote::cloud::local::{self, Home};
use fdl_core::remote::cloud::signin;
use fdl_core::remote::{Error, Http};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

/// Starts a sign-in; Google's page to open in the browser (None for the test
/// sign-in), or why it can't start (sign-in not set up in this build). The
/// result comes as [`Event::SignedIn`]; `cancelled` stops the wait.
pub fn sign_in(home: Home, http: Arc<dyn Http + Send + Sync>, cancelled: Arc<AtomicBool>, tx: Sender<Event>) -> Result<Option<String>, String> {
    let finish = |id_token: Result<String, Error>, home: Home, http: Arc<dyn Http + Send + Sync>, tx: Sender<Event>| {
        let r = id_token.and_then(|t| {
            let user = local::sign_in(&home, http, &t, local::platform())?;
            Ok((user, home.token().unwrap_or_default()))
        });
        let _ = tx.send(Event::SignedIn(r.map_err(|e| e.to_string())));
    };
    if let Some(t) = signin::test_id_token() {
        background("cloud-sign-in", move || finish(Ok(t), home, http, tx));
        return Ok(None);
    }
    let pending = signin::begin().map_err(|e| e.to_string())?;
    let url = pending.url.clone();
    // iOS: the sign-in sheet closes on its own scheme (`ios_auth`); a browser goes to the website's "you can go back".
    #[cfg(target_os = "ios")]
    let signed_in = crate::ios_auth::DONE_URL.to_string();
    #[cfg(not(target_os = "ios"))]
    let signed_in = format!("{}/signed-in", local::web_base(&home.base));
    background("cloud-sign-in", move || {
        let t = pending.wait(&*http, &signed_in, &|| cancelled.load(Ordering::SeqCst));
        if !cancelled.load(Ordering::SeqCst) { finish(t, home, http, tx) }
    });
    Ok(Some(url))
}
