//! Runs `diagrove`: the only way the judge reaches the implementation. `mermaid` for
//! M1 to M3; `mermaid --block`, `convert`, `apply` and `export` as well for M4; `to-mermaid`
//! for M5.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Driver {
    /// The `diagrove` binary, or this judge's own binary for the stub.
    pub bin: PathBuf,
    /// The stub's seeded fault.
    pub fault: Option<String>,
}

pub struct Ran {
    /// The exit status; `None` when a signal ended it or it was killed.
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    pub elapsed: Duration,
}

impl Ran {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    /// How it ended, for a failure message.
    pub fn ending(&self) -> String {
        if self.timed_out {
            format!("no answer within {:.0} s", self.elapsed.as_secs_f64())
        } else {
            match self.status {
                Some(s) => format!("exit status {s}"),
                None => "ended by a signal (a crash)".to_owned(),
            }
        }
    }

    fn tail(&self) -> String {
        let text = self.stderr_text();
        let line = text.lines().last().unwrap_or("").trim();
        let short: String = line.chars().take(200).collect();
        if short.is_empty() {
            String::new()
        } else {
            format!(" ({short})")
        }
    }

    pub fn describe(&self) -> String {
        format!("{}{}", self.ending(), self.tail())
    }
}

impl Driver {
    pub fn mermaid(
        &self,
        input: &Path,
        structure: bool,
        output: Option<&Path>,
        timeout: Duration,
    ) -> Result<Ran, String> {
        let mut args: Vec<OsString> = vec!["mermaid".into(), input.into()];
        if structure {
            args.push("--structure".into());
        }
        if let Some(o) = output {
            args.push("-o".into());
            args.push(o.into());
        }
        self.run(&args, timeout)
    }

    /// `diagrove mermaid <file> --block -o <out.drawio>`.
    pub fn mermaid_block(
        &self,
        input: &Path,
        output: &Path,
        timeout: Duration,
    ) -> Result<Ran, String> {
        let args: Vec<OsString> = vec![
            "mermaid".into(),
            input.into(),
            "--block".into(),
            "-o".into(),
            output.into(),
        ];
        self.run(&args, timeout)
    }

    /// `diagrove convert <in> -o <out>`.
    pub fn convert(&self, input: &Path, output: &Path, timeout: Duration) -> Result<Ran, String> {
        let args: Vec<OsString> = vec!["convert".into(), input.into(), "-o".into(), output.into()];
        self.run(&args, timeout)
    }

    /// `diagrove apply <in> --ops <ops.json> -o <out> --page 1`.
    pub fn apply(
        &self,
        input: &Path,
        ops: &Path,
        output: &Path,
        timeout: Duration,
    ) -> Result<Ran, String> {
        let args: Vec<OsString> = vec![
            "apply".into(),
            input.into(),
            "--ops".into(),
            ops.into(),
            "-o".into(),
            output.into(),
            "--page".into(),
            "1".into(),
        ];
        self.run(&args, timeout)
    }

    /// `diagrove export <in> -o <out.png>`.
    pub fn export(&self, input: &Path, output: &Path, timeout: Duration) -> Result<Ran, String> {
        let args: Vec<OsString> = vec!["export".into(), input.into(), "-o".into(), output.into()];
        self.run(&args, timeout)
    }

    /// `diagrove to-mermaid <in> [--page <n>] [-o <out.mmd>]`.
    pub fn to_mermaid(
        &self,
        input: &Path,
        page: Option<&str>,
        output: Option<&Path>,
        timeout: Duration,
    ) -> Result<Ran, String> {
        let mut args: Vec<OsString> = vec!["to-mermaid".into(), input.into()];
        if let Some(p) = page {
            args.push("--page".into());
            args.push(p.into());
        }
        if let Some(o) = output {
            args.push("-o".into());
            args.push(o.into());
        }
        self.run(&args, timeout)
    }

    /// `diagrove render <file> -o <picture>`, for the report.
    pub fn render(&self, input: &Path, output: &Path) -> bool {
        let args: Vec<OsString> = vec![
            "render".into(),
            input.into(),
            "-o".into(),
            output.into(),
            "--background".into(),
            "#ffffff".into(),
        ];
        matches!(self.run(&args, Duration::from_secs(20)), Ok(r) if r.status == Some(0))
            && output.exists()
    }

    fn run(&self, args: &[OsString], timeout: Duration) -> Result<Ran, String> {
        let mut command = Command::new(&self.bin);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match &self.fault {
            Some(f) => command.env(crate::stub::FAULT_ENV, f),
            None => command.env_remove(crate::stub::FAULT_ENV),
        };
        let start = Instant::now();
        let mut child = command
            .spawn()
            .map_err(|e| format!("cannot run {}: {e}", self.bin.display()))?;
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut p) = pipe {
                    let _ = p.read_to_end(&mut buf);
                }
                buf
            })
        };
        let out = drain(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let err = drain(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let mut timed_out = false;
        let mut pause = Duration::from_micros(500);
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s.code(),
                Ok(None) => {
                    if start.elapsed() > timeout {
                        timed_out = true;
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(10));
                }
                Err(e) => return Err(format!("waiting for {}: {e}", self.bin.display())),
            }
        };
        Ok(Ran {
            status,
            stdout: out.join().unwrap_or_default(),
            stderr: err.join().unwrap_or_default(),
            timed_out,
            elapsed: start.elapsed(),
        })
    }
}
