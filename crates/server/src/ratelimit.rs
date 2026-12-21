//! Fixed-window rate limits per bucket and key (08, "Limits"). Counters live in memory,
//! or in Valkey (or Redis) when `DIAGROVE_REDIS_URL` is set, so they survive restarts
//! and are shared by several servers (D28). Windows follow the server clock, so a test
//! clock advance also opens a new window.
//!
//! When Valkey cannot be reached or does not answer within `VALKEY_TIMEOUT`, the request
//! is counted in memory instead (fail open to per-server limits, never refused for the
//! outage itself), Valkey is left alone for `VALKEY_RETRY`, and a warning is logged at
//! most once a minute. Counts made in memory during an outage are not copied to Valkey.

use crate::config::Rate;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use time::OffsetDateTime;

/// Longest wait for Valkey on one request, connecting included.
pub const VALKEY_TIMEOUT: Duration = Duration::from_millis(250);
/// After a failure, how long requests skip Valkey before it is tried again.
pub const VALKEY_RETRY: Duration = Duration::from_secs(5);
const WARN_EVERY: Duration = Duration::from_secs(60);
const KEY_PREFIX: &str = "diagrove:rl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bucket {
    AuthStart,
    AuthCallback,
    Create,
    Save,
    Upload,
    Share,
    Export,
    Token,
    Ip,
    /// New sync sockets per user, or per IP when anonymous (fifth amendment).
    Sync,
}

impl Bucket {
    fn name(self) -> &'static str {
        match self {
            Bucket::AuthStart => "auth_start",
            Bucket::AuthCallback => "auth_callback",
            Bucket::Create => "create",
            Bucket::Save => "save",
            Bucket::Upload => "upload",
            Bucket::Share => "share",
            Bucket::Export => "export",
            Bucket::Token => "token",
            Bucket::Ip => "ip",
            Bucket::Sync => "sync",
        }
    }
}

/// The window a request falls in: its start (unix seconds) and the seconds left in it.
fn window(rate: Rate, now: OffsetDateTime) -> (i64, u64) {
    let now_s = now.unix_timestamp();
    let len = i64::from(rate.seconds);
    let start = now_s - now_s.rem_euclid(len);
    (start, (start + len - now_s).max(1) as u64)
}

/// The rate-limit key for a client address: the address for IPv4, its /64 for IPv6, so
/// one host cannot step around a per-IP limit by rotating through its prefix (DP-12 F6).
pub fn ip_key(ip: std::net::IpAddr) -> String {
    match ip {
        std::net::IpAddr::V4(v4) => v4.to_string(),
        std::net::IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                let net = std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0);
                format!("{net}/64")
            }
        },
    }
}

/// A counter: (window start, count, window length in seconds).
type Window = (i64, u32, i64);

/// Counters by bucket and key.
#[derive(Default)]
struct Local {
    windows: Mutex<HashMap<(Bucket, String), Window>>,
}

impl Local {
    fn check(&self, bucket: Bucket, key: &str, rate: Rate, now: OffsetDateTime) -> Result<(), u64> {
        let (start, left) = window(rate, now);
        let mut map = self.windows.lock().expect("rate limiter lock");
        if map.len() > 100_000 {
            // Only windows that have ended go, whatever their bucket (DP-12 F6).
            let now_s = now.unix_timestamp();
            map.retain(|_, (s, _, len)| *s + *len > now_s);
        }
        let len = i64::from(rate.seconds);
        let entry = map
            .entry((bucket, key.to_string()))
            .or_insert((start, 0, len));
        if entry.0 != start {
            *entry = (start, 0, len);
        }
        if entry.1 >= rate.count {
            return Err(left);
        }
        entry.1 += 1;
        Ok(())
    }
}

/// Counts one request in the window's key and sets the key to expire with the window.
const INCR_SCRIPT: &str = r"
local n = redis.call('INCR', KEYS[1])
if n == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
return n
";

struct Valkey {
    client: redis::Client,
    conn: Mutex<Option<redis::aio::MultiplexedConnection>>,
    script: redis::Script,
    /// Valkey is skipped until then after a failure.
    down_until: Mutex<Option<Instant>>,
    last_warning: Mutex<Option<Instant>>,
}

