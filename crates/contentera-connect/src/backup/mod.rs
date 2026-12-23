//! Backups of Contentera's own databases.
//!
//! A backup is a folder with one encrypted file per database and a manifest,
//! which is written last: a folder without one is not a backup. The files are
//! made by `pg_dump`, so they can be restored on any newer PostgreSQL.
//!
//! The main and the flex database are read at the same moment. A save that
//! covers both commits in the main database first, so for the instant in which
//! the two snapshots are opened no flex save may be under way
//! ([`Snapshots::open`]).
//!
//! A restore always makes new databases. Nothing here writes to a database
//! that is in use.

pub mod place;
pub mod records;
mod seal;
mod tool;

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::StreamExt;
use object_store::{ObjectStore, ObjectStoreExt, buffered::BufWriter, path::Path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::schema::DDL_LOCK_KEY;
use place::Place;
use seal::{CHUNK, Opener, Sealer, hex};
use tool::Tool;

pub use seal::BackupKey;
pub use tool::Address;

const MANIFEST: &str = "manifest";
const FORMAT: u32 = 1;
/// How long one try for the quiet instant makes saves wait. It is shorter than
/// PostgreSQL's own search for deadlocks (one second), so that a save never
/// fails because of a backup.
const QUIET_WAIT: &str = "500ms";
const QUIET_TRIES: u32 = 40;
const QUIET_PAUSE: Duration = Duration::from_millis(1500);

#[derive(Debug, thiserror::Error, serde::Serialize, serde::Deserialize)]
pub enum BackupError {
    /// Something on this server has to be set up or installed first.
    #[error("{0}")]
    Setup(String),
    #[error("database: {0}")]
    Database(String),
    /// `pg_dump` or `pg_restore` failed.
    #[error("{0}")]
    Tool(String),
    #[error("backup storage: {0}")]
    Storage(String),
    #[error("backup {0} does not exist")]
    NotFound(String),
    #[error("the backup is damaged: {0}")]
    Damaged(String),
    #[error("the backup was made with key {needed}, the server has key {given}")]
    WrongKey { needed: String, given: String },
    /// Saves followed each other without a gap.
    #[error("the databases were too busy to start a backup; try again later")]
    Busy,
}

impl From<sqlx::Error> for BackupError {
    fn from(e: sqlx::Error) -> Self {
        BackupError::Database(e.to_string())
    }
}

impl From<object_store::Error> for BackupError {
    fn from(e: object_store::Error) -> Self {
        // Storage answers with long documents.
        BackupError::Storage(e.to_string().chars().take(500).collect())
    }
}

type Result<T, E = BackupError> = std::result::Result<T, E>;

/// One of our own databases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    /// Content, accounts, activity and websites.
    Main,
    Flex,
    /// The Secret Manager's database. Its secrets are encrypted with a key
    /// that is never in a backup.
    Vault,
}

impl Part {
    fn file(self) -> &'static str {
        match self {
            Part::Main => "main.dump",
            Part::Flex => "flex.dump",
            Part::Vault => "vault.dump",
        }
    }
}

/// The databases that belong together in one backup.
#[derive(Debug, Clone)]
pub struct Databases {
    pub main: Address,
    pub flex: Option<Address>,
    pub vault: Option<Address>,
}

impl Databases {
    fn address(&self, part: Part) -> Option<&Address> {
        match part {
            Part::Main => Some(&self.main),
            Part::Flex => self.flex.as_ref(),
            Part::Vault => self.vault.as_ref(),
        }
    }
}

/// What is in a backup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub name: String,
    /// The version of Contentera that made it.
    pub version: String,
    /// The moment the data is from.
    pub taken_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub parts: Vec<PartInfo>,
}

impl Manifest {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartInfo {
    pub part: Part,
    /// The size of the encrypted file.
    pub bytes: u64,
    /// Of the encrypted file, so that a copy can be checked without the key.
    pub sha256: String,
    /// The number of rows of every table.
    pub tables: BTreeMap<String, i64>,
}

/// A database that a restore made.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Restored {
    pub part: Part,
    pub database: String,
}

/// Makes and restores the backups in one place.
#[derive(Clone)]
pub struct Backups {
    databases: Databases,
    store: Arc<dyn ObjectStore>,
    folder: Option<PathBuf>,
    key: BackupKey,
}

