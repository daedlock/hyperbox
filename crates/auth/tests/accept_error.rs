//! A failed `accept` on the loopback listener does not end the sign-in. This file is its own test
//! binary because it lowers the open-file limit of the process for a moment.

use std::time::Duration;

use hyperbox_auth::{Endpoints, GoogleClient, GoogleOAuth, SignInFailure};
use hyperbox_core::contract::Error;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use url::Url;

fn open_file_limit() -> libc::rlimit {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit into memory we own.
    assert_eq!(
        unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) },
        0
    );
    limit
}

fn set_open_file_limit(limit: &libc::rlimit) {
    // SAFETY: setrlimit reads one rlimit from memory we own.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, limit) }, 0);
}

/// The highest file descriptor number open now.
fn highest_fd() -> u64 {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u64>().ok())
        .max()
        .unwrap()
}

#[tokio::test]
async fn an_accept_error_does_not_end_the_sign_in() {
    // The token endpoint: a closed port on 127.0.0.1, so a received code ends in Offline.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let oauth = GoogleOAuth::new(
        GoogleClient::new("hyperbox-test.apps.example.com", None).unwrap(),
        Endpoints {
            authorize: Url::parse("https://accounts.example.com/o/oauth2/auth").unwrap(),
            token: Url::parse(&format!("http://127.0.0.1:{port}/token")).unwrap(),
            userinfo: Url::parse(&format!("http://127.0.0.1:{port}/userinfo")).unwrap(),
        },
    )
    .unwrap();
    let sign_in = oauth.sign_in().await.unwrap();
    let consent = Url::parse(sign_in.url()).unwrap();
    let q: std::collections::HashMap<_, _> = consent.query_pairs().into_owned().collect();
    let address = q["redirect_uri"].trim_start_matches("http://").to_owned();
    let finish = tokio::spawn(sign_in.finish());

    // The browser connects and sends the redirect.
    let mut browser = TcpStream::connect(&address).await.unwrap();
    let request = format!("GET /?state={}&code=c HTTP/1.1\r\n\r\n", q["state"]);
    browser.write_all(request.as_bytes()).await.unwrap();

    // No new file descriptor for a moment: `accept` fails with EMFILE.
    let normal = open_file_limit();
    let low = libc::rlimit {
        rlim_cur: highest_fd() + 1,
        rlim_max: normal.rlim_max,
    };
    set_open_file_limit(&low);
    tokio::time::sleep(Duration::from_millis(400)).await;
    set_open_file_limit(&normal);

    // After the limit is back, the listener takes the connection and trades the code.
    let outcome = tokio::time::timeout(Duration::from_secs(5), finish)
        .await
        .expect("finish must go on after the accept error")
        .unwrap();
    assert!(
        matches!(outcome, Err(SignInFailure::Other(Error::Offline(_)))),
        "{outcome:?}"
    );
}
