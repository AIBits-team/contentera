//! The `/omni` routes in the OpenAPI document (docs/omni.md has the prose).

use serde_json::{Map, Value, json};

use super::{error_response, json_content};

/// Add the omnichannel publishing paths. Bodies and results are described in
/// words: the engine's types are documented in `docs/omni.md`.
pub(super) fn omni_paths(paths: &mut Map<String, Value>) {
    let obj = || json!({ "type": "object", "additionalProperties": true });
    let ok = |desc: &str| {
        json!({ "description": desc, "content": json_content(json!({
            "type": "object", "properties": { "data": obj() }, "required": ["data"],
        })) })
    };
    let list = |desc: &str| {
        json!({ "description": desc, "content": json_content(json!({
            "type": "object",
            "properties": { "data": { "type": "array", "items": obj() } },
            "required": ["data"],
        })) })
    };
    let id = json!({ "name": "id", "in": "path", "required": true,
        "schema": { "type": "string", "format": "uuid" } });
    let denied = |mut m: Map<String, Value>| {
        m.insert("401".into(), error_response("authentication required"));
        m.insert(
            "403".into(),
            error_response("the role lacks the omni permission"),
        );
        m.insert(
            "503".into(),
            error_response("omnichannel publishing is not configured (CONTENTERA_OMNI_SECRET_KEY)"),
        );
        Value::Object(m)
    };
    let resp = |pairs: Vec<(&str, Value)>| {
        denied(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    };
    let body = |desc: &str| json!({ "required": true, "description": desc, "content": json_content(obj()) });
    let bad = || ("422", error_response("invalid input"));
    let conflict = || ("409", error_response("not allowed in the current state"));
    let missing = || ("404", error_response("not found"));
    let t = |name: &str| json!([name]);

    paths.insert("/omni/clicks".into(),json!({"get":{"operationId":"omniClicks","summary":"Lifetime tracked clicks and top posts and channels","tags":t("omni"),"responses":resp(vec![("200",ok("Click counts"))])}}));
    paths.insert("/omni/c/{id}".into(),json!({"get":{"operationId":"omniClickRedirect","security":[],"summary":"Count a link visit and redirect to the approved destination","parameters":[id.clone()],"tags":t("omni"),"responses":{"302":{"description":"Approved link"},"404":error_response("Unknown tracking link")}}}));
    let range = json!([
        {"name":"from","in":"query","schema":{"type":"string","format":"date-time"},"description":"Deliveries sent at or after (default: 30 days before `to`)"},
        {"name":"to","in":"query","schema":{"type":"string","format":"date-time"},"description":"Deliveries sent before (default: now); at most 366 days after `from`"},
        {"name":"channel_id","in":"query","schema":{"type":"string","format":"uuid"}},
        {"name":"kind","in":"query","schema":{"type":"string"}},
        {"name":"source_collection","in":"query","schema":{"type":"string"}},
        {"name":"source_item","in":"query","schema":{"type":"string"}},
        {"name":"group_by","in":"query","schema":{"type":"string","enum":["day","week","channel","post","item","none"],"default":"day"}}
    ]);
    paths.insert("/omni/analytics/summary".into(),json!({"get":{"operationId":"omniAnalyticsSummary","summary":"Metric totals and rows grouped by day, week, channel, post or item (needs read on ochna_omni_analytics)","parameters":range.clone(),"tags":t("omni"),"responses":resp(vec![("200",ok("totals and rows; null = not available")),bad()])}}));
    paths.insert("/omni/analytics/export".into(),json!({"get":{"operationId":"omniAnalyticsExport","summary":"The summary rows as CSV (recorded in the activity log)","parameters":range.clone(),"tags":t("omni"),"responses":resp(vec![("200",json!({"description":"CSV","content":{"text/csv":{"schema":{"type":"string"}}}})),bad()])}}));
    paths.insert("/omni/analytics/items".into(),json!({"get":{"operationId":"omniAnalyticsItem","summary":"Everything that announced one CMS item, per channel","parameters":range,"tags":t("omni"),"responses":resp(vec![("200",ok("totals and rows per channel")),bad()])}}));
    paths.insert("/omni/analytics/channels/{id}".into(),json!({"get":{"operationId":"omniAnalyticsChannel","summary":"What a channel reports, followers over time, 30-day averages per post, reads this month","parameters":[id.clone()],"tags":t("omni"),"responses":resp(vec![("200",ok("channel analytics")),missing()])}}));
    paths.insert("/omni/posts/{id}/analytics".into(),json!({"get":{"operationId":"omniPostAnalytics","summary":"Latest metrics per delivery of a post, with history and tracked clicks","parameters":[id.clone()],"tags":t("omni"),"responses":resp(vec![("200",ok("post analytics")),missing()])}}));
    paths.insert("/omni/deliveries/{id}/metrics/refresh".into(),json!({"post":{"operationId":"omniRefreshMetrics","summary":"Read a published delivery's metrics at the next pass (publish ability; at most every 15 minutes)","parameters":[id.clone()],"tags":t("omni"),"responses":resp(vec![("202",ok("queued")),missing(),conflict(),bad()])}}));
    paths.insert(
        "/omni/status".into(),
        json!({ "get": { "operationId": "omniStatus", "summary": "Delivery counts and channels needing attention",
            "tags": t("omni"), "responses": resp(vec![("200", ok("status"))]) } }),
    );
    paths.insert(
        "/omni/integrations/test".into(),
        json!({"post":{"operationId":"omniTestIntegration","summary":"Check a custom HTTP draft by HEAD without saving or publishing",
            "tags":t("omni"),"requestBody":body("custom_http channel draft with config and credentials"),
            "responses":resp(vec![("200",ok("connected")),bad(),("502",error_response("endpoint unavailable"))])}}),
    );
    paths.insert(
        "/omni/integrations".into(),
        json!({"get":{"operationId":"omniIntegrations","summary":"Publishing integrations and default capabilities","tags":t("omni"),"responses":resp(vec![("200",ok("integration registry"))])}}),
    );
    paths.insert(
        "/omni/channels".into(),
        json!({
            "get": { "operationId": "omniListChannels", "summary": "Connected channels (never their credentials)",
                "tags": t("omni"), "responses": resp(vec![("200", list("channels"))]) },
            "post": { "operationId": "omniCreateChannel",
                "summary": "Connect a channel: kind (telegram | facebook | mastodon | linkedin | zalo | x | youtube | tiktok | custom_http), name, config, credentials (checked against the platform, stored encrypted, never returned; a credential may be {\"secret_ref\": \"namespace/name\"} to use a stored secret bound to this kind and destination)",
                "tags": t("omni"), "requestBody": body("kind, name, config, credentials, rate_per_minute?, burst?"),
                "responses": resp(vec![("201", ok("the channel")), bad(), conflict()]) },
        }),
    );
    paths.insert(
        "/omni/channels/{id}".into(),
        json!({
            "parameters": [id.clone()],
            "get": { "operationId": "omniGetChannel", "summary": "One channel", "tags": t("omni"),
                "responses": resp(vec![("200", ok("the channel")), missing()]) },
            "patch": { "operationId": "omniUpdateChannel",
                "summary": "Rename, disable, change limits, or replace config or credentials (re-validated)",
                "tags": t("omni"), "requestBody": body("any of name, status, config, credentials, rate_per_minute, burst"),
                "responses": resp(vec![("200", ok("the channel")), missing(), bad(), conflict()]) },
            "delete": { "operationId": "omniDeleteChannel", "summary": "Remove an unused channel", "tags": t("omni"),
                "responses": resp(vec![("204", json!({ "description": "removed" })), missing(), conflict()]) },
        }),
    );
    paths.insert(
        "/omni/channels/{id}/validate".into(),
        json!({ "parameters": [id.clone()], "post": { "operationId": "omniValidateChannel",
            "summary": "Check the stored credentials against the platform now", "tags": t("omni"),
            "responses": resp(vec![("200", ok("the channel")), missing(), ("422", error_response("the platform refused the credentials")),
                ("502", error_response("the platform could not be reached"))]) } }),
    );
    paths.insert(
        "/omni/posts".into(),
        json!({
            "get": { "operationId": "omniListPosts", "summary": "Posts, newest first (filters: status, source_collection, source_item)",
                "tags": t("omni"), "responses": resp(vec![("200", list("posts"))]) },
            "post": { "operationId": "omniCreatePost",
                "summary": "Propose a post for channel_ids; it waits for approval (approve: true needs the publish ability)",
                "tags": t("omni"), "requestBody": body("body, link?, media?, channel_ids, publish_at?, title?, source_collection? + source_item?, approve?"),
                "responses": resp(vec![("201", ok("the post")), bad()]) },
        }),
    );
    paths.insert(
        "/omni/posts/{id}".into(),
        json!({
            "parameters": [id.clone()],
            "get": { "operationId": "omniGetPost", "summary": "A post with its deliveries", "tags": t("omni"),
                "responses": resp(vec![("200", ok("the post")), missing()]) },
            "patch": { "operationId": "omniUpdatePost", "summary": "Edit a post that is still pending approval", "tags": t("omni"),
                "requestBody": body("any of title, body, link, media, channel_ids, publish_at"),
                "responses": resp(vec![("200", ok("the post")), missing(), bad(), conflict()]) },
        }),
    );
    for (suffix, op, summary) in [
        (
            "approve",
            "omniApprovePost",
            "Approve (publish ability): queue one delivery per channel",
        ),
        (
            "reject",
            "omniRejectPost",
            "Reject a post that is pending approval (publish ability)",
        ),
        (
            "cancel",
            "omniCancelPost",
            "Cancel: nothing further is sent",
        ),
        (
            "schedule",
            "omniSchedulePost",
            "Set or clear publish_at (publish ability)",
        ),
    ] {
        paths.insert(
            format!("/omni/posts/{{id}}/{suffix}"),
            json!({ "parameters": [id.clone()], "post": { "operationId": op, "summary": summary, "tags": t("omni"),
                "requestBody": { "required": false, "content": json_content(obj()) },
                "responses": resp(vec![("200", ok("the post")), missing(), conflict()]) } }),
        );
    }
    paths.insert(
        "/omni/deliveries".into(),
        json!({ "get": { "operationId": "omniListDeliveries",
            "summary": "Deliveries (filters: post_id, channel_id, state)", "tags": t("omni"),
            "responses": resp(vec![("200", list("deliveries"))]) } }),
    );
    paths.insert(
        "/omni/deliveries/{id}".into(),
        json!({ "parameters": [id.clone()], "get": { "operationId": "omniGetDelivery",
            "summary": "A delivery with its attempts", "tags": t("omni"),
            "responses": resp(vec![("200", ok("the delivery")), missing()]) } }),
    );
    for (suffix, op, summary) in [
        (
            "retry",
            "omniRetryDelivery",
            "Queue a failed delivery again (publish ability; allow_duplicate when the outcome was unknown)",
        ),
        ("cancel", "omniCancelDelivery", "Cancel a queued delivery"),
        (
            "unpublish",
            "omniUnpublishDelivery",
            "Delete a sent post from its platform (publish ability)",
        ),
    ] {
        paths.insert(
            format!("/omni/deliveries/{{id}}/{suffix}"),
            json!({ "parameters": [id.clone()], "post": { "operationId": op, "summary": summary, "tags": t("omni"),
                "requestBody": { "required": false, "content": json_content(obj()) },
                "responses": resp(vec![("200", ok("the delivery")), missing(), conflict()]) } }),
        );
    }
}
