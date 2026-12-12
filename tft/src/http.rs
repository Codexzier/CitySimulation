//! Kleiner HTTP-Client (nur GET über HTTP/1.1, ohne TLS) für die API der Simulation.
//!
//! Die Simulation läuft im Heimnetz oder auf demselben Pi; ein eigener Client hält das
//! Programm klein und ohne weitere Abhängigkeiten.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const ZEITLIMIT: Duration = Duration::from_secs(5);
/// größte Antwort, die gelesen wird (das Raster einer großen Stadt hat etwa 10 KB)
const MAX_ANTWORT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adresse {
    pub host: String,
    pub port: u16,
    /// Pfad vor den Aufrufen, z. B. `/` oder `/stadtsim`
    pub basis: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fehler {
    /// keine Verbindung, Zeitüberschreitung oder abgebrochene Antwort
    Verbindung(String),
    /// Antwort mit Fehlercode (z. B. 404, wenn die Stadt nicht mehr läuft)
    Status(u16),
    /// Antwort nicht lesbar
    Format(String),
}

impl std::fmt::Display for Fehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fehler::Verbindung(t) => write!(f, "keine Verbindung ({t})"),
            Fehler::Status(c) => write!(f, "Antwort {c}"),
            Fehler::Format(t) => write!(f, "unlesbare Antwort ({t})"),
        }
    }
}

impl std::error::Error for Fehler {}

/// Zerlegt `http://host:port/basis`. Ohne Port gilt 80.
pub fn parse_adresse(url: &str) -> Result<Adresse, String> {
    let rest = url
        .trim()
        .strip_prefix("http://")
        .ok_or_else(|| format!("nur http:// wird unterstützt: {url}"))?;
    let (hostport, pfad) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .map_err(|_| format!("ungültiger Port in {url}"))?,
        ),
        None => (hostport, 80),
    };
    if host.is_empty() {
        return Err(format!("Rechnername fehlt in {url}"));
    }
    Ok(Adresse {
        host: host.to_string(),
        port,
        basis: pfad.trim_end_matches('/').to_string(),
    })
}

/// Anfrage-Text für `GET basis + pfad`.
pub fn anfrage(a: &Adresse, pfad: &str, schluessel: Option<&str>) -> String {
    let mut s = format!(
        "GET {}{} HTTP/1.1\r\nHost: {}:{}\r\nUser-Agent: tft-anzeige\r\nAccept: application/json\r\nConnection: close\r\n",
        a.basis, pfad, a.host, a.port
    );
    if let Some(k) = schluessel {
        s.push_str(&format!("X-Api-Schluessel: {k}\r\n"));
    }
    s.push_str("\r\n");
    s
}

/// Holt `pfad` und gibt den Inhalt bei Status 200 zurück.
pub fn get(a: &Adresse, pfad: &str, schluessel: Option<&str>) -> Result<String, Fehler> {
    let ziel = (a.host.as_str(), a.port)
        .to_socket_addrs()
        .map_err(|e| Fehler::Verbindung(e.to_string()))?
        .next()
        .ok_or_else(|| Fehler::Verbindung(format!("{} nicht gefunden", a.host)))?;
    let mut s = TcpStream::connect_timeout(&ziel, ZEITLIMIT)
        .map_err(|e| Fehler::Verbindung(e.to_string()))?;
    let _ = s.set_read_timeout(Some(ZEITLIMIT));
    let _ = s.set_write_timeout(Some(ZEITLIMIT));
    s.write_all(anfrage(a, pfad, schluessel).as_bytes())
        .map_err(|e| Fehler::Verbindung(e.to_string()))?;
    let mut roh = Vec::with_capacity(16 * 1024);
    s.take(MAX_ANTWORT as u64)
        .read_to_end(&mut roh)
        .map_err(|e| Fehler::Verbindung(e.to_string()))?;
    let (status, inhalt) = parse_antwort(&roh)?;
    if status != 200 {
        return Err(Fehler::Status(status));
    }
    String::from_utf8(inhalt).map_err(|_| Fehler::Format("kein UTF-8".into()))
}

