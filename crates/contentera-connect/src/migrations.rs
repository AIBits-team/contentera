//! How the parts of the main database that are not collections get their
//! tables: idempotent SQL steps embedded in the binary, recorded with a
//! checksum in a table of their own.
//!
//! Everything runs in ONE transaction that holds a transaction-level
//! advisory lock, so nodes that start at the same time take turns: the later
//! ones see every step recorded and do nothing. A failing step leaves no
//! partial state.

use contentera_core::{Error, Result};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgPool};

/// One embedded step.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub name: &'static str,
    pub sql: &'static str,
}

/// The steps of one part, in order.
pub(crate) struct Migrations {
    /// For messages, such as "change set".
    pub what: &'static str,
    /// Where applied steps are recorded.
    pub table: &'static str,
    /// The key of the advisory lock; every part has its own.
    pub lock: i64,
    /// Never edit a released step (its checksum changes, and nodes refuse to
    /// start): append a new one.
    pub steps: &'static [Step],
}

/// Hex sha256 of a step's SQL.
fn checksum(sql: &str) -> String {
    Sha256::digest(sql.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Migrations {
    /// Apply all pending steps. Returns the names of those applied by this call.
    pub async fn run(&self, pool: &PgPool) -> Result<Vec<&'static str>> {
        let Migrations { what, table, .. } = self;
        let mut tx = pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(self.lock)
            .execute(&mut *tx)
            .await?;
        sqlx::query(AssertSqlSafe(format!(
            "CREATE TABLE IF NOT EXISTS {table} (\
                name       text        PRIMARY KEY, \
                applied_at timestamptz NOT NULL DEFAULT now(), \
                checksum   text        NOT NULL)"
        )))
        .execute(&mut *tx)
        .await?;
        let applied: Vec<(String, String)> =
            sqlx::query_as(AssertSqlSafe(format!("SELECT name, checksum FROM {table}")))
                .fetch_all(&mut *tx)
                .await?;

        let mut newly = Vec::new();
        for step in self.steps {
            let sum = checksum(step.sql);
            if let Some((_, recorded)) = applied.iter().find(|(n, _)| n == step.name) {
                if *recorded != sum {
                    return Err(Error::Internal(format!(
                        "{what} migration {} was modified after being applied (checksum mismatch)",
                        step.name
                    )));
                }
                continue;
            }
            sqlx::raw_sql(step.sql)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    Error::Internal(format!("{what} migration {} failed: {e}", step.name))
                })?;
            sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO {table} (name, checksum) VALUES ($1, $2)"
            )))
            .bind(step.name)
            .bind(&sum)
            .execute(&mut *tx)
            .await?;
            newly.push(step.name);
        }
        // Unknown applied steps mean that a newer binary ran here.
        for (name, _) in &applied {
            if !self.steps.iter().any(|s| s.name == name) {
                tracing::warn!(step = %name, "database has a {what} migration this binary does not know");
            }
        }
        tx.commit().await?;
        if !newly.is_empty() {
            tracing::info!(steps = ?newly, "applied {what} migrations");
        }
        Ok(newly)
    }
}

#[cfg(test)]
mod tests {
    use crate::{accounts, change_sets, log, schema::DDL_LOCK_KEY};

    #[test]
    fn steps_are_unique_sorted_and_nonempty() {
        for m in [
            &accounts::MIGRATIONS,
            &change_sets::MIGRATIONS,
            &log::MIGRATIONS,
        ] {
            let names: Vec<_> = m.steps.iter().map(|s| s.name).collect();
            let mut sorted = names.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(names, sorted);
            assert!(m.steps.iter().all(|s| !s.sql.trim().is_empty()));
        }
    }

    #[test]
    fn every_part_has_its_own_lock() {
        let mut keys = [
            accounts::MIGRATIONS.lock,
            change_sets::MIGRATIONS.lock,
            log::MIGRATIONS.lock,
            DDL_LOCK_KEY,
        ];
        keys.sort_unstable();
        assert!(keys.windows(2).all(|k| k[0] != k[1]));
    }
}