impl Backups {
    pub fn new(databases: Databases, place: Place, key: BackupKey) -> Self {
        Backups {
            databases,
            store: place.store,
            folder: place.folder,
            key,
        }
    }

    /// Make a backup. Nothing of it stays when it fails.
    pub async fn take(&self) -> Result<Manifest> {
        let name = new_name(Utc::now());
        let result = self.write(&name).await;
        if result.is_err()
            && let Err(e) = self.delete(&name).await
        {
            tracing::warn!(backup = name, error = %e, "an unfinished backup was not removed");
        }
        result
    }

    async fn write(&self, name: &str) -> Result<Manifest> {
        let mut snapshots = Snapshots::open(&self.databases).await?;
        let taken_at = snapshots.taken_at;
        let mut parts = Vec::new();
        for snapshot in &mut snapshots.parts {
            parts.push(self.dump(name, snapshot).await?);
        }
        let manifest = Manifest {
            format: FORMAT,
            name: name.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            taken_at,
            finished_at: Utc::now(),
            parts,
        };
        let json = serde_json::to_vec(&manifest)
            .map_err(|e| BackupError::Setup(format!("the manifest cannot be written: {e}")))?;
        self.store_sealed(name, MANIFEST, &json[..]).await?;
        Ok(manifest)
    }

    async fn dump(&self, name: &str, snapshot: &mut Snapshot) -> Result<PartInfo> {
        Tool::Dump
            .check(server_version(&mut snapshot.conn).await?)
            .await?;
        let from = format!("--snapshot={}", snapshot.id);
        let args = ["--format=custom", "--no-password", &from];
        let mut program = Tool::Dump.start(&snapshot.address, &args)?;
        let output = program.output();
        let stored = self
            .store_when(name, snapshot.part.file(), output, program.finish())
            .await?;
        Ok(PartInfo {
            part: snapshot.part,
            bytes: stored.bytes,
            sha256: stored.sha256,
            tables: count_rows(&mut snapshot.conn).await?,
        })
    }

    async fn store_sealed(
        &self,
        name: &str,
        file: &str,
        data: impl AsyncRead + Unpin,
    ) -> Result<Stored> {
        self.store_when(name, file, data, async { Ok(()) }).await
    }

    /// Encrypt and store `data`. The file only appears when `source`, where
    /// the data came from, ended well.
    async fn store_when(
        &self,
        name: &str,
        file: &str,
        mut data: impl AsyncRead + Unpin,
        source: impl Future<Output = Result<()>>,
    ) -> Result<Stored> {
        let path = file_path(name, file);
        let mut writer = BufWriter::new(self.store.clone(), path.clone());
        let written = async {
            let (mut sealer, header) = Sealer::new(&self.key, path.as_ref())?;
            let mut stored = Stored::default();
            let mut hash = Sha256::new();
            let mut frame = header;
            let mut chunk = read_chunk(&mut data).await?;
            loop {
                stored.bytes += frame.len() as u64;
                hash.update(&frame);
                writer.put(frame.into()).await?;
                if chunk.is_empty() && stored.ended {
                    break;
                }
                // Only a chunk that nothing follows is the last one.
                let next = match chunk.len() {
                    CHUNK => read_chunk(&mut data).await?,
                    _ => Vec::new(),
                };
                stored.ended = next.is_empty();
                frame = sealer.seal(&chunk, stored.ended)?;
                chunk = next;
            }
            source.await?;
            stored.sha256 = hex(&hash.finalize());
            Ok(stored)
        }
        .await;
        match written {
            Ok(stored) => {
                writer.shutdown().await.map_err(storage)?;
                Ok(stored)
            }
            Err(e) => {
                // The first error is the one that matters.
                let _ = writer.abort().await;
                Err(e)
            }
        }
    }

    /// The names in the storage, oldest first. One without a manifest is not
    /// finished.
    pub async fn names(&self) -> Result<Vec<String>> {
        let found = self.store.list_with_delimiter(None).await?;
        let mut names: Vec<String> = found
            .common_prefixes
            .iter()
            .filter_map(|p| p.filename())
            .filter(|name| check_name(name).is_ok())
            .map(str::to_string)
            .collect();
        names.sort_unstable();
        Ok(names)
    }

