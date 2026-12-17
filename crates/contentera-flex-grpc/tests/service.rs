//! Exercise generated clients over real listeners and a disposable Flex database.
use contentera_flex::{FlexStore, migrate};
use contentera_flex_grpc::{
    router,
    v1::{flex_client::FlexClient, *},
};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{str::FromStr, time::Duration};
use tonic::{Code, Request, transport::Channel};
use uuid::Uuid;

const TOKEN: &str = "test-only-credential-for-the-flex-service";

fn auth<T>(body: T) -> Request<T> {
    let mut r = Request::new(body);
    r.metadata_mut()
        .insert("authorization", format!("Bearer {TOKEN}").parse().unwrap());
    r
}
fn execute(op: Value, scope: Value) -> Request<ExecuteRequest> {
    auth(ExecuteRequest {
        operation_json: op.to_string(),
        scope_json: scope.to_string(),
        ..Default::default()
    })
}

async fn check(channel: Channel) {
    let mut c = FlexClient::new(channel);
    assert_eq!(
        c.list_collections(Empty {}).await.unwrap_err().code(),
        Code::Unauthenticated
    );
    let mut wrong = auth(Empty {});
    wrong
        .metadata_mut()
        .insert("authorization", "Bearer wrong".parse().unwrap());
    assert_eq!(
        c.list_collections(wrong).await.unwrap_err().code(),
        Code::Unauthenticated
    );

    let name = CollectionName {
        name: "notes".into(),
    };
    assert_eq!(
        c.get_collection(auth(name.clone()))
            .await
            .unwrap_err()
            .code(),
        Code::NotFound
    );
    let created = c
        .create_collection(auth(CreateCollectionRequest {
            name: name.name.clone(),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(created.infer_attributes && created.projection);
    c.update_collection(auth(UpdateCollectionRequest {
        name: name.name.clone(),
        infer_attributes: Some(false),
        max_attributes: Some(10),
    }))
    .await
    .unwrap();
    assert_eq!(
        c.list_collections(auth(Empty {}))
            .await
            .unwrap()
            .into_inner()
            .names,
        ["notes"]
    );
    let attr = AttributeName {
        collection: "notes".into(),
        name: "title".into(),
    };
    let defined = c
        .define_attribute(auth(DefineAttributeRequest {
            collection: "notes".into(),
            name: "title".into(),
            value_type: "string".into(),
            default_json: Some(r#""untitled""#.into()),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(defined.version, 1);
    let meta = c
        .get_collection(auth(name.clone()))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(meta.attributes, [defined]);
    assert!(!meta.infer_attributes);
    assert_eq!(meta.max_attributes, 10);

    let create = json!({"op":"create","collection":"notes","items":[{"title":"visible"},{}]});
    for scope in ["", "[]", "{", r#"{"unknown":true}"#] {
        let mut invalid = execute(create.clone(), json!({}));
        invalid.get_mut().scope_json = scope.into();
        assert_eq!(
            c.execute(invalid).await.unwrap_err().code(),
            Code::InvalidArgument
        );
    }
    let mut invalid = execute(create.clone(), json!({}));
    invalid.get_mut().user_id = Some("invalid".into());
    assert_eq!(
        c.execute(invalid).await.unwrap_err().code(),
        Code::InvalidArgument
    );
    assert_eq!(
        c.execute(execute(create.clone(), json!({"writable_fields":[]})))
            .await
            .unwrap_err()
            .code(),
        Code::PermissionDenied
    );
    let out = c
        .execute(execute(create, json!({})))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(out.rows_json.len(), 2);
    let row: Value = serde_json::from_str(&out.rows_json[0]).unwrap();
    let target = json!({"id":row["id"]});
    let read = json!({"op":"read","collection":"notes","total_count":true,"fields":["title"]});
    let mut by_user = execute(read.clone(), json!({"filter":{"id":"$CURRENT_USER"}}));
    by_user.get_mut().user_id = Some(row["id"].as_str().unwrap().into());
    assert_eq!(
        c.execute(by_user).await.unwrap().into_inner().total_count,
        Some(1)
    );
    let rows = c
        .execute(execute(read.clone(), json!({"filter":{"title":"visible"}})))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(rows.total_count, Some(1));
    assert_eq!(rows.rows_json, [r#"{"title":"visible"}"#]);
    c.execute(execute(
        json!({"op":"update","collection":"notes","target":target,"patch":{"title":"edited"}}),
        json!({}),
    ))
    .await
    .unwrap();
    let edited = c
        .execute(execute(read.clone(), json!({"filter":{"title":"edited"}})))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(edited.total_count, Some(1));
    c.execute(execute(
        json!({"op":"delete","collection":"notes","target":target}),
        json!({}),
    ))
    .await
    .unwrap();
    assert_eq!(
        c.execute(execute(read, json!({})))
            .await
            .unwrap()
            .into_inner()
            .rows_json,
        [r#"{"title":"untitled"}"#]
    );

    let changed = c
        .alter_attribute(auth(AlterAttributeRequest {
            collection: "notes".into(),
            name: "title".into(),
            default_change: Some(alter_attribute_request::DefaultChange::ClearDefault(
                Empty {},
            )),
            ..Default::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(changed.default_json.is_none());
    c.retire_attribute(auth(attr.clone())).await.unwrap();
    let history = c.attribute_history(auth(attr)).await.unwrap().into_inner();
    assert_eq!(history.versions.len(), 3);
    c.drop_collection(auth(name)).await.unwrap();
    assert!(
        c.list_collections(auth(Empty {}))
            .await
            .unwrap()
            .into_inner()
            .names
            .is_empty()
    );
}

#[tokio::test]
async fn flex_transports() {
    let url = std::env::var("TEST_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5433/contentera_test".into());
    let opts = PgConnectOptions::from_str(&url).unwrap();
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(opts.clone())
        .await
        .unwrap();
    let db = format!("flex_rpc_{}", Uuid::new_v4().simple());
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {db}")))
        .execute(&admin)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .connect_with(opts.database(&db))
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    let store = FlexStore::new(pool.clone(), Duration::from_secs(1));
    assert!(router(store.clone(), "").is_err());
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = tcp.local_addr().unwrap();
    let server = tokio::spawn(
        router(store.clone(), TOKEN)
            .unwrap()
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(tcp)),
    );
    check(
        Channel::from_shared(format!("http://{addr}"))
            .unwrap()
            .connect()
            .await
            .unwrap(),
    )
    .await;
    server.abort();

    #[cfg(unix)]
    {
        use tokio::net::{UnixListener, UnixStream};
        let path = format!("/tmp/{db}.sock");
        let socket = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(
            router(store, TOKEN)
                .unwrap()
                .serve_with_incoming(tokio_stream::wrappers::UnixListenerStream::new(socket)),
        );
        let p = path.clone();
        let channel = Channel::from_static("http://localhost")
            .connect_with_connector(tower::service_fn(move |_| {
                let p = p.clone();
                async move {
                    UnixStream::connect(p)
                        .await
                        .map(hyper_util::rt::TokioIo::new)
                }
            }))
            .await
            .unwrap();
        std::fs::remove_file(path).unwrap();
        check(channel).await;
        server.abort();
    }
    pool.close().await;
    sqlx::query(AssertSqlSafe(format!("DROP DATABASE {db}")))
        .execute(&admin)
        .await
        .unwrap();
}
