//! Latency collection and percentiles.

use std::time::Duration;

#[derive(Default, Clone)]
pub struct Samples {
    pub micros: Vec<u32>,
    pub errors: u64,
    /// First error message seen (for the report).
    pub first_error: Option<String>,
}

impl Samples {
    pub fn ok(&mut self, d: Duration) {
        self.micros
            .push(u32::try_from(d.as_micros()).unwrap_or(u32::MAX));
    }

    pub fn err(&mut self, msg: String) {
        self.errors += 1;
        if self.first_error.is_none() {
            self.first_error = Some(msg);
        }
    }

    pub fn merge(&mut self, other: Samples) {
        self.micros.extend(other.micros);
        self.errors += other.errors;
        if self.first_error.is_none() {
            self.first_error = other.first_error;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub ops: u64,
    pub errors: u64,
    pub secs: f64,
    pub throughput: f64,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub first_error: Option<String>,
}

pub fn summarize(mut s: Samples, elapsed: Duration) -> Summary {
    s.micros.sort_unstable();
    let n = s.micros.len();
    let pct = |p: f64| -> f64 {
        if n == 0 {
            return 0.0;
        }
        let idx = ((n as f64 * p).ceil() as usize).clamp(1, n) - 1;
        f64::from(s.micros[idx]) / 1000.0
    };
    let mean = if n == 0 {
        0.0
    } else {
        s.micros.iter().map(|&m| f64::from(m)).sum::<f64>() / n as f64 / 1000.0
    };
    let secs = elapsed.as_secs_f64();
    Summary {
        ops: n as u64,
        errors: s.errors,
        secs,
        throughput: if secs > 0.0 { n as f64 / secs } else { 0.0 },
        mean_ms: mean,
        p50_ms: pct(0.50),
        p95_ms: pct(0.95),
        p99_ms: pct(0.99),
        max_ms: s.micros.last().map_or(0.0, |&m| f64::from(m) / 1000.0),
        first_error: s.first_error,
    }
}