    /// What the backup `name` holds.
    pub async fn manifest(&self, name: &str) -> Result<Manifest> {
        check_name(name)?;
        let path = file_path(name, MANIFEST);
        let file = match self.store.get(&path).await {
            Ok(file) => file.bytes().await?,
            Err(object_store::Error::NotFound { .. }) => {
                return Err(BackupError::NotFound(name.to_string()));
            }
            Err(e) => return Err(e.into()),
        };
        let mut opener = Opener::new(&self.key, path.as_ref());
        let mut json = opener.push(&file)?;
        json.extend(opener.finish()?);
        let manifest: Manifest = serde_json::from_slice(&json)
            .map_err(|e| BackupError::Damaged(format!("{path}: {e}")))?;
        if manifest.format != FORMAT {
            return Err(BackupError::Setup(format!(
                "backup {name} was made by a newer Contentera ({})",
                manifest.version
            )));
        }
        Ok(manifest)
    }

    /// Restore the backup into new databases beside the present ones and
    /// compare every table with what the backup says. None of them stays when
    /// that fails.
    pub async fn restore(&self, name: &str) -> Result<Vec<Restored>> {
        let stamp = Utc::now().format("%Y%m%d%H%M%S");
        self.restore_as(name, &format!("restored_{stamp}")).await
    }

    /// Restore the backup into temporary databases to see that it works.
    pub async fn check(&self, name: &str) -> Result<()> {
        let suffix = format!("check_{}", &Uuid::new_v4().simple().to_string()[..12]);
        let made = self.restore_as(name, &suffix).await?;
        self.drop_all(&made).await
    }

    async fn restore_as(&self, name: &str, suffix: &str) -> Result<Vec<Restored>> {
        let manifest = self.manifest(name).await?;
        let mut made = Vec::new();
        let result = async {
            for info in &manifest.parts {
                let server = self.address(info.part)?;
                let database = new_database_name(server.database(), suffix);
                create_database(server, &database).await?;
                let target = server.with_database(&database);
                made.push(Restored {
                    part: info.part,
                    database,
                });
                self.load(name, info, &target).await?;
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => Ok(made),
            Err(e) => {
                if let Err(left) = self.drop_all(&made).await {
                    tracing::warn!(error = %left, "a database of a failed restore was not removed");
                }
                Err(e)
            }
        }
    }

    fn address(&self, part: Part) -> Result<&Address> {
        self.databases.address(part).ok_or_else(|| {
            BackupError::Setup(format!(
                "the backup holds a {part:?} database, and this server has no address for one"
            ))
        })
    }

    async fn load(&self, name: &str, info: &PartInfo, target: &Address) -> Result<()> {
        let mut conn = PgConnection::connect_with(&target.options()).await?;
        Tool::Restore
            .check(server_version(&mut conn).await?)
            .await?;
        let path = file_path(name, info.part.file());
        let mut file = match self.store.get(&path).await {
            Ok(file) => file.into_stream(),
            Err(object_store::Error::NotFound { .. }) => {
                return Err(BackupError::Damaged(format!("{path} is missing")));
            }
            Err(e) => return Err(e.into()),
        };
        // One transaction: when the file turns out to be damaged, the program
        // is stopped and nothing was restored. The roles of the old server may
        // not exist here.
        let database = format!("--dbname={}", target.database());
        let args = [
            "--single-transaction",
            "--exit-on-error",
            "--no-owner",
            "--no-privileges",
            "--no-password",
            &database,
        ];
        let mut program = Tool::Restore.start(target, &args)?;
        let mut input = program.input();
        let mut opener = Opener::new(&self.key, path.as_ref());
        while let Some(piece) = file.next().await {
            let plain = opener.push(&piece?)?;
            if input.write_all(&plain).await.is_err() {
                // It ended early and says why.
                return Err(stopped_early(program.finish().await));
            }
        }
        let rest = opener.finish()?;
        if input.write_all(&rest).await.is_err() || input.shutdown().await.is_err() {
            return Err(stopped_early(program.finish().await));
        }
        drop(input);
        program.finish().await?;

        let found = count_rows(&mut conn).await?;
        if found != info.tables {
            let differs = |t: &&String| found.get(*t) != info.tables.get(*t);
            let table = info.tables.keys().chain(found.keys()).find(differs);
            return Err(BackupError::Damaged(format!(
                "table {} does not have the rows it had",
                table.map_or("?", |t| t)
            )));
        }
        if info.part == Part::Main {
            // The transaction ids belong to the old flex server (ADR-023).
            // Without them the waiting writes are replayed.
            sqlx::query("UPDATE ochna_hybrid_redo SET flex_xid = NULL")
                .execute(&mut conn)
                .await?;
        }
        sqlx::query("ANALYZE").execute(&mut conn).await?;
        conn.close().await?;
        Ok(())
    }

    async fn drop_all(&self, made: &[Restored]) -> Result<()> {
        for r in made {
            let mut conn = PgConnection::connect_with(&self.address(r.part)?.options()).await?;
            let name = &r.database;
            sqlx::query(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {}",
                quoted(name)
            )))
            .execute(&mut conn)
            .await?;
            conn.close().await?;
        }
        Ok(())
    }

    /// Delete a backup, or what is left of an unfinished one.
    pub async fn delete(&self, name: &str) -> Result<()> {
        check_name(name)?;
        // The manifest first: from then on it is not a backup any more.
        let files = [Part::Main, Part::Flex, Part::Vault].map(Part::file);
        for file in [MANIFEST].into_iter().chain(files) {
            match self.store.delete(&file_path(name, file)).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
                Err(e) => return Err(e.into()),
            }
        }
        if let Some(folder) = &self.folder
            && let Err(e) = tokio::fs::remove_dir_all(folder.join(name)).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(storage(e));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Stored {
    bytes: u64,
    sha256: String,
    ended: bool,
}

