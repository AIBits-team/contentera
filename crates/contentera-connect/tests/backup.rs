//! Backups of real databases with the real `pg_dump` and `pg_restore`.

use std::{
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use contentera_connect::backup::{
    Address, BackupError, BackupKey, Backups, Databases, Part,
    place::{self, Place},
};
use object_store::{ObjectStoreExt, path::Path};
use sqlx::{AssertSqlSafe, PgPool, postgres::PgConnectOptions};
use uuid::Uuid;

struct Site {
    admin: PgPool,
    url: String,
    names: [String; 2],
    main: PgPool,
    flex: PgPool,
    folder: tempfile::TempDir,
}

impl Site {
    async fn new() -> Site {
        let url = std::env::var("TEST_DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5434/contentera".to_string());
        let admin = PgPool::connect(&url).await.expect("a test PostgreSQL");
        let id = &Uuid::new_v4().simple().to_string()[..12];
        let names = [
            format!("contentera_b_{id}"),
            format!("contentera_b_{id}_flex"),
        ];
        for name in &names {
            sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
                .execute(&admin)
                .await
                .unwrap();
        }
        let main = open(&url, &names[0]).await;
        let flex = open(&url, &names[1]).await;
        contentera_db::run_migrations(&main).await.unwrap();
        contentera_flex::migrate(&flex).await.unwrap();
        sqlx::raw_sql(
            "CREATE TABLE \"Odd name\" (id int PRIMARY KEY, note text); \
             INSERT INTO \"Odd name\" SELECT i, repeat(md5(i::text), 20) FROM generate_series(1, 5000) i; \
             CREATE TABLE pair (n bigint)",
        )
        .execute(&main)
        .await
        .unwrap();
        sqlx::query("INSERT INTO flex_collections (name) VALUES ('notes')")
            .execute(&flex)
            .await
            .unwrap();
        Site {
            admin,
            url,
            names,
            main,
            flex,
            folder: tempfile::tempdir().unwrap(),
        }
    }

    fn place(&self) -> Place {
        place::folder(self.folder.path().to_str().unwrap()).unwrap()
    }

    fn backups(&self, key: &str) -> Backups {
        self.backups_with(key, None)
    }

    fn backups_with(&self, key: &str, vault: Option<&str>) -> Backups {
        let address = |name: &str| {
            let mut url = url::Url::parse(&self.url).unwrap();
            url.set_path(name);
            Address::parse(url.as_str()).unwrap()
        };
        let databases = Databases {
            main: address(&self.names[0]),
            flex: Some(address(&self.names[1])),
            vault: vault.map(address),
        };
        let key = BackupKey::parse(&key.repeat(64)).unwrap();
        Backups::new(databases, self.place(), key)
    }

    /// The databases that restores and checks made and left.
    async fn left_over(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT datname::text FROM pg_database \
             WHERE datname LIKE $1 || '%' AND datname <> ALL($2) ORDER BY 1",
        )
        .bind(&self.names[0])
        .bind(&self.names[..])
        .fetch_all(&self.admin)
        .await
        .unwrap()
    }

    async fn drop(self) {
        self.main.close().await;
        self.flex.close().await;
        let left = self.left_over().await;
        for name in left.iter().chain(&self.names) {
            sqlx::query(AssertSqlSafe(format!("DROP DATABASE {name} WITH (FORCE)")))
                .execute(&self.admin)
                .await
                .unwrap();
        }
    }
}

async fn open(url: &str, name: &str) -> PgPool {
    let options = PgConnectOptions::from_str(url).unwrap().database(name);
    PgPool::connect_with(options).await.unwrap()
}

