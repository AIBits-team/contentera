//! Playing one logical operation through one protocol.
//!
//! REST and GraphQL requests come from `contentera_graphql::parity::Parity`
//! (which renders a [`LogicalOp`] for both), SOAP requests from
//! `contentera_soap::parity` (which renders a [`Call`]). Every reply goes back
//! through that crate's `*_outcome` function and is then reduced to [`Raw`],
//! the one shape the runner compares.

use contentera_graphql::parity::{GraphqlRequest, Outcome as GqlOutcome, Parity, RestReply};
use contentera_query::{Filter, ItemVersion, SortSpec, Target};
use contentera_schema::{CollectionDef, SchemaSnapshot};
use contentera_soap::{
    Call, ListArgs, SoapVersion,
    parity::{HttpReply, HttpRequest, Outcome as SoapOutcome},
};
use serde_json::{Map, Value as Json, json};
use uuid::Uuid;

use crate::{
    scenario::{BulkTarget, Op, Proto, collection_of},
    world::{Client, World, substitute},
};

/// A protocol's answer before ids and types are normalised.
#[derive(Debug, Clone, PartialEq)]
pub enum Raw {
    Ok {
        /// `null`, a row or an array of rows.
        data: Json,
        total_count: Option<u64>,
    },
    Err {
        code: String,
        status: u16,
        details: Json,
    },
    /// The operation cannot be written in this protocol; nothing was sent.
    NotExpressible(String),
}

/// The operation with `$row:` / `$user:` references resolved and `*` field
/// lists expanded against the live schema.
pub fn resolve(world: &World, op: &Op, snapshot: &SchemaSnapshot) -> Op {
    let mut op = op.clone();
    let sub = |j: &mut Json| substitute(j, &world.rows, &world.users);
    let sub_s = |s: &mut String| {
        let mut j = Json::String(std::mem::take(s));
        substitute(&mut j, &world.rows, &world.users);
        *s = j.as_str().unwrap_or_default().to_string();
    };
    let target = |t: &mut BulkTarget| match t {
        BulkTarget::Keys(k) => k.iter_mut().for_each(sub_s),
        BulkTarget::Filter(f) => sub(f),
    };
    match &mut op {
        Op::List(l) | Op::ListDraft(l) => {
            if let Some(f) = &mut l.filter {
                sub(f);
            }
        }
        Op::Get { id, .. }
        | Op::Delete { id, .. }
        | Op::GetDraft { id, .. }
        | Op::DraftInfo { id, .. }
        | Op::DiscardDraft { id, .. } => sub_s(id),
        Op::UpdateExpect { id, data, .. } => {
            sub_s(id);
            sub(data);
        }
        Op::Create { data, .. } => sub(data),
        Op::CreateMany { data, .. } => data.iter_mut().for_each(sub),
        Op::Update { id, data, .. } => {
            sub_s(id);
            sub(data);
        }
        Op::UpdateMany {
            target: t, data, ..
        } => {
            target(t);
            sub(data);
        }
        Op::DeleteMany { target: t, .. } => target(t),
        Op::Workflow { id, .. } => sub_s(id),
    }
    let all = |collection: &str| {
        let mut out: Vec<String> = contentera_schema::ident::SYSTEM_COLUMNS
            .iter()
            .map(|s| s.to_string())
            .collect();
        if let Some(c) = snapshot.collection(collection) {
            out.extend(c.fields.iter().map(|f| f.name.clone()));
        }
        out
    };
    let c = collection_of(&op).to_string();
    match &mut op {
        Op::List(l) | Op::ListDraft(l) if l.fields == ["*"] => l.fields = all(&c),
        Op::Get { fields, .. }
        | Op::GetDraft { fields, .. }
        | Op::UpdateExpect { fields, .. }
        | Op::DiscardDraft { fields, .. }
        | Op::Create { fields, .. }
        | Op::CreateMany { fields, .. }
        | Op::Update { fields, .. }
        | Op::UpdateMany { fields, .. }
        | Op::Workflow { fields, .. }
            if fields == &["*"] =>
        {
            *fields = all(&c)
        }
        _ => {}
    }
    op
}

