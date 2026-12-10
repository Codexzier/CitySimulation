//! Einstiegspunkt: Webserver für die Stadtsimulation.

use citysimulation::config::Config;
use citysimulation::server::http::{router, AppState};
use citysimulation::server::web::StaticFiles;
use std::sync::Arc;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let cfg = Config::from_env();
    let state = AppState {
        web: Arc::new(StaticFiles::new(&cfg.web_verzeichnis)),
    };
    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], cfg.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Port belegt");
    println!(
        "[http] {} läuft auf http://localhost:{}",
        cfg.stadt_name, cfg.port
    );
    axum::serve(listener, router(state))
        .await
        .expect("Webserver beendet");
}
