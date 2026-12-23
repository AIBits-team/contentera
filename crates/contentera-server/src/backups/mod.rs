//! Backup plans (DC13): one node makes, tests, restores and deletes the
//! backups of Contentera's own databases, one after the other. The plan and
//! what is asked for are in the main database, so any `api` node can take a
//! request. The files are made by [`contentera_connect::backup`].

pub mod plan;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{TimeDelta, Utc};
use contentera_connect::{
    Database, Duty,
    backup::{
        Address, BackupError, BackupKey, Backups, Databases,
        place::{self, S3},
        records::RunRow,
    },
};
use contentera_core::{Error, Result};
use contentera_query::QueryError;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::leader::{self, LeaderFlag};

/// How often the leader looks for something to do.
const POLL: Duration = Duration::from_secs(10);
/// How often the list is compared with what is in the storage.
const SYNC_EVERY: Duration = Duration::from_secs(3600);
/// How many runs are looked at.
pub const RUNS_READ: i64 = 50;

#[derive(Debug, Clone)]
enum Place {
    Folder(String),
    S3(S3),
}

/// `CONTENTERA_BACKUP_*`. Where backups go is a setting of the server and not
/// of the plan: who may change the plan cannot send the data somewhere else.
#[derive(Debug, Clone)]
pub struct BackupOptions {
    /// `None` when another node makes the backups.
    databases: Option<Databases>,
    place: Place,
    key: BackupKey,
    pub poll: Duration,
}

impl BackupOptions {
    /// `None` when backups are not set up.
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>) -> Result<Option<Self>> {
        let get = |name: &str| {
            let value = get(name)?.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let config = |e: BackupError| Error::Config(format!("backups: {e}"));
        let (to, key) = match (get("CONTENTERA_BACKUP_TO"), get("CONTENTERA_BACKUP_KEY")) {
            (None, None) => return Ok(None),
            (Some(to), Some(key)) => (to, BackupKey::parse(&key).map_err(config)?),
            _ => {
                return Err(Error::Config(
                    "backups need both CONTENTERA_BACKUP_TO and CONTENTERA_BACKUP_KEY".into(),
                ));
            }
        };
        let place = match to.strip_prefix("s3://") {
            None => Place::Folder(to),
            Some(rest) => {
                let (bucket, prefix) = rest.split_once('/').unwrap_or((rest, ""));
                let needed = |name: &str| {
                    get(name)
                        .ok_or_else(|| Error::Config(format!("backups to S3 storage need {name}")))
                };
                Place::S3(S3 {
                    bucket: bucket.to_string(),
                    prefix: prefix.trim_matches('/').to_string(),
                    region: get("CONTENTERA_BACKUP_S3_REGION")
                        .unwrap_or_else(|| "us-east-1".into()),
                    endpoint: get("CONTENTERA_BACKUP_S3_ENDPOINT"),
                    access_key: needed("CONTENTERA_BACKUP_S3_ACCESS_KEY_ID")?,
                    secret_key: needed("CONTENTERA_BACKUP_S3_SECRET_ACCESS_KEY")?,
                })
            }
        };
        let address = |name: &str| {
            get(name)
                .map(|url| Address::parse(&url))
                .transpose()
                .map_err(|e| Error::Config(format!("backups: {name}: {e}")))
        };
        let databases = match address("DATABASE_URL")? {
            Some(main) => Some(Databases {
                main,
                flex: address("CONTENTERA_FLEX_DATABASE_URL")?,
                // Of the owner: the server's own user may not read all of it.
                vault: address("CONTENTERA_BACKUP_VAULT_DATABASE_URL")?,
            }),
            None if get("CONTENTERA_CONNECT_URL").is_some() => None,
            None => return Err(Error::Config("backups need DATABASE_URL".into())),
        };
        Ok(Some(BackupOptions {
            databases,
            place,
            key,
            poll: POLL,
        }))
    }

    fn open(&self) -> Result<Backups, BackupError> {
        let databases = self.databases.clone().ok_or_else(|| {
            BackupError::Setup("this server does not know the address of the database".into())
        })?;
        let place = match &self.place {
            Place::Folder(path) => place::folder(path)?,
            Place::S3(s3) => place::s3(s3)?,
        };
        Ok(Backups::new(databases, place, self.key.clone()))
    }

    /// For the Backups screen. Nothing in it is secret.
    pub fn describe(&self, flex: bool, secret_manager: bool) -> Value {
        let vault = self.databases.as_ref().is_some_and(|d| d.vault.is_some());
        let (kind, place) = match &self.place {
            Place::Folder(path) => ("folder", path.clone()),
            Place::S3(s3) => ("s3", format!("{}/{}", s3.bucket, s3.prefix)),
        };
        json!({
            "kind": kind,
            "place": place.trim_end_matches('/'),
            "key_id": self.key.id(),
            "flex": flex,
            // `false`: there are secrets, and no backup has them.
            "secrets": (secret_manager || vault).then_some(vault),
        })
    }
}

