//! HTML mail makes no network request until the user allows remote images (reading.md: "0 remote
//! requests before the user allows them"). A fake server on 127.0.0.1 counts connections while
//! hyperbox-capture shows a mail that asks for it in every way mail can. With images allowed, the
//! page asks for them, and the reader still never reaches a server on this computer: it loads
//! images over https from public hosts only.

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

/// Shows the mail in an HtmlBody (images allowed or not) for 3 s after it loads and returns the
/// connections the server saw and the images the page asked the reader for.
fn connections_while_showing(images: bool) -> (usize, usize) {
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
import Hyperbox
Item {{
    id: test
    property bool busy: true
    width: 800; height: 600
    // The reader fetches the images the page may show (its id is not `reader`: inside the body,
    // that name is the body's own property).
    ThreadReader {{ id: fetcher }}
    property int asked: 0
    Connections {{
        target: later.item?.page ?? null
        function onImageRequested(url) {{ test.asked += 1 }}
    }}
    Loader {{
        id: later
        active: false
        sourceComponent: HtmlBody {{
            width: 800
            html: {html}
            images: {images}
            reader: fetcher
            // With a reader, a body makes its page for a message only; the html given here wins.
            messageId: 1
            onReadyChanged: if (ready) done.start()
        }}
    }}
    Component.onCompleted: later.active = true
    Timer {{ id: done; interval: 3000; onTriggered: test.busy = false }}
    Component.onDestruction: {{
        if (test.busy) console.error("FAIL: the mail did not load")
        console.warn("asked:" + test.asked)
    }}
}}
"#,
        html = serde_json::to_string(&document).unwrap(),
    );
    let stderr = capture(&driver);
    let asked = stderr
        .lines()
        .find_map(|l| l.split("asked:").nth(1))
        .and_then(|n| n.trim().parse().ok())
        .expect("the driver reports what the page asked for");
    (seen.load(Ordering::SeqCst), asked)
}

#[test]
fn blocked_mail_makes_no_request_and_allowed_images_load() {
    assert_eq!(
        connections_while_showing(false),
        (0, 0),
        "a blocked mail asked for images or reached the network"
    );
    let (seen, asked) = connections_while_showing(true);
    assert!(
        asked > 0,
        "the page asked for no allowed image, so this test cannot see requests"
    );
    assert_eq!(
        seen, 0,
        "an allowed image reached a server on this computer"
    );
}

/// Runs the driver and returns what it printed.
fn capture(driver: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let qml = dir.path().join("mail.qml");
    std::fs::write(&qml, driver).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_hyperbox-capture"))
        .arg(format!("file://{}", qml.display()))
        .arg(dir.path().join("mail.png"))
        .args(["800", "600"])
        .output()
        .expect("hyperbox-capture runs");
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(run.status.success() && !stderr.contains("FAIL"), "{stderr}");
    stderr
}

#[test]
fn html_text_is_visible_while_an_allowed_image_is_still_loading() {
    let html =
        "<div style='height:120px'>Available text</div><img src='https://example.com/slow.png'>";
    let document = serde_json::to_string(&hyperbox::html::document(html, true, "", false)).unwrap();
    let driver = format!(
        r#"import QtQuick
import Hyperbox
Item {{
    // No reader answers, so the image the page asked for never comes.
    property bool asked: false
    property bool busy: !asked || !later.item.ready || later.item.pageHeight < 120
    Connections {{
        target: later.item?.page ?? null
        function onImageRequested(url) {{ asked = true }}
    }}
    Loader {{
        id: later
        active: false
        sourceComponent: HtmlBody {{
            width: 800
            images: true
            html: {document}
        }}
    }}
    Component.onCompleted: later.active = true
    Component.onDestruction: if (busy) console.error("FAIL: the available text stayed hidden, or the image was not asked for")
}}
"#
    );
    capture(&driver);
}

/// A sender's color-scheme queries follow the reader's scheme, not the desktop's.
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
import Hyperbox
Item {{
    id: test
    property bool busy: true
    property bool dark: true
    HtmlBody {{
        id: body
        width: 800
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
