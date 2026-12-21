//! A fault proxy between one client and the server (12-evals "Randomised
//! runs"): delays chunks, cuts a connection at a random byte in either
//! direction, stalls the client's side, and refuses connections during a
//! partition.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use diagrove_authjudge::http::Url;

use crate::rng::Rng;

#[derive(Clone, Copy, Debug, Default)]
pub struct Plan {
    /// Chance per chunk of a delay of up to `delay_max_ms`.
    pub delay_p: f64,
    pub delay_max_ms: u64,
    /// Chance per chunk of cutting the connection inside it.
    pub cut_p: f64,
}

struct Ctl {
    target: SocketAddr,
    plan: Mutex<Plan>,
    rng: Mutex<Rng>,
    conns: Mutex<Vec<TcpStream>>,
    stall_up: AtomicBool,
    blocked: AtomicBool,
    stop: AtomicBool,
    down_close: Mutex<Option<u16>>,
    pub cuts: AtomicUsize,
    pub delays: AtomicUsize,
}

pub struct Proxy {
    pub addr: SocketAddr,
    ctl: Arc<Ctl>,
}

impl Proxy {
    pub fn start(server: &Url) -> Result<Proxy, String> {
        Proxy::with_seed(server, Rng::fresh_seed())
    }

    pub fn with_seed(server: &Url, seed: u64) -> Result<Proxy, String> {
        use std::net::ToSocketAddrs;
        let target = (server.host.trim_matches(['[', ']']), server.port)
            .to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .ok_or("cannot resolve the server")?;
        let l = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("proxy: {e}"))?;
        let addr = l.local_addr().map_err(|e| e.to_string())?;
        let ctl = Arc::new(Ctl {
            target,
            plan: Mutex::new(Plan::default()),
            rng: Mutex::new(Rng::new(seed)),
            conns: Mutex::new(Vec::new()),
            stall_up: AtomicBool::new(false),
            blocked: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            down_close: Mutex::new(None),
            cuts: AtomicUsize::new(0),
            delays: AtomicUsize::new(0),
        });
        let c = ctl.clone();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if c.stop.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(client) = conn else { continue };
                if c.blocked.load(Ordering::SeqCst) {
                    let _ = client.shutdown(Shutdown::Both);
                    continue;
                }
                let Ok(server) = TcpStream::connect_timeout(&c.target, Duration::from_secs(5))
                else {
                    let _ = client.shutdown(Shutdown::Both);
                    continue;
                };
                let _ = client.set_nodelay(true);
                let _ = server.set_nodelay(true);
                if let (Ok(c1), Ok(s1)) = (client.try_clone(), server.try_clone()) {
                    if let Ok(mut list) = c.conns.lock() {
                        list.push(c1);
                        list.push(s1);
                    }
                }
                let (Ok(c_r), Ok(s_w), Ok(s_r), Ok(c_w)) = (
                    client.try_clone(),
                    server.try_clone(),
                    server.try_clone(),
                    client.try_clone(),
                ) else {
                    continue;
                };
                let up = c.clone();
                std::thread::spawn(move || pump(up, c_r, s_w, true));
                let down = c.clone();
                std::thread::spawn(move || pump(down, s_r, c_w, false));
            }
        });
        Ok(Proxy { addr, ctl })
    }

    pub fn set_plan(&self, p: Plan) {
        if let Ok(mut x) = self.ctl.plan.lock() {
            *x = p;
        }
    }

    /// Holds the client's bytes (the server hears nothing) while on.
    pub fn stall_upstream(&self, on: bool) {
        self.ctl.stall_up.store(on, Ordering::SeqCst);
    }

    /// A partition: cuts every connection and refuses new ones while on.
    pub fn partition(&self, on: bool) {
        self.ctl.blocked.store(on, Ordering::SeqCst);
        if on {
            self.cut_all();
        }
    }

    pub fn cut_all(&self) {
        if let Ok(mut list) = self.ctl.conns.lock() {
            for s in list.drain(..) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    pub fn cuts(&self) -> usize {
        self.ctl.cuts.load(Ordering::SeqCst)
    }

    pub fn delays(&self) -> usize {
        self.ctl.delays.load(Ordering::SeqCst)
    }

    /// The code of a close frame the server sent through the proxy.
    pub fn wait_downstream_close(&self, wait: Duration) -> Option<u16> {
        let end = Instant::now() + wait;
        while Instant::now() < end {
            if let Some(c) = self.ctl.down_close.lock().ok().and_then(|g| *g) {
                return Some(c);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.ctl.stop.store(true, Ordering::SeqCst);
        self.cut_all();
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

fn pump(ctl: Arc<Ctl>, mut from: TcpStream, mut to: TcpStream, up: bool) {
    let mut buf = vec![0u8; 16 * 1024];
    let _ = from.set_read_timeout(Some(Duration::from_millis(200)));
    let mut held: Vec<u8> = Vec::new();
    loop {
        if ctl.stop.load(Ordering::SeqCst) {
            break;
        }
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if up && !held.is_empty() && !ctl.stall_up.load(Ordering::SeqCst) {
                    if to.write_all(&held).is_err() {
                        break;
                    }
                    held.clear();
                }
                continue;
            }
            Err(_) => break,
        };
        let chunk = &buf[..n];
        if !up {
            scan_close(&ctl, chunk);
        }
        if up && ctl.stall_up.load(Ordering::SeqCst) {
            held.extend_from_slice(chunk);
            continue;
        }
        let plan = ctl.plan.lock().map(|p| *p).unwrap_or_default();
        let (cut, delay, at) = {
            let mut r = ctl.rng.lock().unwrap_or_else(|e| e.into_inner());
            let cut = plan.cut_p > 0.0 && r.chance(plan.cut_p);
            let delay = if plan.delay_p > 0.0 && r.chance(plan.delay_p) {
                Some(r.below(plan.delay_max_ms as usize + 1) as u64)
            } else {
                None
            };
            (cut, delay, r.below(n))
        };
        if let Some(ms) = delay {
            ctl.delays.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(ms));
        }
        if cut {
            ctl.cuts.fetch_add(1, Ordering::SeqCst);
            let _ = to.write_all(&chunk[..at]);
            break;
        }
        if !held.is_empty() {
            if to.write_all(&held).is_err() {
                break;
            }
            held.clear();
        }
        if to.write_all(chunk).is_err() {
            break;
        }
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

/// Finds an unmasked close frame (`0x88`, length, code) in server bytes.
fn scan_close(ctl: &Ctl, chunk: &[u8]) {
    for i in 0..chunk.len().saturating_sub(3) {
        if chunk[i] == 0x88
            && chunk[i + 1] & 0x80 == 0
            && (2..=125).contains(&(chunk[i + 1] & 0x7f))
        {
            let code = u16::from_be_bytes([chunk[i + 2], chunk[i + 3]]);
            if (1000..5000).contains(&code) {
                if let Ok(mut g) = ctl.down_close.lock() {
                    g.get_or_insert(code);
                }
                return;
            }
        }
    }
}