impl Valkey {
    async fn connection(&self) -> redis::RedisResult<redis::aio::MultiplexedConnection> {
        if let Some(c) = self.conn.lock().expect("valkey lock").clone() {
            return Ok(c);
        }
        let c = self.client.get_multiplexed_async_connection().await?;
        *self.conn.lock().expect("valkey lock") = Some(c.clone());
        Ok(c)
    }

    async fn incr(&self, key: &str, expire: u64) -> Result<u64, String> {
        let run = async {
            let mut c = self.connection().await?;
            self.script
                .key(key)
                .arg(expire)
                .invoke_async::<u64>(&mut c)
                .await
        };
        match tokio::time::timeout(VALKEY_TIMEOUT, run).await {
            Ok(Ok(n)) => Ok(n),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!(
                "no answer within {} ms",
                VALKEY_TIMEOUT.as_millis()
            )),
        }
    }

    fn available(&self) -> bool {
        let mut d = self.down_until.lock().expect("valkey lock");
        match *d {
            Some(t) if Instant::now() < t => false,
            Some(_) => {
                *d = None;
                true
            }
            None => true,
        }
    }

    fn failed(&self, why: &str) {
        *self.conn.lock().expect("valkey lock") = None;
        let now = Instant::now();
        *self.down_until.lock().expect("valkey lock") = Some(now + VALKEY_RETRY);
        let mut w = self.last_warning.lock().expect("valkey lock");
        if w.is_none_or(|t| now.duration_since(t) >= WARN_EVERY) {
            *w = Some(now);
            tracing::warn!(
                error = %why,
                "rate-limit counters: Valkey unavailable, counting in memory for now"
            );
        }
    }
}

/// Where counters are kept, for logs and tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterStore {
    Memory,
    Valkey,
}

#[derive(Default)]
pub struct RateLimiter {
    local: Local,
    valkey: Option<Valkey>,
}

impl RateLimiter {
    /// In-memory counters only.
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Counters in Valkey at `url` (`redis://[:password@]host[:port][/db]`). Connects
    /// lazily, so a Valkey that is down at start does not stop the server.
    pub fn with_valkey(url: &str) -> Result<Self, String> {
        let client = redis::Client::open(url).map_err(|e| format!("DIAGROVE_REDIS_URL: {e}"))?;
        Ok(RateLimiter {
            local: Local::default(),
            valkey: Some(Valkey {
                client,
                conn: Mutex::new(None),
                script: redis::Script::new(INCR_SCRIPT),
                down_until: Mutex::new(None),
                last_warning: Mutex::new(None),
            }),
        })
    }

    pub fn configured(&self) -> CounterStore {
        if self.valkey.is_some() {
            CounterStore::Valkey
        } else {
            CounterStore::Memory
        }
    }

    /// Counts one request; `Err(retry_after_seconds)` when over the limit.
    pub async fn check(
        &self,
        bucket: Bucket,
        key: &str,
        rate: Rate,
        now: OffsetDateTime,
    ) -> Result<(), u64> {
        self.check_where(bucket, key, rate, now).await.0
    }

