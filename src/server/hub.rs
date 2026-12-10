//! Live-Datenstrom (Server-Sent Events): verteilt fertige Nachrichten an alle Browser.
//!
//! Nachrichten werden einmal formatiert und als geteilte Bytes an alle Clients
//! verteilt. Ein Client, der zu langsam liest, verliert die Verbindung und baut sie
//! neu auf (wie in der Node-Fassung).

use axum::body::Bytes;
use futures_util::stream::{self, Stream};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;

/// Wartezeit, nach der der Browser die Verbindung neu aufbaut.
pub const RETRY: &str = "retry: 3000\n\n";
/// Lebenszeichen, damit Proxys die Verbindung offen halten.
pub const PING: &str = ": ping\n\n";

/// Formatiert eine SSE-Nachricht.
pub fn frame(event: &str, data: &str) -> Bytes {
    Bytes::from(format!("event: {event}\ndata: {data}\n\n"))
}

#[derive(Clone, Debug)]
enum Msg {
    Data(Bytes),
    Close,
}

/// Verteiler für alle verbundenen Browser.
#[derive(Clone)]
pub struct Hub {
    tx: broadcast::Sender<Msg>,
    clients: Arc<AtomicUsize>,
}

/// Zählt einen verbundenen Client, solange der Datenstrom lebt.
struct ClientGuard(Arc<AtomicUsize>);

impl ClientGuard {
    fn new(c: Arc<AtomicUsize>) -> Self {
        c.fetch_add(1, Ordering::SeqCst);
        Self(c)
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hub {
    /// `capacity`: so viele Nachrichten darf ein Client zurückliegen, bevor er getrennt wird.
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(1));
        Self {
            tx,
            clients: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Anzahl verbundener Browser.
    pub fn clients(&self) -> usize {
        self.clients.load(Ordering::SeqCst)
    }

    /// Sendet an alle; ohne Clients passiert nichts.
    pub fn send(&self, data: Bytes) {
        let _ = self.tx.send(Msg::Data(data));
    }

    /// Beendet alle Datenströme (beim Herunterfahren).
    pub fn close(&self) {
        let _ = self.tx.send(Msg::Close);
    }

    /// Neuer Client: liefert zuerst `first`, danach alle weiteren Nachrichten.
    ///
    /// Muss aufgerufen werden, während die Simulation gesperrt ist, damit zwischen
    /// Startbild (`first`) und folgenden Änderungen nichts verloren geht.
    pub fn subscribe(&self, first: Vec<Bytes>) -> impl Stream<Item = Result<Bytes, Infallible>> {
        let rx = self.tx.subscribe();
        let guard = ClientGuard::new(self.clients.clone());
        let queue: VecDeque<Bytes> = first.into();
        stream::unfold(
            (queue, rx, guard),
            |(mut queue, mut rx, guard)| async move {
                if let Some(b) = queue.pop_front() {
                    return Some((Ok(b), (queue, rx, guard)));
                }
                match rx.recv().await {
                    Ok(Msg::Data(b)) => Some((Ok(b), (queue, rx, guard))),
                    // zu langsam, Hub geschlossen oder Herunterfahren: Strom beenden
                    Ok(Msg::Close)
                    | Err(broadcast::error::RecvError::Lagged(_))
                    | Err(broadcast::error::RecvError::Closed) => None,
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    mod frame {
        use super::*;

        #[test]
        fn formats_event_and_data() {
            assert_eq!(
                frame("s", "{\"a\":1}"),
                Bytes::from("event: s\ndata: {\"a\":1}\n\n")
            );
        }

        #[test]
        fn keeps_empty_data() {
            assert_eq!(frame("w", ""), Bytes::from("event: w\ndata: \n\n"));
        }
    }

    mod subscribe {
        use super::*;

        #[tokio::test]
        async fn delivers_first_then_broadcast_in_order() {
            let hub = Hub::new(8);
            let mut s = Box::pin(hub.subscribe(vec![Bytes::from("a"), Bytes::from("b")]));
            hub.send(Bytes::from("c"));
            let mut got = Vec::new();
            for _ in 0..3 {
                got.push(s.next().await.unwrap().unwrap());
            }
            assert_eq!(
                got,
                vec![Bytes::from("a"), Bytes::from("b"), Bytes::from("c")]
            );
        }

        #[tokio::test]
        async fn counts_clients_until_stream_is_dropped() {
            let hub = Hub::new(8);
            let s1 = hub.subscribe(vec![]);
            let s2 = hub.subscribe(vec![]);
            assert_eq!(hub.clients(), 2);
            drop(s1);
            assert_eq!(hub.clients(), 1);
            drop(s2);
            assert_eq!(hub.clients(), 0);
        }

        #[tokio::test]
        async fn slow_client_is_disconnected() {
            let hub = Hub::new(2);
            let mut s = Box::pin(hub.subscribe(vec![]));
            for i in 0..5 {
                hub.send(Bytes::from(format!("{i}")));
            }
            assert!(
                s.next().await.is_none(),
                "zu langsamer Client wird getrennt"
            );
        }

        #[tokio::test]
        async fn close_ends_all_streams() {
            let hub = Hub::new(8);
            let mut s = Box::pin(hub.subscribe(vec![]));
            hub.close();
            assert!(s.next().await.is_none());
        }
    }
}