/// The snapshot plus an empty collection of the operation's name when the
/// schema has none, so the parity helper can still render a request that the
/// server must then refuse.
fn parity_for(snapshot: &SchemaSnapshot, op: &Op) -> Parity {
    let name = collection_of(op);
    let mut s = snapshot.clone();
    if s.collection(name).is_none() {
        s.collections
            .insert(name.to_string(), CollectionDef::new(name, vec![]));
    }
    Parity::new(s)
}

/// Run `op` (already resolved) through `proto` as the client's principal.
pub async fn run(client: &Client, snapshot: &SchemaSnapshot, proto: Proto, op: &Op) -> Raw {
    let parity = parity_for(snapshot, op);
    match proto {
        Proto::Rest => {
            let mut r = parity.rest_request(op);
            if let Op::Get { fields, .. } = op
                && let Some((relation, _)) = fields.iter().find_map(|f| f.split_once('.'))
            {
                r.path.push_str(&format!("&expand={relation}"));
            }
            let headers: Vec<(String, String)> = r
                .body
                .iter()
                .map(|_| ("content-type".to_string(), "application/json".to_string()))
                .collect();
            let reply = client
                .request(
                    &r.method,
                    &r.path,
                    &headers,
                    r.body
                        .map(|b| b.to_string().into_bytes())
                        .unwrap_or_default(),
                )
                .await;
            let reply = RestReply {
                status: reply.status,
                body: reply.json(),
            };
            with_details(from_gql(parity.rest_outcome(op, &reply)), || {
                reply.body["error"]["details"].clone()
            })
        }
        Proto::GraphQl => {
            let mut selection = op.clone();
            let mut ids = Vec::new();
            let mut pages = Vec::new();
            let def = snapshot.collection(collection_of(op));
            if let Op::Get { fields, .. } | Op::Create { fields, .. } | Op::Update { fields, .. } =
                &mut selection
            {
                for field in fields {
                    if let Some((name, child)) = field.split_once('.') {
                        if def.is_some_and(|c| c.relations.iter().any(|r| r.name == name)) {
                            *field = format!("{name} {{ {child} }}");
                        } else {
                            pages.push(name.to_owned());
                            *field = format!("{name} {{ items {{ {child} }} }}");
                        }
                    } else if def.is_some_and(|c| {
                        c.relations
                            .iter()
                            .any(|r| r.name == *field && r.is_many_to_many())
                    }) {
                        ids.push(field.clone());
                        field.push_str(" { id }");
                    }
                }
            }
            // GraphQL filters on related rows. For an unrestricted principal
            // a matching target id means membership, and no target means empty.
            if let Op::List(l) = &mut selection
                && let Some(filter) = &mut l.filter
                && let Some(obj) = filter.as_object()
                && obj.len() == 1
                && let Some((key, test)) = obj.iter().next()
                && test.as_object().is_some_and(|o| o.len() == 1)
                && def.is_some_and(|c| {
                    c.relations
                        .iter()
                        .any(|r| r.name == *key && r.is_many_to_many())
                })
            {
                if let Some(id) = test.get("_contains") {
                    *filter = json!({key:{"id":{"_eq":id}}});
                } else if test.get("_empty") == Some(&Json::Bool(true)) {
                    *filter = json!({"_not":{key:{"id":{"_nnull":true}}}});
                }
            }
            let GraphqlRequest { query, variables } = parity.graphql_request(&selection);
            let (_, body) = client
                .json(
                    "POST",
                    "/graphql",
                    Some(&json!({"query": query, "variables": variables})),
                )
                .await;
            let mut raw = with_details(from_gql(parity.graphql_outcome(op, &body)), || {
                body["errors"][0]["extensions"]["details"].clone()
            });
            if let Raw::Ok { data, .. } = &mut raw {
                for key in ids {
                    if let Some(rows) = data[&key].as_array_mut() {
                        for row in rows {
                            *row = row["id"].take();
                        }
                    }
                }
                for key in pages {
                    data[&key] = data[&key]["items"].take();
                }
            }
            raw
        }
        Proto::Soap11 | Proto::Soap12 => {
            if matches!(op,Op::Get{fields,..} if fields.iter().any(|f|f.contains('.'))) {
                return Raw::NotExpressible("SOAP has no expand".into());
            }
            let version = if proto == Proto::Soap11 {
                SoapVersion::V11
            } else {
                SoapVersion::V12
            };
            let call = match to_call(op) {
                Ok(c) => c,
                Err(why) => return Raw::NotExpressible(why),
            };
            let req = contentera_soap::parity::soap_request(snapshot, &call, version);
            let reply = send(client, req).await;
            let raw = from_soap(
                op,
                contentera_soap::parity::soap_outcome(snapshot, &call, &reply),
            );
            with_details(raw, || {
                contentera_soap::client::parse_response(snapshot, collection_of(op), &reply.body)
                    .err()
                    .and_then(|e| e.details)
                    .unwrap_or_default()
            })
        }
    }
}