    /// As `check`, also saying where the request was counted.
    pub async fn check_where(
        &self,
        bucket: Bucket,
        key: &str,
        rate: Rate,
        now: OffsetDateTime,
    ) -> (Result<(), u64>, CounterStore) {
        if let Some(v) = &self.valkey {
            if v.available() {
                let (start, left) = window(rate, now);
                let k = format!("{KEY_PREFIX}:{}:{start}:{key}", bucket.name());
                // Expire with the window by the real clock, plus a little slack.
                match v.incr(&k, u64::from(rate.seconds) + 5).await {
                    Ok(n) => {
                        let r = if n > u64::from(rate.count) {
                            Err(left)
                        } else {
                            Ok(())
                        };
                        return (r, CounterStore::Valkey);
                    }
                    Err(why) => v.failed(&why),
                }
            }
        }
        (
            self.local.check(bucket, key, rate, now),
            CounterStore::Memory,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn limits_and_resets() {
        let l = RateLimiter::in_memory();
        let rate = Rate {
            count: 2,
            seconds: 60,
        };
        let t = time::macros::datetime!(2026-01-01 0:00:10 UTC);
        assert!(l.check(Bucket::Save, "u", rate, t).await.is_ok());
        assert!(l.check(Bucket::Save, "u", rate, t).await.is_ok());
        assert_eq!(l.check(Bucket::Save, "u", rate, t).await, Err(50));
        assert!(l.check(Bucket::Save, "v", rate, t).await.is_ok());
        assert!(l.check(Bucket::Create, "u", rate, t).await.is_ok());
        let later = t + time::Duration::seconds(60);
        assert!(l.check(Bucket::Save, "u", rate, later).await.is_ok());
    }

    #[tokio::test]
    async fn eviction_keeps_live_windows_of_other_buckets() {
        let l = RateLimiter::in_memory();
        let hour = Rate {
            count: 1,
            seconds: 3600,
        };
        let minute = Rate {
            count: 1_000_000,
            seconds: 60,
        };
        let t = time::macros::datetime!(2026-01-01 0:00:10 UTC);
        assert!(l.check(Bucket::AuthStart, "victim", hour, t).await.is_ok());
        // Fill the map past its bound with another bucket's keys.
        for i in 0..100_001 {
            l.check(Bucket::Ip, &format!("k{i}"), minute, t)
                .await
                .unwrap();
        }
        let later = t + time::Duration::seconds(120);
        l.check(Bucket::Ip, "trigger", minute, later).await.unwrap();
        // The sign-in counter of the hour still holds; the ended minute windows went.
        assert!(l
            .check(Bucket::AuthStart, "victim", hour, later)
            .await
            .is_err());
        assert!(l.local.windows.lock().unwrap().len() < 10);
    }

    #[test]
    fn ipv6_keys_by_prefix() {
        let k = |s: &str| ip_key(s.parse().unwrap());
        assert_eq!(k("198.51.100.7"), "198.51.100.7");
        assert_eq!(k("2001:db8:1:2:aaaa::1"), k("2001:db8:1:2:ffff::9"));
        assert_ne!(k("2001:db8:1:2::1"), k("2001:db8:1:3::1"));
        assert_eq!(k("2001:db8:1:2::1"), "2001:db8:1:2::/64");
        assert_eq!(k("::ffff:198.51.100.7"), "198.51.100.7");
    }

    #[tokio::test]
    async fn unreachable_valkey_falls_back_to_memory() {
        // Port 1 on loopback: refused at once.
        let l = RateLimiter::with_valkey("redis://127.0.0.1:1/0").unwrap();
        assert_eq!(l.configured(), CounterStore::Valkey);
        let rate = Rate {
            count: 1,
            seconds: 60,
        };
        let t = time::macros::datetime!(2026-01-01 0:00:10 UTC);
        let (r, at) = l.check_where(Bucket::Ip, "a", rate, t).await;
        assert_eq!((r, at), (Ok(()), CounterStore::Memory));
        // Still limited, in memory, and Valkey is not retried at once.
        let started = Instant::now();
        let (r, at) = l.check_where(Bucket::Ip, "a", rate, t).await;
        assert_eq!((r, at), (Err(50), CounterStore::Memory));
        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn silent_valkey_times_out_to_memory() {
        // Accepts connections and never answers.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((s, _)) = listener.accept().await {
                held.push(s);
            }
        });
        let l = RateLimiter::with_valkey(&format!("redis://127.0.0.1:{port}/0")).unwrap();
        let rate = Rate {
            count: 5,
            seconds: 60,
        };
        let t = time::macros::datetime!(2026-01-01 0:00:10 UTC);
        let started = Instant::now();
        let (r, at) = l.check_where(Bucket::Save, "u", rate, t).await;
        assert_eq!((r, at), (Ok(()), CounterStore::Memory));
        let took = started.elapsed();
        assert!(
            took >= VALKEY_TIMEOUT && took < VALKEY_TIMEOUT * 4,
            "{took:?}"
        );
    }

    #[test]
    fn bad_url_is_refused() {
        assert!(RateLimiter::with_valkey("http://x").is_err());
    }
}
