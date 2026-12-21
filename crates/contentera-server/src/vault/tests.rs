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
    contentera_omni::migrate(&pool).await.unwrap();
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
        Omni::start(pool.clone(), managed.clone(), OmniConfig::default())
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
