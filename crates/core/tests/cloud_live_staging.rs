//! The live feed and the shared runtime support against staging. Ignored by default; run with
//!
//! ```sh
//! QUIET_CLOUD_API=https://staging.api.quiet.md \
//! QUIET_CLOUD_TEST_SECRET="$(cat ~/.config/quiet/staging-test-secret)" \
//!   cargo test -p fdl_core --test cloud_live_staging -- --ignored
//! ```

use fdl_core::remote::cloud::api::Live;
use fdl_core::remote::cloud::live;
use fdl_core::remote::cloud::local::{self, Home, Run};
use std::time::{Duration, Instant};

fn temp(what: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("quiet-live-e2e-{what}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
#[ignore]
fn another_device_moving_the_head_is_pushed_live() {
    let base = local::api_base();
    assert!(base.contains("staging"), "set QUIET_CLOUD_API to staging");
    let secret = std::env::var("QUIET_CLOUD_TEST_SECRET").expect("QUIET_CLOUD_TEST_SECRET");
    let email = format!("live-{}@test.quiet.md", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let token = format!("test:{secret}:{email}");
    let (a, b) = (Home::at(&temp("a"), &base), Home::at(&temp("b"), &base));
    let http = local::http_for(&base, None);
    let ua = local::sign_in(&a, http.clone(), &token, "cli").unwrap();
    local::sign_in(&b, http.clone(), &token, "cli").unwrap();
    let root = temp("folder");
    std::fs::write(root.join("x.md"), "1").unwrap();
    let link = local::turn_on(&a, &a.api(http.clone(), "cli"), "k", &root, "Live", None).unwrap();
    let mut feed = live::connect(&base, &b.token().unwrap(), "0.0.0/e2e", &link.library).unwrap();
    // The head as it is, on connecting.
    let first = Instant::now();
    loop {
        if let Some(Live::Head { .. }) = feed.read().unwrap() { break }
        assert!(first.elapsed() < Duration::from_secs(15), "no head on connect");
    }
    let run = Run { home: &a, http: http.clone(), token: a.token().unwrap(), user: ua.id, device: a.device().unwrap(), app: "0.0.0/e2e".into() };
    let (_, out) = local::sync_folder(&run, &link, &|| false, &|_, _, _| {}).unwrap();
    let pushed = out.commit.unwrap();
    let t = Instant::now();
    loop {
        match feed.read().unwrap() {
            Some(Live::Head { commit, .. }) if commit.as_deref() == Some(pushed.as_str()) => break,
            _ => {}
        }
        assert!(t.elapsed() < Duration::from_secs(15), "the move wasn't pushed");
        feed.ping().unwrap();
    }
    eprintln!("pushed in {} ms", t.elapsed().as_millis());
    local::sign_out(&a, http.clone(), "cli").unwrap();
    local::sign_out(&b, http, "cli").unwrap();
    assert!(a.token().is_none());
}
