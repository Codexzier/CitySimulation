//! Ausliefern der Webseite (client/) und der vorbereiteten Modelle und three.js (build/).

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, Response, StatusCode};
use chrono::{DateTime, TimeZone, Utc};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone)]
pub struct StaticFiles {
    roots: Vec<PathBuf>,
}

pub fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("glb") => "model/gltf-binary",
        Some("svg") => "image/svg+xml",
        Some("txt") => "text/plain; charset=utf-8",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Dekodiert %XX-Folgen wie `decodeURIComponent`; ungültige Folgen ergeben `None`.
pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Wandelt den URL-Pfad in einen sicheren relativen Pfad um (ohne „..“).
pub fn safe_relative(url_path: &str) -> Option<PathBuf> {
    let mut decoded = percent_decode(url_path)?;
    if decoded == "/" || decoded.is_empty() {
        decoded = "/index.html".into();
    }
    if decoded.contains('\0') || decoded.contains('\\') {
        return None;
    }
    let mut rel = PathBuf::new();
    for c in Path::new(decoded.trim_start_matches('/')).components() {
        match c {
            Component::Normal(p) => rel.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if rel.as_os_str().is_empty() {
        None
    } else {
        Some(rel)
    }
}

pub fn http_date(t: DateTime<Utc>) -> String {
    t.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(',')
                .any(|p| p.trim().split(';').next() == Some("gzip"))
        })
        .unwrap_or(false)
}

impl StaticFiles {
    pub fn new(web_root: &Path) -> Self {
        Self {
            roots: vec![web_root.join("client"), web_root.join("build")],
        }
    }

    /// Liefert die Datei oder `None`, wenn es sie nicht gibt.
    pub async fn serve(&self, url_path: &str, headers: &HeaderMap) -> Option<Response<Body>> {
        let rel = safe_relative(url_path)?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        for base in &self.roots {
            let file = base.join(&rel);
            let Ok(meta) = tokio::fs::metadata(&file).await else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let secs = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let mtime = Utc.timestamp_opt(secs, 0).single().unwrap_or_default();
            let is_asset = rel_str.starts_with("assets/") || rel_str.starts_with("vendor/");
            let mut res = Response::builder()
                .header(header::CONTENT_TYPE, content_type(&file))
                .header(
                    header::CACHE_CONTROL,
                    if is_asset {
                        "public, max-age=86400"
                    } else {
                        "no-cache"
                    },
                )
                .header(header::LAST_MODIFIED, http_date(mtime));
            let since = headers
                .get(header::IF_MODIFIED_SINCE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| DateTime::parse_from_rfc2822(v).ok());
            if let Some(since) = since {
                if since.with_timezone(&Utc) >= mtime {
                    return res
                        .status(StatusCode::NOT_MODIFIED)
                        .body(Body::empty())
                        .ok();
                }
            }
            if accepts_gzip(headers) {
                let mut gz = file.clone().into_os_string();
                gz.push(".gz");
                if let Ok(data) = tokio::fs::read(&gz).await {
                    res = res
                        .header(header::CONTENT_ENCODING, "gzip")
                        .header(header::VARY, HeaderValue::from_static("Accept-Encoding"));
                    return res.status(StatusCode::OK).body(Body::from(data)).ok();
                }
            }
            let data = tokio::fs::read(&file).await.ok()?;
            return res.status(StatusCode::OK).body(Body::from(data)).ok();
        }
        None
    }
}

/// Hinweise, wenn Webseite oder vorbereitete Modelle fehlen (sonst bleibt der Browser
/// leer). Leer, wenn alles da ist.
pub fn missing_web_files(web_root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if !web_root.join("client/index.html").is_file() {
        out.push(format!(
            "client/index.html fehlt in {} – im Projektordner starten oder WEB_VERZEICHNIS setzen",
            web_root.display()
        ));
    }
    if !web_root
        .join("build/vendor/three/build/three.module.min.js")
        .is_file()
    {
        out.push(format!(
            "three.js und Modelle fehlen in {} – einmalig „npm ci“ und „npm run prepare-assets“ ausführen",
            web_root.join("build").display()
        ));
    }
    out
}

/// Ziel für Abfragen auf diesem Rechner: Lauscht der Server auf allen Adressen
/// (`0.0.0.0` oder `::`), ist er über die Loopback-Adresse erreichbar.
pub fn local_target(adresse: IpAddr) -> IpAddr {
    match adresse {
        IpAddr::V4(a) if a.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(a) if a.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        a => a,
    }
}

