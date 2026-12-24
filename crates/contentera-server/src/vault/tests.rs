//! Requires dedicated, empty CMS and vault test databases. No external calls.
use super::*;
use contentera_omni::{Omni, OmniConfig, Vault as Legacy};

#[tokio::test]
#[ignore = "requires disposable databases, see infra/vault/README.md"]
async fn migrate_and_reopen_channel() {
    let pool = PgPool::connect(&env::var("SM_TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let legacy = Legacy::new(&"ab".repeat(32), []).unwrap();
    let vault = Arc::new(Vault::load().await.unwrap());
    contentera_connect::Database::new(pool.clone())
        .migrate_omni()
        .await
        .unwrap();
    let id = Uuid::new_v4();
    let marker = Uuid::new_v4().to_string();
    let value = json!({"token":marker});
    let old = legacy.seal(id, &value).unwrap();
    sqlx::query(
        "INSERT INTO ochna_omni_channels
        (id,kind,name,status,credentials,rate_per_minute,burst,bucket_tokens,created_by)
        VALUES($1,'telegram',$2,'disabled',$3,1,1,1,'{}')",
    )
    .bind(id)
    .bind(id.to_string())
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();
    let managed = legacy.with_channels(vault.clone());
    for _ in 0..2 {
        Omni::start(
            contentera_connect::Database::new(pool.clone()),
            managed.clone(),
            OmniConfig::default(),
        )
        .await
        .unwrap();
        let reference: String =
            sqlx::query_scalar("SELECT credentials FROM ochna_omni_channels WHERE id=$1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(reference, format!("sm1.{id}.1"));
    }
    use contentera_omni::ChannelSecrets;
    assert_eq!(vault.load_channel(id, 1).await.unwrap(), value);
    assert!(vault.load_channel(Uuid::new_v4(), 1).await.is_err());
    let replacement = json!({"token":"replacement"});
    assert_eq!(vault.store_channel(id, &replacement).await.unwrap(), 2);
    assert_eq!(vault.load_channel(id, 2).await.unwrap(), replacement);
    assert_eq!(vault.load_channel(id, 1).await.unwrap(), value);
}

#[tokio::test]
#[ignore = "requires disposable vault and owner connection, see infra/vault/README.md"]
async fn keys_of_ai_providers() {
    use contentera_server::ai::KeyStore;
    let vault: Arc<dyn KeyStore> = Arc::new(Vault::load().await.unwrap());
    let id = Uuid::new_v4();
    let key = |k: &str| json!({ "key": k, "address": "https://api.example.com/" });
    let first = vault.store(id, &key("one")).await.unwrap();
    assert_eq!(first, "sm1.1");
    assert_eq!(vault.store(id, &key("two")).await.unwrap(), "sm1.2");
    assert_eq!(vault.load(id, "sm1.2").await.unwrap(), key("two"));
    for (id, reference) in [(Uuid::new_v4(), "sm1.1"), (id, "sm1.3"), (id, "v1.x")] {
        assert!(vault.load(id, reference).await.is_err());
    }
    vault.retire(id).await.unwrap();
    assert!(vault.load(id, "sm1.2").await.is_err());
}

#[tokio::test]
#[ignore = "requires disposable vault and owner connection, see infra/vault/README.md"]
async fn namespace_and_revision_guards() {
    let owner = PgPool::connect(&env::var("SM_TEST_VAULT_OWNER_URL").unwrap())
        .await
        .unwrap();
    let vault = Vault::load().await.unwrap();
    let actor = Uuid::new_v4();
    let path = format!("test/s{}", actor.simple());
    let set = |expected| Command {
        action: "set".into(),
        path: path.clone(),
        expected,
        value: Some("fixture".into()),
        source: None,
        consumer: None,
        destination: None,
    };
    assert!(matches!(
        vault.command(actor, set(0)).await,
        Err(Fault::Denied)
    ));
    sqlx::query("INSERT INTO vault.grants VALUES($1,'test',false,now()+interval '5 minutes')")
        .bind(actor)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        vault.command(actor, set(0)).await,
        Err(Fault::Denied)
    ));
    sqlx::query("UPDATE vault.grants SET can_write=true WHERE actor=$1")
        .bind(actor)
        .execute(&owner)
        .await
        .unwrap();
    let mut other = set(0);
    other.path = "system/omni".into();
    assert!(vault.command(actor, other).await.is_err());
    let (a, b) = tokio::join!(vault.command(actor, set(0)), vault.command(actor, set(0)));
    assert!(matches!(
        (a, b),
        (Ok(_), Err(Fault::Conflict)) | (Err(Fault::Conflict), Ok(_))
    ));
    vault.command(actor, set(1)).await.unwrap();
    let restore = Command {
        action: "restore".into(),
        source: Some(1),
        value: None,
        ..set(2)
    };
    assert_eq!(
        vault.command(actor, restore).await.unwrap(),
        json!({"revision":3})
    );
    let view = vault
        .command(
            actor,
            Command {
                action: "list".into(),
                value: None,
                ..set(0)
            },
        )
        .await
        .unwrap();
    assert!(!view.to_string().contains("fixture"));
    sqlx::query("UPDATE vault.grants SET expires_at=now() WHERE actor=$1")
        .bind(actor)
        .execute(&owner)
        .await
        .unwrap();
    assert!(matches!(
        vault.command(actor, set(3)).await,
        Err(Fault::Denied)
    ));
}

#[tokio::test]
#[ignore = "requires disposable vault and owner connection, see infra/vault/README.md"]
async fn a_bound_secret_is_readable_only_for_its_destination() {
    use contentera_omni::ChannelSecrets;
    let owner = PgPool::connect(&env::var("SM_TEST_VAULT_OWNER_URL").unwrap())
        .await
        .unwrap();
    let vault = Vault::load().await.unwrap();
    let actor = Uuid::new_v4();
    let path = format!("test/b{}", actor.simple());
    let run = |action: &str, expected, value: Option<&str>, to: Option<&str>| {
        let cmd = Command {
            action: action.into(),
            path: path.clone(),
            expected,
            value: value.map(Into::into),
            source: None,
            consumer: to.map(|_| "omni.custom_http".into()),
            destination: to.map(Into::into),
        };
        vault.command(actor, cmd)
    };
    let hook = "https://hooks.example/in";
    let read = |to: &'static str| vault.bound_secret(&path, "omni.custom_http", to);
    sqlx::query(
        "INSERT INTO vault.grants(actor,namespace,can_write,expires_at)
         VALUES($1,'test',true,now()+interval '5 minutes')",
    )
    .bind(actor)
    .execute(&owner)
    .await
    .unwrap();
    run("set", 0, Some("one"), None).await.unwrap();
    assert_eq!(read(hook).await.unwrap(), None);
    // Writing a value does not include choosing where it goes, or the reverse.
    let denied = run("bind", 0, None, Some(hook)).await;
    assert!(matches!(denied, Err(Fault::Denied)));
    sqlx::query("UPDATE vault.grants SET can_bind=true,can_write=false WHERE actor=$1")
        .bind(actor)
        .execute(&owner)
        .await
        .unwrap();
    let denied = run("set", 1, Some("x"), None).await;
    assert!(matches!(denied, Err(Fault::Denied)));
    let invalid = run("bind", 0, None, Some("not a url")).await;
    assert!(matches!(invalid, Err(Fault::Invalid)));

    let list = run("bind", 0, None, Some("https://HOOKS.example:443/in"))
        .await
        .unwrap();
    assert_eq!(list[0]["destination"], hook);
    assert_eq!(run("bindings", 0, None, None).await.unwrap(), list);
    // Binding twice changes nothing.
    assert_eq!(run("bind", 0, None, Some(hook)).await.unwrap(), list);
    assert_eq!(read(hook).await.unwrap().as_deref(), Some("one"));
    assert_eq!(read("https://hooks.example/other").await.unwrap(), None);

    sqlx::query("UPDATE vault.grants SET can_write=true WHERE actor=$1")
        .bind(actor)
        .execute(&owner)
        .await
        .unwrap();
    run("set", 1, Some("two"), None).await.unwrap();
    assert_eq!(read(hook).await.unwrap().as_deref(), Some("two"));
    run("disable", 2, None, None).await.unwrap();
    assert_eq!(read(hook).await.unwrap(), None);
    run("set", 3, Some("three"), None).await.unwrap();
    assert_eq!(run("unbind", 0, None, Some(hook)).await.unwrap(), json!([]));
    assert_eq!(read(hook).await.unwrap(), None);
    let gone = run("unbind", 0, None, Some(hook)).await;
    assert!(matches!(gone, Err(Fault::Conflict)));

    let uses: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT e.outcome,e.destination FROM vault.events e JOIN vault.secrets s ON s.id=e.secret_id
         WHERE s.namespace||'/'||s.name=$1 AND e.action='secret.use' ORDER BY e.at",
    )
    .bind(&path)
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(uses, vec![("ok".into(), Some(hook.into())); 2]);
}