/// An open transaction that keeps one state of a database readable.
struct Snapshot {
    part: Part,
    address: Address,
    conn: PgConnection,
    id: String,
}

struct Snapshots {
    taken_at: DateTime<Utc>,
    parts: Vec<Snapshot>,
}

impl Snapshots {
    /// Open the snapshots of all databases.
    ///
    /// Every flex save changes `flex_entities` before its part in the main
    /// database commits. A `SHARE` lock on that table waits for the saves that
    /// are under way and holds back new ones, reads go on. While it is held,
    /// whatever the main database shows as saved is also in the flex one, or
    /// is waiting to be replayed (ADR-023). The lock on schema changes does
    /// the same for the definitions of the collections.
    async fn open(databases: &Databases) -> Result<Self> {
        for attempt in 1.. {
            match Self::try_open(databases).await {
                Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("55P03") => {
                    if attempt == QUIET_TRIES {
                        return Err(BackupError::Busy);
                    }
                    tokio::time::sleep(QUIET_PAUSE).await;
                }
                other => return Ok(other?),
            }
        }
        unreachable!("the loop only ends with a result")
    }

    async fn try_open(databases: &Databases) -> Result<Self, sqlx::Error> {
        let mut schema = quiet(&databases.main).await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(DDL_LOCK_KEY)
            .execute(&mut schema)
            .await?;
        let mut flex = None;
        if let Some(address) = &databases.flex {
            let mut conn = quiet(address).await?;
            sqlx::query("LOCK TABLE flex_entities IN SHARE MODE")
                .execute(&mut conn)
                .await?;
            flex = Some(conn);
        }
        let taken_at = Utc::now();
        let mut parts = Vec::new();
        for part in [Part::Main, Part::Flex, Part::Vault] {
            if let Some(address) = databases.address(part) {
                parts.push(snapshot(part, address).await?);
            }
        }
        // Closing the connections ends their transactions.
        if let Some(conn) = flex {
            conn.close().await?;
        }
        schema.close().await?;
        Ok(Snapshots { taken_at, parts })
    }
}

/// A transaction for a lock that gives up soon.
async fn quiet(address: &Address) -> Result<PgConnection, sqlx::Error> {
    let mut conn = PgConnection::connect_with(&address.options()).await?;
    sqlx::query("BEGIN").execute(&mut conn).await?;
    sqlx::query(AssertSqlSafe(format!(
        "SET LOCAL lock_timeout = '{QUIET_WAIT}'"
    )))
    .execute(&mut conn)
    .await?;
    Ok(conn)
}

