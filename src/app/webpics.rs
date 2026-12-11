//! The pictures on the web a document shows — a README's badges, its
//! screenshots — downloaded so it reads as GitHub shows it. Each picture's
//! words stand in a chip until it comes, and stay when it does not.
//!
//! Only `https`, and only to a host on the internet: a README is anyone's
//! text, and opening one must not make this machine knock on its own
//! network's doors. A picture is kept on disk for a day, so a README read
//! again is drawn from the copy; offline, an older copy is drawn. An SVG
//! that would read anything beyond itself — a file by its path — is no
//! picture shown here.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::Duration;

use crate::app::prelude::*;
use crate::*;

/// A picture on the web, as far as it has come.
#[derive(Debug, Clone)]
pub enum WebPicture {
    /// Being downloaded.
    Loading,
    /// An SVG: drawn at the size it gives itself.
    Svg(iced::widget::svg::Handle),
    /// A picture of pixels, its size, and the film it is where it is a GIF.
    Raster {
        handle: iced::widget::image::Handle,
        film: Option<crate::editor::media::Film>,
        width: f32,
        height: f32,
    },
    /// Not downloaded, or not a picture.
    Failed,
}

/// The largest picture downloaded: a screenshot, not a film.
const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// How long a download may take, all of it.
const DEADLINE: Duration = Duration::from_secs(20);
/// How long a kept copy is used before it is downloaded again: a badge's
/// version moves on.
const FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a copy no README asked for is kept.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

impl App {
    /// Download the web pictures of the documents on screen that are not
    /// yet downloaded or on their way: one download each, the picture's
    /// chip standing in for it meanwhile.
    pub(crate) fn sync_web_pictures(&mut self) -> Option<Task<Message>> {
        let mut wanted: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for viewer in self.proj.panes.iter().flatten() {
            let Some(doc) = viewer.md.as_ref().filter(|_| !viewer.show_source) else {
                continue;
            };
            for url in &doc.web {
                if !self.web_pictures.contains_key(url) && seen.insert(url.as_str()) {
                    wanted.push(url.clone());
                }
            }
        }
        if wanted.is_empty() {
            return None;
        }
        let tasks: Vec<Task<Message>> = wanted
            .into_iter()
            .map(|url| {
                self.web_pictures.insert(url.clone(), WebPicture::Loading);
                let asked = url.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || load(&asked))
                            .await
                            .unwrap_or(WebPicture::Failed)
                    },
                    move |picture| {
                        Message::Content(ContentMsg::WebPicture {
                            url: url.clone(),
                            picture,
                        })
                    },
                )
            })
            .collect();
        Some(Task::batch(tasks))
    }
}

/// The picture at `url`: from the copy kept on disk while it is fresh,
/// else downloaded — and, where that fails, from an older copy.
fn load(url: &str) -> WebPicture {
    let Some(from) = download_url(url) else {
        return WebPicture::Failed;
    };
    let kept = kept_path(url);
    let fresh = kept
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < FRESH_FOR);
    if fresh && let Some(bytes) = kept.as_ref().and_then(|p| std::fs::read(p).ok()) {
        return picture_of(bytes);
    }
    match download(&from) {
        Ok(bytes) => {
            if let Some(path) = &kept {
                keep(path, &bytes);
            }
            picture_of(bytes)
        }
        Err(_) => kept
            .and_then(|p| std::fs::read(p).ok())
            .map_or(WebPicture::Failed, picture_of),
    }
}

#[cfg(not(test))]
fn download(url: &str) -> Result<Vec<u8>, String> {
    clew_core::net::get(
        url,
        &[("Accept", "image/svg+xml,image/*;q=0.9")],
        clew_core::net::Limits {
            max_bytes: MAX_BYTES,
            deadline: DEADLINE,
        },
    )
}

/// Nothing is downloaded while testing.
#[cfg(test)]
fn download(_url: &str) -> Result<Vec<u8>, String> {
    let _ = (MAX_BYTES, DEADLINE);
    Err("no downloads in tests".into())
}

/// Where the copy of the picture at `url` is kept.
fn kept_path(url: &str) -> Option<PathBuf> {
    let dir = clew_core::lsp::store::data_root()?.join("web-pictures");
    Some(dir.join(format!(
        "{:016x}",
        clew_core::incremental::content_hash(url.as_bytes())
    )))
}

/// Keep `bytes` at `path`, whole or not at all; copies no README has asked
/// for in a month go, once a run.
fn keep(path: &std::path::Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    static SWEPT: std::sync::Once = std::sync::Once::new();
    SWEPT.call_once(|| {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > KEPT_FOR);
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    });
    let part = path.with_extension("part");
    if std::fs::write(&part, bytes).is_ok() && std::fs::rename(&part, path).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// Where the picture at `url` is downloaded from: `None` for one that is
/// not downloaded — not `https`, or on this machine or its network. A
/// picture GitHub shows from a repository's page is downloaded from the
/// file itself, as GitHub draws it.
pub(crate) fn download_url(url: &str) -> Option<String> {
    let (host, path) = clew_core::net::https_host_path(url)?;
    if !on_the_internet(&host) {
        return None;
    }
    if host == "github.com"
        && let [owner, repo, "blob", rest @ ..] = path
            .trim_start_matches('/')
            .split('?')
            .next()?
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        && !rest.is_empty()
    {
        return Some(format!(
            "https://raw.githubusercontent.com/{owner}/{repo}/{}",
            rest.join("/")
        ));
    }
    Some(url.to_string())
}

