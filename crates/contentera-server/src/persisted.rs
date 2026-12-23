//! GraphQL persisted queries (ADR-030): stored documents, run by name or by
//! the sha256 of their text, and the change set operations that add and drop
//! them (`{"kind": "ext", "domain": "graphql", "op":
//! "persisted_query.add" | "persisted_query.drop", "payload": {...}}`).

use async_trait::async_trait;
use contentera_audit::{ActivityRecord, Actor, AuditService};
use contentera_auth::Accountability;
use contentera_changeset::{
    ChangeOp, ExtApplied, ExtCx, ExtPlan, GateError, OpHandler, ext_payload, invalid_ext,
};
use contentera_connect::{PersistedQuery, Session};
use contentera_query::QueryError;
use contentera_schema::OpClass;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::settings::{changed_by, db_error};

/// Lower-case hex sha256 of a query text, as clients send it.
pub fn sha256_hex(query: &str) -> String {
    Sha256::digest(query.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What may be stored: a name of letters, digits, `_` and `-` starting with
/// a letter (at most 100), a document that parses, a short description.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NewQuery {
    pub name: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl NewQuery {
    pub fn check(&self) -> Result<(), String> {
        check_name(&self.name)?;
        contentera_graphql::persisted::check(&self.query)?;
        if self
            .description
            .as_ref()
            .is_some_and(|d| d.chars().count() > 1000)
        {
            return Err("the description is longer than 1000 characters".into());
        }
        Ok(())
    }
}

pub fn check_name(name: &str) -> Result<(), String> {
    let mut c = name.chars();
    let ok = name.len() <= 100
        && c.next().is_some_and(|f| f.is_ascii_alphabetic())
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "'{name}' is not a persisted query name (a letter, then letters, digits, _ or -, at most 100)"
        ))
    }
}

/// Store a checked query. `Err` says what it clashes with.
pub async fn add(
    session: &mut Session,
    q: &NewQuery,
    by: Option<Uuid>,
) -> Result<Result<PersistedQuery, String>, QueryError> {
    let hash = sha256_hex(&q.query);
    let stored = session
        .add_persisted_query(&q.name, &hash, &q.query, q.description.as_deref(), by)
        .await?;
    Ok(stored.ok_or_else(|| {
        format!(
            "a persisted query named '{}' or with the same text (sha256 {hash}) already exists",
            q.name
        )
    }))
}

/// Record `graphql.persisted_query_<verb>` in the activity log, in `session`.
pub async fn record(
    audit: &AuditService,
    session: &mut Session,
    who: &Accountability,
    verb: &str,
    q: &PersistedQuery,
    change_set: Option<Uuid>,
) -> Result<(), contentera_audit::AuditError> {
    let a = ActivityRecord::new(
        Actor::from_accountability(who),
        format!("graphql.persisted_query_{verb}"),
    )
    .item("$graphql_persisted_queries", &q.name)
    .change_set(change_set)
    .ip(who.ip.clone())
    .summary(json!({ "name": q.name, "sha256": q.sha256 }));
    audit.record(session.conn(), a, None).await.map(|_| ())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DropPayload {
    name: String,
}

enum Op {
    Add(NewQuery),
    Drop(String),
}

fn parse(op: &str, payload: &Value) -> Result<Op, GateError> {
    match op {
        "persisted_query.add" => {
            let q: NewQuery = ext_payload(op, payload)?;
            q.check().map_err(invalid_ext)?;
            Ok(Op::Add(q))
        }
        "persisted_query.drop" => {
            let p: DropPayload = ext_payload(op, payload)?;
            check_name(&p.name).map_err(invalid_ext)?;
            Ok(Op::Drop(p.name))
        }
        other => Err(invalid_ext(format!(
            "unknown graphql operation '{other}' (expected persisted_query.add or persisted_query.drop)"
        ))),
    }
}

/// The `graphql` extension domain.
pub struct GraphqlOps {
    pub audit: AuditService,
}

#[async_trait]
impl OpHandler for GraphqlOps {
    fn domain(&self) -> &'static str {
        "graphql"
    }

    fn validate(&self, op: &str, payload: &Value) -> Result<ExtPlan, GateError> {
        Ok(match parse(op, payload)? {
            Op::Add(q) => ExtPlan::new(
                OpClass::Instant,
                format!("add GraphQL persisted query '{}'", q.name),
            ),
            // Clients that run it by name or hash stop working.
            Op::Drop(name) => ExtPlan::new(
                OpClass::Destructive,
                format!("drop GraphQL persisted query '{name}'"),
            ),
        })
    }

    async fn apply(
        &self,
        session: &mut Session,
        cx: &ExtCx<'_>,
        op: &str,
        payload: &Value,
    ) -> Result<ExtApplied, GateError> {
        let log = |e: contentera_audit::AuditError| GateError {
            status: 500,
            code: "internal_error".into(),
            message: format!("activity log: {e}"),
        };
        match parse(op, payload)? {
            Op::Add(q) => {
                let stored = add(session, &q, changed_by(cx.who))
                    .await
                    .map_err(db_error)?
                    .map_err(|message| GateError {
                        status: 409,
                        code: "conflict".into(),
                        message,
                    })?;
                if cx.change_set.is_some() {
                    record(&self.audit, session, cx.who, "add", &stored, cx.change_set)
                        .await
                        .map_err(log)?;
                }
                Ok(ExtApplied {
                    affected_rows: 1,
                    inverse: Some(vec![ChangeOp::Ext {
                        domain: "graphql".into(),
                        op: "persisted_query.drop".into(),
                        payload: json!({ "name": stored.name }),
                    }]),
                    warnings: Vec::new(),
                })
            }
            Op::Drop(name) => {
                let gone = session
                    .drop_persisted_query(&name)
                    .await
                    .map_err(db_error)?
                    .ok_or_else(|| GateError {
                        status: 404,
                        code: "not_found".into(),
                        message: format!("no persisted query '{name}'"),
                    })?;
                if cx.change_set.is_some() {
                    record(&self.audit, session, cx.who, "drop", &gone, cx.change_set)
                        .await
                        .map_err(log)?;
                }
                Ok(ExtApplied {
                    affected_rows: 1,
                    inverse: Some(vec![ChangeOp::Ext {
                        domain: "graphql".into(),
                        op: "persisted_query.add".into(),
                        payload: serde_json::to_value(NewQuery {
                            name: gone.name,
                            query: gone.query,
                            description: gone.description,
                        })
                        .unwrap_or_default(),
                    }]),
                    warnings: vec![
                        "clients that run this query by name or hash get persisted_query_not_found until it is added again"
                            .into(),
                    ],
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hashes_and_payloads() {
        assert!(check_name("recentPosts").is_ok());
        assert!(check_name("posts-by_author2").is_ok());
        for bad in ["", "1x", "a b", "a.b", &"a".repeat(101)] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let add = json!({"name": "recent", "query": "{ post { id } }"});
        assert!(matches!(parse("persisted_query.add", &add), Ok(Op::Add(_))));
        assert!(matches!(
            parse("persisted_query.drop", &json!({"name": "recent"})),
            Ok(Op::Drop(_))
        ));
        assert!(
            parse(
                "persisted_query.add",
                &json!({"name": "recent", "query": "{"})
            )
            .is_err()
        );
        assert!(parse("persisted_query.add", &json!({"name": "recent"})).is_err());
        assert!(parse("persisted_query.rename", &add).is_err());
    }
}
