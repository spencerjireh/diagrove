//! `diagrove-excalidrawjudge run`: the judge. `from-excalidraw`, `to-excalidraw`, `info`
//! and `convert`: the stand-in, with the command lines of `diagrove`.

use clap::{Parser, Subcommand};
use diagrove_excalidrawjudge::drive::Driver;
use diagrove_excalidrawjudge::fault::{self, Faulty};
use diagrove_excalidrawjudge::judge::{self, Options, AREAS};
use diagrove_excalidrawjudge::{report, seeded, standin};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(
    about = "Judge for the Excalidraw import and export (docs/specs/12-evals.md, X1, X3, X4, X5)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Judge `diagrove from-excalidraw` and `diagrove to-excalidraw`
    Run {
        /// The `diagrove` binary to judge
        #[arg(long, required_unless_present_any = ["stub", "seeded_faults", "list_cases", "list_faults"])]
        diagrove: Option<PathBuf>,
        /// The hand-written cases and the files real Excalidraw exported
        #[arg(long, default_value = "corpus/judge/excalidraw")]
        corpus: PathBuf,
        /// Where summary.json, table.txt, report.html and the files of failing cases go
        #[arg(long, default_value = "parity-out/excalidraw")]
        out: PathBuf,
        /// An area (`--list-cases` names them), a row (X1, X3, X4, X5) or part of a
        /// case's name; with --seeded-faults an area or a row
        #[arg(long)]
        only: Option<String>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Seconds one command may take
        #[arg(long, default_value_t = judge::TIME_LIMIT.as_secs_f64())]
        time_limit: f64,
        /// Print the cases and, per area, what is checked
        #[arg(long)]
        list_cases: bool,
        /// Judge the stand-in inside this crate
        #[arg(long)]
        stub: bool,
        /// With --stub: one seeded fault
        #[arg(long, requires = "stub")]
        fault: Option<String>,
        /// The stand-in without a fault, then with every seeded fault
        #[arg(long)]
        seeded_faults: bool,
        #[arg(long)]
        list_faults: bool,
        /// A tenth of the generated cases (the crate's tests use it)
        #[arg(long)]
        quick: bool,
    },
    /// The stand-in: `from-excalidraw <file> [-o <out.drawio>]`
    FromExcalidraw {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// The stand-in: `to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]`
    ToExcalidraw {
        input: PathBuf,
        #[arg(long)]
        page: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// The stand-in: `info <file>`
    Info { input: PathBuf },
    /// The stand-in: `convert <in.drawio> -o <out.drawio>`
    Convert {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
}

fn status(code: i32) -> ExitCode {
    ExitCode::from(code.clamp(0, 255) as u8)
}

/// The stand-in's fault, from the environment.
fn seeded() -> Result<Faulty, ExitCode> {
    match std::env::var(standin::FAULT_ENV) {
        Ok(name) => Faulty::named(&name).ok_or_else(|| {
            eprintln!("no seeded fault {name}");
            ExitCode::from(1)
        }),
        Err(_) => Ok(Faulty(None)),
    }
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::FromExcalidraw { input, output } => match seeded() {
            Ok(fault) => status(standin::from_excalidraw(&input, output.as_deref(), fault)),
            Err(code) => code,
        },
        Command::ToExcalidraw {
            input,
            page,
            output,
        } => match seeded() {
            Ok(fault) => status(standin::to_excalidraw(
                &input,
                page.as_deref(),
                output.as_deref(),
                fault,
            )),
            Err(code) => code,
        },
        Command::Info { input } => status(standin::info(&input)),
        Command::Convert { input, output } => status(standin::convert(&input, &output)),
        Command::Run {
            diagrove,
            corpus,
            out,
            only,
            jobs,
            time_limit,
            list_cases,
            stub,
            fault,
            seeded_faults,
            list_faults,
            quick,
        } => {
            let limit = Duration::from_secs_f64(time_limit.max(0.1));
            let all = Run {
                diagrove,
                corpus,
                out,
                only,
                jobs,
                limit,
                list_cases,
                stub,
                fault,
                seeded_faults,
                list_faults,
                quick,
            };
            match run(all) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(1),
                Err(e) => {
                    eprintln!("diagrove-excalidrawjudge: {e}");
                    ExitCode::from(2)
                }
            }
        }
    }
}

struct Run {
    diagrove: Option<PathBuf>,
    corpus: PathBuf,
    out: PathBuf,
    only: Option<String>,
    jobs: usize,
    limit: Duration,
    list_cases: bool,
    stub: bool,
    fault: Option<String>,
    seeded_faults: bool,
    list_faults: bool,
    quick: bool,
}

fn run(r: Run) -> Result<bool, String> {
    if r.list_faults {
        for f in fault::all() {
            println!("{:<13}{:<34}{}", f.area, f.name, f.what);
        }
        println!("{} faults", fault::all().count());
        return Ok(true);
    }
    if r.list_cases {
        let cases = judge::cases(&r.corpus, r.only.as_deref(), r.quick)?;
        for c in &cases {
            println!("{} {}/{}", c.area.group, c.area.key, c.name);
        }
        println!();
        for a in AREAS {
            let n = cases.iter().filter(|c| c.area.key == a.key).count();
            println!(
                "{} {} ({n} cases): {}\n    checks {}",
                a.group, a.key, a.title, a.cite
            );
        }
        println!("\n{} cases", cases.len());
        return Ok(true);
    }
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    if r.seeded_faults {
        let d = seeded::detect(
            &own,
            &r.corpus,
            &r.out,
            r.jobs,
            r.limit,
            r.quick,
            false,
            r.only.as_deref(),
        )?;
        seeded::write(&d, &r.out)?;
        print!("{}", seeded::table(&d));
        return Ok(d.ok());
    }
    if let Some(name) = &r.fault {
        if !fault::all().any(|f| f.name == name) {
            return Err(format!("no seeded fault {name}"));
        }
    }
    let bin = if r.stub {
        own
    } else {
        r.diagrove
            .ok_or("give --diagrove <path to the diagrove binary>")?
    };
    let about = if r.stub {
        match &r.fault {
            Some(f) => format!("The stand-in with the fault {f}."),
            None => "The stand-in without a fault.".to_owned(),
        }
    } else {
        format!("{}", bin.display())
    };
    let opts = Options {
        corpus: r.corpus,
        driver: Driver {
            bin,
            fault: r.fault,
            limit: r.limit,
        },
        out: r.out.clone(),
        only: r.only,
        jobs: r.jobs,
        stop_at_failure: false,
        quick: r.quick,
    };
    let results = judge::run(&opts)?;
    report::write(&results, &r.out, &about)?;
    print!("{}", report::table(&results));
    Ok(results.iter().all(|c| !c.failed()))
}
