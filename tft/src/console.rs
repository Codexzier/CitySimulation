//! Konsole in den Grafikmodus schalten, damit der Kernel keinen Text (Anmeldung,
//! Meldungen, Cursor) über das Bild schreibt. Beim Beenden kommt der Text zurück.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::io::AsRawFd;
use std::path::Path;

const KDSETMODE: libc::c_ulong = 0x4B3A;
const KD_TEXT: libc::c_ulong = 0x00;
const KD_GRAPHICS: libc::c_ulong = 0x01;

pub struct Grafikmodus {
    tty: File,
}

impl Grafikmodus {
    /// Schaltet `tty` (z. B. `/dev/tty0` = die sichtbare Konsole) in den Grafikmodus.
    pub fn an(tty: &Path) -> io::Result<Self> {
        let tty = OpenOptions::new().read(true).write(true).open(tty)?;
        modus(&tty, KD_GRAPHICS)?;
        Ok(Self { tty })
    }
}

fn modus(tty: &File, m: libc::c_ulong) -> io::Result<()> {
    // SAFETY: tty ist offen, KDSETMODE erwartet den Modus als Zahl
    if unsafe { libc::ioctl(tty.as_raw_fd(), KDSETMODE as _, m) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl Drop for Grafikmodus {
    fn drop(&mut self) {
        let _ = modus(&self.tty, KD_TEXT);
    }
}
