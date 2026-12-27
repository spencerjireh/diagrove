//! `diagrove-mermaidjudge run`: the judge. `diagrove-mermaidjudge mermaid`, `convert`,
//! `apply`, `export` and `to-mermaid`: the reference stub, with the command lines of `diagrove`.

use clap::{Parser, Subcommand};
use diagrove_mermaidjudge::corpus::Corpus;
use diagrove_mermaidjudge::drive::Driver;
use diagrove_mermaidjudge::judge::{self, Options};
use diagrove_mermaidjudge::stub::fault::{Faulty, On, FAULTS};
use diagrove_mermaidjudge::{report, seeded, stub};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(about = "Judge for Mermaid support (docs/specs/12-evals.md, M1 to M5)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Judge `diagrove mermaid`, for live blocks `convert`, `apply` and `export`, and `to-mermaid`
    Run {
        /// The `diagrove` binary to judge
        #[arg(long, required_unless_present_any = ["stub", "seeded_faults", "list_cases", "list_faults"])]
        diagrove: Option<PathBuf>,
        /// The judge's sources
        #[arg(long, default_value = "corpus/judge/mermaid")]
        corpus: PathBuf,
        /// Where summary.json, table.txt, report.html and the written files go
        #[arg(long, default_value = "parity-out/mermaid")]
        out: PathBuf,
        /// Cases whose name contains the text, or whose group (M1 to M5) or area is the
        /// text; `third` is the cases about class, state and ER diagrams, `earlier` the rest of M1 to M4
        #[arg(long)]
        only: Option<String>,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Print the cases with the sentences they cite
        #[arg(long)]
        list_cases: bool,
        /// Judge the reference stub inside this crate
        #[arg(long)]
        stub: bool,
        /// With --stub: one seeded fault
        #[arg(long, requires = "stub")]
        fault: Option<String>,
        /// The control and every seeded fault
        #[arg(long)]
        seeded_faults: bool,
        #[arg(long)]
        list_faults: bool,
    },
    /// The reference stub: `mermaid <file> [--structure] [--block] [-o out.drawio]`
    Mermaid {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        structure: bool,
        /// Write a page with one live block instead of the diagram's elements
        #[arg(long)]
        block: bool,
    },
    /// The reference stub: `convert <in.drawio> -o <out.drawio>`
    Convert {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// The reference stub: `apply <in.drawio> --ops <ops.json> -o <out.drawio>`
    Apply {
        input: PathBuf,
        #[arg(long)]
        ops: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Accepted and ignored: the stub's files have one page
        #[arg(long)]
        page: Option<usize>,
    },
    /// The reference stub: `export <in.drawio> -o <out.png>`
    Export {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// The reference stub: `to-mermaid <in.drawio> [--page <n>] [-o <out.mmd>]`
    ToMermaid {
        input: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Writes `export/sources.json` in the corpus: the source the contract gives for
    /// every page of M5, for the upstream oracle (scripts/reference/mermaid/run.sh)
    ExportSources {
        #[arg(long, default_value = "corpus/judge/mermaid")]
        corpus: PathBuf,
        /// Write nothing; fail when the committed file is not what would be written
        #[arg(long)]
        check: bool,
    },
}

/// The seeded fault the stub runs with, from the environment.
fn fault() -> Result<Faulty, ExitCode> {
    match std::env::var(stub::FAULT_ENV) {
        Ok(name) => Faulty::named(&name).ok_or_else(|| {
            eprintln!("no seeded fault {name}");
            ExitCode::from(1)
        }),
        Err(_) => Ok(Faulty(None)),
    }
}

fn status(code: i32) -> ExitCode {
    ExitCode::from(code.clamp(0, 255) as u8)
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Mermaid {
            input,
            output,
            structure,
            block,
        } => match fault() {
            Ok(f) => status(stub::run(&input, structure, output.as_deref(), block, f)),
            Err(code) => code,
        },
        Command::Convert { input, output } => match fault() {
            Ok(f) => status(stub::live::convert(&input, &output, f)),
            Err(code) => code,
        },
        Command::Apply {
            input,
            ops,
            output,
            page: _,
        } => match fault() {
            Ok(f) => status(stub::live::apply(&input, &ops, &output, f)),
            Err(code) => code,
        },
        Command::Export { input, output } => match fault() {
            Ok(f) => status(stub::live::export(&input, &output, f)),
            Err(code) => code,
        },
        Command::ToMermaid {
            input,
            page,
            output,
        } => match fault() {
            Ok(f) => status(stub::export::run(&input, page, output.as_deref(), f)),
            Err(code) => code,
        },
        Command::ExportSources { corpus, check } => {
            match judge::export::write_sources(&corpus, check) {
                Ok(n) => {
                    println!("{n} sources");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("diagrove-mermaidjudge: {e}");
                    ExitCode::from(1)
                }
            }
        }
        Command::Run {
            diagrove,
            corpus,
            out,
            only,
            jobs,
            list_cases,
            stub,
            fault,
            seeded_faults,
            list_faults,
        } => match run(
            diagrove,
            corpus,
            out,
            only,
            jobs,
            list_cases,
            stub,
            fault,
            seeded_faults,
            list_faults,
        ) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(1),
            Err(e) => {
                eprintln!("diagrove-mermaidjudge: {e}");
                ExitCode::from(2)
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    diagrove: Option<PathBuf>,
    corpus: PathBuf,
    out: PathBuf,
    only: Option<String>,
    jobs: usize,
    list_cases: bool,
    stub: bool,
    fault: Option<String>,
    seeded_faults: bool,
    list_faults: bool,
) -> Result<bool, String> {
    if list_faults {
        for f in FAULTS {
            println!("{:<4}{:<30}{}", f.group, f.name, f.what);
        }
        println!("{} faults", FAULTS.len());
        return Ok(true);
    }
    if list_cases {
        let loaded = Corpus::load(&corpus)?;
        let cases = judge::cases(&loaded);
        for (area, source) in &cases {
            println!("{} {}/{}", area.group, area.key, source);
        }
        println!();
        for a in judge::AREAS {
            let n = cases.iter().filter(|(x, _)| x.key == a.key).count();
            println!(
                "{} {} ({n} cases): {}\n    checks {}",
                a.group, a.key, a.title, a.cite
            );
        }
        println!("\n{} cases", cases.len());
        return Ok(true);
    }
    let own = std::env::current_exe().map_err(|e| e.to_string())?;
    if seeded_faults {
        let d = seeded::detect(&own, &corpus, &out, jobs)?;
        seeded::write(&d, &out)?;
        print!("{}", seeded::detection_table(&d));
        return Ok(d.ok());
    }
    let fault = match fault {
        Some(name) => Some(
            FAULTS
                .iter()
                .find(|f| f.name == name)
                .ok_or_else(|| format!("no seeded fault {name}"))?,
        ),
        None => None,
    };
    let bin = if stub {
        own
    } else {
        diagrove.ok_or("give --diagrove <path to the diagrove binary>")?
    };
    let opts = Options {
        corpus: corpus.clone(),
        driver: Driver {
            bin,
            fault: fault.map(|f| f.name.to_owned()),
        },
        out: out.clone(),
        only,
        on: On::Any,
        stop_at_failure: false,
        jobs,
    };
    let mut ran = judge::run(&opts)?;
    report::pictures(&mut ran.results, &opts.driver, &out);
    let about = if stub {
        match fault {
            Some(f) => format!("The reference stub with the fault {}: {}.", f.name, f.what),
            None => "The reference stub without a fault.".to_owned(),
        }
    } else {
        format!("{}", opts.driver.bin.display())
    };
    report::write(&ran.results, &out, &corpus, &about)?;
    print!("{}", report::table(&ran.results));
    Ok(ran.results.iter().all(|r| !r.failed()))
}
