//! The load generator: an open loop of mixed reads and writes over REST,
//! GraphQL and SOAP against random nodes.
//!
//! Open loop on purpose: a request stuck on a frozen node must not stop the
//! load on the other nodes, or the availability criterion of fault (c) would
//! measure nothing. Every row is touched by one request at a time (`busy`),
//! so its history is a sequence the ledger can reason about.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use crate::{
    api::{KEY_IN_USE, OUTCOME_LOST, Proto, Res, Row},
    ledger::{Event, Op, Outcome, State, step},
    model::{Doc, EVOLVING, FLEX, TYPED},
    rng::Rng,
    state::{Sample, Shared},
};

/// Largest number of requests in flight (a frozen node accumulates them).
const MAX_INFLIGHT: usize = 2500;
/// Share (percent) of the writes sent by the retrying client.
const RETRY_SHARE: usize = 50;
/// How long the retrying client keeps repeating one write.
const RETRY_BUDGET: Duration = Duration::from_secs(45);
/// Share (percent) of the retrying client's writes whose first attempt hangs
/// up after a few milliseconds, while the server is still working on it: a
/// lost answer after the write may have committed, the case an
/// `Idempotency-Key` exists for (and the one the negative control must fail
/// on).
const HANG_UP_SHARE: u64 = 15;

/// Whether the first attempt of the write with this key hangs up, and after
/// how long (5 to 64 ms). Derived from the key, so a seed repeats it.
fn hang_up(key: &str) -> Option<Duration> {
    // FNV-1a
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    (h % 100 < HANG_UP_SHARE).then(|| Duration::from_millis(5 + (h / 100) % 60))
}

/// How the retrying client repeats a write whose outcome it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retries {
    /// With the same `Idempotency-Key` (ADR-021): never applied twice.
    Keyed,
    /// Without a key: the negative control. A retried create can then
    /// duplicate its row and a retried update or delete can be applied twice,
    /// which the verifier must report.
    Unkeyed,
}
/// Live rows per collection above which the load prefers deleting.
const SOFT_CAP: usize = 250;

#[derive(Debug, Clone)]
struct Slot {
    coll: &'static str,
    tok: String,
    id: Option<String>,
    possible: Vec<State>,
    next_n: i64,
    busy: bool,
    /// An unknown-outcome write was made: the row is only read from now on.
    frozen: bool,
    dead: bool,
}

#[derive(Default)]
pub struct Slots(Mutex<Vec<Slot>>);

impl Slots {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Slot>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// `retry`: sent by the retrying client.
enum Job {
    Create {
        slot: usize,
        n: i64,
        retry: bool,
    },
    Update {
        slot: usize,
        id: String,
        n: i64,
        retry: bool,
    },
    Delete {
        slot: usize,
        id: String,
        retry: bool,
    },
    Get {
        slot: usize,
        id: String,
    },
    List {
        coll: &'static str,
        limit: u32,
        offset: u32,
    },
}

fn pick_coll(rng: &mut Rng) -> &'static str {
    // alpha/beta/gamma 22 % each, evolving 17 %, flex 17 %
    let r = rng.range(0, 100);
    match r {
        0..22 => TYPED[0],
        22..44 => TYPED[1],
        44..66 => TYPED[2],
        66..83 => EVOLVING,
        _ => FLEX,
    }
}

