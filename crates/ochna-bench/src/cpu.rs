//! CPU accounting from `/proc`, to tell the benchmark's own load from other
//! tenants of the machine (this runs on shared VMs) and to see which of the
//! client, the server and PostgreSQL is the bottleneck.

use std::{
    fs,
    time::{Duration, Instant},
};

/// Clock ticks per second (`getconf CLK_TCK` is 100 on Linux x86-64).
const CLK_TCK: f64 = 100.0;

/// (busy, total) jiffies of all CPUs.
fn sys_times() -> Option<(u64, u64)> {
    let s = fs::read_to_string("/proc/stat").ok()?;
    let line = s.lines().next()?;
    let v: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse().ok())
        .collect();
    if v.len() < 8 {
        return None;
    }
    let idle = v[3] + v[4];
    let total: u64 = v.iter().take(8).sum();
    Some((total - idle, total))
}

/// utime + stime (ticks) and parent pid of a process.
fn proc_stat(pid: u32) -> Option<(u64, u32)> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    // after the comm: state ppid ... utime (index 11) stime (index 12)
    let ppid: u32 = f.get(1)?.parse().ok()?;
    let ut: u64 = f.get(11)?.parse().ok()?;
    let st: u64 = f.get(12)?.parse().ok()?;
    Some((ut + st, ppid))
}

pub fn cpus() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// A snapshot of the counters.
#[derive(Clone, Copy)]
pub struct Snap {
    at: Instant,
    sys: (u64, u64),
    server: u64,
    pg: u64,
    me: u64,
}

pub struct Watch {
    pub server_pid: Option<u32>,
    pub pg_postmaster: Option<u32>,
    /// Total seconds the quiet gate may still wait in this run.
    pub wait_budget_secs: std::sync::atomic::AtomicU64,
}

impl Watch {
    pub fn snap(&self) -> Snap {
        let pg = self
            .pg_postmaster
            .map(|pm| {
                let mut t = proc_stat(pm).map_or(0, |p| p.0);
                if let Ok(rd) = fs::read_dir("/proc") {
                    for e in rd.flatten() {
                        if let Some(pid) =
                            e.file_name().to_str().and_then(|n| n.parse::<u32>().ok())
                            && let Some((ticks, ppid)) = proc_stat(pid)
                            && ppid == pm
                        {
                            t += ticks;
                        }
                    }
                }
                t
            })
            .unwrap_or(0);
        Snap {
            at: Instant::now(),
            sys: sys_times().unwrap_or((0, 1)),
            server: self.server_pid.and_then(proc_stat).map_or(0, |p| p.0),
            pg,
            me: proc_stat(std::process::id()).map_or(0, |p| p.0),
        }
    }

    /// Wait until the machine is quiet (system-wide CPU use below `max_pct`
    /// over a one second window), at most `max_wait`. `true`: it was quiet.
    pub async fn wait_quiet(&self, max_pct: f64, max_wait: Duration) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let t = Instant::now();
        let max_wait = max_wait.min(Duration::from_secs(self.wait_budget_secs.load(Relaxed)));
        let spend = |t: &Instant| {
            let used = t.elapsed().as_secs();
            let left = self.wait_budget_secs.load(Relaxed).saturating_sub(used);
            self.wait_budget_secs.store(left, Relaxed);
        };
        loop {
            let a = sys_times().unwrap_or((0, 1));
            tokio::time::sleep(Duration::from_millis(1000)).await;
            let b = sys_times().unwrap_or((0, 1));
            let busy = (b.0 - a.0) as f64 / ((b.1 - a.1).max(1)) as f64 * 100.0;
            if busy < max_pct {
                spend(&t);
                return true;
            }
            if t.elapsed() >= max_wait {
                spend(&t);
                return false;
            }
        }
    }
}

/// CPU use between two snapshots, in cores (1.0 = one CPU fully busy).
#[derive(Debug, Clone, Copy, Default)]
pub struct Usage {
    pub sys_busy_pct: f64,
    pub server_cores: f64,
    pub pg_cores: f64,
    pub bench_cores: f64,
    /// Everything else that was running: other tenants of the machine.
    pub other_cores: f64,
}

pub fn usage(a: Snap, b: Snap) -> Usage {
    let secs = b.at.duration_since(a.at).as_secs_f64().max(1e-3);
    let cores = |x: u64, y: u64| (y.saturating_sub(x)) as f64 / CLK_TCK / secs;
    let sys_busy = (b.sys.0.saturating_sub(a.sys.0)) as f64
        / ((b.sys.1.saturating_sub(a.sys.1)).max(1)) as f64;
    let server = cores(a.server, b.server);
    let pg = cores(a.pg, b.pg);
    let me = cores(a.me, b.me);
    Usage {
        sys_busy_pct: sys_busy * 100.0,
        server_cores: server,
        pg_cores: pg,
        bench_cores: me,
        other_cores: (sys_busy * cpus() as f64 - server - pg - me).max(0.0),
    }
}

/// The parent of `pid` (used to find the postmaster from a backend pid).
pub fn parent_of(pid: u32) -> Option<u32> {
    proc_stat(pid).map(|p| p.1)
}
