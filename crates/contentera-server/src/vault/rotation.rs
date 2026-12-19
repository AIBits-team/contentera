//! Offline local-provider maintenance. No HTTP listener or application startup.
use super::*;
use sqlx::Connection;

pub(super) fn marker_context(deployment: Uuid, generation: i64) -> String {
    // Preserve the original SM1 marker until the first rotation.
    if generation == 1 {
        format!("vault:v1:{deployment}")
    } else {
        format!("vault:v1:{deployment}:root:{generation}")
    }
}

#[derive(sqlx::FromRow)]
struct Envelope {
    secret_id: Uuid,
    revision: i64,
    namespace: String,
    name: String,
    key_version: i64,
    sealed: Vec<u8>,
    wrapped_key: Vec<u8>,
}

impl Envelope {
    fn rewrap(&self, deployment: Uuid, current: &[u8], next: &[u8]) -> Result<Vec<u8>> {
        let path = format!("{}/{}", self.namespace, self.name);
        let ctx = record_context(deployment, self.secret_id, &path, self.revision);
        let wrap = format!("wrap:{ctx}");
        let key = crypto::open(current, &wrap, &self.wrapped_key)?;
        // Authenticate the stored value too. Never log or rewrite the payload.
        drop(crypto::open(&key, &ctx, &self.sealed)?);
        let wrapped = crypto::seal(next, &wrap, &key)?;
        if crypto::open(next, &wrap, &wrapped)? != key {
            return Err(Fault::Unavailable);
        }
        Ok(wrapped)
    }
}

async fn rotate(
    db: &mut PgConnection,
    current: &[u8],
    next: &[u8],
    expected: i64,
    apply: bool,
) -> Result<i64> {
    if current.len() != 32 || next.len() != 32 || current == next {
        return Err(Fault::Invalid);
    }
    let target = expected.checked_add(1).ok_or(Fault::Invalid)?;
    let mut tx = db.begin().await?;
    let (deployment, marker, version): (Uuid, Vec<u8>, i64) = sqlx::query_as(
        "SELECT deployment,marker,key_version FROM vault.settings FOR UPDATE NOWAIT",
    )
    .fetch_one(&mut *tx)
    .await?;
    if version != expected {
        return Err(Fault::Conflict);
    }
    let plain = crypto::open(current, &marker_context(deployment, version), &marker)?;
    if plain.as_slice() != b"initialized" {
        return Err(Fault::Unavailable);
    }
    let context = marker_context(deployment, target);
    let marker = crypto::seal(next, &context, &plain)?;
    if crypto::open(next, &context, &marker)? != plain {
        return Err(Fault::Unavailable);
    }

    // Page on immutable identifiers, including disabled, historical and system rows.
    let mut cursor: Option<Uuid> = None;
    let mut revision = 0i64;
    let mut count = 0i64;
    loop {
        let rows: Vec<Envelope> = sqlx::query_as(
            "SELECT v.secret_id,v.revision,s.namespace,s.name,v.key_version,v.sealed,v.wrapped_key
             FROM vault.versions v JOIN vault.secrets s ON s.id=v.secret_id
             WHERE $1::uuid IS NULL OR (v.secret_id,v.revision)>($1,$2)
             ORDER BY v.secret_id,v.revision LIMIT 128",
        )
        .bind(cursor)
        .bind(revision)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            if row.key_version != version {
                return Err(Fault::Conflict);
            }
            let wrapped = row.rewrap(deployment, current, next)?;
            if apply {
                let changed = sqlx::query(
                    "UPDATE vault.versions SET wrapped_key=$1,key_version=$2
                     WHERE secret_id=$3 AND revision=$4 AND key_version=$5",
                )
                .bind(wrapped)
                .bind(target)
                .bind(row.secret_id)
                .bind(row.revision)
                .bind(version)
                .execute(&mut *tx)
                .await?;
                if changed.rows_affected() != 1 {
                    return Err(Fault::Conflict);
                }
            }
            cursor = Some(row.secret_id);
            revision = row.revision;
            count += 1;
        }
    }
    if apply {
        let changed =
            sqlx::query("UPDATE vault.settings SET marker=$1,key_version=$2 WHERE key_version=$3")
                .bind(marker)
                .bind(target)
                .bind(version)
                .execute(&mut *tx)
                .await?;
        if changed.rows_affected() != 1 {
            return Err(Fault::Conflict);
        }
        sqlx::query(
            "INSERT INTO vault.events(action,outcome,revision,versions_processed)
                     VALUES('root.rotate','ok',$1,$2)",
        )
        .bind(target)
        .bind(count)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(count)
}