fn plan(slots: &Slots, rng: &mut Rng, prefix: &str, counter: &mut u64) -> Job {
    let coll = pick_coll(rng);
    let mut g = slots.lock();
    let live: usize = g
        .iter()
        .filter(|s| s.coll == coll && !s.dead && s.possible == [Some(s.next_n - 1)])
        .count();
    let roll = rng.range(0, 100);
    let want_create = live == 0 || (live < SOFT_CAP && roll < 30);
    let want_delete = live > SOFT_CAP && roll < 40;
    let want_list = !want_create && roll >= 85;

    if want_list {
        return Job::List {
            coll,
            limit: [10, 50, 100][rng.below(3)],
            offset: rng.range(0, 40) as u32,
        };
    }
    if !want_create {
        // find a usable slot of this collection by random probing
        let len = g.len();
        for _ in 0..24 {
            if len == 0 {
                break;
            }
            let i = rng.below(len);
            let s = &mut g[i];
            if s.coll != coll || s.busy || s.dead || s.id.is_none() {
                continue;
            }
            let id = s.id.clone().unwrap_or_default();
            if s.frozen {
                // only reads on rows with an unknown write
                s.busy = true;
                return Job::Get { slot: i, id };
            }
            s.busy = true;
            let retry = rng.below(100) < RETRY_SHARE;
            return if want_delete || roll < 40 + 5 && live > 20 {
                Job::Delete { slot: i, id, retry }
            } else if roll < 60 {
                let n = s.next_n;
                Job::Update {
                    slot: i,
                    id,
                    n,
                    retry,
                }
            } else {
                Job::Get { slot: i, id }
            };
        }
    }
    *counter += 1;
    let tok = format!("{prefix}-{:06}", *counter);
    g.push(Slot {
        coll,
        tok,
        id: None,
        possible: vec![None],
        next_n: 1,
        busy: true,
        frozen: false,
        dead: false,
    });
    Job::Create {
        slot: g.len() - 1,
        n: 1,
        retry: rng.below(100) < RETRY_SHARE,
    }
}

fn outcome_of<T>(r: &Res<T>) -> Outcome {
    match r {
        Res::Ok(_) => Outcome::Acked,
        Res::Rejected { .. } | Res::NotSent(_) => Outcome::NotApplied,
        Res::Unknown(_) => Outcome::Unknown,
    }
}

struct Ctx {
    shared: Arc<Shared>,
    slots: Arc<Slots>,
    inflight: Arc<AtomicUsize>,
    retries: Retries,
}

/// One of the three writes.
enum Write<'a> {
    Create {
        coll: &'static str,
        doc: &'a Doc,
    },
    Update {
        coll: &'static str,
        id: &'a str,
        doc: &'a Doc,
    },
    Delete {
        coll: &'static str,
        id: &'a str,
    },
}

impl Write<'_> {
    fn coll(&self) -> &'static str {
        match self {
            Write::Create { coll, .. }
            | Write::Update { coll, .. }
            | Write::Delete { coll, .. } => coll,
        }
    }

    /// Send it once; a create answers its id, the others an empty string.
    async fn send(
        &self,
        api: &crate::api::Api,
        node: usize,
        proto: Proto,
        key: Option<&str>,
    ) -> Res<String> {
        match self {
            Write::Create { coll, doc } => api.create(node, proto, coll, doc, key).await,
            Write::Update { coll, id, doc } => api
                .update(node, proto, coll, id, doc, key)
                .await
                .map(|_| String::new()),
            Write::Delete { coll, id } => api
                .delete(node, proto, coll, id, key)
                .await
                .map(|_| String::new()),
        }
    }
}

/// An answer that does not settle the write: try again.
fn unsettled<T>(r: &Res<T>) -> bool {
    match r {
        Res::Ok(_) => false,
        Res::NotSent(_) => true,
        Res::Unknown(m) => !m.contains(OUTCOME_LOST),
        Res::Rejected { status, code } => *status >= 500 || code == KEY_IN_USE,
    }
}

impl Ctx {
    // each argument is one fact about the finished request; a struct would only rename them
    #[allow(clippy::too_many_arguments)]
    fn finish_write(
        &self,
        slot: usize,
        op: Op,
        outcome: Outcome,
        detail: String,
        proto: Proto,
        node: usize,
        id: Option<String>,
    ) {
        let (coll, tok) = {
            let mut g = self.slots.lock();
            let s = &mut g[slot];
            step(&mut s.possible, op, outcome);
            match outcome {
                Outcome::Acked => {
                    if let Op::Create { .. } = op {
                        s.id = id;
                    }
                    match op {
                        Op::Delete => s.dead = true,
                        _ => s.next_n += 1,
                    }
                }
                Outcome::Unknown => {
                    s.frozen = true;
                    if matches!(op, Op::Create { .. }) {
                        // the id is unknown: nothing more can be done with it
                        s.dead = s.id.is_none();
                    }
                }
                Outcome::NotApplied => {
                    if matches!(op, Op::Create { .. }) {
                        s.dead = true;
                    }
                }
            }
            s.busy = false;
            (s.coll, s.tok.clone())
        };
        self.shared.ledger.record(Event {
            seq: 0,
            t_ms: self.shared.now_ms(),
            coll: coll.to_string(),
            tok,
            op,
            outcome,
            proto: proto.name(),
            node,
            detail,
        });
    }

