//! `mcs-serve`: serve the web planner (or any folder of static files) over HTTP.
//!
//! MCS_SERVE_DIR   the folder (default /srv, where the container image puts the planner)
//! MCS_SERVE_ADDR  where to listen (default 0.0.0.0:8080: every interface, inside a container)

fn main() {
    let dir = std::env::var("MCS_SERVE_DIR").unwrap_or_else(|_| "/srv".into());
    let addr = std::env::var("MCS_SERVE_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    if !std::path::Path::new(&dir).join("index.html").is_file() {
        eprintln!("mcs-serve: {dir} has no index.html (set MCS_SERVE_DIR)");
        std::process::exit(1);
    }
    let listener = match std::net::TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mcs-serve: can't listen on {addr}: {e}");
            std::process::exit(1);
        }
    };
    println!("mcs-serve: serving {dir} on http://{addr}/");
    mcs_serve::serve(listener, dir.into());
}
