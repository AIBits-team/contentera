//! The adapter's entry point: execute one GraphQL request for one caller.

use std::sync::{Arc, Mutex};

use async_graphql::{Request, Response, Value, dynamic::Schema};
use contentera_auth::Accountability;

use crate::{
    backend::{Backend, GqlError},
    batch::{Batcher, Driven},
    error::{ensure_codes, server_error},
    gate::{self, RootMap},
    limits,
    loader::RelLoader,
    names::Names,
    options::GraphqlOptions,
    relations::Relations,
    schema,
};

/// Per-request data every resolver reads: who is calling, the backend, and the
/// request's relation loader.
pub(crate) struct RequestCtx {
    pub who: Accountability,
    pub backend: Arc<dyn Backend>,
    pub loader: Arc<Batcher>,
}

/// The schema generated for one schema version, with its root field map.
#[derive(Clone)]
struct Built {
    version: i64,
    schema: Arc<Schema>,
    roots: Arc<RootMap>,
    relations: Arc<Relations>,
}

/// The GraphQL adapter: holds the backend, the options and the schema cache.
///
/// The schema is generated from the backend's current [`SchemaSnapshot`]
/// (`contentera_schema::SchemaSnapshot`) and cached per schema version, like the
/// OpenAPI document: the first request after a schema change rebuilds it
/// (milliseconds); every other request reuses it.
pub struct GraphqlService {
    backend: Arc<dyn Backend>,
    options: GraphqlOptions,
    cache: Mutex<Option<Built>>,
}

impl GraphqlService {
    pub fn new(backend: Arc<dyn Backend>, options: GraphqlOptions) -> Self {
        GraphqlService {
            backend,
            options,
            cache: Mutex::new(None),
        }
    }

    pub fn options(&self) -> &GraphqlOptions {
        &self.options
    }

    /// The schema for the backend's current snapshot (built at most once per
    /// schema version).
    pub fn schema(&self) -> Result<Arc<Schema>, GqlError> {
        Ok(self.built()?.schema)
    }

    fn built(&self) -> Result<Built, GqlError> {
        let snapshot = self.backend.snapshot();
        let mut slot = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(b) = slot.as_ref()
            && b.version == snapshot.version
        {
            return Ok(b.clone());
        }
        let version = snapshot.version;
        let roots = Arc::new(RootMap::new(&Names::for_snapshot(&snapshot)));
        let relations = Arc::new(Relations::new(&snapshot, self.options.infer_relations));
        let schema = schema::build(snapshot, &self.options)
            .map_err(|e| GqlError::internal(format!("cannot build the GraphQL schema: {e}")))?;
        let built = Built {
            version,
            schema: Arc::new(schema),
            roots,
            relations,
        };
        *slot = Some(built.clone());
        Ok(built)
    }

    /// The schema in GraphQL SDL (what introspection describes).
    pub fn sdl(&self) -> Result<String, GqlError> {
        Ok(self.schema()?.sdl())
    }

    /// Execute `request` as `who`. Never fails: problems are errors in the
    /// response, each with `extensions.code`.
    pub async fn execute(&self, who: Accountability, request: Request) -> Response {
        self.execute_limited(
            who,
            request,
            self.options.max_depth,
            self.options.max_complexity,
        )
        .await
    }

    /// [`Self::execute`] with this depth and complexity limit instead of the
    /// configured ones (the runtime settings `graphql.max_depth` and
    /// `graphql.max_complexity`, ADR-030).
    pub async fn execute_limited(
        &self,
        who: Accountability,
        request: Request,
        max_depth: usize,
        max_complexity: usize,
    ) -> Response {
        let options = GraphqlOptions {
            max_depth,
            max_complexity,
            ..self.options.clone()
        };
        let Built {
            schema,
            roots,
            relations,
            ..
        } = match self.built() {
            Ok(b) => b,
            Err(e) => return Response::from_errors(vec![server_error(e)]),
        };
        // Parse once, check the limits on the document, and hand the parsed
        // document to the engine (which would otherwise walk it unchecked).
        let mut request = request;
        let variables = request.variables.clone();
        match request.parsed_query() {
            Ok(doc) => {
                if let Err(e) = limits::check(doc, &variables, &options, &who) {
                    return Response::from_errors(vec![server_error(e)]);
                }
                // Nested relations: the same limit as REST `expand` (ADR-019 B2).
                let depth = limits::relation_depth(doc, &roots, &relations);
                let max = self.options.max_expand_depth;
                if depth > max {
                    let e = GqlError::new(
                        400,
                        "expand_too_deep",
                        format!(
                            "the query nests relations {depth} deep, the limit is {max} (CONTENTERA_MAX_EXPAND_DEPTH)"
                        ),
                    )
                    .with_details(serde_json::json!({ "depth": depth, "max_depth": max }));
                    return Response::from_errors(vec![server_error(e)]);
                }
            }
            Err(e) => {
                let mut errors = vec![e];
                ensure_codes(&mut errors);
                return Response::from_errors(errors);
            }
        }
        // Root fields the caller may not use answer like a hidden collection,
        // whether the collection exists or not (see `gate`).
        let gated = match request.parsed_query() {
            Ok(doc) if !who.admin => {
                let mut doc = doc.clone();
                let op = request.operation_name.clone();
                let g = gate::check(&mut doc, op.as_deref(), &roots, &who, &*self.backend).await;
                if g.is_some() {
                    request.set_parsed_query(doc);
                }
                g
            }
            _ => None,
        };
        if let Some(g) = &gated
            && !g.rest
        {
            return merge_denied(Response::new(Value::Object(Default::default())), g);
        }
        let loader = Batcher::new(RelLoader {
            backend: self.backend.clone(),
            who: who.clone(),
            max_rows: self.options.max_relation_rows,
        });
        let request = request.data(RequestCtx {
            who,
            backend: self.backend.clone(),
            loader: loader.clone(),
        });
        let mut response = Driven::new(Box::pin(schema.execute(request)), loader).await;
        ensure_codes(&mut response.errors);
        match &gated {
            Some(g) => merge_denied(response, g),
            None => response,
        }
    }
}

/// Put the root fields the gate removed back into the response: `null` in
/// `data` (in document order) and their errors, as the resolver of a hidden
/// collection answers. A response that failed before execution (no `data`)
/// stays as it is.
fn merge_denied(mut response: Response, g: &gate::Gated) -> Response {
    let Value::Object(data) = std::mem::take(&mut response.data) else {
        return response;
    };
    let mut data = data;
    let mut out = async_graphql::indexmap::IndexMap::with_capacity(g.keys.len());
    for key in &g.keys {
        if let Some(v) = data.shift_remove(key) {
            out.insert(key.clone(), v);
        } else if g.denied.iter().any(|d| &d.key == key) {
            out.insert(key.clone(), Value::Null);
        }
    }
    // Anything the engine added that the walk did not list keeps its place
    // at the end.
    out.extend(data);
    response.data = Value::Object(out);
    let denied: Vec<_> = g.denied.iter().map(gate::Denied::server_error).collect();
    response.errors.splice(0..0, denied);
    response
}