/// Keep to the plan, on one node at a time.
pub fn spawn(
    db: Database,
    options: BackupOptions,
    retry: Duration,
    flag: LeaderFlag,
) -> tokio::task::JoinHandle<()> {
    let poll = options.poll;
    let worker = Arc::new(Mutex::new(Worker::new(db.clone(), options)));
    leader::spawn(db, Duty::Backups, "backups", poll, retry, flag, move || {
        let worker = worker.clone();
        async move {
            if let Err(e) = worker.lock().await.pass().await {
                tracing::warn!(error = %e, "looking after the backups failed");
            }
        }
    })
}

/// The node that makes the backups.
pub struct Worker {
    db: Database,
    options: BackupOptions,
    synced: Option<Instant>,
}

impl Worker {
    pub fn new(db: Database, options: BackupOptions) -> Self {
        Worker {
            db,
            options,
            synced: None,
        }
    }

    /// Do everything that waits or is due.
    pub async fn pass(&mut self) -> Result<(), QueryError> {
        self.db
            .tidy_backup_runs("The server stopped before this was finished.")
            .await?;
        let backups = match self.options.open() {
            Ok(backups) => backups,
            // Whoever asks for a backup has to learn why there is none.
            Err(e) => {
                self.plan_ahead().await?;
                while let Some(run) = self.db.start_backup_run().await? {
                    self.end(&run, None, Err(e.to_string())).await?;
                }
                return Ok(());
            }
        };
        if self.synced.is_none_or(|t| t.elapsed() >= SYNC_EVERY) {
            match sync(&self.db, &backups).await {
                Ok(()) => self.synced = Some(Instant::now()),
                Err(e) => tracing::warn!(error = %e, "the backup storage cannot be listed"),
            }
        }
        loop {
            self.plan_ahead().await?;
            let Some(run) = self.db.start_backup_run().await? else {
                return Ok(());
            };
            self.run(&backups, &run).await?;
        }
    }

    /// Ask for what the plan wants.
    async fn plan_ahead(&self) -> Result<(), QueryError> {
        let now = Utc::now();
        let plan = self.db.backup_plan().await?;
        let known = self.db.backups().await?;
        let runs = self.db.backup_runs(RUNS_READ).await?;
        if plan::is_due(&plan, known.first(), &runs, now) {
            return self.db.plan_backup_run("backup", None).await;
        }
        let check = plan::to_check(&plan, &known, now).map(|b| ("check", b.name.as_str()));
        let delete = plan::to_delete(&plan, &known, now);
        for (kind, name) in check
            .into_iter()
            .chain(delete.into_iter().map(|name| ("delete", name)))
        {
            if !plan::is_tried(&runs, kind, Some(name), now) {
                self.db.plan_backup_run(kind, Some(name)).await?;
            }
        }
        Ok(())
    }

    async fn run(&self, backups: &Backups, run: &RunRow) -> Result<(), QueryError> {
        let name = run.backup.as_deref().unwrap_or_default();
        let mut made = None;
        let end = match run.kind.as_str() {
            "backup" => match backups.take().await {
                Ok(manifest) => {
                    self.db.add_backup(&manifest).await?;
                    tracing::info!(
                        backup = manifest.name,
                        bytes = manifest.bytes(),
                        "backup made"
                    );
                    made = Some(manifest.name);
                    Ok(None)
                }
                Err(e) => Err(e),
            },
            "check" => {
                let end = backups.check(name).await;
                match &end {
                    // They say nothing about the backup.
                    Err(
                        BackupError::Setup(_)
                        | BackupError::Database(_)
                        | BackupError::Storage(_)
                        | BackupError::Busy,
                    ) => {}
                    _ => {
                        let error = end.as_ref().err().map(ToString::to_string);
                        self.db.set_backup_checked(name, error.as_deref()).await?;
                    }
                }
                end.map(|()| None)
            }
            "restore" => backups.restore(name).await.map(|databases| {
                Some(json!(
                    databases
                        .iter()
                        .map(|r| json!({"part": r.part, "database": r.database}))
                        .collect::<Vec<_>>()
                ))
            }),
            _ => match backups.delete(name).await {
                Ok(()) => {
                    self.db.drop_backup(name).await?;
                    Ok(None)
                }
                Err(e) => Err(e),
            },
        };
        self.end(run, made.as_deref(), end.map_err(|e| e.to_string()))
            .await
    }

