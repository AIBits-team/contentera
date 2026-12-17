//! What one relation batch is, decided without any timing.
//!
//! A time-window dataloader (collect keys for a millisecond, then load) splits
//! a level into several batches whenever the resolvers of that level take
//! longer than the window to run, which happens under CPU load: a level then
//! costs more than one statement, and the one-to-many cap
//! ([`crate::GraphqlOptions::max_relation_rows`]) applies to each part instead
//! of to the whole level, so the same request passes or fails depending on
//! the load of the machine.
//!
//! Here the request's execution future is wrapped in [`Driven`], which polls
//! it and starts a batch only when it is *idle*: its last poll ended without
//! any of its resolvers being woken, so every resolver that could still
//! queue a key is waiting, on a batch or on something else. At that point all
//! the keys of the round are queued, however long it took to get there. A
//! batch hands its outcomes to all its waiters in one go (inside the same
//! task), so the parents of the next level all continue before the request
//! is idle again. The batch runs inside the request's task: nothing is
//! spawned, and dropping the request drops its loads.

use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

use async_graphql::futures_util::{StreamExt, future::BoxFuture, stream::FuturesUnordered};
use tokio::sync::oneshot;

use crate::{
    backend::GqlError,
    loader::{RelKey, RelLoader, RelOutcome},
};

type Waiter = (Vec<RelKey>, oneshot::Sender<HashMap<RelKey, RelOutcome>>);

/// The per-request queue of relation keys.
pub(crate) struct Batcher {
    loader: Arc<RelLoader>,
    queue: Mutex<Vec<Waiter>>,
}

impl Batcher {
    pub(crate) fn new(loader: RelLoader) -> Arc<Batcher> {
        Arc::new(Batcher {
            loader: Arc::new(loader),
            queue: Mutex::new(Vec::new()),
        })
    }

    /// The outcome of one key, loaded with the rest of its round.
    pub(crate) async fn load_one(&self, key: RelKey) -> RelOutcome {
        let mut out = self.load_many(vec![key.clone()]).await?;
        out.remove(&key)
            .unwrap_or_else(|| Err(Arc::new(GqlError::internal("relation key not loaded"))))
    }

    /// The outcomes of these keys, loaded with the rest of their round.
    pub(crate) async fn load_many(
        &self,
        keys: Vec<RelKey>,
    ) -> Result<HashMap<RelKey, RelOutcome>, Arc<GqlError>> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let (tx, rx) = oneshot::channel();
        self.queue.lock().expect("batch queue").push((keys, tx));
        rx.await
            .map_err(|_| Arc::new(GqlError::internal("relation batch dropped")))
    }

    /// Everything queued so far as one load, or `None` when nothing is queued.
    fn take(&self) -> Option<BoxFuture<'static, ()>> {
        let waiters = std::mem::take(&mut *self.queue.lock().expect("batch queue"));
        if waiters.is_empty() {
            return None;
        }
        let loader = self.loader.clone();
        Some(Box::pin(async move {
            let mut seen = HashSet::new();
            let keys: Vec<RelKey> = waiters
                .iter()
                .flat_map(|(ks, _)| ks.iter())
                .filter(|k| seen.insert(*k))
                .cloned()
                .collect();
            let mut out = loader.load(&keys).await;
            for (ks, tx) in waiters {
                let mine = ks
                    .into_iter()
                    .filter_map(|k| out.get(&k).cloned().map(|v| (k, v)))
                    .collect();
                // A waiter that went away (its field was cancelled) needs nothing.
                let _ = tx.send(mine);
            }
            out.clear();
        }))
    }
}

/// Wakes the task and records that something inside it was woken.
struct Flagged {
    woken: Arc<AtomicBool>,
    task: Waker,
}

impl Wake for Flagged {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::SeqCst);
        self.task.wake_by_ref();
    }
}

/// A request's execution, with its relation batches (see the module docs).
pub(crate) struct Driven<'a, T> {
    inner: BoxFuture<'a, T>,
    batcher: Arc<Batcher>,
    loads: FuturesUnordered<BoxFuture<'static, ()>>,
    woken: Arc<AtomicBool>,
}

impl<'a, T> Driven<'a, T> {
    pub(crate) fn new(inner: BoxFuture<'a, T>, batcher: Arc<Batcher>) -> Self {
        Driven {
            inner,
            batcher,
            loads: FuturesUnordered::new(),
            woken: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl<T> Future for Driven<'_, T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let this = self.get_mut();
        loop {
            // A finished load has handed its outcomes to its waiters.
            while let Poll::Ready(Some(())) = this.loads.poll_next_unpin(cx) {}
            this.woken.store(false, Ordering::SeqCst);
            let waker = Waker::from(Arc::new(Flagged {
                woken: this.woken.clone(),
                task: cx.waker().clone(),
            }));
            if let Poll::Ready(out) = this.inner.as_mut().poll(&mut Context::from_waker(&waker)) {
                return Poll::Ready(out);
            }
            if this.woken.load(Ordering::SeqCst) {
                // Some resolver can go on: not idle yet. The task is woken.
                return Poll::Pending;
            }
            // Idle: every key of this round is queued.
            match this.batcher.take() {
                Some(load) => this.loads.push(load),
                None => return Poll::Pending,
            }
        }
    }
}