    /// Send a write. The plain client sends it once; the retrying client
    /// repeats it (same protocol and body, the next node, with the same
    /// `Idempotency-Key` unless this is the negative control) while the
    /// answer does not settle it, for up to [`RETRY_BUDGET`] and not after
    /// the load has stopped. The availability sample is the first attempt's.
    #[allow(clippy::too_many_arguments)]
    async fn write(
        &self,
        w: &Write<'_>,
        first: usize,
        proto: Proto,
        retry: bool,
        key: &str,
        t_ms: u64,
        started: Instant,
    ) -> Res<String> {
        let api = self.shared.load_api();
        let stats = &self.shared.retry;
        let key_name = key;
        let key = (retry && self.retries == Retries::Keyed).then_some(key);
        if retry {
            stats.writes.fetch_add(1, Ordering::Relaxed);
        }
        let deadline = Instant::now() + RETRY_BUDGET;
        let mut node = first;
        let mut attempt = 0u32;
        let impatient = if retry { hang_up(key_name) } else { None };
        loop {
            let r = match impatient {
                Some(after) if attempt == 0 => {
                    stats.hung_up.fetch_add(1, Ordering::Relaxed);
                    let api = crate::api::Api {
                        timeout: after,
                        ..api.clone()
                    };
                    w.send(&api, node, proto, key).await
                }
                _ => w.send(api, node, proto, key).await,
            };
            if attempt == 0 {
                // A hang-up is the client's doing, not the server's.
                let error = impatient.is_none() && r.is_availability_error();
                self.sample(t_ms, node, w.coll(), true, error, started);
            }
            let again = retry
                && unsettled(&r)
                && Instant::now() < deadline
                && !self.shared.stop.load(Ordering::Relaxed);
            if !again {
                if attempt > 0 {
                    stats.retried.fetch_add(1, Ordering::Relaxed);
                    if matches!(r, Res::Ok(_)) {
                        stats.recovered.fetch_add(1, Ordering::Relaxed);
                    }
                }
                if retry && unsettled(&r) {
                    stats.gave_up.fetch_add(1, Ordering::Relaxed);
                }
                return match r {
                    // still executing elsewhere: it may yet be applied
                    Res::Rejected { status, code } if code == KEY_IN_USE => {
                        Res::Unknown(format!("HTTP {status} {code} (gave up)"))
                    }
                    other => other,
                };
            }
            attempt += 1;
            stats.attempts.fetch_add(1, Ordering::Relaxed);
            let backoff =
                Duration::from_millis(200u64 << attempt.min(4)).min(Duration::from_secs(3));
            tokio::time::sleep(backoff).await;
            node = (node + 1) % api.addrs.len();
        }
    }

    fn release(&self, slot: usize) {
        self.slots.lock()[slot].busy = false;
    }

    fn sample(
        &self,
        t_ms: u64,
        node: usize,
        coll: &'static str,
        write: bool,
        error: bool,
        started: Instant,
    ) {
        let node = if self.shared.load_via.is_some() {
            crate::state::VIA_GATEWAY
        } else {
            node
        };
        self.shared.sample(Sample {
            t_ms,
            node,
            coll,
            write,
            error,
            latency_ms: started.elapsed().as_millis() as u64,
        });
    }

    fn unexpected(
        &self,
        what: &str,
        coll: &str,
        proto: Proto,
        node: usize,
        status: u16,
        code: &str,
    ) {
        self.shared.violation(
            "unexpected_rejection",
            format!(
                "{what} on {coll} via {} on node {} answered {status} {code}",
                proto.name(),
                node + 1
            ),
        );
    }
}

