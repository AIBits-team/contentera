//! The chaos suite as a test: every fault of the roadmap's exit gate once, with
//! short pauses (about 40 to 60 seconds). It starts its own PostgreSQL
//! instances and three `contentera-server` processes, so it is `#[ignore]`d and does
//! not run in the per-PR test job. Run it with
//!
//! ```text
//! cargo build -p contentera-server
//! CONTENTERA_CHAOS_SEED=1 cargo test -p contentera-chaos --test smoke -- --ignored --nocapture
//! ```
//!
//! The full scenario (10 s freeze, long outages, a random fault sequence) is the
//! binary: `cargo run -p contentera-chaos` (see `docs/resilience.md`).

use contentera_chaos::{Config, run};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts PostgreSQL and three server processes; run on demand: see docs/resilience.md"]
async fn every_fault_of_the_gate_once_with_no_violation() {
    let seed = std::env::var("CONTENTERA_CHAOS_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let report = run(Config::smoke(seed)).await.expect("the harness ran");
    let text = report.render(&format!(
        "CONTENTERA_CHAOS_SEED={seed} cargo test -p contentera-chaos --test smoke -- --ignored --nocapture"
    ));
    println!("{text}");
    assert!(report.passed(), "chaos run failed (seed {seed}):\n{text}");
}

/// The same smoke run in split mode (ADR-028): three `api` nodes under load
/// and faults, a `worker` and two `scheduler` nodes beside them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts PostgreSQL and six server processes; run on demand: see docs/resilience.md"]
async fn split_roles_survive_the_gate_faults() {
    let seed = std::env::var("CONTENTERA_CHAOS_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let mut cfg = Config::smoke(seed);
    cfg.split = true;
    let report = run(cfg).await.expect("the harness ran");
    let text = report.render(&format!(
        "CONTENTERA_CHAOS_SEED={seed} cargo test -p contentera-chaos --test smoke split -- --ignored --nocapture"
    ));
    println!("{text}");
    assert!(
        report.passed(),
        "split chaos run failed (seed {seed}):\n{text}"
    );
}
