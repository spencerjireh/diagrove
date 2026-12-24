//! `diagrove-mermaidjudge run`: the judge. `diagrove-mermaidjudge mermaid`: the
//! reference stub, with the command line of `diagrove mermaid`.

use clap::{Parser, Subcommand};
use diagrove_mermaidjudge::corpus::Corpus;
use diagrove_mermaidjudge::drive::Driver;
use diagrove_mermaidjudge::judge::{self, Options};
use diagrove_mermaidjudge::stub::fault::{Faulty, On, FAULTS};
use diagrove_mermaidjudge::{report, seeded, stub};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(about = "Judge for Mermaid support (docs/specs/12-evals.md, M1 to M3)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Judge `diagrove mermaid`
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
        /// Cases whose name contains the text, or whose group (M1, M2, M3) or area is the text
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
    /// The reference stub: `mermaid <file> [--structure] [-o out.drawio]`
    Mermaid {
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        structure: bool,
    },
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Mermaid {
            input,
            output,
            structure,
        } => {
            let fault = match std::env::var(stub::FAULT_ENV) {
                Ok(name) => match Faulty::named(&name) {
                    Some(f) => f,
                    None => {
                        eprintln!("no seeded fault {name}");
                        return ExitCode::from(1);
                    }
                },
                Err(_) => Faulty(None),
            };
            let status = stub::run(&input, structure, output.as_deref(), fault);
            ExitCode::from(status.clamp(0, 255) as u8)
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
        format!("{} mermaid", opts.driver.bin.display())
    };
    report::write(&ran.results, &out, &corpus, &about)?;
    print!("{}", report::table(&ran.results));
    Ok(ran.results.iter().all(|r| !r.failed()))
}
