//! Backend-free tests of the adapter: a counting mock `Backend` proves that
//! relations are batched (no N+1), that the schema is built once per schema
//! version, and that the generated SDL has the expected shape. The behaviour
//! against a real database and the permission matrix are tested in
//! `crates/contentera-server/tests/graphql.rs`.

use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;
use contentera_auth::{Accountability, Action};
use contentera_graphql::{Backend, GqlError, GraphqlOptions, GraphqlService, ReadParams, Request};
use contentera_query::{Condition, Filter, Op, Output, Record, Target};
use contentera_schema::{CollectionDef, FieldDef, FieldType, SchemaSnapshot};
use serde_json::{Value, json};
use uuid::Uuid;

fn snapshot(version: i64, extra_field: bool) -> SchemaSnapshot {
    let mut author = vec![FieldDef::new("name", FieldType::String)];
    if extra_field {
        author.push(FieldDef::new("bio", FieldType::String));
    }
    SchemaSnapshot::new(
        version,
        [
            CollectionDef::new("author", author),
            CollectionDef::new(
                "article",
                vec![
                    FieldDef::new("title", FieldType::String),
                    FieldDef::new("author_id", FieldType::Uuid),
                ],
            ),
        ],
    )
}

fn row(v: Value) -> Record {
    v.as_object().unwrap().clone()
}

struct Mock {
    snapshot: Mutex<Arc<SchemaSnapshot>>,
    authors: Vec<Uuid>,
    articles: Vec<Uuid>,
    reads: AtomicUsize,
    log: Mutex<Vec<String>>,
    /// When set, read `n` (counted from 0) sleeps `n % 4` milliseconds, so
    /// reads finish out of order and while other resolvers are running.
    latency: bool,
}

impl Mock {
    fn new(n_articles: usize) -> Arc<Self> {
        Mock::with(3, n_articles)
    }

    /// `n_authors` authors; article `i` is written by author `i % n_authors`.
    fn with(n_authors: usize, n_articles: usize) -> Arc<Self> {
        Mock::build(n_authors, n_articles, false)
    }

    /// Like [`Mock::with`], with uneven read latency.
    fn slow(n_authors: usize, n_articles: usize) -> Arc<Self> {
        Mock::build(n_authors, n_articles, true)
    }

    fn build(n_authors: usize, n_articles: usize, latency: bool) -> Arc<Self> {
        Arc::new(Mock {
            snapshot: Mutex::new(Arc::new(snapshot(1, false))),
            authors: (0..n_authors).map(|_| Uuid::new_v4()).collect(),
            articles: (0..n_articles).map(|_| Uuid::new_v4()).collect(),
            reads: AtomicUsize::new(0),
            log: Mutex::new(Vec::new()),
            latency,
        })
    }
}

/// The values of a `field: {_in: [...]}` condition of the filter, if any.
fn in_values(filter: &Filter, field: &str) -> Option<HashSet<String>> {
    match filter {
        Filter::Cond(Condition {
            field: f,
            op: Op::In(values),
        }) if f == field => Some(
            values
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        ),
        Filter::And(all) => all.iter().find_map(|f| in_values(f, field)),
        _ => None,
    }
}

#[async_trait]
impl Backend for Mock {
    fn snapshot(&self) -> Arc<SchemaSnapshot> {
        self.snapshot.lock().unwrap().clone()
    }

    async fn read(
        &self,
        _who: &Accountability,
        collection: &str,
        params: ReadParams,
    ) -> Result<Output, GqlError> {
        let n = self.reads.fetch_add(1, Ordering::SeqCst);
        self.log.lock().unwrap().push(collection.to_string());
        if self.latency {
            tokio::time::sleep(std::time::Duration::from_millis(n as u64 % 4)).await;
        }
        let of_authors = params
            .filter
            .as_ref()
            .and_then(|f| in_values(f, "author_id"));
        let rows: Vec<Record> = match collection {
            "author" => self
                .authors
                .iter()
                .enumerate()
                .map(|(i, id)| row(json!({"id": id, "name": format!("author {i}")})))
                .collect(),
            "article" => self
                .articles
                .iter()
                .enumerate()
                .map(|(i, id)| (i, id, self.authors[i % self.authors.len()]))
                .filter(|(_, _, a)| {
                    of_authors
                        .as_ref()
                        .is_none_or(|s| s.contains(&a.to_string()))
                })
                .map(|(i, id, a)| {
                    row(json!({
                        "id": id,
                        "title": format!("article {i}"),
                        "author_id": a,
                    }))
                })
                .collect(),
            other => panic!("unexpected collection {other}"),
        };
        let rows = rows
            .into_iter()
            .skip(usize::try_from(params.offset).unwrap())
            .take(params.limit.map_or(usize::MAX, |l| l as usize))
            .collect();
        Ok(Output {
            rows,
            total_count: None,
        })
    }

