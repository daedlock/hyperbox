//! The images of an AI design beyond the logo (docs/adr/0025). The answer names each one in its
//! `images` list (an SVG the AI drew, a file it saved in its run folder, a website whose logo it
//! wants, or a public `https:` address), and the HTML refers to it
//! as `src="hb-image:<id>"`. Hyperbox draws or fetches each one, checks it as it checks a logo,
//! and gives it its image host address (the SHA-256 of its bytes): the mail never loads an image
//! from anywhere else. An image that cannot be made goes from the HTML.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::html::{self, Node};
use crate::sanitize::IMAGE_HOST;
use crate::site::{client, draw_svg, fetch, raster_size};
use crate::upload::MAX_IMAGE_BYTES;

/// The most images an answer may add.
pub const MAX_IMAGES: usize = 12;
/// The longer side an AI drawing is drawn at: crisp at 2× for a mark of up to 128 px.
const DRAWN_PX: u32 = 256;
/// The whole step, every download together.
const LIMIT: Duration = Duration::from_secs(30);
const PREFIX: &str = "hb-image:";

/// One image made for the design: its host address, its bytes and their type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub url: String,
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

/// What the image step did: the images made, and one line per image for the AI log ("“Yahoo”:
/// from yahoo.com", "“Mark”: not used: the server answered 404").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub made: Vec<Made>,
    pub notes: Vec<String>,
}

/// Where one image comes from.
struct Ask {
    id: String,
    alt: String,
    svg: Option<String>,
    file: Option<String>,
    site: Option<String>,
    url: Option<String>,
}

