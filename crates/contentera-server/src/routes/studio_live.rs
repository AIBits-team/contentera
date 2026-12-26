//! Short-lived, per-user rendezvous for proposals. No access to stored sites.
use super::ai::person;
use crate::{
    error::ApiError,
    extract::{ApiJson, Authed},
};
use axum::{Extension, Json, http::HeaderMap};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub(super) struct Rooms(Arc<Mutex<HashMap<(Uuid, Uuid), Room>>>);
struct Room {
    expires: Instant,
    seen: Instant,
    widgets: Value,
    events: Vec<Value>,
    last: u64,
    status: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Message {
    room: Uuid,
    action: String,
    #[serde(default)]
    payload: Value,
}
pub(super) async fn relay(
    Authed(who): Authed,
    headers: HeaderMap,
    Extension(rooms): Extension<Rooms>,
    ApiJson(msg): ApiJson<Message>,
) -> Result<Json<Value>, ApiError> {
    if !person(&who, &headers) {
        return Err(ApiError::forbidden("Sign in to Studio first."));
    }
    rooms.exchange(who.user_id, msg, Instant::now()).map(Json)
}
impl Rooms {
    fn exchange(&self, user: Uuid, msg: Message, now: Instant) -> Result<Value, ApiError> {
        let invalid = || ApiError::invalid_operation("Invalid Studio message or pairing expired.");
        if msg.payload.to_string().len() > 32768 {
            return Err(invalid());
        }
        let mut rooms = self.0.lock().map_err(|_| invalid())?;
        rooms
            .retain(|_, r| r.expires > now && now.duration_since(r.seen) < Duration::from_secs(60));
        let key = (user, msg.room);
        if msg.action == "open" {
            if rooms.len() >= 128 || rooms.contains_key(&key) || !msg.payload.is_array() {
                return Err(invalid());
            }
            rooms.insert(
                key,
                Room {
                    expires: now + Duration::from_secs(900),
                    seen: now,
                    widgets: msg.payload,
                    events: vec![],
                    last: 0,
                    status: Value::Null,
                },
            );
            return Ok(json!({"paired":true}));
        }
        let room = rooms.get_mut(&key).ok_or_else(invalid)?;
        match msg.action.as_str() {
            "close" => {
                rooms.remove(&key);
                Ok(json!({"paired":false}))
            }
            "inspect" => {
                Ok(json!({"widgets":room.widgets,"status":room.status,"revision":room.last}))
            }
            "propose" => {
                if msg.payload["revision"].as_u64() != Some(room.last) || room.events.len() >= 12 {
                    return Err(invalid());
                }
                room.last += 1;
                room.events
                    .push(json!({"id":room.last,"proposal":msg.payload}));
                Ok(json!({"queued":room.last}))
            }
            "poll" => {
                let ack = msg.payload["ack"].as_u64().ok_or_else(invalid)?;
                if ack > room.last || !msg.payload["widgets"].is_array() {
                    return Err(invalid());
                }
                room.seen = now;
                room.status = msg.payload["status"].clone();
                room.widgets = msg.payload["widgets"].clone();
                room.events
                    .retain(|event| event["id"].as_u64().is_some_and(|n| n > ack));
                Ok(json!({"events":room.events}))
            }
            _ => Err(invalid()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_ordered_expiring() {
        let rooms = Rooms::default();
        let now = Instant::now();
        let id = Uuid::new_v4();
        let user = Uuid::new_v4();
        let message = |action: &str, payload| Message {
            room: id,
            action: action.into(),
            payload,
        };
        rooms
            .exchange(user, message("open", json!([])), now)
            .unwrap();
        assert!(
            rooms
                .exchange(Uuid::new_v4(), message("inspect", Value::Null), now)
                .is_err()
        );
        let edit = || message("propose", json!({"revision":0}));
        rooms.exchange(user, edit(), now).unwrap();
        assert!(rooms.exchange(user, edit(), now).is_err());
        for ack in [0, 0, 1] {
            let result = rooms
                .exchange(user, message("poll", json!({"ack":ack,"widgets":[]})), now)
                .unwrap();
            assert_eq!(result["events"].as_array().unwrap().len(), 1 - ack);
        }
        assert!(
            rooms
                .exchange(
                    user,
                    message("inspect", Value::Null),
                    now + Duration::from_secs(61)
                )
                .is_err()
        );
    }
}
