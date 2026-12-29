//! `diagrove`: command-line front end for rendering, inspecting and measuring.

mod apply;
mod edits;
mod export;
mod from_excalidraw;
mod interact;
mod interactions;
mod layout;
mod measure;
mod mermaid;
mod roundtrip;
mod scorecard;
mod to_excalidraw;
mod to_mermaid;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod census;
mod gate;

use clap::{Parser, Subcommand};
use diagrove_parity::Status;
use diagrove_render::PngOptions;
use diagrove_text::Fonts;

#[derive(Parser)]
#[command(
    name = "diagrove",
    version,
    about = "Render and inspect .drawio diagrams"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render one page of a .drawio file to PNG or SVG (chosen by the output extension)
    Render {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Page number, starting at 1
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// Scale factor for PNG output
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
        /// Background colour for PNG output as #RRGGBB; transparent if omitted
        #[arg(long)]
        background: Option<String>,
    },
    /// Show the pages of a .drawio file and what could not be rendered faithfully
    Info { input: PathBuf },
    /// Read a .drawio file and write it back without edits. The output holds the
    /// same pages, cells and data as the input, including everything Diagrove does
    /// not interpret
    Convert {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Page content: as in the input, inline XML, or compressed
        #[arg(long, value_enum, default_value_t = PagesArg::Keep)]
        pages: PagesArg,
        /// Whitespace between elements: as in the input, one element per line, or none
        #[arg(long, value_enum, default_value_t = LayoutArg::Keep)]
        layout: LayoutArg,
    },
    /// Compare renders of every page of every .drawio file in a directory with its
    /// reference (X.ref.png for the first page, X.pN.ref.png for page N)
    Parity {
        corpus: PathBuf,
        /// Directory for the report and images
        #[arg(long, default_value = "parity-out")]
        out: PathBuf,
        /// Gate on a known-failures list: succeed when exactly the pages listed
        /// for this tier fail, and fail on any other failure or on a listed page
        /// that passes
        #[arg(long)]
        known_failures: Option<PathBuf>,
        /// With --known-failures: rewrite this tier's entries from this run
        #[arg(long, requires = "known_failures")]
        update_known_failures: bool,
        /// Tier name used in the known-failures list; defaults to the directory name
        #[arg(long)]
        tier: Option<String>,
    },
    /// Run every corpus tier present, compute feature coverage and write the
    /// scorecard (docs/specs/12-evals.md)
    Scorecard {
        /// Directory holding the tier directories
        #[arg(long, default_value = "corpus")]
        corpus: PathBuf,
        /// Directory holding features.tsv, census.tsv, known-failures.tsv and
        /// history.jsonl
        #[arg(long, default_value = "eval")]
        eval: PathBuf,
        /// Directory for the scorecard and the per-tier reports
        #[arg(long, default_value = "parity-out")]
        out: PathBuf,
        /// Do not append this run to the history file
        #[arg(long)]
        no_history: bool,
        /// Converter for the round-trip row, as for `roundtrip --converter`;
        /// defaults to this program's `convert` command when it has one
        #[arg(long)]
        roundtrip_converter: Option<String>,
        /// Also render the converted round-trip files with real draw.io (needs Docker)
        #[arg(long)]
        roundtrip_drawio: bool,
        /// Editor command for the edited-document row, as for `edits --editor`;
        /// defaults to this program's `apply` command when it has one
        #[arg(long)]
        edits_editor: Option<String>,
        /// Also render the edited files with real draw.io (needs Docker)
        #[arg(long)]
        edits_drawio: bool,
    },
    /// Edited-document check: run an editor command on every case of a directory
    /// (a source .drawio file and a script of operations) and compare its output
    /// with the file real draw.io produces for the same edit: the edited places
    /// must match, nothing else may change, and a script that must be refused
    /// must write nothing (docs/specs/12-evals.md, E6)
    Edits {
        dir: PathBuf,
        /// The editor command. `{in}`, `{ops}` and `{out}` stand for the source
        /// file, the operation script and the output path; without them
        /// `{in} --ops {ops} -o {out}` is appended. Defaults to this program's
        /// `apply` command when it has one
        #[arg(long)]
        editor: Option<String>,
        /// Directory for the report and the edited files
        #[arg(long, default_value = "parity-out/edits")]
        out: PathBuf,
        /// Also render every output with real draw.io and compare it with the
        /// expected file's reference render, pixel for pixel (needs Docker)
        #[arg(long)]
        drawio: bool,
        /// The script that renders references for a directory
        #[arg(long, default_value = "scripts/reference/render.sh")]
        reference_script: PathBuf,
        /// Time limit per case, in seconds
        #[arg(long, default_value_t = 60.0)]
        timeout: f64,
        /// Test the harness instead of an editor: run each seeded faulty editor
        /// and the control over the cases and print which checks flag them
        #[arg(long, conflicts_with = "editor")]
        seeded_faults: bool,
        /// Maintenance: write every NAME.expected.drawio from draw.io's saves in
        /// this directory (see scripts/reference/edit.sh)
        #[arg(long, value_name = "DIR", conflicts_with_all = ["editor", "seeded_faults"])]
        build_expected: Option<PathBuf>,
        /// Maintenance, with --build-expected: draw.io's saves of the expected
        /// files, which must equal its saves of its own results
        #[arg(long, value_name = "DIR", requires = "build_expected")]
        check_resaved: Option<PathBuf>,
    },
    /// Interaction check: run an editor's `interact` command on every case of a
    /// directory (a source .drawio file and a script of pointer and key events)
    /// and compare its output with the file real draw.io produces when the same
    /// events reach its canvas: the changed places must match, nothing else may
    /// change (docs/specs/12-evals.md, "Pointer interactions against draw.io")
    Interactions {
        dir: PathBuf,
        /// The editor. A program gets `interact {in} --script {script} -o {out}`
        /// and, for a case on another page, `--page {page}` appended; a command
        /// naming `{in}`, `{script}`, `{out}` or `{page}` is run as written
        #[arg(long)]
        editor: Option<String>,
        /// Directory for the report and the editor's outputs
        #[arg(long, default_value = "parity-out/interactions")]
        out: PathBuf,
        /// Also render every output with real draw.io and compare it with the
        /// expected file's reference render, pixel for pixel (needs Docker)
        #[arg(long)]
        drawio: bool,
        /// The script that renders references for a directory
        #[arg(long, default_value = "scripts/reference/render.sh")]
        reference_script: PathBuf,
        /// Time limit per case, in seconds
        #[arg(long, default_value_t = 60.0)]
        timeout: f64,
        /// Test the harness instead of an editor: run each seeded faulty editor
        /// and the control over the cases and print which checks flag them
        #[arg(long, conflicts_with = "editor")]
        seeded_faults: bool,
        /// Maintenance: write every NAME.expected.drawio from draw.io's saves in
        /// this directory (see scripts/reference/interact.sh)
        #[arg(long, value_name = "DIR", conflicts_with_all = ["editor", "seeded_faults"])]
        build_expected: Option<PathBuf>,
        /// Maintenance, with --build-expected: draw.io's saves of the expected
        /// files, which must equal its saves of its own results
        #[arg(long, value_name = "DIR", requires = "build_expected")]
        check_resaved: Option<PathBuf>,
    },
    /// Round-trip check: run a converter (import then export, no edits) over every
    /// .drawio file in a directory and report, per file, whether the result is
    /// semantically equal XML, renders identically in Diagrove and in real draw.io,
    /// and converts to itself (docs/specs/12-evals.md)
    Roundtrip {
        dir: PathBuf,
        /// The converter command. `{in}` and `{out}` stand for the input and output
        /// paths; without them `{in} -o {out}` is appended. Defaults to this
        /// program's `convert` command
        #[arg(long)]
        converter: Option<String>,
        /// Directory for the report and the converted files
        #[arg(long, default_value = "parity-out/roundtrip")]
        out: PathBuf,
        /// Also render every converted file with real draw.io and compare it with
        /// the original's reference render, pixel for pixel (needs Docker)
        #[arg(long)]
        drawio: bool,
        /// The script that renders references for a directory
        #[arg(long, default_value = "scripts/reference/render.sh")]
        reference_script: PathBuf,
        /// Time limit per conversion, in seconds
        #[arg(long, default_value_t = 60.0)]
        timeout: f64,
        /// Test the harness instead of a converter: apply each seeded loss and each
        /// tolerated rewrite to the files and print which checks flag it
        #[arg(long, conflicts_with = "converter")]
        seeded_losses: bool,
        /// With --seeded-losses: use at most this many files per rewrite
        #[arg(long, requires = "seeded_losses")]
        sample: Option<usize>,
    },
    /// Apply a list of edit operations to a .drawio file and write the result.
    /// The operations file is a JSON array of operations
    /// (docs/specs/03-document-model.md, "JSON form"). If an operation is refused
    /// nothing is written and the exit status is 2
    Apply {
        input: PathBuf,
        /// The operations: a file holding a JSON array
        #[arg(long)]
        ops: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Apply every operation to this page of the input (starting at 1),
        /// replacing the `page` field of each operation. Without it the `page`
        /// fields are page keys
        #[arg(long)]
        page: Option<usize>,
    },
    /// Load a .drawio file into the editor without a window, replay a script of
    /// pointer and key events through the editor's input handling and save the
    /// result (docs/specs/10-ui.md, "Scripted interaction")
    Interact {
        input: PathBuf,
        /// The events: a JSON file
        #[arg(long)]
        script: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// The ID of the page to run on; the first page without it
        #[arg(long)]
        page: Option<String>,
    },
    /// Arrange the shapes of a page and write the result
    /// (docs/specs/09-agent-api.md, "Batch", the `Layout` operation). If the layout
    /// is refused nothing is written and the exit status is 2
    Layout {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// layered, tree or grid
        #[arg(long)]
        algorithm: String,
        /// down, right, up or left
        #[arg(long, default_value = "down")]
        direction: String,
        /// Page number, starting at 1
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// The IDs of the shapes to arrange, separated by commas; they must share
        /// one parent. Without it, every top-level shape of the visible layers
        #[arg(long, value_delimiter = ',')]
        ids: Option<Vec<String>>,
        /// Least distance between shapes of one rank
        #[arg(long, default_value_t = 40.0)]
        node: f64,
        /// Least distance between ranks
        #[arg(long, default_value_t = 60.0)]
        rank: f64,
    },
    /// Print a JSON Schema for the operations file read by `apply`
    OpsSchema,
    /// Read a Mermaid source: print its structure, write it as a .drawio file, or
    /// both (docs/specs/06-mermaid.md, "Contract (M5)"). Exit status 2 when the
    /// source is refused
    Mermaid(mermaid::Args),
    /// Write a page of a .drawio file as a Mermaid flowchart source: nodes, edges,
    /// texts and containment only (docs/specs/06-mermaid.md, "Contract (M5, fourth
    /// round)"). Edges left out are named on standard error
    ToMermaid(to_mermaid::Args),
    /// Convert an Excalidraw scene (.excalidraw, or an SVG or PNG with the scene
    /// embedded) to a .drawio file; elements left out or approximated are listed on
    /// standard error
    FromExcalidraw(from_excalidraw::Args),
    /// Write a page as an Excalidraw scene (best effort); cells left out or
    /// approximated are listed on standard error
    ToExcalidraw(to_excalidraw::Args),
    /// List the built-in shape catalogue as tab-separated text (id, category,
    /// name, kind, width, height, style), or the entries a search finds, best first
    Shapes {
        /// Search words; all entries when omitted
        query: Vec<String>,
    },
    /// Write the generated corpus files into <DIR>/unit and <DIR>/feature
    CorpusGen { dir: PathBuf },
    /// Count the shapes, style keys, edge styles, perimeters and markers used by the
    /// .drawio files in a directory, as tab-separated text
    Census {
        dir: PathBuf,
        /// Write the table to this file instead of standard output
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Crash and hang gate: render every page of every .drawio file in a directory,
    /// each in its own process with a time limit, and report panics, crashes, errors
    /// and timeouts. Images are not compared
    Gate {
        dir: PathBuf,
        /// Time limit per page, in seconds
        #[arg(long, default_value_t = 20.0)]
        timeout: f64,
        /// Pages rendered at the same time; defaults to the number of CPUs
        #[arg(long)]
        jobs: Option<usize>,
        /// Write one row per page to this file as tab-separated text
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Export a page, every page or selected cells as PNG or SVG (chosen by the
    /// output extension) with draw.io's export options; with --embed the image
    /// holds a copy of the diagram and opens in draw.io and Diagrove as the diagram.
    /// The input may be a .drawio file or such an image. Flags follow draw.io's
    /// desktop command line where it has them
    Export(export::Args),
    /// Internal: renders one page for `gate`
    #[command(hide = true)]
    GateWorker { file: PathBuf, page: usize },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum PagesArg {
    Keep,
    Plain,
    Compressed,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum LayoutArg {
    Keep,
    Pretty,
    Compact,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn load(path: &Path) -> Result<diagrove_compat_drawio::Import, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    diagrove_compat_drawio::import(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn page(
    document: &diagrove_model::Document,
    number: usize,
) -> Result<&diagrove_model::Page, String> {
    let count = document.pages.len();
    if count == 0 {
        return Err("the file contains no pages".to_owned());
    }
    number
        .checked_sub(1)
        .and_then(|i| document.pages.get(i))
        .ok_or_else(|| format!("page {number} does not exist; the file has {count} page(s)"))
}

fn parse_background(value: &str) -> Result<[u8; 4], String> {
    let c = diagrove_style::Color::parse(value)
        .ok_or_else(|| format!("{value:?} is not a colour; use the form #RRGGBB"))?;
    Ok([c.r, c.g, c.b, c.a])
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Render {
            input,
            output,
            page: number,
            scale,
            background,
        } => {
            let import = load(&input)?;
            let scene = diagrove_scene::build_for_export(
                page(&import.document, number)?,
                &Fonts::bundled(),
            );
            let ext = output
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let bytes = match ext.as_str() {
                "png" => {
                    let background = background.as_deref().map(parse_background).transpose()?;
                    diagrove_render::to_png(&scene, PngOptions { scale, background })
                        .map_err(|e| e.to_string())?
                }
                "svg" => diagrove_render::to_svg(&scene).into_bytes(),
                _ => {
                    return Err(format!(
                        "output must end in .png or .svg, got {}",
                        output.display()
                    ))
                }
            };
            fs::write(&output, bytes)
                .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
            if !scene.notes.is_empty() {
                eprintln!(
                    "{} feature(s) were not rendered faithfully; run `diagrove info` for details",
                    scene.notes.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Info { input } => {
            let import = load(&input)?;
            let fonts = Fonts::bundled();
            for w in &import.warnings {
                println!("warning (page {}): {}", w.page + 1, w.message);
            }
            let keys = apply::page_keys(&import.document);
            for (i, p) in import.document.pages.iter().enumerate() {
                let scene = diagrove_scene::build(p, &fonts);
                println!(
                    "page {}: {:?}, key {:?}, {} cells, {} layers, bounds {}x{}",
                    i + 1,
                    p.name,
                    keys.get(i).map_or("", String::as_str),
                    p.elements().len(),
                    p.layers().len(),
                    scene.bounds.width,
                    scene.bounds.height
                );
                for note in &scene.notes {
                    println!("  cell {}: {}", note.element, note.message);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Convert {
            input,
            output,
            pages,
            layout,
        } => {
            use diagrove_compat_drawio::{ExportOptions, Layout, PageEncoding};
            let import = load(&input)?;
            let options = ExportOptions {
                pages: match pages {
                    PagesArg::Keep => PageEncoding::Keep,
                    PagesArg::Plain => PageEncoding::Plain,
                    PagesArg::Compressed => PageEncoding::Compressed,
                },
                layout: match layout {
                    LayoutArg::Keep => Layout::Keep,
                    LayoutArg::Pretty => Layout::Pretty,
                    LayoutArg::Compact => Layout::Compact,
                },
            };
            let text = diagrove_compat_drawio::export_with(&import.document, &options);
            fs::write(&output, text)
                .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Parity {
            corpus,
            out,
            known_failures,
            update_known_failures,
            tier,
        } => {
            if !corpus.is_dir() {
                return Err(format!("{} is not a directory", corpus.display()));
            }
            let report = measure::run_tier(&corpus, &out)?;
            for case in &report.cases {
                if case.status != Status::Pass {
                    let page = if case.pages > 1 {
                        format!(" ({:?})", case.page_name)
                    } else {
                        String::new()
                    };
                    println!(
                        "{:13} {}{}{}",
                        format!("{:?}", case.status).to_lowercase(),
                        case.name,
                        page,
                        case.reason
                            .as_deref()
                            .map(|r| format!(": {r}"))
                            .unwrap_or_default()
                    );
                }
            }
            println!(
                "{} of {} measured pages pass the strict diff; {} passed the tolerant diff; mean score {} ({} fail, {} errors, {} without a reference), from {} file(s)",
                report.count(&Status::Pass),
                report.measured(),
                report.legacy_pass(),
                report
                    .mean_score()
                    .map_or("n/a".to_owned(), |s| format!("{s:.4}")),
                report.count(&Status::Fail),
                report.count(&Status::Error),
                report.count(&Status::NoReference),
                report.files(),
            );
            let causes: Vec<_> = report
                .causes()
                .into_iter()
                .filter(|c| c.failing_pages > 0)
                .collect();
            if !causes.is_empty() {
                println!("known gaps on failing pages (pages, cells):");
                for c in causes.iter().take(12) {
                    println!("  {:3} {:5}  {}", c.failing_pages, c.cells, c.note);
                }
                if causes.len() > 12 {
                    println!("  and {} more in the report", causes.len() - 12);
                }
            }
            println!("report: {}", out.join("report.html").display());
            println!("gallery: {}", out.join("gallery.html").display());
            let clean = match &known_failures {
                Some(path) => {
                    let tier = tier.unwrap_or_else(|| measure::tier_name(&corpus));
                    let mut known = measure::read_known(path)?;
                    if update_known_failures {
                        known.replace_tier(&tier, &report);
                        fs::write(path, known.to_tsv())
                            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                        println!("wrote {}", path.display());
                    }
                    measure::report_known(&known, &tier, &report)
                }
                None => measure::failing(&report) == 0,
            };
            Ok(if clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Command::Scorecard {
            corpus,
            eval,
            out,
            no_history,
            roundtrip_converter,
            roundtrip_drawio,
            edits_editor,
            edits_drawio,
        } => scorecard::run(
            &corpus,
            &eval,
            &out,
            !no_history,
            roundtrip_converter.as_deref(),
            roundtrip_drawio,
            edits_editor.as_deref(),
            edits_drawio,
        ),
        Command::Edits {
            dir,
            editor,
            out,
            drawio,
            reference_script,
            timeout,
            seeded_faults,
            build_expected,
            check_resaved,
        } => edits::run(&edits::Args {
            dir,
            editor,
            out,
            drawio,
            reference_script,
            timeout,
            seeded: seeded_faults,
            build_expected,
            check_resaved,
        }),
        Command::Interactions {
            dir,
            editor,
            out,
            drawio,
            reference_script,
            timeout,
            seeded_faults,
            build_expected,
            check_resaved,
        } => interactions::run(&interactions::Args {
            dir,
            editor,
            out,
            drawio,
            reference_script,
            timeout,
            seeded: seeded_faults,
            build_expected,
            check_resaved,
        }),
        Command::Roundtrip {
            dir,
            converter,
            out,
            drawio,
            reference_script,
            timeout,
            seeded_losses,
            sample,
        } => roundtrip::run(&roundtrip::Args {
            dir,
            converter,
            out,
            drawio,
            reference_script,
            timeout,
            seeded: seeded_losses,
            sample,
        }),
        Command::Apply {
            input,
            ops,
            output,
            page,
        } => apply::run(&input, &ops, &output, page),
        Command::Export(args) => export::run(args),
        Command::Interact {
            input,
            script,
            output,
            page,
        } => interact::run(&input, &script, &output, page.as_deref()),
        Command::Layout {
            input,
            output,
            algorithm,
            direction,
            page,
            ids,
            node,
            rank,
        } => layout::run(&layout::Args {
            input: &input,
            output: &output,
            algorithm: &algorithm,
            direction: &direction,
            page,
            ids,
            node,
            rank,
        }),
        Command::Mermaid(args) => mermaid::run(&args),
        Command::ToMermaid(args) => to_mermaid::run(&args),
        Command::FromExcalidraw(args) => from_excalidraw::run(&args),
        Command::ToExcalidraw(args) => to_excalidraw::run(&args),
        Command::OpsSchema => {
            println!("{}", apply::schema());
            Ok(ExitCode::SUCCESS)
        }
        Command::Shapes { query } => {
            let entries: Vec<&diagrove_library::Entry> = if query.is_empty() {
                diagrove_library::catalogue().iter().collect()
            } else {
                diagrove_library::search(&query.join(" "))
            };
            for e in entries {
                println!(
                    "{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
                    e.id,
                    e.category.title(),
                    e.name,
                    e.kind(),
                    e.width,
                    e.height,
                    e.style
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::CorpusGen { dir } => {
            let tiers = [
                ("unit", diagrove_parity::corpus::unit_files()),
                ("feature", diagrove_parity::corpus::feature_files()),
            ];
            for (tier, files) in tiers {
                let tier_dir = dir.join(tier);
                fs::create_dir_all(&tier_dir)
                    .map_err(|e| format!("cannot create {}: {e}", tier_dir.display()))?;
                for (name, contents) in &files {
                    let path = tier_dir.join(format!("{name}.drawio"));
                    fs::write(&path, contents)
                        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                }
                println!("wrote {} files to {}", files.len(), tier_dir.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Census { dir, output } => {
            if !dir.is_dir() {
                return Err(format!("{} is not a directory", dir.display()));
            }
            let (table, unreadable) = census::run(&dir)?;
            let tsv = table.to_tsv();
            match &output {
                Some(path) => fs::write(path, tsv)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?,
                None => print!("{tsv}"),
            }
            eprintln!(
                "{} file(s), {} page(s), {} cell(s); {} file(s) could not be read",
                table.files, table.pages, table.cells, unreadable
            );
            Ok(ExitCode::SUCCESS)
        }
        Command::Gate {
            dir,
            timeout,
            jobs,
            output,
        } => {
            if !dir.is_dir() {
                return Err(format!("{} is not a directory", dir.display()));
            }
            if !(timeout.is_finite() && timeout > 0.0) {
                return Err("the time limit must be a positive number of seconds".to_owned());
            }
            let jobs = jobs
                .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
                .unwrap_or(1);
            let rows = gate::run(&dir, std::time::Duration::from_secs_f64(timeout), jobs)?;
            if let Some(path) = &output {
                fs::write(path, gate::to_tsv(&rows))
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            }
            use gate::Outcome;
            for r in rows.iter().filter(|r| r.outcome != Outcome::Ok) {
                let page = if r.page == 0 {
                    String::new()
                } else {
                    format!(" page {}", r.page)
                };
                println!("{:12} {}{}: {}", r.outcome.label(), r.file, page, r.detail);
            }
            let slowest = rows
                .iter()
                .filter(|r| r.outcome == Outcome::Ok)
                .max_by(|a, b| a.seconds.total_cmp(&b.seconds));
            println!(
                "{} page(s) from {} file(s): {} ok, {} panic, {} crash, {} timeout, {} error, {} import error",
                rows.iter().filter(|r| r.page > 0).count(),
                {
                    let mut files: Vec<&str> = rows.iter().map(|r| r.file.as_str()).collect();
                    files.dedup();
                    files.len()
                },
                gate::count(&rows, Outcome::Ok),
                gate::count(&rows, Outcome::Panic),
                gate::count(&rows, Outcome::Crash),
                gate::count(&rows, Outcome::Timeout),
                gate::count(&rows, Outcome::Error),
                gate::count(&rows, Outcome::ImportError),
            );
            if let Some(r) = slowest {
                println!(
                    "slowest page that finished: {} page {} ({:.2} s)",
                    r.file, r.page, r.seconds
                );
            }
            let clean = rows.iter().all(|r| r.outcome == Outcome::Ok);
            Ok(if clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Command::GateWorker { file, page } => Ok(gate::worker(&file, page)),
    }
}
