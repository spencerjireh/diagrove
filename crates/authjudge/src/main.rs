//! `diagrove-authjudge`: see docs/specs/12-evals.md, "Accounts and permissions".

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};

use diagrove_authjudge::http::Url;
use diagrove_authjudge::idp::Providers;
use diagrove_authjudge::judge::{self, Ctx};
use diagrove_authjudge::setup::Setup;
use diagrove_authjudge::stub::fault;
use diagrove_authjudge::{report, seeded};

#[derive(Parser)]
#[command(
    name = "diagrove-authjudge",
    about = "Black-box judge for accounts and permissions (12-evals S1 to S6)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Writes the server's environment for a judged run, with client secrets
    /// generated now.
    Env {
        /// DIAGROVE_PUBLIC_URL of the server under test (http on a loopback host).
        #[arg(long, default_value = "http://127.0.0.1:8080")]
        public_url: String,
        #[arg(long, default_value_t = 9101)]
        oidc_port: u16,
        #[arg(long, default_value_t = 9102)]
        github_port: u16,
        #[arg(long, default_value = "judge.env")]
        out: PathBuf,
    },
    /// Runs the cases against a server, or against the reference stub.
    Run {
        /// The file `env` wrote, which the server was started with.
        #[arg(long, required_unless_present_any = ["stub", "seeded_faults"])]
        env: Option<PathBuf>,
        /// The server's captured output, searched for tokens and secrets (S6).
        #[arg(long)]
        server_log: Option<PathBuf>,
        /// Run against the in-process reference stub instead of a server.
        #[arg(long)]
        stub: bool,
        /// With --stub: switch on these faults (names from --list-faults).
        #[arg(long = "fault")]
        faults: Vec<String>,
        /// Run the control and every seeded fault and print the detection table.
        #[arg(long)]
        seeded_faults: bool,
        /// Only cases whose name contains this text, or whose row (S1..S5) or area is this.
        #[arg(long)]
        only: Option<String>,
        /// Requests sent per rate-limit case before giving up on a 429.
        #[arg(long, default_value_t = 1000)]
        rate_attempts: u32,
        /// Parallel stub runs for --seeded-faults.
        #[arg(long, default_value_t = 6)]
        jobs: usize,
        #[arg(long, default_value = "parity-out/auth")]
        out: PathBuf,
        /// List the seeded faults and exit.
        #[arg(long)]
        list_faults: bool,
    },
}

fn main() -> ExitCode {
    match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("diagrove-authjudge: {e}");
            ExitCode::from(2)
        }
    }
}

fn real_main() -> Result<ExitCode, String> {
    match Cli::parse().command {
        Command::Env {
            public_url,
            oidc_port,
            github_port,
            out,
        } => {
            let url = Url::parse(&public_url).ok_or("--public-url must be http://host:port")?;
            if !url.is_loopback() {
                return Err("the server under test must be on a loopback address (the test clock only works there)".into());
            }
            let setup = Setup::generate(&public_url, oidc_port, github_port);
            fs::write(&out, setup.env_file())
                .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
            println!("wrote {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Run {
            env,
            server_log,
            stub,
            faults,
            seeded_faults,
            only,
            rate_attempts,
            jobs,
            out,
            list_faults,
        } => {
            if list_faults {
                for (_, name, what) in fault::FAULTS {
                    println!("{name:32} {what}");
                }
                return Ok(ExitCode::SUCCESS);
            }
            fs::create_dir_all(&out)
                .map_err(|e| format!("cannot create {}: {e}", out.display()))?;
            if seeded_faults {
                return seeded_main(only.as_deref(), rate_attempts, jobs, &out);
            }
            let run = if stub {
                let mut list = Vec::new();
                for f in &faults {
                    list.push(
                        fault::by_name(f)
                            .ok_or_else(|| format!("no fault named {f} (see --list-faults)"))?,
                    );
                }
                seeded::stub_run(&list, only.as_deref(), rate_attempts, true)?
            } else {
                let env = env.ok_or("name the environment file with --env")?;
                let setup = Setup::from_env_file(&env)?;
                let providers = Arc::new(Providers::start(&setup)?);
                let ctx = Ctx::new(&setup, providers, rate_attempts)?;
                let mut b = ctx.browser();
                let h = b.get("/healthz");
                if h.status != 200 {
                    return Err(format!(
                        "{}/healthz answered {} {}",
                        setup.public_url,
                        h.status,
                        h.text_body()
                    ));
                }
                let log = server_log.clone();
                let read_log = move || log.as_ref().and_then(|p| fs::read_to_string(p).ok());
                judge::run(&ctx, only.as_deref(), Some(&read_log), true)?
            };
            report::write(&run, &out).map_err(|e| format!("cannot write reports: {e}"))?;
            print!("{}", report::summary(&run));
            for f in report::failures(&run).iter().take(40) {
                println!("FAIL {} {}: {}", f.row, f.name, f.outcome.reason());
            }
            println!("report: {}", out.join("report.html").display());
            println!("summary: {}", out.join("summary.json").display());
            Ok(if report::clean(&run) {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
    }
}

fn seeded_main(
    only: Option<&str>,
    rate_attempts: u32,
    jobs: usize,
    out: &std::path::Path,
) -> Result<ExitCode, String> {
    eprintln!(
        "running the control and {} seeded faults against the reference stub",
        fault::FAULTS.len()
    );
    let (control, rows) = seeded::detect(only, rate_attempts, jobs)?;
    let text = seeded::table(&control, &rows);
    print!("{text}");
    let write = |name: &str, body: String| {
        fs::write(out.join(name), body).map_err(|e| format!("cannot write {name}: {e}"))
    };
    write("detection.txt", text)?;
    write(
        "detection.json",
        serde_json::to_string_pretty(&seeded::to_json(&control, &rows)).unwrap_or_default() + "\n",
    )?;
    write("detection.html", seeded::to_html(&control, &rows))?;
    report::write(&control, &out.join("control"))
        .map_err(|e| format!("cannot write control reports: {e}"))?;
    let mut clean = report::clean(&control);
    for f in report::failures(&control) {
        println!(
            "over-strict    the control fails {} {}: {}",
            f.row,
            f.name,
            f.outcome.reason()
        );
    }
    for d in rows.iter().filter(|d| !d.caught()) {
        println!(
            "missed         {}: no case failed{}",
            d.fault,
            d.error
                .as_ref()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default()
        );
        clean = false;
    }
    println!("detection table: {}", out.join("detection.txt").display());
    Ok(if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
