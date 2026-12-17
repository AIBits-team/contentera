pub mod v1 {
    tonic::include_proto!("contentera.flex.v1");
}

use contentera_flex::{AttributePatch, AttributeSpec, CollectionOptions, FlexStore, QueryError};
use contentera_query::VarContext;
use contentera_schema::FieldType;
use subtle::ConstantTimeEq;
use tonic::{
    Request, Response, Status,
    transport::{Server, server::Router},
};
use v1::{
    flex_server::{Flex, FlexServer},
    *,
};

struct Service(FlexStore);

/// Authenticate the trusted enforcement service before dispatching any RPC.
pub fn router(store: FlexStore, token: &str) -> Result<Router, &'static str> {
    if token.len() < 32 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("expected a service token of at least 32 visible ASCII characters");
    }
    let expected = format!("Bearer {token}");
    let service = FlexServer::with_interceptor(Service(store), move |req: Request<()>| {
        let valid = req
            .metadata()
            .get("authorization")
            .is_some_and(|v| bool::from(v.as_bytes().ct_eq(expected.as_bytes())));
        if valid {
            Ok(req)
        } else {
            Err(Status::unauthenticated("invalid service credentials"))
        }
    });
    Ok(Server::builder()
        .concurrency_limit_per_connection(32)
        .add_service(service))
}

// Only stable error codes cross the wire. SQL errors can include row data.
fn status(e: QueryError) -> Status {
    use QueryError::*;
    let code = e.code();
    match e {
        UnknownCollection(_) | UnknownField { .. } => Status::not_found(code),
        FieldNotAllowed { .. } => Status::permission_denied(code),
        Conflict { .. } => Status::already_exists(code),
        RelationRestricted { .. } => Status::failed_precondition(code),
        NotSupported(_) => Status::unimplemented(code),
        Database(_) => Status::unavailable(code),
        Internal(_) => Status::internal(code),
        _ => Status::invalid_argument(code),
    }
}

fn field_type(name: &str) -> Result<FieldType, Status> {
    FieldType::parse(name).map_err(|_| Status::invalid_argument("invalid value_type"))
}

fn default_value(s: String) -> Result<serde_json::Value, Status> {
    serde_json::from_str(&s).map_err(|_| Status::invalid_argument("invalid default_json"))
}

impl From<&contentera_flex::AttributeDef> for Attribute {
    fn from(a: &contentera_flex::AttributeDef) -> Self {
        Self {
            id: a.id,
            name: a.name.clone(),
            value_type: a.value_type.as_str().into(),
            required: a.required,
            unique: a.unique,
            default_json: a.default.as_ref().map(ToString::to_string),
            version: a.version,
            inferred: a.inferred,
        }
    }
}

impl From<&contentera_flex::CollectionMeta> for Collection {
    fn from(c: &contentera_flex::CollectionMeta) -> Self {
        Self {
            name: c.name.clone(),
            schema_version: c.schema_version,
            infer_attributes: c.infer_attributes,
            max_attributes: c.max_attributes,
            projection: c.projection,
            attributes: c.attributes.values().map(Attribute::from).collect(),
        }
    }
}

type Reply<T> = Result<Response<T>, Status>;

#[tonic::async_trait]
impl Flex for Service {
    async fn execute(&self, req: Request<ExecuteRequest>) -> Reply<Output> {
        let r = req.into_inner();
        let op = serde_json::from_str(&r.operation_json)
            .map_err(|_| Status::invalid_argument("invalid operation_json"))?;
        if !r.scope_json.trim_start().starts_with('{') {
            return Err(Status::invalid_argument("scope_json must be an object"));
        }
        let scope = serde_json::from_str(&r.scope_json)
            .map_err(|_| Status::invalid_argument("invalid scope_json"))?;
        let mut vars = VarContext::anonymous();
        vars.user_id = r
            .user_id
            .as_deref()
            .map(uuid::Uuid::parse_str)
            .transpose()
            .map_err(|_| Status::invalid_argument("invalid user_id"))?;
        vars.role_id = r
            .role_id
            .as_deref()
            .map(uuid::Uuid::parse_str)
            .transpose()
            .map_err(|_| Status::invalid_argument("invalid role_id"))?;
        let out = self.0.execute(op, scope, vars).await.map_err(status)?;
        let rows_json = out
            .rows
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<_, _>>()
            .map_err(|_| Status::internal("row encoding failed"))?;
        Ok(Response::new(Output {
            rows_json,
            total_count: out.total_count,
        }))
    }

