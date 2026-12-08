//! The closed-loop load generator: `clients` tasks, each with its own
//! keep-alive connection, send requests back to back.

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{
    data::{Rng, judge},
    http::Conn,
    scenarios::Gen,
    stats::{Samples, Summary, summarize},
};

pub struct RunOpts {
    pub clients: usize,
    pub warmup: Duration,
    pub duration: Duration,
    pub max_ops: Option<u64>,
}

pub async fn run(addr: SocketAddr, token: &str, o: &RunOpts, maker: &Gen) -> Summary {
    let start = Instant::now();
    let measure_from = start + o.warmup;
    let deadline = measure_from + o.duration;
    let issued = Arc::new(AtomicU64::new(0));
    let mut handles = Vec::new();
    for i in 0..o.clients {
        let maker = maker.clone();
        let token = token.to_string();
        let issued = issued.clone();
        let max_ops = o.max_ops;
        handles.push(tokio::spawn(async move {
            let mut conn = Conn::new(addr);
            let mut rng = Rng::new(0xBE7C + i as u64 * 7919 + start.elapsed().as_nanos() as u64);
            let mut samples = Samples::default();
            let mut last_measured = measure_from;
            loop {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                if let Some(m) = max_ops
                    && issued.fetch_add(1, Ordering::Relaxed) >= m
                {
                    break;
                }
                let req = maker(&mut rng);
                let t = Instant::now();
                let r = conn
                    .send(req.method, &req.path, req.ct, &token, &req.body)
                    .await;
                let took = t.elapsed();
                if t < measure_from {
                    continue;
                }
                match r {
                    Ok(resp) => match judge(req.proto, resp.status, &resp.body) {
                        Ok(()) => samples.ok(took),
                        Err(e) => samples.err(e),
                    },
                    Err(e) => samples.err(e),
                }
                last_measured = Instant::now();
            }
            (samples, last_measured)
        }));
    }
    let mut all = Samples::default();
    let mut end = measure_from;
    for h in handles {
        if let Ok((s, last)) = h.await {
            all.merge(s);
            end = end.max(last);
        }
    }
    // With an op cap the run ends early: use the time actually measured.
    let elapsed = if o.max_ops.is_some() {
        end.saturating_duration_since(measure_from)
            .max(Duration::from_millis(1))
    } else {
        o.duration
    };
    summarize(all, elapsed)
}