async fn run_job(cx: Arc<Ctx>, job: Job, node: usize, proto: Proto) {
    let started = Instant::now();
    let t_ms = cx.shared.now_ms();
    let api = cx.shared.load_api();
    match job {
        Job::Create { slot, n, retry } => {
            let (coll, tok) = {
                let g = cx.slots.lock();
                (g[slot].coll, g[slot].tok.clone())
            };
            let doc = Doc::make(&tok, n);
            let key = format!("{tok}-create");
            let w = Write::Create { coll, doc: &doc };
            let r = cx.write(&w, node, proto, retry, &key, t_ms, started).await;
            if let Res::Rejected { status, code } = &r
                && *status < 500
            {
                cx.unexpected("create", coll, proto, node, *status, code);
            }
            let id = if let Res::Ok(id) = &r {
                Some(id.clone())
            } else {
                None
            };
            cx.finish_write(
                slot,
                Op::Create { n },
                outcome_of(&r),
                r.describe(),
                proto,
                node,
                id,
            );
        }
        Job::Update { slot, id, n, retry } => {
            let (coll, tok) = {
                let g = cx.slots.lock();
                (g[slot].coll, g[slot].tok.clone())
            };
            let doc = Doc::make(&tok, n);
            let key = format!("{tok}-update-{n}");
            let w = Write::Update {
                coll,
                id: &id,
                doc: &doc,
            };
            let r = cx.write(&w, node, proto, retry, &key, t_ms, started).await;
            if let Res::Rejected { status, code } = &r
                && *status < 500
            {
                cx.unexpected(
                    "update of an acknowledged row",
                    coll,
                    proto,
                    node,
                    *status,
                    code,
                );
            }
            cx.finish_write(
                slot,
                Op::Update { n },
                outcome_of(&r),
                r.describe(),
                proto,
                node,
                None,
            );
        }
        Job::Delete { slot, id, retry } => {
            let (coll, tok) = {
                let g = cx.slots.lock();
                (g[slot].coll, g[slot].tok.clone())
            };
            let key = format!("{tok}-delete");
            let w = Write::Delete { coll, id: &id };
            let r = cx.write(&w, node, proto, retry, &key, t_ms, started).await;
            if let Res::Rejected { status, code } = &r
                && *status < 500
            {
                cx.unexpected(
                    "delete of an acknowledged row",
                    coll,
                    proto,
                    node,
                    *status,
                    code,
                );
            }
            cx.finish_write(
                slot,
                Op::Delete,
                outcome_of(&r),
                r.describe(),
                proto,
                node,
                None,
            );
        }
        Job::Get { slot, id } => {
            let (coll, tok, possible) = {
                let g = cx.slots.lock();
                (g[slot].coll, g[slot].tok.clone(), g[slot].possible.clone())
            };
            let r = api.get(node, proto, coll, &id).await;
            cx.sample(t_ms, node, coll, false, r.is_availability_error(), started);
            match &r {
                Res::Ok(Some(row)) => check_row(
                    &cx,
                    "read",
                    coll,
                    proto,
                    node,
                    row,
                    Some((&tok, &id, &possible)),
                ),
                Res::Ok(None) => {
                    if !possible.contains(&None) {
                        cx.shared.violation(
                            "acked_write_lost",
                            format!(
                                "{coll}/{id} (tok {tok}) is acknowledged as {possible:?} but node {} answers not found via {}",
                                node + 1,
                                proto.name()
                            ),
                        );
                    }
                }
                Res::Rejected { status, code } if *status < 500 => cx.unexpected(
                    "read of an acknowledged row",
                    coll,
                    proto,
                    node,
                    *status,
                    code,
                ),
                _ => {}
            }
            cx.release(slot);
        }
        Job::List {
            coll,
            limit,
            offset,
        } => {
            let r = api.list(node, proto, coll, limit, offset).await;
            cx.sample(t_ms, node, coll, false, r.is_availability_error(), started);
            match &r {
                Res::Ok(rows) => {
                    let mut seen = std::collections::HashSet::new();
                    for row in rows {
                        check_row(&cx, "list", coll, proto, node, row, None);
                        if !seen.insert(row.id.clone()) {
                            cx.shared.violation(
                                "duplicate_in_page",
                                format!(
                                    "{coll}: id {} twice in one page via {}",
                                    row.id,
                                    proto.name()
                                ),
                            );
                        }
                    }
                }
                Res::Rejected { status, code } if *status < 500 => {
                    cx.unexpected("list", coll, proto, node, *status, code)
                }
                _ => {}
            }
        }
    }
    cx.inflight.fetch_sub(1, Ordering::Relaxed);
}

