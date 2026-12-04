//! Signing in from the app (cloud-sync.md §4.2): Google's page in the system
//! browser, the answer on a loopback port, the session into the keychain
//! (`fdl_core::remote::cloud::{signin, local}` do the work, shared with
//! `quiet sync login`). With `QUIET_CLOUD_TEST_SECRET` and
//! `QUIET_CLOUD_TEST_EMAIL` set, the service's test sign-in instead (staging
//! only), which is how automated runs sign in.

use super::runtime::{Event, background};
use fdl_core::remote::cloud::local::{self, Home};
use fdl_core::remote::cloud::{api, signin};
use fdl_core::remote::{Error, Http};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

/// How long a sign-in sheet has to come back.
#[cfg(target_os = "ios")]
const WAIT: std::time::Duration = signin::WAIT;

/// Starts a sign-in; Google's page to open in the browser, and (iOS) the URL scheme
/// its sheet closes on (None for the test sign-in), or why it can't start (sign-in
/// not set up in this build). The result comes as [`Event::SignedIn`]; `cancelled`
/// stops the wait.
pub fn sign_in(home: Home, http: Arc<dyn Http + Send + Sync>, cancelled: Arc<AtomicBool>, tx: Sender<Event>) -> Result<Option<(String, String)>, String> {
    let finish = |id_token: Result<String, Error>, home: Home, http: Arc<dyn Http + Send + Sync>, tx: Sender<Event>| {
        let r = id_token.and_then(|t| {
            let user = local::sign_in(&home, http, &t, local::platform())?;
            Ok((user, home.token().unwrap_or_default()))
        });
        // The closed beta's sentence alone: the page puts it in the person's language.
        let _ = tx.send(Event::SignedIn(r.map_err(|e| match e { Error::Auth(m) if m == api::CLOSED_BETA => m, e => e.to_string() })));
    };
    if let Some(t) = signin::test_id_token() {
        background("cloud-sign-in", move || finish(Ok(t), home, http, tx));
        return Ok(None);
    }
    // iOS with the app's own client: the answer comes back on the sheet's scheme, traded without a secret.
    #[cfg(target_os = "ios")]
    if let Some(client) = crate::ios_auth::google_client() {
        let m = signin::begin_mobile(&client).map_err(|e| e.to_string())?;
        let start = (m.url.clone(), m.scheme.clone());
        background("cloud-sign-in", move || {
            let t0 = std::time::Instant::now();
            let callback = loop {
                if cancelled.load(Ordering::SeqCst) { return }
                if let Some(c) = crate::ios_auth::take_callback() { break c }
                if t0.elapsed() > WAIT { break String::new() }
                std::thread::sleep(std::time::Duration::from_millis(100));
            };
            let t = if callback.is_empty() { Err(Error::Other("the sign-in took too long; try again".into())) } else { m.finish(&*http, &callback) };
            if !cancelled.load(Ordering::SeqCst) { finish(t, home, http, tx) }
        });
        return Ok(Some(start));
    }
    let pending = signin::begin().map_err(|e| e.to_string())?;
    let url = pending.url.clone();
    // iOS: the sign-in sheet closes on its own scheme (`ios_auth`); a browser goes to the website's "you can go back".
    #[cfg(target_os = "ios")]
    let signed_in = crate::ios_auth::DONE_URL.to_string();
    #[cfg(not(target_os = "ios"))]
    let signed_in = format!("{}/signed-in", local::web_base(&home.base));
    #[cfg(target_os = "ios")]
    let scheme = crate::ios_auth::SCHEME.to_string();
    #[cfg(not(target_os = "ios"))]
    let scheme = String::new();
    background("cloud-sign-in", move || {
        let t = pending.wait(&*http, &signed_in, &|| cancelled.load(Ordering::SeqCst));
        if !cancelled.load(Ordering::SeqCst) { finish(t, home, http, tx) }
    });
    Ok(Some((url, scheme)))
}

/// Sign in with Apple (iOS): opens the system's sheet with a fresh nonce's hash (main
/// thread), then waits off it for the sheet's answer and hands it to the service with the
/// raw nonce. The result comes as [`Event::SignedIn`]; `cancelled` stops the wait (closing
/// the sheet cancels the sign-in through `ios_auth::take_closed`).
#[cfg(target_os = "ios")]
pub fn sign_in_apple(home: Home, http: Arc<dyn Http + Send + Sync>, cancelled: Arc<AtomicBool>, tx: Sender<Event>) -> Result<(), String> {
    let (nonce, hash) = signin::apple_nonce();
    if !crate::ios_apple::present(&hash) { return Err("Sign in with Apple isn't available on this device".into()) }
    background("cloud-sign-in-apple", move || {
        let t0 = std::time::Instant::now();
        let answer = loop {
            if cancelled.load(Ordering::SeqCst) { return }
            if let Some(a) = crate::ios_apple::take() { break a }
            if t0.elapsed() > WAIT { break Err("the sign-in took too long; try again".into()) }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        if cancelled.load(Ordering::SeqCst) || answer.as_ref().is_err_and(|e| e == "cancelled") { return }
        let r = answer.and_then(|a| {
            let a = local::Apple { identity_token: a.identity_token, authorization_code: a.authorization_code, nonce, name: a.name };
            // the closed beta's sentence alone, as Google's (`finish` above)
            let user = local::sign_in_apple(&home, http, &a, local::platform()).map_err(|e| match e { Error::Auth(m) if m == api::CLOSED_BETA => m, e => e.to_string() })?;
            Ok((user, home.token().unwrap_or_default()))
        });
        let _ = tx.send(Event::SignedIn(r));
    });
    Ok(())
}