/// Whether `host` names somewhere on the internet: not this machine, not
/// an address of a private network, not a name only a local network knows.
fn on_the_internet(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|end| host.ends_with(end))
        || !host.contains('.') && host.parse::<IpAddr>().is_err()
    {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation()
                // Shared address space (100.64.0.0/10): a carrier's, or a
                // tailnet's.
                || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64))
        }
        Ok(IpAddr::V6(ip)) => {
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some())
        }
        Err(_) => true,
    }
}

/// `bytes` as a picture: an SVG that reads nothing beyond itself, or a
/// picture of pixels whose size its head gives.
pub(crate) fn picture_of(bytes: Vec<u8>) -> WebPicture {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    if head.starts_with('<') && head.contains("<svg") {
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return WebPicture::Failed;
        };
        if !self_contained(text) {
            return WebPicture::Failed;
        }
        return WebPicture::Svg(iced::widget::svg::Handle::from_memory(bytes));
    }
    match imagesize::blob_size(&bytes) {
        Ok(size) if size.width > 0 && size.height > 0 => {
            let handle = iced::widget::image::Handle::from_bytes(bytes);
            WebPicture::Raster {
                width: size.width as f32,
                height: size.height as f32,
                film: crate::editor::media::Film::of(&handle),
                handle,
            }
        }
        _ => WebPicture::Failed,
    }
}

/// Whether the SVG `text` reads nothing beyond itself: each of its links
/// to a part of itself (`#id`) or carrying what it links to (`data:`).
/// One naming a file was read from this machine's disk by the renderer.
fn self_contained(text: &str) -> bool {
    let inside = |target: &str| {
        let target = target.trim_start_matches(['"', '\'']).trim_start();
        target.starts_with('#') || target.to_ascii_lowercase().starts_with("data:")
    };
    let mut rest = text;
    while let Some(at) = rest.find("href") {
        rest = &rest[at + 4..];
        let after = rest.trim_start();
        if let Some(value) = after.strip_prefix('=')
            && !inside(value.trim_start())
        {
            return false;
        }
    }
    let lower = text.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("url(") {
        rest = &rest[at + 4..];
        if !inside(rest.trim_start()) {
            return false;
        }
    }
    !lower.contains("@import")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only `https` to the internet is downloaded; a repository's page for
    /// a picture is downloaded from the file.
    #[test]
    fn only_pictures_on_the_internet_are_downloaded() {
        let badge = "https://img.shields.io/crates/v/x?style=flat-square";
        assert_eq!(download_url(badge).as_deref(), Some(badge));
        assert_eq!(
            download_url("https://github.com/o/r/blob/main/docs/shot.png?raw=true").as_deref(),
            Some("https://raw.githubusercontent.com/o/r/main/docs/shot.png")
        );
        for refused in [
            "http://img.shields.io/badge/x",
            "https://localhost/x.png",
            "https://printer.local/x.png",
            "https://127.0.0.1/x.png",
            "https://10.0.0.8/x.png",
            "https://192.168.1.1/x.png",
            "https://169.254.169.254/latest/meta-data",
            "https://100.100.1.1/x.png",
            "https://[::1]/x.png",
            "https://[fd00::1]/x.png",
            "https://intranet/x.png",
            "file:///etc/passwd",
        ] {
            assert_eq!(download_url(refused), None, "{refused}");
        }
    }

    /// An SVG badge is a picture; one linking to a file is not, nor are
    /// bytes that are no picture. A PNG's size is read from its head.
    #[test]
    fn what_was_downloaded_is_a_picture_or_not() {
        let badge = br##"<svg xmlns="http://www.w3.org/2000/svg" width="88" height="20"><linearGradient id="s"/><rect fill="url(#s)"/><image href="data:image/png;base64,AAAA"/><text>crates.io</text></svg>"##;
        assert!(matches!(picture_of(badge.to_vec()), WebPicture::Svg(_)));
        let peeking = br#"<?xml version="1.0"?><svg xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="/Users/me/secret.png"/></svg>"#;
        assert!(matches!(picture_of(peeking.to_vec()), WebPicture::Failed));
        let styled = br#"<svg><style>rect { fill: url( 'file:///x' ) }</style></svg>"#;
        assert!(matches!(picture_of(styled.to_vec()), WebPicture::Failed));
        assert!(matches!(
            picture_of(b"<!doctype html><html>Not found</html>".to_vec()),
            WebPicture::Failed
        ));
        // A PNG's signature and its IHDR: 3 by 2 pixels.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend_from_slice(&3u32.to_be_bytes());
        png.extend_from_slice(&2u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert!(matches!(
            picture_of(png),
            WebPicture::Raster { width, height, .. } if width == 3.0 && height == 2.0
        ));
    }

    /// A copy kept on disk is drawn without a download; with none, and
    /// nothing downloaded, the picture is said not to have come.
    #[test]
    fn a_kept_copy_is_drawn() {
        let dir = crate::app::tests::test_dir("web-pictures-kept");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _data = crate::app::tests::data_dir_override(&dir);
        let url = "https://img.shields.io/badge/kept-yes-green";
        assert!(matches!(load(url), WebPicture::Failed));
        keep(
            &kept_path(url).unwrap(),
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"/>"#,
        );
        assert!(matches!(load(url), WebPicture::Svg(_)));
    }
}
