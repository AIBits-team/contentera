//! One LISTEN connection per active node, shared across review screens.
use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    extract::State,
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
};
use futures_util::stream;
use sqlx::{PgPool, postgres::PgListener};
use tokio::sync::{Mutex, broadcast};
use uuid::Uuid;

use crate::{error::ApiError, extract::Authed, state::AppState};

#[derive(Default, Clone)]
pub(crate) struct Reviews(Arc<Mutex<Option<broadcast::WeakSender<Uuid>>>>);

impl Reviews {
    async fn subscribe(&self, pool: &PgPool) -> Result<broadcast::Receiver<Uuid>, ApiError> {
        let mut slot = self.0.lock().await;
        if let Some(tx) = slot.as_ref().and_then(broadcast::WeakSender::upgrade) {
            return Ok(tx.subscribe());
        }
        let mut listener = PgListener::connect_with(pool).await.map_err(unavailable)?;
        listener.listen("ochna_review").await.map_err(unavailable)?;
        let (tx, rx) = broadcast::channel(128);
        *slot = Some(tx.downgrade());
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    () = tx.closed() => break,
                    result = listener.try_recv() => {
                        // Disconnect subscribers on any notification gap. They re-read on reconnect.
                        let Ok(Some(event)) = result else { break };
                        if let Ok(id) = Uuid::parse_str(event.payload()) {
                            let _ = tx.send(id);
                        }
                    }
                }
            }
        });
        Ok(rx)
    }
}

fn unavailable(_: sqlx::Error) -> ApiError {
    ApiError::http(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "review_offline",
        "Review updates unavailable",
    )
}

pub(super) async fn events(
    Authed(who): Authed,
    State(st): State<AppState>,
) -> Result<Response, ApiError> {
    let rx = st.reviews.subscribe(st.schema.pool()).await?;
    // Limit the lifetime of an authorization snapshot, including idle connections.
    let until = tokio::time::Instant::now() + Duration::from_secs(60);
    let events = stream::unfold(
        (rx, true, st, who),
        move |(mut rx, first, st, who)| async move {
            let event = if first {
                Event::default().data("ready")
            } else {
                loop {
                    let id = tokio::time::timeout_at(until, rx.recv()).await.ok()?.ok()?;
                    let set = st.changesets.get(id).await.ok()?;
                    if st.changesets.can_view(&set, &who).await.ok()? {
                        break Event::default().data("changed");
                    }
                }
            };
            Some((Ok::<_, Infallible>(event), (rx, false, st, who)))
        },
    );
    Ok((
        [("x-accel-buffering", "no")],
        Sse::new(events).keep_alive(KeepAlive::default()),
    )
        .into_response())
}
