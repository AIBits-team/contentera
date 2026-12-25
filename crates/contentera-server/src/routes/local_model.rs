//! The model of Ollama on this machine that the environment names
//! (`CONTENTERA_LOCAL_MODEL`), for the people that it names. It needs no
//! connection.

use axum::http::{HeaderMap, StatusCode};
use contentera_auth::Accountability;
use contentera_changeset::AuthorKind;

use super::change_sets::author_of;
use crate::{
    ai::{Protocol, Provider, Target, Turn},
    error::ApiError,
    state::AppState,
};

pub(super) fn configured(who: &Accountability, headers: &HeaderMap) -> Option<String> {
    if !who.app_access || !matches!(author_of(who, headers).kind, AuthorKind::User) {
        return None;
    }
    let users = std::env::var("CONTENTERA_LOCAL_MODEL_USERS").ok()?;
    let user = who.user_id.to_string();
    if !users.split(',').any(|id| id.trim() == user) {
        return None;
    }
    std::env::var("CONTENTERA_LOCAL_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty() && !s.to_lowercase().contains("cloud"))
}

pub(super) fn id(model: &str) -> String {
    format!("local/{model}")
}

pub(super) async fn ask(
    st: &AppState,
    turn: &Turn,
    model: &str,
) -> Result<(Target, reqwest::Response), ApiError> {
    let failed = || {
        ApiError::http(
            StatusCode::BAD_GATEWAY,
            "model_unavailable",
            "Local model unavailable. Check the Ollama service and model.",
        )
    };
    let to = Target {
        provider: Provider::Ollama,
        protocol: Protocol::Messages,
        address: "http://127.0.0.1:11434/v1".parse().map_err(|_| failed())?,
        key: None,
    };
    // Only one that is installed here and can use tools.
    let models = st.ai.models(&to).await.map_err(|_| failed())?;
    let named = |m: &str| m == model || m.strip_suffix(":latest") == Some(model);
    if !models.iter().any(|m| named(&m.model) && m.tools) {
        return Err(failed());
    }
    let response = st.ai.ask(&to, turn, model, None).await;
    Ok((to, response.map_err(|_| failed())?))
}
