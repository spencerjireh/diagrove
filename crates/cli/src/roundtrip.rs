//! `diagrove roundtrip`: runs a converter over a directory of `.drawio` files and
//! checks that nothing was lost (docs/specs/12-evals.md, E1 and E2). The checks
//! live in `diagrove_parity::roundtrip`; this file supplies Diagrove's renderer, the
//! draw.io reference renderer and the command line.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use diagrove_parity::roundtrip::{
    self, seeded, CommandConverter, Converter, Detection, Options, Run,
};
use diagrove_text::Fonts;

use crate::measure;

/// Where the judging files are, under the corpus directory.
pub const CORPUS: &str = "judge/roundtrip";

pub struct Args {
    pub dir: PathBuf,
    pub converter: Option<String>,
    pub out: PathBuf,
    pub drawio: bool,
    pub reference_script: PathBuf,
    pub timeout: f64,
    pub seeded: bool,
    pub sample: Option<usize>,
}

/// The converter named on the command line, or this binary's own `convert`
/// subcommand when it has one. `Ok(None)` means neither.
pub fn converter(
    command: Option<&str>,
    timeout: Duration,
) -> Result<Option<CommandConverter>, String> {
    if let Some(command) = command {
        return CommandConverter::parse(command, timeout).map(Some);
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let has_convert = Command::new(&exe)
        .args(["convert", "--help"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    Ok(has_convert.then(|| {
        CommandConverter::from_args(
            vec![
                exe.to_string_lossy().into_owned(),
                "convert".to_owned(),
                "{in}".to_owned(),
                "-o".to_owned(),
                "{out}".to_owned(),
            ],
            timeout,
        )
    }))
}

fn count_references(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .map(|p| {
            if p.is_dir() {
                count_references(&p)
            } else {
                usize::from(p.to_string_lossy().ends_with(".ref.png"))
            }
        })
        .sum()
}

/// Renders references for a directory with the reference script. The export server
/// answers HTTP 500 when several sessions render at once, and the script skips
/// pages it already has, so it is rerun while it still makes progress.
pub fn render_references(script: &Path, dir: &Path) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..5 {
        let before = count_references(dir);
        let output = Command::new(script)
            .arg(dir)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", script.display()))?;
        if output.status.success() {
            return Ok(());
        }
        last = String::from_utf8_lossy(&output.stderr)
            .lines()
            .filter(|l| l.starts_with("FAIL"))
            .collect::<Vec<_>>()
            .join("; ");
        if count_references(dir) == before {
            break;
        }
    }
    Err(if last.is_empty() {
        format!("{} failed", script.display())
    } else {
        last
    })
}

fn render_pages(fonts: &Fonts, path: &Path) -> Result<Vec<Result<Vec<u8>, String>>, String> {
    measure::render_file(fonts, path)
        .map(|pages| pages.into_iter().map(|p| p.result.map(|r| r.png)).collect())
}

/// Runs the round trip over `dir` and writes the reports into `out`.
pub fn measure(
    dir: &Path,
    out: &Path,
    converter: &dyn Converter,
    reference_script: Option<&Path>,
) -> Result<Run, String> {
    let fonts = Fonts::bundled();
    let files = roundtrip::find(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    if files.is_empty() {
        return Err(format!("no .drawio files under {}", dir.display()));
    }
    let render = |path: &Path| render_pages(&fonts, path);
    let reference = |converted: &Path| match reference_script {
        Some(script) => render_references(script, converted),
        None => Ok(()),
    };
    let options = Options {
        converter,
        render: Some(&render),
        reference: reference_script.is_some().then_some(&reference),
    };
    let run = roundtrip::run(dir, &files, out, &options)
        .map_err(|e| format!("round-trip run failed: {e}"))?;
    roundtrip::write_reports(&run, out).map_err(|e| format!("cannot write reports: {e}"))?;
    Ok(run)
}

fn detection_json(losses: &[Detection], tolerated: &[Detection]) -> String {
    let rows = |rows: &[Detection]| {
        rows.iter()
            .map(|r| {
                let flags = |t: &roundtrip::Tally| format!("{{\"flagged\": {}, \"measured\": {}}}", t.fail, t.measured());
                format!(
                    "    {{\"rewrite\": \"{}\", \"files\": {}, \"xml\": {}, \"drawio\": {}, \"diagrove\": {}}}",
                    r.name,
                    r.applies,
                    flags(&r.xml),
                    flags(&r.drawio),
                    flags(&r.diagrove)
                )
            })
            .collect::<Vec<_>>()
            .join(",\n")
    };
    format!(
        "{{\n  \"losses\": [\n{}\n  ],\n  \"tolerated\": [\n{}\n  ]\n}}\n",
        rows(losses),
        rows(tolerated)
    )
}

/// Runs the seeded losses and the tolerated rewrites over `dir`: the harness
/// testing itself. Succeeds when the XML check flags every loss on every file it
/// applies to and passes every tolerated rewrite.
fn seeded_losses(args: &Args) -> Result<ExitCode, String> {
    let fonts = Fonts::bundled();
    let files = roundtrip::find(&args.dir)
        .map_err(|e| format!("cannot read {}: {e}", args.dir.display()))?;
    let render = |path: &Path| render_pages(&fonts, path);
    let reference = |converted: &Path| render_references(&args.reference_script, converted);
    let reference: Option<roundtrip::ReferenceRender<'_>> = args.drawio.then_some(&reference);
    let detect = |rewrites: &[seeded::Rewrite], sub: &str| {
        roundtrip::detect(
            &args.dir,
            &files,
            &args.out.join(sub),
            rewrites,
            args.sample,
            Some(&render),
            reference,
        )
        .map_err(|e| format!("seeded run failed: {e}"))
    };
    let losses = detect(seeded::LOSSES, "seeded")?;
    let tolerated = detect(seeded::TOLERATED, "tolerated")?;

    let mut text = String::from("Seeded losses: every one must be flagged by the xml check.\n");
    text.push_str(&roundtrip::detection_table(&losses));
    text.push_str("\nTolerated rewrites: none may be flagged by the xml check.\n");
    text.push_str(&roundtrip::detection_table(&tolerated));
    print!("{text}");
    let write = |name: &str, contents: &str| {
        let path = args.out.join(name);
        fs::write(&path, contents).map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    write("detection.txt", &text)?;
    write("detection.json", &detection_json(&losses, &tolerated))?;

    let mut clean = true;
    for row in &losses {
        if row.applies == 0 {
            println!("not exercised  {}: applies to no file", row.name);
            clean = false;
        }
        for file in &row.missed {
            println!("missed         {}: not flagged on {file}", row.name);
            clean = false;
        }
    }
    for row in &tolerated {
        if row.xml.fail > 0 {
            println!(
                "over-strict    {}: flagged on {} file(s)",
                row.name, row.xml.fail
            );
            clean = false;
        }
    }
    println!(
        "detection table: {}",
        args.out.join("detection.txt").display()
    );
    Ok(if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    if !args.dir.is_dir() {
        return Err(format!("{} is not a directory", args.dir.display()));
    }
    if !(args.timeout.is_finite() && args.timeout > 0.0) {
        return Err("the time limit must be a positive number of seconds".to_owned());
    }
    fs::create_dir_all(&args.out)
        .map_err(|e| format!("cannot create {}: {e}", args.out.display()))?;
    if args.seeded {
        return seeded_losses(args);
    }
    let timeout = Duration::from_secs_f64(args.timeout);
    let converter = converter(args.converter.as_deref(), timeout)?.ok_or(
        "this build has no `diagrove convert` command; name a converter with --converter, \
         for example --converter \"cp {in} {out}\"",
    )?;
    let script = args.drawio.then_some(args.reference_script.as_path());
    let run = measure(&args.dir, &args.out, &converter, script)?;
    print!("{}", roundtrip::to_table(&run));
    println!();
    print!("{}", roundtrip::to_summary(&run));
    println!("report: {}", args.out.join("report.html").display());
    println!("summary: {}", args.out.join("summary.json").display());
    Ok(if run.clean() == run.files.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