async fn snapshot(part: Part, address: &Address) -> Result<Snapshot, sqlx::Error> {
    let mut conn = PgConnection::connect_with(&address.options()).await?;
    // The transaction waits while `pg_dump` works, and counting takes time.
    for setting in ["statement_timeout", "idle_in_transaction_session_timeout"] {
        sqlx::query(AssertSqlSafe(format!("SET {setting} = 0")))
            .execute(&mut conn)
            .await?;
    }
    sqlx::query("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut conn)
        .await?;
    let id = sqlx::query_scalar("SELECT pg_export_snapshot()")
        .fetch_one(&mut conn)
        .await?;
    Ok(Snapshot {
        part,
        address: address.clone(),
        conn,
        id,
    })
}

/// The major version of the server.
async fn server_version(conn: &mut PgConnection) -> Result<u32> {
    let version: i32 = sqlx::query_scalar("SELECT current_setting('server_version_num')::int")
        .fetch_one(conn)
        .await?;
    Ok(version.unsigned_abs() / 10_000)
}

/// The number of rows of every table that is not PostgreSQL's own.
async fn count_rows(conn: &mut PgConnection) -> Result<BTreeMap<String, i64>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', n.nspname, c.relname) \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relkind = 'r' AND c.relpersistence <> 't' \
           AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_' \
         ORDER BY 1",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut counts = BTreeMap::new();
    for table in tables {
        // The name was quoted by PostgreSQL. ONLY: a child table counts itself.
        let rows = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM ONLY {table}")))
            .fetch_one(&mut *conn)
            .await?;
        counts.insert(table, rows);
    }
    Ok(counts)
}

/// An empty database with the text rules of the one at `server`.
async fn create_database(server: &Address, name: &str) -> Result<()> {
    let mut conn = PgConnection::connect_with(&server.options()).await?;
    let (encoding, collate, ctype): (String, String, String) = sqlx::query_as(
        "SELECT pg_encoding_to_char(encoding)::text, datcollate::text, datctype::text \
         FROM pg_database WHERE datname = current_database()",
    )
    .fetch_one(&mut conn)
    .await?;
    sqlx::query(AssertSqlSafe(format!(
        "CREATE DATABASE {} TEMPLATE template0 ENCODING {} LC_COLLATE {} LC_CTYPE {}",
        quoted(name),
        literal(&encoding),
        literal(&collate),
        literal(&ctype)
    )))
    .execute(&mut conn)
    .await?;
    conn.close().await?;
    Ok(())
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// PostgreSQL cuts names off after 63 bytes; the suffix must survive.
fn new_database_name(old: &str, suffix: &str) -> String {
    let mut end = old.len().min(62 - suffix.len());
    while !old.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}_{suffix}", &old[..end])
}

/// Sorted by name, backups are sorted by time.
fn new_name(now: DateTime<Utc>) -> String {
    let time = now
        .to_rfc3339_opts(SecondsFormat::Secs, true)
        .replace(':', "-");
    format!("{time}-{}", &Uuid::new_v4().simple().to_string()[..8])
}

/// Names become paths, so only what [`new_name`] makes is one.
fn check_name(name: &str) -> Result<()> {
    let fits = name.len() == 29 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    fits.then_some(())
        .ok_or_else(|| BackupError::NotFound(name.chars().take(40).collect()))
}

fn file_path(name: &str, file: &str) -> Path {
    Path::from_iter([name, file])
}

/// The next [`CHUNK`] bytes, or fewer at the end.
async fn read_chunk(data: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let mut chunk = Vec::with_capacity(CHUNK);
    data.take(CHUNK as u64)
        .read_to_end(&mut chunk)
        .await
        .map_err(|e| BackupError::Tool(format!("the data cannot be read: {e}")))?;
    Ok(chunk)
}

fn storage(e: std::io::Error) -> BackupError {
    BackupError::Storage(e.to_string())
}

fn stopped_early(end: Result<()>) -> BackupError {
    end.err()
        .unwrap_or_else(|| BackupError::Tool("pg_restore stopped before the end".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_backups_become_paths() {
        assert!(check_name(&new_name(Utc::now())).is_ok());
        for bad in ["", "..", "../../../etc/passwd-aaaaaaaaaa", "a/b"] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_restored_database_keeps_its_suffix() {
        assert_eq!(new_database_name("site", "check_1"), "site_check_1");
        let long = new_database_name(&"é".repeat(40), "check_1");
        assert!(long.len() <= 63 && long.ends_with("_check_1"), "{long}");
    }
}
