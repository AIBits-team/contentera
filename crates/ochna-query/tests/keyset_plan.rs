//! A keyset page must *seek*: PostgreSQL has to start at the cursor position in
//! the index instead of reading (and discarding) every row before it. The
//! plan is checked with `EXPLAIN (ANALYZE)` on the compiled statement of a
//! cursor in the middle of 30 000 rows, for every shape of first order key:
//! NOT NULL ascending and descending, nullable descending, nullable ascending
//! (read as two branches, the values and then the NULL group).
//!
//! Before the fixes of the performance stream a nullable key sorted
//! ascending, which is what a field is unless it says `nullable: false`, read
//! from the start of the index: 15 000 rows examined for this cursor, 100 ms
//! at one million rows.

mod common;

use common::*;
use ochna_query::{Operation, Scope, VarContext, bind_all, compile};
use ochna_schema::{FieldDef, FieldType};
use serde_json::{Value, json};

/// Rows the plan examined: what its scan nodes produced plus what they threw
/// away (`Rows Removed by Filter`).
fn examined(plan: &Value) -> u64 {
    let mut n = 0;
    if let Some(node) = plan.as_object() {
        let kind = node.get("Node Type").and_then(Value::as_str).unwrap_or("");
        let loops = node
            .get("Actual Loops")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        if kind.contains("Scan") {
            n += node.get("Actual Rows").and_then(Value::as_u64).unwrap_or(0) * loops
                + node
                    .get("Rows Removed by Filter")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
        }
        for child in node
            .get("Plans")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            n += examined(child);
        }
    }
    n
}

async fn plan_of(db: &TestDb, op: Value) -> (u64, String) {
    let op: Operation = serde_json::from_value(op).unwrap();
    let c = compile(
        &db.snapshot(),
        &op,
        &Scope::default(),
        &VarContext::anonymous(),
    )
    .unwrap();
    let sql = format!("EXPLAIN (ANALYZE, FORMAT JSON) {}", c.sql);
    let row = bind_all(&sql, &c.binds).fetch_one(&db.pool).await.unwrap();
    let doc: Value = sqlx::Row::try_get(&row, 0).unwrap();
    (examined(&doc[0]["Plan"]), c.sql)
}

#[tokio::test]
async fn keyset_pages_seek_into_the_index_for_every_kind_of_first_key() {
    let db = TestDb::create().await;
    db.collection(
        "big",
        vec![
            FieldDef::new("n", FieldType::Integer).not_null().indexed(),
            // 2 % of the rows have no value
            FieldDef::new("v", FieldType::Integer).indexed(),
            FieldDef::new("k", FieldType::String).indexed(),
        ],
    )
    .await;
    sqlx::query(
        "INSERT INTO c_big (n, v, k) \
         SELECT g, CASE WHEN g % 50 = 0 THEN NULL ELSE g END, \
                CASE WHEN g % 50 = 0 THEN NULL ELSE 'k' || lpad(g::text, 6, '0') END \
         FROM generate_series(1, 30000) g",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE c_big")
        .execute(&db.pool)
        .await
        .unwrap();
    let id = "00000000-0000-0000-0000-000000000000";

    for (what, sort, after) in [
        (
            "not null, ascending",
            json!([{"field": "n"}]),
            json!([15000, id]),
        ),
        (
            "not null, descending",
            json!([{"field": "n", "desc": true}]),
            json!([15000, id]),
        ),
        (
            "nullable, descending",
            json!([{"field": "v", "desc": true}]),
            json!([15001, id]),
        ),
        (
            "nullable, ascending (the values, then the NULL group)",
            json!([{"field": "k"}]),
            json!(["k015001", id]),
        ),
    ] {
        let (rows, sql) = plan_of(
            &db,
            json!({"op": "read", "collection": "big", "sort": sort, "limit": 50,
                   "cursor": true, "after": after}),
        )
        .await;
        // the page (51 rows) plus the NULL group's branch (600 rows at most)
        assert!(
            rows < 1500,
            "{what}: the plan examined {rows} rows of 30000 (it should seek)\n{sql}"
        );
    }

    // the control: an unbounded filter on the same data does read everything
    let (rows, _) = plan_of(
        &db,
        json!({"op": "read", "collection": "big", "limit": 50,
               "filter": {"_or": [{"v": {"_gt": 15000}}, {"n": {"_gt": 29990}}]},
               "sort": [{"field": "v"}]}),
    )
    .await;
    assert!(rows > 5000, "the control must scan ({rows})");
    db.cleanup().await;
}
