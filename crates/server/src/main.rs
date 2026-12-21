//! `diagrove-server`: configuration from `DIAGROVE_*` environment variables (see
//! crates/server/README.md and docs/specs/08-collaboration-and-server.md, "Server").

use diagrove_server::config::Config;
use diagrove_server::{install_crypto, router, spawn_purge, AppState};
use diagrove_store::Store;
use std::net::SocketAddr;

#[tokio::main]
async fn main() {
    use std::io::IsTerminal;
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("DIAGROVE_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    install_crypto();
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("diagrove-server: configuration error: {e}");
            std::process::exit(2);
        }
    };
    if config.test_clock {
        tracing::warn!(
            "DIAGROVE_TEST_CLOCK is on: /api/test/clock and /api/test/purge are enabled"
        );
    }
    let store = match Store::connect_with(&config.database_url, &config.data_dir, config.s3.clone())
        .await
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("diagrove-server: storage error: {e}");
            std::process::exit(1);
        }
    };
    let listen = config.listen;
    tracing::info!(?config, "starting");
    let state = match AppState::try_new(config, store) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("diagrove-server: configuration error: {e}");
            std::process::exit(2);
        }
    };
    tracing::info!(
        images = if state.store.images().is_s3() { "s3" } else { "disk" },
        counters = ?state.limiter.configured(),
        "storage"
    );
    spawn_purge(state.clone());
    let shutdown_state = state.clone();
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .unwrap_or_else(|e| {
            eprintln!("diagrove-server: cannot listen on {listen}: {e}");
            std::process::exit(1);
        });
    tracing::info!(%listen, "listening");
    // No Nagle delay: small frames (presence, acks) go out when written.
    let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
        if let Err(e) = tcp.set_nodelay(true) {
            tracing::warn!(error = %e, "TCP_NODELAY");
        }
    });
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let ctrl_c = tokio::signal::ctrl_c();
            #[cfg(unix)]
            {
                let mut term =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                        .expect("signal handler");
                tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
            }
            #[cfg(not(unix))]
            {
                let _ = ctrl_c.await;
            }
            // Seal live documents, close sockets with 1001 and release the locks
            // (08 "Several server instances").
            diagrove_server::sync::shutdown(&shutdown_state).await;
        })
        .await
        .expect("server");
}
