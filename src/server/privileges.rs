//! Im Docker-Container startet der Server als root, macht das Datenverzeichnis für
//! den Laufzeitbenutzer beschreibbar und gibt danach die Root-Rechte ab.

use std::path::Path;

/// Sucht Benutzer- und Gruppennummer in einer `/etc/passwd`-Datei.
pub fn parse_passwd(content: &str, user: &str) -> Option<(u32, u32)> {
    content.lines().find_map(|line| {
        let mut f = line.split(':');
        if f.next()? != user {
            return None;
        }
        let _pw = f.next()?;
        let uid = f.next()?.parse().ok()?;
        let gid = f.next()?.parse().ok()?;
        Some((uid, gid))
    })
}

fn chown_recursive(p: &Path, uid: u32, gid: u32) -> std::io::Result<()> {
    std::os::unix::fs::lchown(p, Some(uid), Some(gid))?;
    let meta = std::fs::symlink_metadata(p)?;
    if meta.is_dir() {
        for e in std::fs::read_dir(p)? {
            chown_recursive(&e?.path(), uid, gid)?;
        }
    }
    Ok(())
}

/// Gibt Root-Rechte ab, wenn der Prozess als root läuft und `user` gesetzt ist.
/// Liefert true, wenn gewechselt wurde.
pub fn drop_privileges(dir: &Path, user: Option<&str>, log: &dyn Fn(&str)) -> bool {
    let Some(user) = user.filter(|u| !u.is_empty()) else {
        return false;
    };
    // SAFETY: getuid hat keine Vorbedingungen.
    if unsafe { libc::getuid() } != 0 {
        return false;
    }
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let Some((uid, gid)) = parse_passwd(&passwd, user) else {
        log(&format!(
            "[rechte] Benutzer {user} nicht gefunden – laufe weiter als root"
        ));
        return false;
    };
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| chown_recursive(dir, uid, gid)) {
        log(&format!("[rechte] Datenverzeichnis nicht übertragbar: {e}"));
    }
    // SAFETY: einfache Systemaufrufe; Reihenfolge Gruppen vor Benutzer.
    let ok = unsafe {
        libc::setgroups(0, std::ptr::null()) == 0
            && libc::setgid(gid) == 0
            && libc::setuid(uid) == 0
    };
    if !ok {
        log("[rechte] Rechte konnten nicht abgegeben werden");
        // ohne Rechtewechsel lieber nicht weiterlaufen
        std::process::exit(1);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    mod parse_passwd {
        use super::*;

        const PASSWD: &str =
            "root:x:0:0:root:/root:/bin/sh\nstadt:x:1000:1001::/home/stadt:/bin/sh\n";

        #[test]
        fn finds_uid_and_gid() {
            assert_eq!(parse_passwd(PASSWD, "stadt"), Some((1000, 1001)));
            assert_eq!(parse_passwd(PASSWD, "root"), Some((0, 0)));
        }

        #[test]
        fn unknown_or_prefix_user_is_none() {
            assert_eq!(parse_passwd(PASSWD, "nobody"), None);
            assert_eq!(parse_passwd(PASSWD, "sta"), None);
            assert_eq!(parse_passwd("kaputt:x:a:b", "kaputt"), None);
        }
    }

    mod drop_privileges {
        use super::*;

        #[test]
        fn without_user_nothing_happens() {
            assert!(!drop_privileges(Path::new("/tmp"), None, &|_| {}));
            assert!(!drop_privileges(Path::new("/tmp"), Some(""), &|_| {}));
        }
    }
}
