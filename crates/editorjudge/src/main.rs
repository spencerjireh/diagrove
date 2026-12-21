use std::io::Write as _;
use std::path::PathBuf;

use clap::Parser;
use diagrove_editorjudge::server::{start, Config};

/// The scripted sync server for the editor judge (EV-31). It serves the built
/// editor (or the judge's reference page), the HTTP routes the editor needs, the
/// sync socket of 08, and control routes under /judge/ for the browser runner.
#[derive(Parser)]
struct Args {
    /// The built editor directory (dist-editor). Without it the reference page is served.
    #[arg(long = "static")]
    static_dir: Option<PathBuf>,
    /// Address to listen on; port 0 picks a free port.
    #[arg(long, default_value = "127.0.0.1:0")]
    listen: String,
}

fn main() {
    let args = Args::parse();
    if let Some(dir) = &args.static_dir {
        if !dir.join("index.html").is_file() {
            eprintln!(
                "{} has no index.html: build the editor first (scripts/build-app.sh)",
                dir.display()
            );
            std::process::exit(2);
        }
    }
    let (addr, _server) = match start(
        Config {
            static_dir: args.static_dir,
        },
        &args.listen,
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot listen on {}: {e}", args.listen);
            std::process::exit(2);
        }
    };
    // The runner reads this line to learn the port.
    println!("listening http://{addr}");
    let _ = std::io::stdout().flush();
    loop {
        std::thread::park();
    }
}
