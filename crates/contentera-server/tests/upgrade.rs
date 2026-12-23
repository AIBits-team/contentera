//! Upgrading: the current server starts on a database that the oldest public
//! version wrote, and everything in it still works. See
//! `fixtures/db-2026-12-08/README.md` for where the dumps come from.

mod common;

use axum::http::StatusCode;
use common::{Client, TestDb, test_options};
use contentera_connect::schema::sync::SyncConfig;
use contentera_omni::{OmniConfig, OmniSettings, Vault, testing::MockTelegram};
use contentera_server::{Node, ServerOptions};
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

const MAIN: &str = include_str!("fixtures/db-2026-12-08/main.sql");
const FLEX: &str = include_str!("fixtures/db-2026-12-08/flex.sql");

// What the old server answered while the data was made.
const ARTICLE: &str = "3896082d-7cc4-478e-be77-cc9c1c857eed";
const DRAFT: &str = "1e857c21-9e75-4abf-8855-de4ceefdb229";
const PUBLISHED: &str = "7709e2eb-c6b2-4b43-95bf-7ac868d397b1";
const SCHEDULED: &str = "e6bd428c-298a-417b-842d-08d5b286d054";
const NOTE: &str = "3951455a-2909-41a2-a3e6-8b3359846f96";
const API_TOKEN: &str = "ochna_pat_2Ae3rIWNQ6v9Vyp61F1Vo4oFuOpAShnhQvXc5wMkFX8";
const AGENT_TOKEN: &str = "ochna_agt_mnGiUspOwi9nNeS7Gi2EpnnlpORisd5LzE2wU6Q99zU";
const PENDING_SET: &str = "687d192f-6b26-4b25-9a3d-28ce75d37ab9";
const APPLIED_SET: &str = "64e20016-9672-4dc1-9f9a-b27179e95c7f";
const CHANNEL: &str = "58d547d4-f2d5-403f-912b-7cc06dfbe6fc";
const OMNI_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
const BOT_TOKEN: &str = "123456:SECRET-telegram-bot-token";

struct Old {
    main: TestDb,
    flex: TestDb,
    telegram: MockTelegram,
}

impl Old {
    async fn restore() -> Old {
        let (main, flex) = (TestDb::create().await, TestDb::create().await);
        for (db, dump) in [(&main, MAIN), (&flex, FLEX)] {
            // A pool of its own: the dump changes session settings.
            let pool = db.pool(1).await;
            sqlx::raw_sql(AssertSqlSafe(dump.to_string()))
                .execute(&pool)
                .await
                .expect("restore the dump");
            pool.close().await;
        }
        let telegram = MockTelegram::start(BOT_TOKEN, "-1001234").await;
        Old {
            main,
            flex,
            telegram,
        }
    }

    fn options(&self) -> ServerOptions {
        let mut opts = test_options();
        opts.flex = Some(contentera_flex::FlexConfig::new(self.flex.url()));
        opts.omni = Some(OmniSettings {
            vault: Vault::new(OMNI_KEY, []).unwrap(),
            config: OmniConfig {
                allow_insecure_urls: true,
                telegram_api_base: self.telegram.base_url(),
                ..Default::default()
            },
            worker: false,
        });
        opts
    }

    async fn start(&self, name: &str) -> Node {
        self.main
            .node_opts(name, SyncConfig::default(), self.options())
            .await
    }

    async fn cleanup(self) {
        self.main.cleanup().await;
        self.flex.cleanup().await;
    }
}

async fn ok(c: &Client, uri: &str) -> Value {
    let (s, b) = c.get(uri).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {b}");
    b["data"].clone()
}