/// Makes the answer's images and writes their host addresses into its HTML; an image that
/// cannot be made goes from the HTML. `workspace` is the run's folder, where a `file` image is.
pub async fn resolve(answer: &mut Value, workspace: Option<&Path>) -> Report {
    let asks: Vec<Ask> = answer
        .get("images")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .take(MAX_IMAGES)
                .filter_map(|i| {
                    let text = |k: &str| {
                        i.get(k)
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    };
                    Some(Ask {
                        id: text("id")?,
                        alt: text("alt").unwrap_or_default(),
                        svg: text("svg"),
                        file: text("file"),
                        site: text("site"),
                        url: text("url"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut notes = Vec::new();
    let made = tokio::time::timeout(LIMIT, make_all(asks, workspace, &mut notes))
        .await
        .unwrap_or_else(|_| {
            notes.push("The images took longer than 30 s; Hyperbox used none of them.".into());
            BTreeMap::new()
        });
    if let Some(html) = answer.get("html").and_then(Value::as_str) {
        let html = place(html, &made);
        answer["html"] = Value::String(html);
    }
    Report {
        made: made.into_values().collect(),
        notes,
    }
}

async fn make_all(
    asks: Vec<Ask>,
    workspace: Option<&Path>,
    notes: &mut Vec<String>,
) -> BTreeMap<String, Made> {
    let mut made = BTreeMap::new();
    for ask in asks {
        let name = if ask.alt.is_empty() {
            &ask.id
        } else {
            &ask.alt
        };
        let (from, bytes) = if let Some(svg) = &ask.svg {
            (
                "drawn".to_owned(),
                draw_svg(svg, DRAWN_PX).ok_or_else(|| "the SVG could not be drawn".to_owned()),
            )
        } else if let Some(file) = &ask.file {
            (format!("from the file {file}"), read_file(workspace, file))
        } else if let Some(site) = &ask.site {
            (format!("from {site}"), from_site(site).await)
        } else if let Some(url) = &ask.url {
            (format!("from {url}"), fetch_image(url).await)
        } else {
            ("".into(), Err("it named no source".into()))
        };
        match bytes.and_then(|b| {
            hosted(b)
                .ok_or_else(|| "it is not a PNG, JPEG or GIF of at most 1 MB and 2048 px".into())
        }) {
            Ok(image) => {
                notes.push(format!("Image “{name}”: {from}."));
                made.insert(ask.id, image);
            }
            Err(why) => notes.push(format!("Image “{name}” ({from}): not used, {why}.")),
        }
    }
    made
}

/// A file the agent saved in its run folder: only a plain file directly inside the folder (no
/// path, no link), at most 1 MiB; an SVG is drawn.
fn read_file(workspace: Option<&Path>, name: &str) -> Result<Vec<u8>, String> {
    let folder = workspace.ok_or("this run had no folder")?;
    let plain = Path::new(name).file_name().is_some_and(|f| f == name) && !name.starts_with('.');
    if !plain {
        return Err("a file must be a plain name in the run's folder".into());
    }
    let path = folder.join(name);
    let meta = std::fs::symlink_metadata(&path).map_err(|_| "the file is not there".to_owned())?;
    if !meta.is_file() {
        return Err("it is not a plain file".into());
    }
    if meta.len() as usize > MAX_IMAGE_BYTES {
        return Err("it is larger than 1 MB".into());
    }
    let bytes = std::fs::read(&path).map_err(|_| "the file could not be read".to_owned())?;
    raster_or_drawn(bytes)
}

/// A brand's or company's logo from its own website (the lookup a work address uses).
async fn from_site(site: &str) -> Result<Vec<u8>, String> {
    let domain = site
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let domain = crate::site::site_domain(&domain).ok_or("it is not a website's name")?;
    crate::site::look(&domain)
        .await
        .logo
        .ok_or_else(|| "the website shows no logo Hyperbox can use".into())
}

/// A public image: `https:` only, redirects only on its own host, at most 1 MiB; an SVG is
/// drawn as a PNG.
async fn fetch_image(url: &str) -> Result<Vec<u8>, String> {
    let url = Url::parse(url).map_err(|_| "the address is not valid".to_owned())?;
    if url.scheme() != "https" {
        return Err("only https: addresses are fetched".into());
    }
    let host = url.host_str().ok_or("the address has no host")?.to_owned();
    let client = client(&host, true).ok_or("Hyperbox could not start the download")?;
    let (bytes, _) = fetch(&client, url, MAX_IMAGE_BYTES, false).await?;
    raster_or_drawn(bytes)
}

fn raster_or_drawn(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if raster_size(&bytes).is_some() {
        return Ok(bytes);
    }
    std::str::from_utf8(&bytes)
        .ok()
        .and_then(|svg| draw_svg(svg, DRAWN_PX))
        .ok_or_else(|| "it is no image (PNG, JPEG, GIF or SVG)".into())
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
        let made = resolve(&mut answer, None).await.made;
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
        assert!(resolve(&mut answer, None).await.made.is_empty());
        assert_eq!(answer["html"], "<div data-hb=\"name\">Lina</div>");
    }

    #[tokio::test]
    async fn at_most_twelve_images() {
        let images: Vec<Value> = (0..15)
            .map(|i| json!({"id": format!("m{i}"), "svg": DOT.replace("#0f766e", &format!("#{:06x}", 0x0f7660 + i)), "url": null, "alt": ""}))
            .collect();
        let html: String = (0..15)
            .map(|i| format!("<img src=\"hb-image:m{i}\">"))
            .collect();
        let mut answer = json!({"html": html, "images": images});
        assert_eq!(resolve(&mut answer, None).await.made.len(), MAX_IMAGES);
        assert_eq!(
            answer["html"].as_str().unwrap().matches("<img").count(),
            MAX_IMAGES
        );
    }

    #[tokio::test]
    async fn a_file_from_the_run_folder_and_never_outside_it() {
        let folder = std::env::temp_dir().join(format!("hb-images-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("mark.svg"), DOT).unwrap();
        std::fs::write(folder.join("big.png"), vec![0u8; MAX_IMAGE_BYTES + 1]).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", folder.join("link.png")).unwrap();
        let ask = |id: &str, file: &str| json!({"id": id, "alt": id, "svg": null, "url": null, "site": null, "file": file});
        let mut answer = json!({
            "html": "<img src=\"hb-image:a\"><img src=\"hb-image:b\"><img src=\"hb-image:c\"><img src=\"hb-image:d\"><img src=\"hb-image:e\">",
            "images": [ask("a", "mark.svg"), ask("b", "../mark.svg"), ask("c", "link.png"), ask("d", "big.png"), ask("e", "gone.png")]
        });
        let report = resolve(&mut answer, Some(&folder)).await;
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(report.made.len(), 1);
        assert_eq!(answer["html"].as_str().unwrap().matches("<img").count(), 1);
        let notes = report.notes.join("\n");
        assert!(
            notes.contains("Image “a”: from the file mark.svg."),
            "{notes}"
        );
        assert!(notes.contains("plain name"), "{notes}");
        assert!(notes.contains("not a plain file"), "{notes}");
        assert!(notes.contains("larger than 1 MB"), "{notes}");
        assert!(notes.contains("not there"), "{notes}");
    }

    #[tokio::test]
    async fn a_failed_download_says_why() {
        let mut answer = json!({
            "html": "<img src=\"hb-image:y\">",
            "images": [{"id": "y", "alt": "Yahoo", "svg": null, "file": null, "site": null, "url": "http://example.com/y.png"}]
        });
        let report = resolve(&mut answer, None).await;
        assert!(report.made.is_empty());
        assert_eq!(
            report.notes,
            [
                "Image “Yahoo” (from http://example.com/y.png): not used, only https: addresses are fetched."
            ]
        );
    }
}