/// Zerlegt eine vollständige HTTP/1.1-Antwort in Status und Inhalt
/// (Content-Length, chunked oder bis zum Ende der Verbindung).
pub fn parse_antwort(roh: &[u8]) -> Result<(u16, Vec<u8>), Fehler> {
    let ende = roh
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| Fehler::Verbindung("Antwort unvollständig".into()))?;
    let kopf = std::str::from_utf8(&roh[..ende]).map_err(|_| Fehler::Format("Kopf".into()))?;
    let rumpf = &roh[ende + 4..];
    let mut zeilen = kopf.split("\r\n");
    let status = zeilen
        .next()
        .and_then(|z| z.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| Fehler::Format("Statuszeile".into()))?;
    let mut laenge = None;
    let mut chunked = false;
    for z in zeilen {
        let Some((k, v)) = z.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        if k == "content-length" {
            laenge = v.parse::<usize>().ok();
        } else if k == "transfer-encoding" && v.eq_ignore_ascii_case("chunked") {
            chunked = true;
        }
    }
    let inhalt = if chunked {
        dechunk(rumpf)?
    } else if let Some(n) = laenge {
        if rumpf.len() < n {
            return Err(Fehler::Verbindung("Antwort abgebrochen".into()));
        }
        rumpf[..n].to_vec()
    } else {
        rumpf.to_vec()
    };
    Ok((status, inhalt))
}

/// Setzt einen Inhalt mit `Transfer-Encoding: chunked` zusammen.
fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, Fehler> {
    let mut out = Vec::with_capacity(rest.len());
    loop {
        let zeile_ende = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| Fehler::Verbindung("Block unvollständig".into()))?;
        let groesse_text = std::str::from_utf8(&rest[..zeile_ende])
            .map_err(|_| Fehler::Format("Blockgröße".into()))?;
        let groesse =
            usize::from_str_radix(groesse_text.split(';').next().unwrap_or("").trim(), 16)
                .map_err(|_| Fehler::Format("Blockgröße".into()))?;
        rest = &rest[zeile_ende + 2..];
        if groesse == 0 {
            return Ok(out);
        }
        if rest.len() < groesse {
            return Err(Fehler::Verbindung("Block abgebrochen".into()));
        }
        out.extend_from_slice(&rest[..groesse]);
        rest = rest.get(groesse + 2..).unwrap_or(&[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod parse_adresse {
        use super::*;

        #[test]
        fn reads_host_port_and_base_path() {
            let a = parse_adresse("http://stadt:8080").unwrap();
            assert_eq!(
                a,
                Adresse {
                    host: "stadt".into(),
                    port: 8080,
                    basis: "".into()
                }
            );
            let b = parse_adresse("http://192.168.1.5/sim/").unwrap();
            assert_eq!(
                (b.host.as_str(), b.port, b.basis.as_str()),
                ("192.168.1.5", 80, "/sim")
            );
        }

        #[test]
        fn rejects_https_and_bad_ports() {
            assert!(parse_adresse("https://stadt").is_err());
            assert!(parse_adresse("http://stadt:abc").is_err());
            assert!(parse_adresse("http://:8080").is_err());
        }
    }

    mod anfrage {
        use super::*;

        #[test]
        fn has_path_host_and_closes_the_connection() {
            let a = parse_adresse("http://stadt:8080/x").unwrap();
            let r = anfrage(&a, "/api/v1/staedte", None);
            assert!(r.starts_with("GET /x/api/v1/staedte HTTP/1.1\r\n"));
            assert!(r.contains("Host: stadt:8080\r\n"));
            assert!(r.contains("Connection: close\r\n"));
            assert!(r.ends_with("\r\n\r\n"));
            assert!(!r.contains("X-Api-Schluessel"));
        }

        #[test]
        fn sends_the_api_key_as_header() {
            let a = parse_adresse("http://stadt").unwrap();
            assert!(anfrage(&a, "/", Some("geheim")).contains("X-Api-Schluessel: geheim\r\n"));
        }
    }

    mod parse_antwort {
        use super::*;

        #[test]
        fn reads_content_length_body() {
            let roh =
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\ncontent-length: 2\r\n\r\n{}";
            assert_eq!(parse_antwort(roh).unwrap(), (200, b"{}".to_vec()));
        }

        #[test]
        fn joins_chunked_body() {
            let roh = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\nA;x=1\r\n0123456789\r\n0\r\n\r\n";
            assert_eq!(parse_antwort(roh).unwrap().1, b"abc0123456789".to_vec());
        }

        #[test]
        fn reports_status_and_cut_off_answers() {
            let roh = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            assert_eq!(parse_antwort(roh).unwrap().0, 404);
            let kurz = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc";
            assert!(matches!(parse_antwort(kurz), Err(Fehler::Verbindung(_))));
            assert!(parse_antwort(b"HTTP/1.1 200 OK\r\n").is_err());
        }
    }
}