async fn number(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn a_backup_is_restored_beside_the_running_database() {
    let site = Site::new().await;
    sqlx::query(
        "INSERT INTO ochna_hybrid_redo (collection, item_key, token, state, flex_xid) \
         VALUES ('notes', $1, $1, '{}', '12345')",
    )
    .bind(Uuid::new_v4())
    .execute(&site.main)
    .await
    .unwrap();

    let backups = site.backups("a");
    let made = backups.take().await.unwrap();
    assert_eq!(made.parts.len(), 2);
    assert_eq!(made.parts[0].tables["public.\"Odd name\""], 5000);
    assert_eq!(backups.manifest(&made.name).await.unwrap(), made);

    // The files do not show what is in them, and the sizes are true.
    let dump = site.folder.path().join(&made.name).join("main.dump");
    let bytes = std::fs::read(dump).unwrap();
    assert_eq!(bytes.len() as u64, made.parts[0].bytes);
    assert!(!bytes.windows(8).any(|w| w == b"Odd name"));

    // What happens after the backup is not in it.
    sqlx::query("DELETE FROM \"Odd name\"")
        .execute(&site.main)
        .await
        .unwrap();
    backups.check(&made.name).await.unwrap();
    assert!(site.left_over().await.is_empty());

    let restored = backups.restore(&made.name).await.unwrap();
    assert_eq!(
        restored.iter().map(|r| r.part).collect::<Vec<_>>(),
        [Part::Main, Part::Flex]
    );
    let main = open(&site.url, &restored[0].database).await;
    assert_eq!(
        number(&main, "SELECT count(*) FROM \"Odd name\"").await,
        5000
    );
    // The write that waits for the flex database is replayed there.
    let waiting = "SELECT count(*) FROM ochna_hybrid_redo WHERE flex_xid IS NULL";
    assert_eq!(number(&main, waiting).await, 1);
    assert_eq!(
        number(&site.main, "SELECT count(*) FROM \"Odd name\"").await,
        0
    );
    main.close().await;
    site.drop().await;
}

#[tokio::test]
async fn both_databases_are_from_the_same_moment() {
    let site = Site::new().await;
    // Like a hybrid save: the flex part is written first and commits last.
    let stop = Arc::new(AtomicBool::new(false));
    let writers: Vec<_> = (0..4)
        .map(|_| {
            let (main, flex, stop) = (site.main.clone(), site.flex.clone(), stop.clone());
            tokio::spawn(async move {
                while !stop.load(Ordering::Relaxed) {
                    let mut f = flex.begin().await.unwrap();
                    sqlx::query("INSERT INTO flex_entities (id, collection) VALUES ($1, 'notes')")
                        .bind(Uuid::new_v4())
                        .execute(&mut *f)
                        .await
                        .unwrap();
                    let mut m = main.begin().await.unwrap();
                    sqlx::query("INSERT INTO pair VALUES (1)")
                        .execute(&mut *m)
                        .await
                        .unwrap();
                    m.commit().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(3)).await;
                    f.commit().await.unwrap();
                }
            })
        })
        .collect();
    let backups = site.backups("a");
    for _ in 0..3 {
        let made = backups.take().await.unwrap();
        let rows = |part: usize, table: &str| made.parts[part].tables[table];
        assert!(rows(0, "public.pair") > 0);
        assert_eq!(rows(0, "public.pair"), rows(1, "public.flex_entities"));
    }
    stop.store(true, Ordering::Relaxed);
    for w in writers {
        w.await.unwrap();
    }
    site.drop().await;
}

#[tokio::test]
async fn a_damaged_backup_leaves_nothing_behind() {
    let site = Site::new().await;
    let backups = site.backups("a");
    let made = backups.take().await.unwrap();

    let wrong = site.backups("b").check(&made.name).await.unwrap_err();
    assert!(matches!(wrong, BackupError::WrongKey { .. }), "{wrong}");

    // The end of the flex file is missing: the main database was restored by
    // then and has to go as well.
    let path = Path::from(format!("{}/flex.dump", made.name));
    let whole = site
        .place()
        .store
        .get(&path)
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let cut = whole.slice(..whole.len() - 1);
    site.place().store.put(&path, cut.into()).await.unwrap();
    let err = backups.restore(&made.name).await.unwrap_err();
    assert!(matches!(err, BackupError::Damaged(_)), "{err}");
    assert!(site.left_over().await.is_empty());

    // What a stopped server left there goes as well.
    let left = site.folder.path().join(&made.name).join("main.dump#1");
    std::fs::write(left, "half a file").unwrap();
    assert_eq!(
        backups.names().await.unwrap(),
        std::slice::from_ref(&made.name)
    );
    backups.delete(&made.name).await.unwrap();
    assert!(backups.names().await.unwrap().is_empty());
    let gone = backups.manifest(&made.name).await.unwrap_err();
    assert!(matches!(gone, BackupError::NotFound(_)), "{gone}");
    site.drop().await;
}

