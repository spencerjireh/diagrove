//! Runs `diagrove`: the only way the judge reaches the implementation.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Driver {
    /// The `diagrove` binary, or this judge's own binary for the stand-in.
    pub bin: PathBuf,
    /// The stand-in's seeded fault.
    pub fault: Option<String>,
    /// How long one command may take.
    pub limit: Duration,
}

pub struct Ran {
    /// The exit status; `None` when a signal ended it or it was stopped.
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
    pub elapsed: Duration,
}

impl Ran {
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

    pub fn describe(&self) -> String {
        let text = String::from_utf8_lossy(&self.stderr);
        let line: String = text
            .lines()
            .last()
            .unwrap_or("")
            .chars()
            .take(200)
            .collect();
        if line.is_empty() {
            self.ending()
        } else {
            format!("{} ({line})", self.ending())
        }
    }
}

impl Driver {
    /// `diagrove from-excalidraw <file> [-o <out.drawio>]`.
    pub fn from_excalidraw(&self, input: &Path, output: Option<&Path>) -> Result<Ran, String> {
        let mut args: Vec<OsString> = vec!["from-excalidraw".into(), input.into()];
        if let Some(o) = output {
            args.push("-o".into());
            args.push(o.into());
        }
        self.run(&args)
    }

    /// `diagrove to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]`.
    pub fn to_excalidraw(
        &self,
        input: &Path,
        page: Option<&str>,
        output: Option<&Path>,
    ) -> Result<Ran, String> {
        let mut args: Vec<OsString> = vec!["to-excalidraw".into(), input.into()];
        if let Some(p) = page {
            args.push("--page".into());
            args.push(p.into());
        }
        if let Some(o) = output {
            args.push("-o".into());
            args.push(o.into());
        }
        self.run(&args)
    }

    /// `diagrove info <file>`.
    pub fn info(&self, input: &Path) -> Result<Ran, String> {
        self.run(&["info".into(), input.into()])
    }

    /// `diagrove convert <in> -o <out>`.
    pub fn convert(&self, input: &Path, output: &Path) -> Result<Ran, String> {
        self.run(&["convert".into(), input.into(), "-o".into(), output.into()])
    }

    fn run(&self, args: &[OsString]) -> Result<Ran, String> {
        let mut command = Command::new(&self.bin);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match &self.fault {
            Some(f) => command.env(crate::standin::FAULT_ENV, f),
            None => command.env_remove(crate::standin::FAULT_ENV),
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
                    if start.elapsed() > self.limit {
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
