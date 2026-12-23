//! What a database can do, and the check of a request against it.

use contentera_query::{DeleteOp, Filter, Op, Operation, QueryError, Scope, Target, UpdateOp};
use contentera_schema::SchemaSnapshot;

use crate::{ReadRequest, SavePackage, Write};

type Result<T> = std::result::Result<T, QueryError>;

/// Groups of filter operators that databases support or lack together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// `_eq`, `_in`.
    Equal,
    /// `_neq`, `_nin`.
    NotEqual,
    /// `_lt`, `_lte`, `_gt`, `_gte`, `_between`.
    Range,
    /// `_null`, `_nnull`, `_empty`.
    Missing,
    /// `_starts_with`.
    Prefix,
    /// `_contains`, `_ends_with`.
    Substring,
    /// `_icontains`, `_istarts_with`.
    IgnoreCase,
}

impl Operator {
    fn of(op: &Op) -> Operator {
        match op {
            Op::Eq(_) | Op::In(_) => Operator::Equal,
            Op::Neq(_) | Op::Nin(_) => Operator::NotEqual,
            Op::Lt(_) | Op::Lte(_) | Op::Gt(_) | Op::Gte(_) | Op::Between(..) => Operator::Range,
            Op::IsNull | Op::NotNull | Op::Empty(_) => Operator::Missing,
            Op::StartsWith(_) => Operator::Prefix,
            Op::Contains(_) | Op::EndsWith(_) => Operator::Substring,
            Op::IContains(_) | Op::IStartsWith(_) => Operator::IgnoreCase,
        }
    }
}

/// Declared by a connector. [`Abilities::default`] can do nothing but read
/// items without a filter, so a new connector has to claim each ability.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Abilities {
    pub operators: Vec<Operator>,
    /// `_or` and `_not` in filters.
    pub logic: bool,
    /// Filters through a relation (`author.name`).
    pub relation_filters: bool,
    pub sort: bool,
    /// Count the matching items (`total_count`).
    pub count: bool,
    /// Skip items (`offset`).
    pub offset: bool,
    /// Whole [`SavePackage`]s. `false`: the database is read-only for us.
    pub save: bool,
    /// The content workflow: pending versions, publishing and schedules.
    pub drafts: bool,
}

impl Abilities {
    /// Everything the request language has.
    pub fn all() -> Self {
        Abilities {
            operators: vec![
                Operator::Equal,
                Operator::NotEqual,
                Operator::Range,
                Operator::Missing,
                Operator::Prefix,
                Operator::Substring,
                Operator::IgnoreCase,
            ],
            logic: true,
            relation_filters: true,
            sort: true,
            count: true,
            offset: true,
            save: true,
            drafts: true,
        }
    }

    pub(crate) fn check_read(&self, r: &ReadRequest) -> Result<()> {
        need(self.sort || r.op.sort.is_empty(), "sorting")?;
        need(self.count || !r.op.total_count, "counting items")?;
        need(self.offset || r.op.offset == 0, "skipping items")?;
        self.check_filter(r.op.filter.as_ref())?;
        self.check_scope(&r.scope)
    }

    pub(crate) fn check_save(&self, schema: &SchemaSnapshot, p: &SavePackage) -> Result<()> {
        need(self.save, "saving")?;
        let workflow = schema
            .collection(&p.collection)
            .is_some_and(|c| c.has_workflow());
        need(self.drafts || !workflow, "a content workflow")?;
        let target = match &p.write {
            Write::Items { op, .. } => match op {
                Operation::Update(UpdateOp { target, .. })
                | Operation::Delete(DeleteOp { target, .. }) => Some(target),
                Operation::Create(_) | Operation::Read(_) => None,
            },
            Write::Publish { target, .. }
            | Write::Unpublish { target, .. }
            | Write::Schedule { target, .. } => Some(target),
            Write::Discard { .. } | Write::PublishDue { .. } | Write::UnpublishDue { .. } => None,
        };
        if let Some(Target::Filter(f)) = target {
            self.check_filter(Some(f))?;
        }
        for r in &p.references {
            self.check_filter(Some(&r.filter))?;
        }
        self.check_filter(p.validation.as_ref())?;
        self.check_scope(&p.scope)
    }

