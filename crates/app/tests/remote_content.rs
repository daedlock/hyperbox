//! HTML mail makes no network request until the user allows remote images (reading.md: "0 remote
//! requests before the user allows them"). A fake server on 127.0.0.1 counts connections while
//! hyperbox-capture shows a mail that asks for it in every way mail can; then, as a control, the
//! same mail with images allowed must reach it.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// A mail that asks for the server with images, backgrounds, styles, fonts, frames, media,
/// forms, prefetch hints and a refresh.
fn mail(base: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head>
<link rel="stylesheet" href="{base}/link.css"><link rel="preconnect" href="{base}/">
<link rel="dns-prefetch" href="{base}/"><link rel="prefetch" href="{base}/prefetch">
<li<link>nk rel="preconnect" href="{base}/split"><li<link>nk rel="stylesheet" href="{base}/split.css">
<meta http-equiv="refresh" content="1;url={base}/refresh">
<style>@import url("{base}/import.css");
@font-face {{ font-family: Tracker; src: url("{base}/font.woff2"); }}
body {{ font-family: Tracker; background-image: url("{base}/body.png"); }}</style>
</head><body>
<p>Hi, this is a newsletter.</p>
<img src="{base}/pixel.gif" width="1" height="1">
<picture><source srcset="{base}/source.png"><img src="{base}/picture.png"></picture>
<table background="{base}/table.png"><tr><td style="background:url({base}/td.png)">x</td></tr></table>
<iframe src="{base}/frame"></iframe><object data="{base}/object"></object><embed src="{base}/embed">
<video src="{base}/video.mp4" poster="{base}/poster.png" autoplay></video><audio src="{base}/audio.mp3" autoplay></audio>
<form action="{base}/form"><input type="image" src="{base}/input.png"></form>
<a href="{base}/link">a link nobody clicks</a>
</body></html>"#
    )
}

/// Shows the mail in an HtmlBody (images allowed or not) for 3 s after it loads and returns the connections the
/// server saw.
fn connections_while_showing(images: bool) -> usize {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let Ok(mut stream) = stream else { continue };
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    });

    let palette = "--hb-scheme:dark;--hb-surface:#222;--hb-fg:#eee;--hb-link:#acf";
    let document = hyperbox::html::document(&mail(&base), images, palette, true);
    let driver = format!(
        r#"import QtQuick
import QtWebEngine
import Hyperbox
Item {{
    id: test
    property bool busy: true
    width: 800; height: 600
    WebEngineProfilePrototype {{ id: offTheRecord }}
    // Made after the profile is complete: before that, `instance()` has no profile.
    Loader {{
        id: later
        active: false
        sourceComponent: HtmlBody {{
            width: 800
            html: {html}
            images: {images}
            profile: offTheRecord.instance()
            onReadyChanged: if (ready) done.start()
        }}
    }}
    Component.onCompleted: later.active = true
    Timer {{ id: done; interval: 3000; onTriggered: test.busy = false }}
    Component.onDestruction: if (test.busy) console.error("FAIL: the mail did not load")
}}
"#,
        html = serde_json::to_string(&document).unwrap(),
    );
    capture(&driver);
    seen.load(Ordering::SeqCst)
}

#[test]
fn blocked_mail_makes_no_request_and_allowed_images_load() {
    assert_eq!(
        connections_while_showing(false),
        0,
        "a blocked mail reached the network"
    );
    assert!(
        connections_while_showing(true) > 0,
        "allowed images never reached the server, so this test cannot see requests"
    );
}

fn capture(driver: &str) {
    let dir = tempfile::tempdir().unwrap();
    let qml = dir.path().join("mail.qml");
    std::fs::write(&qml, driver).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_hyperbox-capture"))
        .arg(format!("file://{}", qml.display()))
        .arg(dir.path().join("mail.png"))
        .args(["800", "600"])
        .output()
        .expect("hyperbox-capture runs");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success() && !stderr.contains("FAIL"), "{stderr}");
}

#[tokio::test]
async fn html_text_is_visible_while_an_allowed_image_is_still_loading() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let html = format!(
        "<div style='height:120px'>Available text</div><img src='http://{}/slow.png'>",
        server.local_addr().unwrap()
    );
    let document =
        serde_json::to_string(&hyperbox::html::document(&html, true, "", false)).unwrap();
    let driver = format!(
        r#"import QtQuick
import QtWebEngine
import Hyperbox
Item {{
    property bool busy: !later.item || !later.item.ready || later.item.pageHeight < 120
    WebEngineProfilePrototype {{ id: profile }}
    Loader {{
        id: later
        active: false
        sourceComponent: HtmlBody {{
            width: 800
            images: true
            profile: profileForMail
            html: {document}
        }}
    }}
    property var profileForMail
    Component.onCompleted: {{ profileForMail = profile.instance(); later.active = true }}
    Component.onDestruction: if (busy) console.error("FAIL: the available text stayed hidden")
}}
"#
    );
    let showing = tokio::task::spawn_blocking(move || capture(&driver));
    let (_pending_image, _) = tokio::time::timeout(Duration::from_secs(10), server.accept())
        .await
        .expect("the enabled image was requested")
        .unwrap();
    // Keep the response open. The reader must be able to show the text before it arrives.
    tokio::time::timeout(Duration::from_secs(5), showing)
        .await
        .expect("the reader waited for the remote image")
        .unwrap();
}

/// Chromium's desktop preference can differ from the explicit Hyperbox appearance.
/// Measure the rendered box so the test catches a native query taking the host branch.
#[test]
fn senders_native_media_queries_follow_the_reader_scheme() {
    let mail = r#"<!doctype html><style>
        body{margin:0;background:white}.box{height:40px}
        @media (prefers-color-scheme:dark) and (min-width:200px){.box{height:220px}}
        </style><style media="(prefers-color-scheme:light)">.box{height:90px}</style>
        <div class="box">Mail</div>"#;
    let page = |scheme| {
        let look = format!("--hb-scheme:{scheme};--hb-surface:#222;--hb-fg:#eee;--hb-link:#acf");
        serde_json::to_string(&hyperbox::html::document(mail, false, &look, true)).unwrap()
    };
    capture(&format!(
        r#"import QtQuick
import QtWebEngine
import Hyperbox
Item {{
    id: test
    property bool busy: true
    property bool dark: true
    property var sharedProfile
    WebEngineProfilePrototype {{ id: profile }}
    Component.onCompleted: sharedProfile = profile.instance()
    HtmlBody {{
        id: body
        width: 800
        profile: test.sharedProfile ?? null
        html: test.dark ? {dark} : {light}
    }}
    Timer {{
        interval: 25; repeat: true; running: test.busy
        onTriggered: {{
            if (!body.ready || body.pageHeight !== (test.dark ? 220 : 90)) return
            if (test.dark) test.dark = false
            else test.busy = false
        }}
    }}
    Component.onDestruction: if (busy) console.error("FAIL: sender media query in " +
        (dark ? "dark" : "light") + " measured " + body.pageHeight)
}}
"#,
        dark = page("dark"),
        light = page("light"),
    ));
}