#[tokio::test]
async fn a_failed_backup_leaves_no_files() {
    let site = Site::new().await;
    // The flex database is not one.
    sqlx::query("ALTER TABLE flex_entities RENAME TO other")
        .execute(&site.flex)
        .await
        .unwrap();
    let err = site.backups("a").take().await.unwrap_err();
    assert!(matches!(err, BackupError::Database(_)), "{err}");
    let files = std::fs::read_dir(site.folder.path()).unwrap().count();
    assert_eq!(files, 0);
    site.drop().await;
}

/// Run one of the files of `infra/vault`, which are written for psql.
async fn vault_script(pool: &PgPool, name: &str, role: &str) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../infra/vault");
    let read = |name: &str| std::fs::read_to_string(format!("{folder}/{name}")).unwrap();
    let sql: String = read(name)
        .lines()
        .map(|line| match line.strip_prefix("\\ir ") {
            Some(other) => read(other),
            None => format!("{line}\n"),
        })
        .collect();
    let sql = sql.replace(":\"runtime\"", role);
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn secrets_come_back_encrypted_as_they_were() {
    let site = Site::new().await;
    let name = format!("{}_vault", site.names[0]);
    let role = format!("{}_role", site.names[0]);
    for sql in [
        format!("CREATE DATABASE {name}"),
        format!("CREATE ROLE {role}"),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&site.admin)
            .await
            .unwrap();
    }
    let vault = open(&site.url, &name).await;
    vault_script(&vault, "install.sql", &role).await;
    sqlx::raw_sql(
        "WITH s AS (INSERT INTO vault.secrets (namespace, name, revision) \
           VALUES ('integrations', 'mail', 1) RETURNING id) \
         INSERT INTO vault.versions (secret_id, revision, sealed, wrapped_key) \
         SELECT id, 1, '\\x00ff10', '\\xabcdef' FROM s",
    )
    .execute(&vault)
    .await
    .unwrap();

    let backups = site.backups_with("a", Some(&name));
    let made = backups.take().await.unwrap();
    let restored = backups.restore(&made.name).await.unwrap();
    assert_eq!(restored[2].part, Part::Vault);

    // As the server reads it, once the role has its rights again.
    let back = open(&site.url, &restored[2].database).await;
    vault_script(&back, "grants.sql", &role).await;
    let stored = "SELECT s.id, t.deployment, v.sealed, v.wrapped_key, v.key_version \
         FROM vault.secrets s JOIN vault.versions v ON v.secret_id = s.id, vault.settings t";
    type Stored = (Uuid, Uuid, Vec<u8>, Vec<u8>, i64);
    let before: Stored = sqlx::query_as(stored).fetch_one(&vault).await.unwrap();
    let mut conn = back.acquire().await.unwrap();
    sqlx::query(AssertSqlSafe(format!("SET ROLE {role}")))
        .execute(&mut *conn)
        .await
        .unwrap();
    let after: Stored = sqlx::query_as(stored).fetch_one(&mut *conn).await.unwrap();
    assert_eq!(after, before);

    drop(conn);
    back.close().await;
    vault.close().await;
    let admin = site.admin.clone();
    site.drop().await;
    sqlx::query(AssertSqlSafe(format!("DROP ROLE {role}")))
        .execute(&admin)
        .await
        .unwrap();
}
