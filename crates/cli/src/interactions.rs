//! `diagrove interactions`: runs an editor's `interact` command over the
//! interaction cases and compares its output with what real draw.io produces
//! for the same pointer and key events (docs/specs/12-evals.md, "Pointer
//! interactions against draw.io"). The checks live in
//! `diagrove_parity::interact`; this file supplies the draw.io reference
//! renderer and the command line.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use diagrove_parity::interact::{self, seeded, CommandEditor, Editor, Options, Run};

use crate::roundtrip::render_references;

pub struct Args {
    pub dir: PathBuf,
    pub editor: Option<String>,
    pub out: PathBuf,
    pub drawio: bool,
    pub reference_script: PathBuf,
    pub timeout: f64,
    pub seeded: bool,
    pub build_expected: Option<PathBuf>,
    pub check_resaved: Option<PathBuf>,
}

/// Runs the editor over the cases of `dir` and writes the reports into `out`.
pub fn measure(
    dir: &Path,
    out: &Path,
    editor: &dyn Editor,
    reference_script: Option<&Path>,
) -> Result<Run, String> {
    let cases = interact::find(dir)?;
    if cases.is_empty() {
        return Err(format!("no cases listed in {}/manifest.tsv", dir.display()));
    }
    let reference = |written: &Path| match reference_script {
        Some(script) => render_references(script, written),
        None => Ok(()),
    };
    let options = Options {
        editor,
        reference: reference_script.is_some().then_some(&reference),
    };
    let run =
        interact::run(&cases, out, &options).map_err(|e| format!("interaction run failed: {e}"))?;
    interact::write_reports(&run, out).map_err(|e| format!("cannot write reports: {e}"))?;
    Ok(run)
}

fn report(what: &str, failures: &[(String, String)]) -> ExitCode {
    for (case, why) in failures {
        println!("FAIL {case}: {why}");
    }
    println!("{what}: {} failure(s)", failures.len());
    if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Runs the seeded faulty editors and the control: the harness testing itself.
fn seeded_faults(args: &Args) -> Result<ExitCode, String> {
    let cases = interact::find(&args.dir)?;
    let failed = |e: std::io::Error| format!("seeded run failed: {e}");
    let control = seeded::control(&cases, &args.out.join("control")).map_err(failed)?;
    let rows = seeded::detect(&cases, &args.out.join("seeded")).map_err(failed)?;
    let mut text = format!(
        "Control (the expected file as output): {} of {} cases pass every check.\n\n\
         Seeded faulty editors: each must be flagged on every case it applies to.\n",
        control.clean(),
        control.cases.len()
    );
    text.push_str(&seeded::detection_table(&rows));
    print!("{text}");
    let path = args.out.join("detection.txt");
    fs::write(&path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;

    let mut clean = control.clean() == control.cases.len();
    for case in control.cases.iter().filter(|c| !c.clean()) {
        println!("over-strict    the control fails {}", case.name);
    }
    for row in &rows {
        if row.applies == 0 {
            println!("not exercised  {}: applies to no case", row.name);
            clean = false;
        }
        for case in &row.missed {
            println!("missed         {}: not flagged on {case}", row.name);
            clean = false;
        }
    }
    println!("detection table: {}", path.display());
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
    if let Some(raw) = &args.build_expected {
        let cases = interact::find(&args.dir)?;
        let failures = interact::build_expected(&cases, raw);
        if !failures.is_empty() || args.check_resaved.is_none() {
            return Ok(report("expected files built", &failures));
        }
        let resaved = args.check_resaved.as_deref().unwrap_or(raw);
        let failures = interact::check_expected(&cases, raw, resaved);
        return Ok(report("expected files checked against draw.io", &failures));
    }
    fs::create_dir_all(&args.out)
        .map_err(|e| format!("cannot create {}: {e}", args.out.display()))?;
    if args.seeded {
        return seeded_faults(args);
    }
    let timeout = Duration::from_secs_f64(args.timeout);
    let command = args.editor.as_deref().ok_or(
        "name the editor with --editor, for example --editor \"target/release/diagrove\" \
         (the harness appends `interact {in} --script {script} -o {out}`)",
    )?;
    let editor = CommandEditor::parse(command, timeout)?;
    let script = args.drawio.then_some(args.reference_script.as_path());
    let run = measure(&args.dir, &args.out, &editor, script)?;
    print!("{}", interact::to_table(&run));
    println!();
    print!("{}", interact::to_summary(&run));
    println!("report: {}", args.out.join("report.html").display());
    println!("summary: {}", args.out.join("summary.json").display());
    Ok(if run.clean() == run.cases.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