/// Adresse für die Startmeldung, z. B. `http://127.0.0.1:8080`. Lauscht der Server auf
/// allen Adressen (im Docker-Container immer), steht das dabei; wer ihn dann von außen
/// erreicht, entscheidet die Port-Freigabe.
pub fn reachable_url(addr: SocketAddr) -> String {
    let url = format!(
        "http://{}",
        SocketAddr::new(local_target(addr.ip()), addr.port())
    );
    if addr.ip().is_unspecified() {
        format!("{url} (lauscht auf allen Adressen)")
    } else {
        url
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod missing_web_files_fn {
        use super::*;

        fn temp_root(name: &str) -> PathBuf {
            let dir =
                std::env::temp_dir().join(format!("citysim-web-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        #[test]
        fn complete_folder_has_no_hints() {
            let root = temp_root("ok");
            std::fs::create_dir_all(root.join("client")).unwrap();
            std::fs::write(root.join("client/index.html"), "<html>").unwrap();
            std::fs::create_dir_all(root.join("build/vendor/three/build")).unwrap();
            std::fs::write(
                root.join("build/vendor/three/build/three.module.min.js"),
                "",
            )
            .unwrap();
            assert!(missing_web_files(&root).is_empty());
            let _ = std::fs::remove_dir_all(&root);
        }

        #[test]
        fn empty_folder_names_page_and_models() {
            let root = temp_root("leer");
            let hints = missing_web_files(&root);
            assert_eq!(hints.len(), 2);
            assert!(hints[0].contains("client/index.html"));
            assert!(hints[1].contains("npm run prepare-assets"));
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    mod local_target_fn {
        use super::*;

        #[test]
        fn unspecified_becomes_loopback() {
            assert_eq!(
                local_target(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
                IpAddr::V4(Ipv4Addr::LOCALHOST)
            );
            assert_eq!(
                local_target(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
                IpAddr::V6(Ipv6Addr::LOCALHOST)
            );
        }

        #[test]
        fn concrete_address_stays() {
            let lan: IpAddr = "192.168.1.20".parse().unwrap();
            assert_eq!(local_target(lan), lan);
            assert_eq!(
                local_target(IpAddr::V4(Ipv4Addr::LOCALHOST)),
                IpAddr::V4(Ipv4Addr::LOCALHOST)
            );
        }
    }

    mod reachable_url_fn {
        use super::*;

        #[test]
        fn local_address_is_shown_as_is() {
            assert_eq!(
                reachable_url("127.0.0.1:8080".parse().unwrap()),
                "http://127.0.0.1:8080"
            );
            assert_eq!(
                reachable_url("[::1]:9000".parse().unwrap()),
                "http://[::1]:9000"
            );
        }

        #[test]
        fn all_addresses_mention_the_network() {
            assert_eq!(
                reachable_url("0.0.0.0:8080".parse().unwrap()),
                "http://127.0.0.1:8080 (lauscht auf allen Adressen)"
            );
        }
    }

    mod safe_relative_fn {
        use super::*;

        #[test]
        fn root_maps_to_index_html() {
            assert_eq!(safe_relative("/"), Some(PathBuf::from("index.html")));
            assert_eq!(
                safe_relative("/js/main.js"),
                Some(PathBuf::from("js/main.js"))
            );
            assert_eq!(safe_relative("/a%20b.txt"), Some(PathBuf::from("a b.txt")));
        }

        #[test]
        fn parent_dirs_and_bad_escapes_are_rejected() {
            assert_eq!(safe_relative("/../etc/passwd"), None);
            assert_eq!(safe_relative("/js/%2e%2e/%2e%2e/x"), None);
            assert_eq!(safe_relative("/%zz"), None);
            assert_eq!(safe_relative("/a\\b"), None);
        }
    }

    mod content_type_fn {
        use super::*;

        #[test]
        fn known_extensions_have_types() {
            assert_eq!(
                content_type(Path::new("x/index.html")),
                "text/html; charset=utf-8"
            );
            assert_eq!(content_type(Path::new("a.GLB")), "model/gltf-binary");
        }

        #[test]
        fn unknown_extension_is_octet_stream() {
            assert_eq!(content_type(Path::new("a.bin")), "application/octet-stream");
            assert_eq!(content_type(Path::new("noext")), "application/octet-stream");
        }
    }

    mod http_date_fn {
        use super::*;

        #[test]
        fn formats_imf_fixdate() {
            let t = Utc.timestamp_opt(1_445_412_480, 0).unwrap();
            assert_eq!(http_date(t), "Wed, 21 Oct 2015 07:28:00 GMT");
        }

        #[test]
        fn imf_fixdate_parses_back() {
            let s = "Wed, 21 Oct 2015 07:28:00 GMT";
            let t = DateTime::parse_from_rfc2822(s).unwrap();
            assert_eq!(t.timestamp(), 1_445_412_480);
        }
    }
}
