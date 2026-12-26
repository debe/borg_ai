//! `borg web [--port 7979] [--dir DIR]`: the command line around the page (lib.rs).

use std::path::PathBuf;
use std::sync::Arc;

use borg_web::{App, USAGE, minds, publish, router};

/// The page's port unless `--port` says otherwise. Protocol: the address the docs and `borg web`
/// print; one fixed port so a bookmark keeps working.
const PORT: u16 = 7979;

/// glibc's malloc arenas for this process. glibc keeps one per thread that met contention (up to 8 per
/// core) and keeps what a request freed in each, so after eight requests at once the page rested at
/// the peak (324 MB on a team store with a 25 MB live heap). Four arenas rest at 186-202 MB for about
/// 6% more instructions; two save 30 MB more for 15-18% (benches/load.rs).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const ARENAS: libc::c_int = 4;

fn main() {
    // Before the runtime starts its threads, so no arena beyond the cap exists yet. An engineer's own
    // MALLOC_ARENA_MAX wins.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if std::env::var_os("MALLOC_ARENA_MAX").is_none() {
        // SAFETY: mallopt(3) only sets an allocator parameter; it takes plain integers, and it runs here
        // on the main thread before any other thread exists.
        unsafe { libc::mallopt(libc::M_ARENA_MAX, ARENAS) };
    }
    serve();
}

#[tokio::main]
async fn serve() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("borg-web {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let port: u16 = match flag("--port").map(|p| p.parse()) {
        None => PORT,
        Some(Ok(p)) => p,
        Some(Err(_)) => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let dir = flag("--dir").map(PathBuf::from).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let dir = std::path::absolute(&dir).unwrap_or(dir).display().to_string();
    let (minds, first) = match minds(&dir) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("borg web: invalid collectives config: {e}");
            std::process::exit(1);
        }
    };
    if minds.is_empty() {
        eprintln!("borg web: no collective on this machine");
        std::process::exit(1);
    }
    tokio::spawn(publish(minds.clone()));
    // Loopback only: the page shows lessons and who works where, never to the network.
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("borg web: cannot listen on {addr}: {e}");
            std::process::exit(1);
        }
    };
    println!("borg web: http://{addr}/  ({} collectives, showing {first}; Ctrl-C or SIGTERM stops)", minds.len());
    let (stopping, stop) = tokio::sync::watch::channel(false);
    let app = Arc::new(App { minds, first, cwd: dir, stop, ranking: Default::default(), schedule: Default::default() });
    // Ctrl-C, systemd's SIGINT, or launchd's SIGTERM (borg's services, service.rs): a graceful stop.
    let stop = async move {
        let term = async {
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(mut s) => drop(s.recv().await),
                Err(_) => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            () = term => {}
        }
        let _ = stopping.send(true);
    };
    if let Err(e) = axum::serve(listener, router(app)).with_graceful_shutdown(stop).await {
        eprintln!("borg web: {e}");
        std::process::exit(1);
    }
}