    fn check_scope(&self, s: &Scope) -> Result<()> {
        self.check_filter(s.filter.as_ref())?;
        s.related
            .iter()
            .flat_map(|m| m.values())
            .try_for_each(|r| self.check_scope(r))
    }

    fn check_filter(&self, f: Option<&Filter>) -> Result<()> {
        match f {
            None => Ok(()),
            Some(Filter::And(all)) => all.iter().try_for_each(|f| self.check_filter(Some(f))),
            Some(Filter::Or(any)) => {
                need(self.logic, "'_or' in a filter")?;
                any.iter().try_for_each(|f| self.check_filter(Some(f)))
            }
            Some(Filter::Not(f)) => {
                need(self.logic, "'_not' in a filter")?;
                self.check_filter(Some(f))
            }
            Some(Filter::Cond(c)) => {
                need(
                    self.relation_filters || !c.field.contains('.'),
                    "filtering through a relation",
                )?;
                need(
                    self.operators.contains(&Operator::of(&c.op)),
                    &format!("the operator '{}'", c.op.name()),
                )
            }
        }
    }
}

fn need(able: bool, what: &str) -> Result<()> {
    if able {
        return Ok(());
    }
    Err(QueryError::NotSupported(format!(
        "the database of this collection does not support {what}"
    )))
}

#[cfg(test)]
mod tests {
    use contentera_query::{ReadOp, SortSpec, VarContext};
    use serde_json::{Value, json};

    use super::*;

    fn read(filter: Value) -> ReadRequest {
        let mut op = ReadOp::new("post");
        op.filter = Some(Filter::from_json(&filter).unwrap());
        ReadRequest {
            op,
            scope: Scope::default(),
            vars: VarContext::anonymous(),
        }
    }

    fn refused(a: &Abilities, r: &ReadRequest) -> bool {
        match a.check_read(r) {
            Ok(()) => false,
            Err(e) => {
                assert_eq!(e.code(), "not_supported");
                true
            }
        }
    }

    #[test]
    fn everything_undeclared_is_refused() {
        let equal = Abilities {
            operators: vec![Operator::Equal],
            ..Abilities::default()
        };
        assert!(!refused(&equal, &read(json!({"a": 1, "b": {"_in": [1]}}))));
        for f in [
            json!({"a": {"_neq": 1}}),
            json!({"a": {"_gt": 1}}),
            json!({"a": null}),
            json!({"a": {"_starts_with": "x"}}),
            json!({"a": {"_contains": "x"}}),
            json!({"a": {"_icontains": "x"}}),
            json!({"_or": [{"a": 1}, {"b": 1}]}),
            json!({"_not": {"a": 1}}),
            json!({"author.name": "x"}),
        ] {
            assert!(refused(&equal, &read(f.clone())), "{f}");
            assert!(!refused(&Abilities::all(), &read(f)));
        }
        let mut r = read(json!({}));
        assert!(!refused(&equal, &r));
        r.op.sort = vec![SortSpec::asc("a")];
        assert!(refused(&equal, &r));
        let mut r = read(json!({}));
        r.op.total_count = true;
        assert!(refused(&equal, &r));
        let mut r = read(json!({}));
        r.op.offset = 5;
        assert!(refused(&equal, &r));
    }

    /// A permission's filter counts too: ignoring it would show hidden rows.
    #[test]
    fn the_scope_is_checked_as_well() {
        let none = Abilities::default();
        let mut r = read(json!({}));
        r.scope.filter = Some(Filter::from_json(&json!({"owner": "x"})).unwrap());
        assert!(refused(&none, &r));
        let mut r = read(json!({}));
        let hidden = Scope {
            filter: Some(Filter::from_json(&json!({"a": 1})).unwrap()),
            ..Scope::default()
        };
        r.scope.related = Some([("author".to_string(), hidden)].into());
        assert!(refused(&none, &r));
    }
}