async fn post_ok(c: &Client, uri: &str, body: Value) -> Value {
    let (s, b) = c.post(uri, body).await;
    assert!(s.is_success(), "{uri}: {s} {b}");
    b["data"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_of_the_oldest_version_keeps_working() {
    let old = Old::restore().await;
    let node = old.start("n1").await;
    let admin = Client::admin(&node).await;
    let anon = Client::new(&node);

    // Content of every field type, in both kinds of storage.
    let a = ok(&admin, &format!("/items/article/{ARTICLE}")).await;
    assert_eq!(a["title"], "Ünï 'quoted' \\ text");
    assert_eq!(a["body"], "changed");
    assert_eq!(a["summary"], "added");
    assert_eq!(a["views"], 7);
    assert_eq!(a["big"].to_string().trim_matches('"'), "9007199254740993");
    assert_eq!(a["price"], "12.50");
    assert_eq!(a["featured"], true);
    assert_eq!(a["event_at"], "2026-12-01T10:00:00.000000Z");
    assert_eq!(a["meta"], json!({"a": [1, null, "x"]}));
    let n = ok(&admin, &format!("/items/note/{NOTE}")).await;
    assert_eq!((&n["title"], &n["stars"]), (&json!("flexible"), &json!(5)));

    // The workflow: who sees what, the pending version, the schedule.
    let public = ok(&anon, "/items/post").await;
    assert_eq!(public.as_array().unwrap().len(), 1, "{public}");
    assert_eq!(public[0]["title"], "live");
    assert_eq!(
        ok(&admin, &format!("/items/post/{DRAFT}")).await["status"],
        "draft"
    );
    let s = ok(&admin, &format!("/items/post/{SCHEDULED}")).await;
    assert!(
        s["publish_at"].as_str().unwrap().starts_with("2099-01-01"),
        "{s}"
    );
    let uri = format!("/items/post/{PUBLISHED}");
    post_ok(&admin, &format!("{uri}/publish"), json!({})).await;
    assert_eq!(ok(&anon, &uri).await["title"], "pending");
    let history = ok(&admin, &format!("{uri}/revisions")).await;
    assert_eq!(history.as_array().unwrap().len(), 4, "{history}");

    // People, permissions and tokens, with the prefixes of the old name.
    Client::login(&node, "editor@example.com", "another long password").await;
    let editor = admin.with_token(API_TOKEN);
    let seen = ok(&editor, "/items/article").await;
    assert_eq!(seen.as_array().unwrap().len(), 1, "the row filter: {seen}");
    assert!(seen[0].get("secret").is_none() && seen[0].get("body").is_none());
    let agent = admin.with_token(AGENT_TOKEN);
    assert_eq!(ok(&agent, "/agents/me").await["name"], "helper");

    // Change sets: the open one can be approved, the applied one undone.
    let uri = format!("/change-sets/{PENDING_SET}");
    assert_eq!(ok(&admin, &uri).await["status"], "proposed");
    post_ok(&admin, &format!("{uri}/approve"), json!({})).await;
    post_ok(
        &admin,
        &format!("/change-sets/{APPLIED_SET}/undo"),
        json!({}),
    )
    .await;
    let a = ok(&admin, &format!("/items/article/{ARTICLE}")).await;
    assert_eq!(a["views"], 8);
    assert_eq!(a["body"], "line 1\nline 2");
    assert!(a.get("summary").is_none(), "{a}");

    // The channel's credentials still decrypt: the platform accepts them.
    post_ok(
        &admin,
        &format!("/omni/channels/{CHANNEL}/validate"),
        json!({}),
    )
    .await;

    // The old collections take what was added since.
    post_ok(
        &admin,
        "/schema/collections/article/indexes",
        json!({"name": "by_views", "fields": ["views"], "confirm": true}),
    )
    .await;
    post_ok(&admin, "/items/article", json!({"title": "new"})).await;

    // A restart, and a second node, find nothing left to do.
    let second = old.start("n2").await;
    let b = ok(&Client::admin(&second).await, "/items/article").await;
    assert_eq!(b.as_array().unwrap().len(), 3, "{b}");
    drop((node, second));
    old.cleanup().await;
}
