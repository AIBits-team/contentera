//! Signals that the copies of the server send each other through the main
//! database.

use std::time::Duration;

use contentera_query::QueryError;
use sqlx::postgres::PgListener;
use tokio::sync::{Mutex, broadcast};

use crate::{
    Database, PostgresConnector,
    remote::client::{self, Remote},
};

const RETRY: Duration = Duration::from_millis(500);
/// Every channel there is.
const CHANNELS: [&str; 4] = [
    crate::schema::NOTIFY_CHANNEL,
    crate::change_sets::REVIEW,
    crate::omni::WAKE,
    crate::accounts::roles::CHANGED,
];
/// How many signals a slow listener may be behind before it is told that it
/// missed some.
const BEHIND: usize = 256;

/// Hears channels on a connection of its own.
pub(crate) struct OpenSignals(PgListener);

#[derive(Clone)]
pub(crate) enum Heard {
    Signal {
        channel: String,
        text: String,
    },
    /// Signals may have been missed.
    Gap,
    /// The database was closed; nothing will come any more.
    Lost,
}

impl PostgresConnector {
    async fn open_signals(&self, channels: &[&str]) -> Result<OpenSignals, QueryError> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen_all(channels.iter().copied()).await?;
        Ok(OpenSignals(listener))
    }
}

impl OpenSignals {
    pub async fn hear(&mut self) -> Heard {
        loop {
            match self.0.try_recv().await {
                Ok(Some(signal)) => {
                    return Heard::Signal {
                        channel: signal.channel().to_string(),
                        text: signal.payload().to_string(),
                    };
                }
                Ok(None) => return Heard::Gap,
                Err(sqlx::Error::PoolClosed) => return Heard::Lost,
                Err(e) => {
                    tracing::warn!(error = %e, "waiting for signals failed; retrying");
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }
}

/// All channels for any number of listeners, on one connection. A service has
/// several listeners for every node that calls it; with a connection for each
/// they would use up the pool.
#[derive(Default)]
pub(crate) struct SharedSignals(Mutex<Option<broadcast::WeakSender<Heard>>>);

impl SharedSignals {
    pub async fn subscribe(&self, db: &PostgresConnector) -> Result<SharedListener, QueryError> {
        let mut shared = self.0.lock().await;
        if let Some(open) = shared.as_ref().and_then(broadcast::WeakSender::upgrade) {
            return Ok(SharedListener(open.subscribe()));
        }
        let mut signals = db.open_signals(&CHANNELS).await?;
        let (to, listener) = broadcast::channel(BEHIND);
        *shared = Some(to.downgrade());
        tokio::spawn(async move {
            loop {
                let heard = tokio::select! {
                    heard = signals.hear() => heard,
                    () = to.closed() => return,
                };
                if matches!(heard, Heard::Lost) || to.send(heard).is_err() {
                    return;
                }
            }
        });
        Ok(SharedListener(listener))
    }
}

pub(crate) struct SharedListener(broadcast::Receiver<Heard>);

impl SharedListener {
    /// The next signal of `channel`: its text, or `None` when some may have
    /// been missed. An error when nothing will come any more.
    pub async fn hear(&mut self, channel: &str) -> Result<Option<String>, ()> {
        loop {
            match self.0.recv().await {
                Ok(Heard::Signal { channel: c, text }) if c == channel => return Ok(Some(text)),
                Ok(Heard::Signal { .. }) => {}
                Ok(Heard::Gap) | Err(broadcast::error::RecvError::Lagged(_)) => return Ok(None),
                Ok(Heard::Lost) | Err(broadcast::error::RecvError::Closed) => return Err(()),
            }
        }
    }
}

/// What one channel announces.
pub struct Signals(Source);

enum Source {
    Here(OpenSignals),
    There {
        service: Remote,
        channel: String,
        stream: client::Heard,
    },
}

impl Database {
    pub(crate) async fn signals(&self, channel: &str) -> Result<Signals, QueryError> {
        Ok(Signals(match self {
            Database::Here(on) => Source::Here(on.open_signals(&[channel]).await?),
            Database::There(on) => Source::There {
                stream: on.listen(channel).await?,
                service: on.clone(),
                channel: channel.to_string(),
            },
        }))
    }
}

impl Signals {
    /// Wait for a signal and give its text. `None` when some may have been
    /// missed: the caller has to look for itself.
    pub async fn next_text(&mut self) -> Option<String> {
        match &mut self.0 {
            Source::Here(on) => match on.hear().await {
                Heard::Signal { text, .. } => Some(text),
                Heard::Gap | Heard::Lost => None,
            },
            Source::There { stream, .. } => stream.next().await?.text,
        }
    }

    /// Wait until something may have changed. False when the database was
    /// closed.
    pub async fn next(&mut self) -> bool {
        match &mut self.0 {
            Source::Here(on) => !matches!(on.hear().await, Heard::Lost),
            Source::There {
                service,
                channel,
                stream,
            } => {
                if stream.next().await.is_some() {
                    return true;
                }
                // That copy is gone. Another one hears the same.
                loop {
                    tokio::time::sleep(RETRY).await;
                    if let Ok(new) = service.listen(channel).await {
                        *stream = new;
                        return true;
                    }
                }
            }
        }
    }
}
