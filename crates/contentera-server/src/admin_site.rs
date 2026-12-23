//! The admin app's static files (`CONTENTERA_ADMIN_DIR`), served by the binary
//! next to the API.

use std::path::Path;

use axum::{
    Router,
    extract::{OriginalUri, Request},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::Response,
};
use tower_http::services::{ServeDir, ServeFile};

/// No other site may frame the admin app (a click there acts with the
/// signed-in person's rights), and nothing in it loads plugins or moves its
/// base URL. The scripts are not restricted here: the app's start script is
/// inline.
const CSP: &str = "frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'self'";

/// The files below `dir`; any other path is the app itself (`index.html`),
/// except below `/_app`, where a missing file is `404`.
pub fn routes(dir: &Path) -> Router {
    Router::new()
        .nest_service("/_app", ServeDir::new(dir.join("_app")))
        .fallback_service(ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html"))))
        .layer(axum::middleware::from_fn(headers))
}

/// Files below `/_app/immutable` have a new name when they change, so a browser
/// may keep them. It must ask again for every other file: without a rule it may
/// keep an old `index.html`, and with it the old app, for hours after an update.
fn cache_control(path: &str, status: StatusCode) -> &'static str {
    let kept = status.is_success() || status == StatusCode::NOT_MODIFIED;
    if kept && path.starts_with("/_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

async fn headers(uri: OriginalUri, req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let cache = cache_control(uri.path(), resp.status());
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        (header::CACHE_CONTROL, cache),
    ] {
        resp.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    resp
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn the_admin_app_cannot_be_framed_and_is_never_stale() {
        let dir = std::env::temp_dir().join(format!("contentera-admin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("_app/immutable")).unwrap();
        std::fs::write(dir.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(dir.join("_app/version.json"), "{}").unwrap();
        std::fs::write(dir.join("_app/immutable/a.js"), "").unwrap();
        let forever = "public, max-age=31536000, immutable";
        for (path, status, cache) in [
            ("/", StatusCode::OK, "no-cache"),
            ("/content/post", StatusCode::OK, "no-cache"),
            ("/_app/version.json", StatusCode::OK, "no-cache"),
            ("/_app/immutable/a.js", StatusCode::OK, forever),
            ("/_app/immutable/gone.js", StatusCode::NOT_FOUND, "no-cache"),
            ("/_app/missing.js", StatusCode::NOT_FOUND, "no-cache"),
        ] {
            let req = Request::get(path).body(Body::empty()).unwrap();
            let resp = routes(&dir).oneshot(req).await.unwrap();
            assert_eq!(resp.status(), status, "{path}");
            let h = resp.headers();
            assert_eq!(h["cache-control"], cache, "{path}");
            assert_eq!(h["x-frame-options"], "DENY");
            assert_eq!(h["x-content-type-options"], "nosniff");
            let csp = h["content-security-policy"].to_str().unwrap();
            assert!(csp.contains("frame-ancestors 'none'"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