    async fn end(
        &self,
        run: &RunRow,
        backup: Option<&str>,
        end: Result<Option<Value>, String>,
    ) -> Result<(), QueryError> {
        if let Err(error) = &end {
            tracing::error!(
                kind = run.kind,
                backup = run.backup,
                error,
                "backup run failed"
            );
        }
        self.db.end_backup_run(run.id, backup, end).await
    }
}

/// Bring the list up to date with the storage. A new server that is given the
/// storage and the key of an old one finds the backups that way.
async fn sync(db: &Database, backups: &Backups) -> Result<(), BackupError> {
    let failed = |e: QueryError| BackupError::Database(e.to_string());
    let stored = backups.names().await?;
    let known = db.backups().await.map_err(failed)?;
    // Names start with the time, so they can be compared with one.
    let abandoned = (Utc::now() - TimeDelta::days(1))
        .format("%Y-%m-%dT%H-%M-%SZ")
        .to_string();
    for name in &stored {
        if known.iter().any(|b| b.name == *name) {
            continue;
        }
        match backups.manifest(name).await {
            Ok(manifest) => db.add_backup(&manifest).await.map_err(failed)?,
            Err(BackupError::NotFound(_)) if *name < abandoned => backups.delete(name).await?,
            Err(BackupError::NotFound(_)) => {}
            Err(e) => tracing::warn!(backup = name, error = %e, "a backup cannot be read"),
        }
    }
    db.keep_backups(&stored).await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(pairs: &[(&str, &str)]) -> Result<Option<BackupOptions>> {
        let key = "ab".repeat(32);
        BackupOptions::from_lookup(&|name| match name {
            "DATABASE_URL" => Some("postgres://u:dbpass@h/site".into()),
            _ => {
                let (_, value) = pairs.iter().find(|(n, _)| *n == name)?;
                Some(value.replace("KEY", &key))
            }
        })
    }

    #[test]
    fn backups_are_off_until_they_are_set_up() {
        assert!(options(&[]).unwrap().is_none());
        assert!(options(&[("CONTENTERA_BACKUP_TO", " ")]).unwrap().is_none());
        assert!(options(&[("CONTENTERA_BACKUP_TO", "/b")]).is_err());
        assert!(options(&[("CONTENTERA_BACKUP_KEY", "KEY")]).is_err());
    }

    #[test]
    fn a_place_is_a_folder_or_a_bucket() {
        let folder = [
            ("CONTENTERA_BACKUP_TO", "/b"),
            ("CONTENTERA_BACKUP_KEY", "KEY"),
        ];
        let shown = options(&folder).unwrap().unwrap().describe(false, true);
        assert_eq!(
            (&shown["kind"], &shown["place"]),
            (&json!("folder"), &json!("/b"))
        );
        assert_eq!(shown["secrets"], false);

        let mut bucket = vec![
            ("CONTENTERA_BACKUP_TO", "s3://mine/some/folder/"),
            ("CONTENTERA_BACKUP_KEY", "KEY"),
            ("CONTENTERA_BACKUP_S3_ACCESS_KEY_ID", "id"),
        ];
        let err = options(&bucket).unwrap_err().to_string();
        assert!(
            err.contains("CONTENTERA_BACKUP_S3_SECRET_ACCESS_KEY"),
            "{err}"
        );
        bucket.push(("CONTENTERA_BACKUP_S3_SECRET_ACCESS_KEY", "s3cret"));
        let made = options(&bucket).unwrap().unwrap();
        let shown = made.describe(false, false);
        assert_eq!(shown["place"], "mine/some/folder");
        assert_eq!(shown["secrets"], Value::Null);
        let printed = format!("{made:?}{shown}");
        for secret in ["s3cret", "abab", "dbpass"] {
            assert!(!printed.contains(secret), "{secret}");
        }
    }
}
