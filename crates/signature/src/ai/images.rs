//! The images of an AI design beyond the logo (docs/adr/0025). The answer names each one in its
//! `images` list, as an SVG the AI drew or a public `https:` address, and the HTML refers to it
//! as `src="hb-image:<id>"`. Hyperbox draws or fetches each one, checks it as it checks a logo,
//! and gives it its image host address (the SHA-256 of its bytes): the mail never loads an image
//! from anywhere else. An image that cannot be made goes from the HTML.

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::html::{self, Node};
use crate::sanitize::IMAGE_HOST;
use crate::site::{client, draw_svg, get, raster_size};
use crate::upload::MAX_IMAGE_BYTES;

/// The most images an answer may add.
pub const MAX_IMAGES: usize = 6;
/// The longer side an AI drawing is drawn at: crisp at 2× for a mark of up to 128 px.
const DRAWN_PX: u32 = 256;
/// The whole step, every download together.
const LIMIT: Duration = Duration::from_secs(10);
const PREFIX: &str = "hb-image:";

/// One image made for the design: its host address, its bytes and their type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub url: String,
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// Makes the answer's images and writes their host addresses into its HTML; an image that
/// cannot be made goes from the HTML. Gives the images made.
pub async fn resolve(answer: &mut Value) -> Vec<Made> {
    let asks: Vec<(String, Option<String>, Option<String>)> = answer
        .get("images")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .take(MAX_IMAGES)
                .filter_map(|i| {
                    let id = i.get("id")?.as_str()?.trim().to_owned();
                    let text = |k: &str| i.get(k).and_then(Value::as_str).map(str::to_owned);
                    (!id.is_empty()).then(|| (id, text("svg"), text("url")))
                })
                .collect()
        })
        .unwrap_or_default();
    let made = tokio::time::timeout(LIMIT, make_all(asks))
        .await
        .unwrap_or_default();
    if let Some(html) = answer.get("html").and_then(Value::as_str) {
        let html = place(html, &made);
        answer["html"] = Value::String(html);
    }
    made.into_values().collect()
}

async fn make_all(asks: Vec<(String, Option<String>, Option<String>)>) -> BTreeMap<String, Made> {
    let mut made = BTreeMap::new();
    for (id, svg, url) in asks {
        let bytes = match (svg.filter(|s| !s.trim().is_empty()), url) {
            (Some(svg), _) => draw_svg(&svg, DRAWN_PX),
            (None, Some(url)) => fetch(&url).await,
            (None, None) => None,
        };
        if let Some(image) = bytes.and_then(hosted) {
            made.insert(id, image);
        }
    }
    made
}

/// A public image: `https:` only, redirects only on its own host, at most 1 MiB; an SVG is
/// drawn as a PNG.
async fn fetch(url: &str) -> Option<Vec<u8>> {
    let url = Url::parse(url.trim()).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?.to_owned();
    let client = client(&host, true)?;
    let (bytes, _) = get(&client, url, MAX_IMAGE_BYTES, false).await?;
    if raster_size(&bytes).is_some() {
        return Some(bytes);
    }
    draw_svg(std::str::from_utf8(&bytes).ok()?, DRAWN_PX)
}

/// The image with its host address, when the host takes it (PNG, JPEG or GIF, 2048 px a side).
fn hosted(bytes: Vec<u8>) -> Option<Made> {
    let (w, h) = raster_size(&bytes)?;
    if w == 0 || h == 0 || w.max(h) > 2048 || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let (ext, mime) = if bytes.starts_with(b"\x89PNG") {
        ("png", "image/png")
    } else if bytes.starts_with(b"GIF8") {
        ("gif", "image/gif")
    } else {
        ("jpg", "image/jpeg")
    };
    let hex: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Some(Made {
        url: format!("{IMAGE_HOST}{hex}.{ext}"),
        bytes,
        mime,
    })
}

/// The HTML with each `hb-image:` image at its host address, and without the ones not made.
fn place(input: &str, made: &BTreeMap<String, Made>) -> String {
    fn walk(nodes: &mut Vec<Node>, made: &BTreeMap<String, Made>) {
        nodes.retain_mut(|node| {
            let Node::Element(e) = node else {
                return true;
            };
            if e.name == "img"
                && let Some(id) = e.attr("src").and_then(|s| s.trim().strip_prefix(PREFIX))
            {
                let Some(image) = made.get(id.trim()) else {
                    return false;
                };
                let url = image.url.clone();
                e.set_attr("src", &url);
                return true;
            }
            walk(&mut e.children, made);
            true
        });
    }
    let mut nodes = html::parse(input);
    walk(&mut nodes, made);
    html::write(&nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const DOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="5" fill="#0f766e"/></svg>"##;

    #[tokio::test]
    async fn a_drawing_goes_to_the_host_and_a_failed_image_goes() {
        let mut answer = json!({
            "html": "<div data-hb=\"name\">Lina</div><img src=\"hb-image:mark\" height=\"24\"><img src=\"hb-image:missing\"><img src=\"hb-image:bad\">",
            "images": [
                {"id": "mark", "svg": DOT, "url": null, "alt": "A mark"},
                {"id": "bad", "svg": "<html>not a drawing</html>", "url": null, "alt": ""},
                {"id": "insecure", "svg": null, "url": "http://example.com/a.png", "alt": ""}
            ]
        });
        let made = resolve(&mut answer).await;
        assert_eq!(made.len(), 1);
        let image = &made[0];
        assert!(crate::is_hosted_image(&image.url), "{}", image.url);
        assert_eq!(raster_size(&image.bytes), Some((DRAWN_PX, DRAWN_PX)));
        let html = answer["html"].as_str().unwrap();
        assert!(html.contains(&format!("src=\"{}\"", image.url)), "{html}");
        assert!(!html.contains("hb-image:"), "unmade images go: {html}");
        assert_eq!(html.matches("<img").count(), 1);
    }

    #[tokio::test]
    async fn no_images_leaves_the_html_as_it_was() {
        let mut answer = json!({"html": "<div data-hb=\"name\">Lina</div>", "images": []});
        assert!(resolve(&mut answer).await.is_empty());
        assert_eq!(answer["html"], "<div data-hb=\"name\">Lina</div>");
    }

    #[tokio::test]
    async fn at_most_six_images() {
        let images: Vec<Value> = (0..9)
            .map(|i| json!({"id": format!("m{i}"), "svg": DOT.replace("#0f766e", &format!("#0f766{i}")), "url": null, "alt": ""}))
            .collect();
        let html: String = (0..9)
            .map(|i| format!("<img src=\"hb-image:m{i}\">"))
            .collect();
        let mut answer = json!({"html": html, "images": images});
        assert_eq!(resolve(&mut answer).await.len(), MAX_IMAGES);
        assert_eq!(
            answer["html"].as_str().unwrap().matches("<img").count(),
            MAX_IMAGES
        );
    }
}