    async fn create(
        &self,
        _: &Accountability,
        _: &str,
        _: Vec<Record>,
    ) -> Result<Vec<Record>, GqlError> {
        unreachable!("not used")
    }

    async fn update(
        &self,
        _: &Accountability,
        _: &str,
        _: Target,
        _: Record,
    ) -> Result<Vec<Record>, GqlError> {
        unreachable!("not used")
    }

    async fn delete(
        &self,
        _: &Accountability,
        _: &str,
        _: Target,
    ) -> Result<Vec<Record>, GqlError> {
        unreachable!("not used")
    }

    async fn authorize(&self, _: &Accountability, _: &str, _: Action) -> Result<(), GqlError> {
        Ok(())
    }
}

async fn run(svc: &GraphqlService, q: &str) -> Value {
    let resp = svc
        .execute(Accountability::anonymous(), Request::new(q))
        .await;
    serde_json::to_value(&resp).unwrap()
}

#[tokio::test]
async fn many_to_one_is_one_extra_read_however_many_rows() {
    let mock = Mock::new(30);
    let svc = GraphqlService::new(mock.clone(), GraphqlOptions::default());
    let r = run(
        &svc,
        "{ article_list(limit: 100) { items { title author { name } } } }",
    )
    .await;
    assert!(r.get("errors").is_none(), "{r}");
    let items = r["data"]["article_list"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 30);
    assert_eq!(items[0]["author"]["name"], "author 0");
    assert_eq!(items[4]["author"]["name"], "author 1");
    // One read for the list and one batched read for all the authors, not 31.
    assert_eq!(mock.reads.load(Ordering::SeqCst), 2);
    assert_eq!(*mock.log.lock().unwrap(), ["article", "author"]);
}

#[tokio::test]
async fn one_to_many_is_one_extra_read_however_many_parents() {
    let mock = Mock::new(9);
    let svc = GraphqlService::new(mock.clone(), GraphqlOptions::default());
    let r = run(
        &svc,
        "{ author_list { items { name article_by_author_id { items { title } } } } }",
    )
    .await;
    assert!(r.get("errors").is_none(), "{r}");
    let authors = r["data"]["author_list"]["items"].as_array().unwrap();
    assert_eq!(authors.len(), 3);
    for a in authors {
        assert_eq!(
            a["article_by_author_id"]["items"].as_array().unwrap().len(),
            3
        );
    }
    assert_eq!(mock.reads.load(Ordering::SeqCst), 2);
}

// The level below a list of 900 parents takes far longer than a millisecond
// to resolve in a debug build: the batch must still be the whole level, on a
// multi-threaded runtime where a timer-driven batch would fire mid-level.
const WIDE: usize = 900;
const WIDE_QUERY: &str = "{ author_list(limit: 1000) { items { name article_by_author_id(limit: 1) { items { title } } } } }";

