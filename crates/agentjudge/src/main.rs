//! `diagrove-agentjudge`: see docs/specs/12-evals.md, "Agent API" (rows A2
//! and A3, groups G1 to G8), and the crate's README.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};

use diagrove_agentjudge::judge::{self, Ctx, Options};
use diagrove_agentjudge::stub::fault;
use diagrove_agentjudge::{report, seeded, setup};
use diagrove_authjudge::http::Url;
use diagrove_authjudge::idp::Providers;
use diagrove_authjudge::judge::Ctx as AuthCtx;

#[derive(Parser)]
#[command(
    name = "diagrove-agentjudge",
    about = "Black-box judge for the agent API (12-evals A2 and A3, groups G1 to G8)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Writes the server's environment for a judged run.
    Env {
        /// DIAGROVE_PUBLIC_URL of the server under test (http on a loopback host).
        #[arg(long, default_value = "http://127.0.0.1:8090")]
        public_url: String,
        #[arg(long, default_value_t = 9111)]
        oidc_port: u16,
        #[arg(long, default_value_t = 9112)]
        github_port: u16,
        #[arg(long, default_value = "judge.env")]
        out: PathBuf,
    },
    /// Runs the cases against a server, or against the reference stub.
    Run {
        /// The file `env` wrote, which the server was started with.
        #[arg(long, required_unless_present_any = ["stub", "seeded_faults", "list_faults", "list_cases"])]
        env: Option<PathBuf>,
        /// Run against the in-process reference stub instead of a server.
        #[arg(long)]
        stub: bool,
        /// With --stub: switch on these faults (names from --list-faults).
        #[arg(long = "fault")]
        faults: Vec<String>,
        /// Run the control and every seeded fault and print the detection table.
        #[arg(long)]
        seeded_faults: bool,
        /// Only cases whose name contains this text, or whose group (G1..G8) or area is this.
        #[arg(long)]
        only: Option<String>,
        /// Leave out the real-time case (an agent's presence ends after 30 s).
        #[arg(long)]
        fast: bool,
        /// How many batches the rate case sends before it gives up on a 429 (0 skips it).
        #[arg(long, default_value_t = 400)]
        rate_attempts: usize,
        /// Parallel stub runs for --seeded-faults.
        #[arg(long, default_value_t = 6)]
        jobs: usize,
        #[arg(long, default_value = "parity-out/agent")]
        out: PathBuf,
        /// List the seeded faults and exit.
        #[arg(long)]
        list_faults: bool,
        /// List the cases with the sentences they cite, and exit.
        #[arg(long)]
        list_cases: bool,
    },
}

fn main() -> ExitCode {
    match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("diagrove-agentjudge: {e}");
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
            let s = setup::generate(&public_url, oidc_port, github_port);
            fs::write(&out, setup::env_file(&s))
                .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
            println!("wrote {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Run {
            env,
            stub,
            faults,
            seeded_faults,
            only,
            fast,
            rate_attempts,
            jobs,
            out,
            list_faults,
            list_cases,
        } => {
            if list_faults {
                for (f, name, what) in fault::FAULTS {
                    println!("{} {name:28} {what}", fault::group(*f));
                }
                return Ok(ExitCode::SUCCESS);
            }
            if list_cases {
                let all = judge::cases();
                for (row, title) in judge::ROWS {
                    let of: Vec<_> = all.iter().filter(|c| c.row == *row).collect();
                    println!("{row} {title}: {} cases", of.len());
                    for c in of {
                        println!("  [{}] {}\n      {}", c.area, c.name, c.cites);
                    }
                }
                println!("{} cases", all.len());
                return Ok(ExitCode::SUCCESS);
            }
            let opts = Options {
                slow: !fast,
                rate_attempts,
            };
            fs::create_dir_all(&out)
                .map_err(|e| format!("cannot create {}: {e}", out.display()))?;
            if seeded_faults {
                return seeded_main(only.as_deref(), &opts, jobs, &out);
            }
            let run = if stub {
                let mut list = Vec::new();
                for f in &faults {
                    list.push(
                        fault::by_name(f)
                            .ok_or_else(|| format!("no fault named {f} (see --list-faults)"))?,
                    );
                }
                seeded::stub_run(&list, only.as_deref(), &opts, true)?
            } else {
                let env = env.ok_or("name the environment file with --env")?;
                let s = setup::read(&env)?;
                let providers = Arc::new(Providers::start(&s)?);
                let auth = AuthCtx::new(&s, providers, 1000)?;
                let mut b = auth.browser();
                let h = b.get("/healthz");
                if h.status != 200 {
                    return Err(format!(
                        "{}/healthz answered {} {}",
                        s.public_url,
                        h.status,
                        h.text_body()
                    ));
                }
                let ctx = Ctx::new(seeded::sync_ctx(auth), opts);
                judge::run(&ctx, only.as_deref(), true)?
            };
            report::write(&run, &out).map_err(|e| format!("cannot write reports: {e}"))?;
            print!("{}", report::summary(&run));
            for f in report::failures(&run).iter().take(60) {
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
    opts: &Options,
    jobs: usize,
    out: &std::path::Path,
) -> Result<ExitCode, String> {
    eprintln!(
        "running the control and {} seeded faults against the reference stub",
        fault::FAULTS.len()
    );
    let (control, rows) = seeded::detect(only, opts, jobs)?;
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
