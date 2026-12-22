//! The admin app's static files (`CONTENTERA_ADMIN_DIR`), served by the binary
//! next to the API.

use std::path::Path;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, header},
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
        .layer(axum::middleware::from_fn(security_headers))
}

async fn security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        resp.headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    resp
}

#[cfg(test)]
mod tests {
    use axum::{body::Body, http::StatusCode};
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn the_admin_app_cannot_be_framed() {
        let dir = std::env::temp_dir().join(format!("contentera-admin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("_app")).unwrap();
        std::fs::write(dir.join("index.html"), "<!doctype html>").unwrap();
        for (path, status) in [
            ("/", StatusCode::OK),
            ("/content/post", StatusCode::OK),
            ("/_app/missing.js", StatusCode::NOT_FOUND),
        ] {
            let req = Request::get(path).body(Body::empty()).unwrap();
            let resp = routes(&dir).oneshot(req).await.unwrap();
            assert_eq!(resp.status(), status, "{path}");
            let h = resp.headers();
            assert_eq!(h["x-frame-options"], "DENY");
            assert_eq!(h["x-content-type-options"], "nosniff");
            let csp = h["content-security-policy"].to_str().unwrap();
            assert!(csp.contains("frame-ancestors 'none'"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