fn wide_options() -> GraphqlOptions {
    GraphqlOptions {
        max_complexity: 10_000,
        ..GraphqlOptions::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_level_is_one_batch_however_long_it_takes_to_resolve() {
    for _ in 0..5 {
        let mock = Mock::with(WIDE, WIDE);
        let svc = GraphqlService::new(mock.clone(), wide_options());
        let r = run(&svc, WIDE_QUERY).await;
        assert!(r.get("errors").is_none(), "{r}");
        let authors = r["data"]["author_list"]["items"].as_array().unwrap();
        assert_eq!(authors.len(), WIDE);
        for a in authors {
            assert_eq!(
                a["article_by_author_id"]["items"].as_array().unwrap().len(),
                1
            );
        }
        assert_eq!(*mock.log.lock().unwrap(), ["author", "article"]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_relation_cap_applies_to_the_whole_level() {
    for _ in 0..5 {
        // One row more than the cap, spread over 900 parents of one row each:
        // the field fails for every parent, never for some of them.
        let mock = Mock::with(WIDE, WIDE);
        let opts = GraphqlOptions {
            max_relation_rows: WIDE - 1,
            ..wide_options()
        };
        let svc = GraphqlService::new(mock.clone(), opts);
        let r = run(&svc, WIDE_QUERY).await;
        let errors = r["errors"].as_array().expect("errors");
        assert_eq!(errors.len(), WIDE, "one error per parent");
        assert!(
            errors
                .iter()
                .all(|e| e["extensions"]["code"] == "limit_exceeded"),
            "{r}"
        );
        let authors = r["data"]["author_list"]["items"].as_array().unwrap();
        assert!(
            authors
                .iter()
                .all(|a| a["article_by_author_id"] == Value::Null)
        );
        assert_eq!(*mock.log.lock().unwrap(), ["author", "article"]);
    }
}

// Two root lists read concurrently, each with a relation field, while the
// backend answers out of order: whichever finishes first, each relation field
// is still one read for all its parents (and its cap counts all of them).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_fields_each_load_their_level_in_one_batch() {
    const Q: &str = "{ a: author_list(limit: 1000) { items { article_by_author_id(limit: 1) { items { title } } } } \
                     b: author_list(limit: 1000) { items { name x: article_by_author_id(limit: 1) { items { title } } } } }";
    for _ in 0..5 {
        let mock = Mock::slow(WIDE, WIDE);
        let svc = GraphqlService::new(mock.clone(), wide_options());
        let r = run(&svc, Q).await;
        assert!(r.get("errors").is_none(), "{r}");
        for list in ["a", "b"] {
            let authors = r["data"][list]["items"].as_array().unwrap();
            assert_eq!(authors.len(), WIDE);
            for a in authors {
                let field = if list == "a" {
                    "article_by_author_id"
                } else {
                    "x"
                };
                assert_eq!(a[field]["items"].as_array().unwrap().len(), 1, "{a}");
            }
        }
        let mut log = mock.log.lock().unwrap().clone();
        log.sort();
        assert_eq!(log, ["article", "article", "author", "author"]);

        let mock = Mock::slow(WIDE, WIDE);
        let opts = GraphqlOptions {
            max_relation_rows: WIDE - 1,
            ..wide_options()
        };
        let svc = GraphqlService::new(mock.clone(), opts);
        let r = run(&svc, Q).await;
        let errors = r["errors"].as_array().expect("errors");
        assert_eq!(errors.len(), 2 * WIDE, "one error per parent of each field");
        assert!(
            errors
                .iter()
                .all(|e| e["extensions"]["code"] == "limit_exceeded")
        );
    }
}

#[tokio::test]
async fn a_relation_not_selected_is_not_read() {
    let mock = Mock::new(5);
    let svc = GraphqlService::new(mock.clone(), GraphqlOptions::default());
    let r = run(&svc, "{ article_list { items { title } } }").await;
    assert!(r.get("errors").is_none(), "{r}");
    assert_eq!(mock.reads.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_schema_is_built_once_per_version_and_rebuilt_on_change() {
    let mock = Mock::new(1);
    let svc = GraphqlService::new(mock.clone(), GraphqlOptions::default());
    let a = svc.schema().unwrap();
    let b = svc.schema().unwrap();
    assert!(Arc::ptr_eq(&a, &b), "same version, same schema");
    assert!(!svc.sdl().unwrap().contains("bio"));

    *mock.snapshot.lock().unwrap() = Arc::new(snapshot(2, true));
    let c = svc.schema().unwrap();
    assert!(!Arc::ptr_eq(&a, &c), "new version, new schema");
    assert!(svc.sdl().unwrap().contains("bio"));
}

#[tokio::test]
async fn the_sdl_has_the_generated_surface() {
    let svc = GraphqlService::new(Mock::new(0), GraphqlOptions::default());
    let sdl = svc.sdl().unwrap();
    for needle in [
        "type Article",
        "input ArticleFilter",
        "input ArticleCreateInput",
        "input ArticleUpdateInput",
        "type ArticlePage",
        "enum ArticleSortField",
        "article_list(",
        "create_article(",
        "create_article_many(",
        "update_article_many(",
        "delete_article_many(",
        "_and:",
        "_or:",
        "_not:",
        "article_by_author_id",
        "author: Author",
    ] {
        assert!(sdl.contains(needle), "missing `{needle}` in:\n{sdl}");
    }
}

#[tokio::test]
async fn relation_inference_can_be_switched_off() {
    let opts = GraphqlOptions {
        infer_relations: false,
        ..GraphqlOptions::default()
    };
    let svc = GraphqlService::new(Mock::new(0), opts);
    let sdl = svc.sdl().unwrap();
    assert!(!sdl.contains("article_by_author_id"), "{sdl}");
    assert!(!sdl.contains("author: Author"), "{sdl}");
}
