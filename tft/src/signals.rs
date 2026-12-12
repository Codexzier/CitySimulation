//! SIGTERM (docker stop, systemctl stop) und SIGINT (Strg+C) als Nachricht an die
//! Hauptschleife, damit Bildschirm und Konsole sauber zurückgesetzt werden.

use std::sync::mpsc::Sender;

/// Muss vor allen anderen Threads aufgerufen werden: Die Signale werden für den Prozess
/// gesperrt und nur von einem eigenen Thread mit `sigwait` abgeholt.
pub fn starten<T: Send + 'static>(tx: Sender<T>, nachricht: T) {
    // SAFETY: sigset_t wird von sigemptyset vollständig gesetzt
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: Aufrufe mit gültigem Zeiger auf set
    unsafe {
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    std::thread::Builder::new()
        .name("signale".into())
        .spawn(move || {
            let mut sig: libc::c_int = 0;
            // SAFETY: set und sig sind gültig; sigwait blockiert bis zu einem Signal
            unsafe { libc::sigwait(&set, &mut sig) };
            let _ = tx.send(nachricht);
        })
        .expect("Signal-Thread");
}