// Other errors still compare by code and status. ADR-019 also guarantees
// the field, relation and target in invalid_reference responses.
fn with_details(mut raw: Raw, read: impl FnOnce() -> Json) -> Raw {
    if let Raw::Err { code, details, .. } = &mut raw
        && code == "invalid_reference"
    {
        *details = read();
    }
    raw
}

async fn send(client: &Client, r: HttpRequest) -> HttpReply {
    let reply = client.request(&r.method, &r.path, &r.headers, r.body).await;
    HttpReply {
        status: reply.status,
        body: reply.body,
    }
}

fn from_gql(o: GqlOutcome) -> Raw {
    match o {
        GqlOutcome::Ok { data, total_count } => Raw::Ok { data, total_count },
        GqlOutcome::Err { code, status } => Raw::Err {
            code,
            status,
            details: Json::Null,
        },
    }
}

fn project(row: &Map<String, Json>, fields: &[String]) -> Json {
    Json::Object(
        fields
            .iter()
            .filter_map(|f| row.get(f).map(|v| (f.clone(), v.clone())))
            .collect(),
    )
}

fn from_soap(op: &Op, o: SoapOutcome) -> Raw {
    let ok = |data| Raw::Ok {
        data,
        total_count: None,
    };
    match o {
        SoapOutcome::Failed { status, code } => {
            if matches!(op, Op::Get { .. } | Op::GetDraft { .. })
                && status == 404
                && code == "not_found"
            {
                ok(Json::Null)
            } else {
                Raw::Err {
                    code,
                    status,
                    details: Json::Null,
                }
            }
        }
        SoapOutcome::Deleted => ok(Json::Null),
        SoapOutcome::Rows { rows, total_count } => {
            let rows: Vec<Map<String, Json>> = rows;
            match op {
                Op::List(_) | Op::ListDraft(_) => Raw::Ok {
                    data: Json::Array(rows.into_iter().map(Json::Object).collect()),
                    total_count,
                },
                Op::Get { .. } | Op::GetDraft { .. } | Op::DraftInfo { .. } => {
                    ok(rows.into_iter().next().map_or(Json::Null, Json::Object))
                }
                Op::Create { fields, .. }
                | Op::Update { fields, .. }
                | Op::UpdateExpect { fields, .. }
                | Op::DiscardDraft { fields, .. }
                | Op::Workflow { fields, .. } => {
                    ok(rows.first().map_or(Json::Null, |r| project(r, fields)))
                }
                Op::CreateMany { fields, .. } | Op::UpdateMany { fields, .. } => ok(Json::Array(
                    rows.iter().map(|r| project(r, fields)).collect(),
                )),
                Op::Delete { .. } | Op::DeleteMany { .. } => ok(Json::Null),
            }
        }
    }
}

// ------------------------------------------------------------------ SOAP

fn uuid(s: &str) -> Result<Uuid, String> {
    Uuid::parse_str(s)
        .map_err(|_| format!("'{s}' is not a UUID, which the SOAP `Uuid` type requires"))
}