    async fn list_collections(&self, _: Request<Empty>) -> Reply<Collections> {
        Ok(Response::new(Collections {
            names: self.0.collections().await.map_err(status)?,
        }))
    }
    async fn get_collection(&self, req: Request<CollectionName>) -> Reply<Collection> {
        let meta = self
            .0
            .fresh_registry(&req.into_inner().name)
            .await
            .map_err(status)?;
        Ok(Response::new(meta.as_ref().into()))
    }
    async fn create_collection(&self, req: Request<CreateCollectionRequest>) -> Reply<Collection> {
        let r = req.into_inner();
        let defaults = CollectionOptions::default();
        let opts = CollectionOptions {
            infer_attributes: r.infer_attributes.unwrap_or(defaults.infer_attributes),
            projection: r.projection.unwrap_or(defaults.projection),
        };
        let meta = self
            .0
            .create_collection(&r.name, opts)
            .await
            .map_err(status)?;
        Ok(Response::new(meta.as_ref().into()))
    }
    async fn update_collection(&self, req: Request<UpdateCollectionRequest>) -> Reply<Empty> {
        let r = req.into_inner();
        self.0
            .update_collection(&r.name, r.infer_attributes, r.max_attributes)
            .await
            .map_err(status)?;
        Ok(Response::new(Empty {}))
    }
    async fn drop_collection(&self, req: Request<CollectionName>) -> Reply<Empty> {
        self.0
            .drop_collection(&req.into_inner().name)
            .await
            .map_err(status)?;
        Ok(Response::new(Empty {}))
    }
    async fn define_attribute(&self, req: Request<DefineAttributeRequest>) -> Reply<Attribute> {
        let r = req.into_inner();
        let spec = AttributeSpec {
            name: r.name,
            value_type: field_type(&r.value_type)?,
            required: r.required,
            unique: r.unique,
            default: r.default_json.map(default_value).transpose()?,
        };
        let attr = self
            .0
            .define_attribute(&r.collection, spec)
            .await
            .map_err(status)?;
        Ok(Response::new((&attr).into()))
    }
    async fn alter_attribute(&self, req: Request<AlterAttributeRequest>) -> Reply<Attribute> {
        use alter_attribute_request::DefaultChange;
        let r = req.into_inner();
        let patch = AttributePatch {
            name: r.new_name,
            value_type: r.value_type.as_deref().map(field_type).transpose()?,
            required: r.required,
            unique: r.unique,
            default: match r.default_change {
                Some(DefaultChange::DefaultJson(v)) => Some(Some(default_value(v)?)),
                Some(DefaultChange::ClearDefault(_)) => Some(None),
                None => None,
            },
        };
        let attr = self
            .0
            .alter_attribute(&r.collection, &r.name, patch)
            .await
            .map_err(status)?;
        Ok(Response::new((&attr).into()))
    }
    async fn retire_attribute(&self, req: Request<AttributeName>) -> Reply<Empty> {
        let r = req.into_inner();
        self.0
            .retire_attribute(&r.collection, &r.name)
            .await
            .map_err(status)?;
        Ok(Response::new(Empty {}))
    }
    async fn attribute_history(&self, req: Request<AttributeName>) -> Reply<History> {
        let r = req.into_inner();
        let versions = self
            .0
            .attribute_history(&r.collection, &r.name)
            .await
            .map_err(status)?
            .into_iter()
            .map(|a| AttributeVersion {
                name: a.name,
                version: a.version,
                value_type: a.value_type.as_str().into(),
                required: a.required,
                unique: a.unique,
                default_json: a.default.map(|v| v.to_string()),
                change: a.change,
            })
            .collect();
        Ok(Response::new(History { versions }))
    }
}
