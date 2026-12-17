//! Argument parsing shared by the core providers (same rules and errors as
//! the REST query parameters).

use contentera_query::{Filter, SortSpec};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ToolError;

/// Largest page a search returns.
pub const MAX_PAGE_SIZE: u32 = 100;
/// Page size of a search when the agent gives none.
pub const DEFAULT_PAGE_SIZE: u32 = 20;

/// How change sets work, for the descriptions of capabilities that propose.
pub const CHANGE_SET_HELP: &str = "Every change goes through a change set: Contentera stores your operations, runs them as \
a dry run (planner class instant / rewrite / destructive, affected rows, your permission per operation, failures) \
and decides: auto_apply (applied now, only within your autonomy level), needs_approval (a person must approve it \
in the Contentera admin before anything changes) or refused (fix the reported problem and propose again). Destructive \
steps (dropping a field or collection, deleting items) and permission changes ALWAYS need a person's approval, \
whatever your level; so do rewrite schema steps and, if you are not an administrator, schema changes. Do not \
claim a change is done unless the result says applied: true. Every applied change set can be undone by a person.";

/// Short reference of the filter language, shared by the descriptions.
pub const FILTER_HELP: &str = "The filter is a JSON object in Contentera's filter language (the same as the REST `filter` \
parameter). Keys are field names; a value is either a literal (equality) or an object of operators: \
_eq, _neq, _lt, _lte, _gt, _gte, _in and _nin (arrays), _null and _nnull (true), _between ([low, high]), \
and for text _contains, _icontains, _starts_with, _istarts_with, _ends_with, _empty. Combine filters \
with _and / _or (arrays) and _not. A key may be a path through a relation listed by describe_collection, \
e.g. {\"author.name\": \"Ada\"} (for a list relation, any linked item matches). \
The variables \"$CURRENT_USER\" and \"$NOW\" are allowed as values. \
Example: {\"status\": \"published\", \"views\": {\"_gte\": 100}, \"_or\": [{\"title\": {\"_icontains\": \"rust\"}}, \
{\"summary\": {\"_icontains\": \"rust\"}}]}. describe_collection lists the operators each field accepts.";

/// Parse arguments into `T`, reporting problems as `invalid_arguments`.
pub fn parse<T: for<'de> Deserialize<'de>>(what: &str, args: Value) -> Result<T, ToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    serde_json::from_value(args)
        .map_err(|e| ToolError::invalid_arguments(format!("invalid arguments for {what}: {e}")))
}

/// A filter argument: absent or `null` = no filter; otherwise it must be an
/// object in the filter language.
pub fn parse_filter(v: Option<Value>) -> Result<Option<Filter>, ToolError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(m)) if m.is_empty() => Ok(None),
        Some(v @ Value::Object(_)) => Ok(Some(Filter::from_json(&v)?)),
        Some(_) => Err(ToolError::invalid_arguments(
            "filter must be a JSON object in the filter language",
        )),
    }
}

pub fn parse_sort(keys: Option<Vec<String>>) -> Result<Vec<SortSpec>, ToolError> {
    keys.unwrap_or_default()
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| match s.strip_prefix('-') {
            Some("") => Err(ToolError::invalid_arguments("empty sort key")),
            Some(f) => Ok(SortSpec::desc(f)),
            None => Ok(SortSpec::asc(s)),
        })
        .collect()
}

/// `fields`: `None` or `["*"]` = all readable fields.
pub fn parse_fields(fields: Option<Vec<String>>) -> Option<Vec<String>> {
    let fields: Vec<String> = fields?
        .into_iter()
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty())
        .collect();
    if fields.is_empty() || fields.iter().any(|f| f == "*") {
        return None;
    }
    Some(fields)
}

/// Page size and offset from `limit` / `page`.
pub fn page_window(limit: Option<u32>, page: Option<u64>) -> Result<(u32, u64, u64), ToolError> {
    let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE);
    if !(1..=MAX_PAGE_SIZE).contains(&limit) {
        return Err(ToolError::invalid_arguments(format!(
            "limit must be between 1 and {MAX_PAGE_SIZE}"
        )));
    }
    let page = page.unwrap_or(1);
    if page == 0 {
        return Err(ToolError::invalid_arguments("page starts at 1"));
    }
    let offset = (page - 1)
        .checked_mul(u64::from(limit))
        .ok_or_else(|| ToolError::invalid_arguments("page is too large"))?;
    Ok((limit, page, offset))
}

pub fn parse_id(raw: &str) -> Result<Uuid, ToolError> {
    Uuid::parse_str(raw.trim()).map_err(|_| {
        ToolError::invalid_arguments("id must be a UUID such as 0b6c7d1e-...")
            .with_details(json!({"field": "id"}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_filters_and_sorts() {
        assert_eq!(page_window(None, None).unwrap(), (20, 1, 0));
        assert_eq!(page_window(Some(10), Some(3)).unwrap(), (10, 3, 20));
        assert!(page_window(Some(101), None).is_err());
        assert!(page_window(Some(0), None).is_err());
        assert!(page_window(None, Some(0)).is_err());
        assert!(page_window(Some(100), Some(u64::MAX)).is_err());
        assert!(parse_filter(None).unwrap().is_none());
        assert!(parse_filter(Some(json!({}))).unwrap().is_none());
        assert!(
            parse_filter(Some(json!({"a": {"_eq": 1}})))
                .unwrap()
                .is_some()
        );
        assert!(parse_filter(Some(json!("a = 1"))).is_err());
        assert!(parse_filter(Some(json!({"a": {"_wat": 1}}))).is_err());
        assert_eq!(
            parse_sort(Some(vec!["-created_at".into(), "title".into()])).unwrap(),
            vec![SortSpec::desc("created_at"), SortSpec::asc("title")]
        );
        assert!(parse_sort(Some(vec!["-".into()])).is_err());
        assert_eq!(parse_fields(Some(vec!["*".into()])), None);
        assert_eq!(
            parse_fields(Some(vec![" title ".into()])),
            Some(vec!["title".into()])
        );
        assert!(parse_id("nope").is_err());
    }
}