pub async fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(2).collect();
    let [mode, flag, n] = args.as_slice() else {
        return Err(Fault::Invalid.into());
    };
    if flag != "--from-version" || !matches!(mode.as_str(), "--dry-run" | "--apply") {
        return Err(Fault::Invalid.into());
    }
    let version = n
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or(Fault::Invalid)?;
    let current = file("CONTENTERA_VAULT_KEY_FILE")?;
    let next = file("CONTENTERA_VAULT_NEXT_KEY_FILE")?;
    let url = file("CONTENTERA_VAULT_ROTATION_URL_FILE")?;
    let mut db = PgConnection::connect(
        std::str::from_utf8(&url)
            .map_err(|_| Fault::Invalid)?
            .trim(),
    )
    .await
    .map_err(Fault::from)?;
    let apply = mode == "--apply";
    let count = rotate(&mut db, &current, &next, version, apply)
        .await
        .map_err(|e| match e {
            Fault::Invalid => "expected two distinct 32-byte root keys and a valid version",
            Fault::Conflict => "vault version mismatch, check vault.settings before retrying",
            _ => "rotation unconfirmed, check the maintenance lock, stored keys and audit record",
        })?;
    let message = if apply {
        "Committed. Switch all nodes to the next key before restart."
    } else {
        "Dry run passed. No changes committed."
    };
    println!(
        "Root version {version} -> {}. Verified {count} stored versions. {message}",
        version + 1
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrap_authenticates_context_payload_and_old_key() {
        let deployment = Uuid::new_v4();
        let id = Uuid::new_v4();
        let ctx = record_context(deployment, id, "mail/token", 1);
        let (sealed, wrapped_key) = crypto::encrypt(&[1; 32], &ctx, b"fixture").unwrap();
        let mut row = Envelope {
            secret_id: id,
            revision: 1,
            namespace: "mail".into(),
            name: "token".into(),
            key_version: 1,
            sealed,
            wrapped_key,
        };
        let wrapped = row.rewrap(deployment, &[1; 32], &[2; 32]).unwrap();
        assert_eq!(
            crypto::decrypt(&[2; 32], &ctx, &row.sealed, &wrapped)
                .unwrap()
                .as_slice(),
            b"fixture"
        );
        assert!(crypto::decrypt(&[1; 32], &ctx, &row.sealed, &wrapped).is_err());
        assert!(row.rewrap(Uuid::new_v4(), &[1; 32], &[2; 32]).is_err());
        assert!(row.rewrap(deployment, &[3; 32], &[2; 32]).is_err());
        row.sealed[24] ^= 1;
        assert!(row.rewrap(deployment, &[1; 32], &[2; 32]).is_err());
    }

    #[tokio::test]
    #[ignore = "SM_TEST_ROTATION_URL must point to an empty disposable PostgreSQL database"]
    async fn atomic_rotation_across_page_boundary() {
        let url = env::var("SM_TEST_ROTATION_URL").unwrap();
        let mut db = PgConnection::connect(&url).await.unwrap();
        // All DDL and data live inside an outer transaction. An existing vault fails CREATE SCHEMA.
        let mut scope = db.begin().await.unwrap();
        let ddl = include_str!("../../../../infra/vault/install.sql")
            .split_once("BEGIN;")
            .unwrap()
            .1
            .split_once("\\ir key-versions.sql")
            .unwrap()
            .0;
        sqlx::raw_sql(ddl).execute(&mut *scope).await.unwrap();
        sqlx::raw_sql(include_str!("../../../../infra/vault/key-versions.sql"))
            .execute(&mut *scope)
            .await
            .unwrap();
        let deployment: Uuid = sqlx::query_scalar("SELECT deployment FROM vault.settings")
            .fetch_one(&mut *scope)
            .await
            .unwrap();
        let old = [1; 32];
        let new = [2; 32];
        let marker = crypto::seal(&old, &marker_context(deployment, 1), b"initialized").unwrap();
        sqlx::query("UPDATE vault.settings SET marker=$1")
            .bind(&marker)
            .execute(&mut *scope)
            .await
            .unwrap();
        let id:Uuid=sqlx::query_scalar("INSERT INTO vault.secrets(namespace,name,revision,enabled) VALUES('test','disabled',129,false) RETURNING id")
            .fetch_one(&mut *scope).await.unwrap();
        for rev in 1..=129 {
            let ctx = record_context(deployment, id, "test/disabled", rev);
            let (sealed, wrapped) = crypto::encrypt(&old, &ctx, b"value").unwrap();
            sqlx::query("INSERT INTO vault.versions(secret_id,revision,sealed,wrapped_key) VALUES($1,$2,$3,$4)")
                .bind(id).bind(rev).bind(sealed).bind(wrapped).execute(&mut *scope).await.unwrap();
        }
        assert!(rotate(&mut scope, &old, &old, 1, true).await.is_err());
        assert!(rotate(&mut scope, &old, &new, 2, true).await.is_err());
        assert_eq!(rotate(&mut scope, &old, &new, 1, false).await.unwrap(), 129);
        // Fail the last write after all changes, then confirm the original state is still usable.
        sqlx::query("ALTER TABLE vault.events ADD CONSTRAINT reject_rotation CHECK(action <> 'root.rotate')")
            .execute(&mut *scope).await.unwrap();
        assert!(rotate(&mut scope, &old, &new, 1, true).await.is_err());
        sqlx::query("ALTER TABLE vault.events DROP CONSTRAINT reject_rotation")
            .execute(&mut *scope)
            .await
            .unwrap();
        assert_eq!(rotate(&mut scope, &old, &new, 1, true).await.unwrap(), 129);
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *scope)
            .await
            .unwrap();
        assert_eq!(
            rotate(&mut scope, &new, &[3; 32], 2, false).await.unwrap(),
            129
        );
        assert!(rotate(&mut scope, &old, &[3; 32], 2, false).await.is_err());
        let events: Vec<(i64, i64)> =
            sqlx::query_as("SELECT revision,versions_processed FROM vault.events")
                .fetch_all(&mut *scope)
                .await
                .unwrap();
        assert_eq!(events, vec![(2, 129)]);
        scope.rollback().await.unwrap();
    }
}
