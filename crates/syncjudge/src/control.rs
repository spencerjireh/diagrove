//! Killing and restarting the server under test (C1, C3): the reference stub
//! in process, or a server process the judge starts from `--server-cmd`.

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use diagrove_authjudge::http::{send_within, Url};

use crate::judge::Control;
use crate::stub::Stub;

pub struct StubControl(pub Arc<Stub>);

impl Control for StubControl {
    fn kill(&self) -> Result<(), String> {
        self.0.kill();
        Ok(())
    }
    fn start(&self) -> Result<(), String> {
        self.0.start();
        Ok(())
    }
}

/// A server started with `sh -c <command>` and the environment file; its
/// output is appended to the server log. Kill is SIGKILL.
pub struct Process {
    command: String,
    env: Vec<(String, String)>,
    log: Option<PathBuf>,
    server: Url,
    child: Mutex<Option<Child>>,
}

impl Process {
    pub fn new(
        command: String,
        env: Vec<(String, String)>,
        log: Option<PathBuf>,
        server: Url,
    ) -> Process {
        Process {
            command,
            env,
            log,
            server,
            child: Mutex::new(None),
        }
    }

    fn healthy(&self) -> bool {
        send_within(
            &self.server.with_target("/healthz"),
            "GET",
            &[],
            b"",
            Duration::from_secs(2),
        )
        .is_ok_and(|r| r.status == 200)
    }
}

impl Control for Process {
    fn kill(&self) -> Result<(), String> {
        let mut g = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut c) = g.take() {
            c.kill()
                .map_err(|e| format!("cannot kill the server: {e}"))?;
            let _ = c.wait();
        }
        Ok(())
    }

    fn start(&self) -> Result<(), String> {
        let mut g = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some() {
            return Ok(());
        }
        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(&self.command).stdin(Stdio::null());
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        if let Some(p) = &self.log {
            let f = OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .map_err(|e| format!("cannot open {}: {e}", p.display()))?;
            let f2 = f.try_clone().map_err(|e| e.to_string())?;
            cmd.stdout(f).stderr(f2);
        } else {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("cannot start `{}`: {e}", self.command))?;
        *g = Some(child);
        drop(g);
        let end = Instant::now() + Duration::from_secs(90);
        while Instant::now() < end {
            if self.healthy() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("the server did not answer /healthz within 90 s of starting".into())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = Control::kill(self);
    }
}