fn filter(v: &Json) -> Result<Filter, String> {
    Filter::from_json(v).map_err(|e| format!("the SOAP filter schema cannot say it: {e}"))
}

fn record(v: &Json) -> Result<Map<String, Json>, String> {
    v.as_object()
        .cloned()
        .ok_or_else(|| "an item must be a structure in SOAP".to_string())
}

fn target(t: &BulkTarget) -> Result<Option<Target>, String> {
    Ok(match t {
        BulkTarget::Keys(k) if k.is_empty() => None,
        BulkTarget::Keys(k) => Some(Target::Ids(
            k.iter()
                .map(|s| uuid(s).map(Into::into))
                .collect::<Result<_, _>>()?,
        )),
        BulkTarget::Filter(f) => Some(Target::Filter(filter(f)?)),
    })
}

/// The SOAP form of a logical operation, or why SOAP cannot say it.
pub fn to_call(op: &Op) -> Result<Call, String> {
    Ok(match op {
        Op::List(l) | Op::ListDraft(l) => Call::List {
            collection: l.collection.clone(),
            args: ListArgs {
                fields: Some(l.fields.clone()),
                filter: l.filter.as_ref().map(filter).transpose()?,
                sort: l
                    .sort
                    .iter()
                    .map(|s| SortSpec {
                        field: s.field.clone(),
                        desc: s.desc,
                    })
                    .collect(),
                limit: l.limit,
                offset: l.offset.unwrap_or(0),
                total_count: l.total_count,
                version: if matches!(op, Op::ListDraft(_)) {
                    ItemVersion::Draft
                } else {
                    ItemVersion::Published
                },
            },
        },
        Op::Get {
            collection,
            id,
            fields,
        }
        | Op::GetDraft {
            collection,
            id,
            fields,
        } => Call::Get {
            collection: collection.clone(),
            id: uuid(id)?,
            fields: Some(fields.clone()),
            version: if matches!(op, Op::GetDraft { .. }) {
                ItemVersion::Draft
            } else {
                ItemVersion::Published
            },
        },
        Op::UpdateExpect {
            collection,
            id,
            data,
            expected_draft_version,
            ..
        } => Call::Update {
            collection: collection.clone(),
            id: uuid(id)?,
            patch: record(data)?,
            expected_draft_version: *expected_draft_version,
        },
        Op::DraftInfo { collection, id } => Call::Draft {
            collection: collection.clone(),
            id: uuid(id)?,
        },
        Op::DiscardDraft {
            collection,
            id,
            expected_draft_version,
            ..
        } => Call::Discard {
            collection: collection.clone(),
            id: uuid(id)?,
            expected_draft_version: *expected_draft_version,
        },
        Op::Create {
            collection, data, ..
        } => Call::Create {
            collection: collection.clone(),
            items: vec![record(data)?],
        },
        Op::CreateMany {
            collection, data, ..
        } => Call::Create {
            collection: collection.clone(),
            items: data.iter().map(record).collect::<Result<_, _>>()?,
        },
        Op::Update {
            collection,
            id,
            data,
            ..
        } => Call::Update {
            collection: collection.clone(),
            id: uuid(id)?,
            patch: record(data)?,
            expected_draft_version: None,
        },
        Op::UpdateMany {
            collection,
            target: t,
            data,
            ..
        } => Call::BulkUpdate {
            collection: collection.clone(),
            target: target(t)?,
            patch: record(data)?,
        },
        Op::Delete { collection, id } => Call::Delete {
            collection: collection.clone(),
            id: uuid(id)?,
        },
        Op::DeleteMany {
            collection,
            target: t,
        } => Call::BulkDelete {
            collection: collection.clone(),
            target: target(t)?,
        },
        Op::Workflow {
            collection,
            id,
            step,
            ..
        } => Call::Workflow {
            collection: collection.clone(),
            id: uuid(id)?,
            op: step.clone(),
        },
    })
}
