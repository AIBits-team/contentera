//! Local contract endpoints for the five additional channels.
use super::*;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct State {
    core: Core,
    accepted: AtomicUsize,
    polls: AtomicUsize,
    poll_failure: Mutex<bool>,
}
pub struct MockPublishing {
    server: Server,
    state: Arc<State>,
}
impl MockPublishing {
    pub async fn start() -> Self {
        let state = Arc::new(State::default());
        let s = state.clone();
        let server = Server::start(move |req| {
            let s = s.clone();
            async move {
                let rec = record(req).await;
                let zalo = rec.path.contains("/oa/");
                let write = rec.method == "POST"
                    && !rec.path.ends_with("/query/")
                    && !rec.path.ends_with("/fetch/");
                respond(
                    &s.core,
                    rec,
                    write,
                    |r| {
                        let response = handle(&s, r);
                        if write && response.status().is_success() {
                            s.accepted.fetch_add(1, Ordering::SeqCst);
                        }
                        response
                    },
                    |fault| match fault {
                        Fault::RateLimit(n) if zalo => Response::builder()
                            .status(200)
                            .header("retry-after", n.to_string())
                            .body(Body::from(r#"{"error":-32}"#))
                            .unwrap(),
                        Fault::AuthExpired if zalo => json_response(200, json!({"error":-216})),
                        Fault::Reject if zalo => json_response(200, json!({"error":-210})),
                        Fault::RateLimit(n) => Response::builder()
                            .status(429)
                            .header("retry-after", n.to_string())
                            .body(Body::empty())
                            .unwrap(),
                        Fault::AuthExpired => json_response(401, json!({"error":"expired"})),
                        Fault::ServerError(n) => json_response(*n, json!({})),
                        _ => json_response(400, json!({"message":"fixture-secret"})),
                    },
                )
                .await
            }
        })
        .await;
        Self { server, state }
    }
    pub fn url(&self) -> String {
        self.server.url()
    }
    pub fn inject(&self, f: Fault) {
        self.state.core.inject(f)
    }
    pub fn accepted(&self) -> usize {
        self.state.accepted.load(Ordering::SeqCst)
    }
    pub fn fail_poll(&self) {
        *self.state.poll_failure.lock().unwrap() = true;
    }
    pub fn requests(&self) -> Vec<Recorded> {
        self.state.core.requests()
    }
}
fn handle(s: &State, r: &Recorded) -> Response {
    let b = r.json();
    let path = r.path.as_str();
    if path == "/video.mp4" && r.method == "GET" && r.header("authorization").is_none() {
        return ([(header::CONTENT_TYPE, "video/mp4")], "video-bytes").into_response();
    }
    let valid = if path.contains("/oa/") {
        r.header("access_token") == Some("fixture-secret")
    } else {
        r.header("authorization") == Some("Bearer fixture-secret")
    };
    if !valid {
        return json_response(401, json!({}));
    }
    let data = match (r.method.as_str(), path) {
        ("GET", "/v2/userinfo") => json!({"sub":"member"}),
        ("GET", "/2/users/me") => json!({"data":{"username":"editor"}}),
        ("GET", "/v2.0/oa/getoa") => json!({"error":0,"data":{"name":"OA"}}),
        ("GET", "/youtube/v3/channels")
            if r.query_map().get("mine").is_some_and(|v| v == "true") =>
        {
            json!({"items":[{"snippet":{"title":"News"}}]})
        }
        ("POST", "/v2/post/publish/creator_info/query/") => {
            json!({"error":{"code":"ok"},"data":{"creator_username":"user","privacy_level_options":["SELF_ONLY"]}})
        }
        ("POST", "/rest/posts")
            if r.header("linkedin-version") == Some("202606")
                && r.header("x-restli-protocol-version") == Some("2.0.0")
                && b["author"] == "urn:li:person:member"
                && b["commentary"].is_string()
                && b["lifecycleState"] == "PUBLISHED"
                && b["distribution"]["feedDistribution"] == "MAIN_FEED" =>
        {
            return Response::builder()
                .status(201)
                .header("x-restli-id", "urn:li:share:10")
                .body(Body::empty())
                .unwrap();
        }
        ("POST", "/2/tweets") if b["text"].is_string() => json!({"data":{"id":"20"}}),
        ("POST", "/v3.0/oa/message/cs")
            if b["recipient"]["user_id"] == "123" && b["message"]["text"].is_string() =>
        {
            json!({"error":0,"data":{"message_id":"30"}})
        }
        ("POST", "/upload/youtube/v3/videos")
            if r.query == "uploadType=multipart&part=snippet,status"
                && r.header("content-type")
                    .is_some_and(|v| v.starts_with("multipart/related; boundary=")) =>
        {
            let body = String::from_utf8_lossy(&r.body);
            if !body.contains("video/mp4\r\n\r\nvideo-bytes")
                || !body.contains(r#""privacyStatus":"private""#)
                || !body.contains(r#""title":"hello""#)
            {
                return json_response(400, json!({}));
            }
            json!({"id":"40"})
        }
        ("POST", "/v2/post/publish/video/init/")
            if b["post_info"]["privacy_level"] == "SELF_ONLY"
                && b["source_info"]["source"] == "PULL_FROM_URL"
                && b["source_info"]["video_url"]
                    .as_str()
                    .is_some_and(|v| v.ends_with("/video.mp4")) =>
        {
            s.polls.store(0, Ordering::SeqCst);
            json!({"error":{"code":"ok"},"data":{"publish_id":"50"}})
        }
        ("POST", "/v2/post/publish/status/fetch/") if b["publish_id"] == "50" => {
            if *s.poll_failure.lock().unwrap() {
                return json_response(429, json!({}));
            }
            let state = if s.polls.fetch_add(1, Ordering::SeqCst) == 0 {
                "PROCESSING_DOWNLOAD"
            } else {
                "PUBLISH_COMPLETE"
            };
            json!({"error":{"code":"ok"},"data":{"status":state}})
        }
        _ => return json_response(400, json!({})),
    };
    json_response(200, data)
}