fn check_row(
    cx: &Ctx,
    how: &str,
    coll: &str,
    proto: Proto,
    node: usize,
    row: &Row,
    expect: Option<(&String, &String, &Vec<State>)>,
) {
    if !row.doc.is_intact() {
        cx.shared.violation(
            "corrupt_row",
            format!(
                "{how} of {coll}/{} via {} on node {}: {:?} is not what its token and n produce",
                row.id,
                proto.name(),
                node + 1,
                row.doc
            ),
        );
    }
    if let Some((tok, id, possible)) = expect {
        if row.doc.tok != *tok || row.id != *id {
            cx.shared.violation(
                "wrong_row",
                format!(
                    "{how} of {coll}/{id} returned {}/{} ({})",
                    row.id, row.doc.tok, tok
                ),
            );
        } else if !possible.contains(&Some(row.doc.n)) {
            cx.shared.violation(
                "stale_or_lost_write",
                format!(
                    "{how} of {coll}/{id} (tok {tok}) via {} on node {} returned n={} but only {possible:?} is possible",
                    proto.name(),
                    node + 1,
                    row.doc.n
                ),
            );
        }
    }
}

/// Run the load until `shared.stop`, then wait for the requests in flight.
/// Returns the number of requests started.
pub async fn run(
    shared: Arc<Shared>,
    retries: Retries,
    rps: u64,
    mut rng: Rng,
    prefix: String,
) -> u64 {
    let slots = Arc::new(Slots::default());
    let inflight = Arc::new(AtomicUsize::new(0));
    let cx = Arc::new(Ctx {
        shared: shared.clone(),
        slots,
        inflight: inflight.clone(),
        retries,
    });
    let nodes = shared.load_api().addrs.len();
    let mut tick = tokio::time::interval(Duration::from_micros(1_000_000 / rps.max(1)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut counter = 0u64;
    let mut started = 0u64;
    while !shared.stop.load(Ordering::Relaxed) {
        tick.tick().await;
        if inflight.load(Ordering::Relaxed) >= MAX_INFLIGHT {
            continue;
        }
        let job = plan(&cx.slots, &mut rng, &prefix, &mut counter);
        let node = rng.below(nodes);
        let proto = *rng.pick(&Proto::ALL);
        inflight.fetch_add(1, Ordering::Relaxed);
        started += 1;
        tokio::spawn(run_job(cx.clone(), job, node, proto));
    }
    // Drain: every request has a timeout, so this ends.
    let deadline = Instant::now() + shared.load_api().timeout + Duration::from_secs(10);
    while inflight.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_answers_the_retrying_client_repeats() {
        let rej = |status, code: &str| Res::<()>::Rejected {
            status,
            code: code.into(),
        };
        assert!(unsettled(&Res::<()>::Unknown("connection lost".into())));
        assert!(unsettled(&Res::<()>::NotSent("refused".into())));
        assert!(unsettled(&rej(409, KEY_IN_USE)));
        assert!(unsettled(&rej(503, "schema_busy")));
        assert!(!unsettled(&Res::Ok(())));
        assert!(!unsettled(&rej(404, "not_found")));
        assert!(!unsettled(&rej(422, "idempotency_key_reused")));
        // the server knows the first attempt ran: repeating cannot help
        assert!(!unsettled(&Res::<()>::Unknown(format!(
            "HTTP 409 {OUTCOME_LOST}"
        ))));
    }

    #[test]
    fn a_share_of_first_attempts_hangs_up_and_a_key_always_decides_the_same() {
        let keys: Vec<String> = (0..2000).map(|i| format!("t7-{i:06}-create")).collect();
        let hung = keys.iter().filter(|k| hang_up(k).is_some()).count();
        assert!((200..400).contains(&hung), "{hung} of 2000");
        for k in &keys {
            assert_eq!(hang_up(k), hang_up(k));
            if let Some(d) = hang_up(k) {
                assert!((5..65).contains(&d.as_millis()), "{d:?}");
            }
        }
    }
}
