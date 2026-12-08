//! The scenario catalogue.

use std::sync::Arc;

use serde_json::json;

use crate::{
    data::{self, CATEGORIES, ListSpec, NewArticle, Proto, Req, Rng, Store},
    setup::{Ctx, Principal, idx},
};

pub type Gen = Arc<dyn Fn(&mut Rng) -> Req + Send + Sync>;

pub struct Scenario {
    pub name: String,
    pub group: &'static str,
    pub store: Store,
    pub proto: Proto,
    pub principal: Principal,
    pub maker: Gen,
    /// Client counts to run at.
    pub clients: Vec<usize>,
    /// Creates rows (cleaned up afterwards).
    pub write: bool,
    /// Stop after this many requests (writes).
    pub max_ops: Option<u64>,
    /// Items one request carries (bulk operations), for items/s.
    pub items_per_op: u32,
}

/// The nil uuid: a cursor position "before every row with this key value".
const NIL: &str = "00000000-0000-0000-0000-000000000000";

/// RFC 3339 UTC text of a unix time.
fn ts(secs: i64) -> String {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil-from-days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn pick<'a>(v: &'a [String], rng: &mut Rng) -> &'a str {
    &v[rng.below(v.len() as u64) as usize]
}

fn new_article(rng: &mut Rng, authors: &[String], public_only: bool) -> NewArticle {
    let author = pick(authors, rng).to_string();
    NewArticle::random(rng, &author, public_only, "w-")
}

fn cat(rng: &mut Rng) -> String {
    format!("cat-{}", rng.below(CATEGORIES))
}

/// Build the scenarios of one store. `clients` is the full list of client
/// counts (read scenarios run at all of them).
pub fn build(ctx: &Arc<Ctx>, store: Store, clients: &[usize]) -> Vec<Scenario> {
    let mut out = Vec::new();
    let n = ctx.n;
    let s = idx(store);
    let all_clients = clients.to_vec();
    let perm_clients: Vec<usize> = clients.iter().copied().filter(|c| *c <= 8).collect();

    let mut add = |name: &str,
                   group: &'static str,
                   proto: Proto,
                   principal: Principal,
                   clients: &Vec<usize>,
                   write: bool,
                   max_ops: Option<u64>,
                   maker: Gen| {
        out.push(Scenario {
            name: name.to_string(),
            group,
            store,
            proto,
            principal,
            maker,
            clients: clients.clone(),
            write,
            max_ops,
            items_per_op: if name.contains("_100") { 100 } else { 1 },
        });
    };

    // ---- point reads and pages over the three protocols ----
    for proto in [Proto::Rest, Proto::Graphql, Proto::Soap] {
        let c = ctx.clone();
        add(
            "get_by_id",
            "read",
            proto,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| data::get(proto, store, pick(&c.ids[s], rng))),
        );
        add(
            "list_first_page_50",
            "read",
            proto,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |_| {
                data::list(
                    proto,
                    store,
                    &ListSpec {
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "filter_category_eq",
            "read",
            proto,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    proto,
                    store,
                    &ListSpec {
                        filter: Some(json!({"category": {"_eq": cat(rng)}})),
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
    }

    // ---- pagination (REST) ----
    add(
        "list_deep_offset",
        "paging",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    limit: 50,
                    offset: n / 2 + rng.below(1000),
                    ..Default::default()
                },
            )
        }),
    );
    add(
        "list_with_total_count",
        "paging",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |_| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    limit: 50,
                    total_count: true,
                    ..Default::default()
                },
            )
        }),
    );
    {
        // Keyset by hand with the existing filter language: slug > last, sort slug
        // (`_gt` is not available on uuid, so `id` cannot be used).
        add(
            "list_keyset_by_slug_manual",
            "paging",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(
                            json!({"slug": {"_gt": format!("slug-{}", 1 + rng.below(n))}}),
                        ),
                        sort: vec![("slug", false)],
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
    }

    // ---- filters and sorts, indexed and not (REST) ----
    add(
        "filter_slug_eq_unique_idx",
        "filter",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    filter: Some(json!({"slug": {"_eq": format!("slug-{}", 1 + rng.below(n))}})),
                    limit: 50,
                    ..Default::default()
                },
            )
        }),
    );
    add(
        "filter_views_between",
        "filter",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            let lo = rng.below(99_000) as i64;
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    filter: Some(json!({"views": {"_between": [lo, lo + 100]}})),
                    limit: 50,
                    ..Default::default()
                },
            )
        }),
    );
    add(
        "filter_title_icontains",
        "filter",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    filter: Some(
                        json!({"title": {"_icontains": format!("about topic {}", rng.below(997))}}),
                    ),
                    limit: 50,
                    ..Default::default()
                },
            )
        }),
    );
    add(
        "filter_category_count",
        "filter",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    filter: Some(json!({"category": {"_eq": cat(rng)}})),
                    limit: 50,
                    total_count: true,
                    ..Default::default()
                },
            )
        }),
    );
    for (name, field, desc) in [
        ("sort_created_at_desc", "created_at", true),
        ("sort_views_desc", "views", true),
        ("sort_slug_asc_unique_idx", "slug", false),
    ] {
        add(
            name,
            "sort",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |_| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        sort: vec![(field, desc)],
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
    }
    add(
        "filter_category_sort_views",
        "sort",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            data::list(
                Proto::Rest,
                store,
                &ListSpec {
                    filter: Some(json!({"category": {"_eq": cat(rng)}})),
                    sort: vec![("views", true)],
                    limit: 20,
                    ..Default::default()
                },
            )
        }),
    );

    // ---- the same filters and sorts on indexed columns (typed only) ----
    if store == Store::Typed {
        add(
            "filter_category_ix_eq",
            "filter",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(json!({"category_ix": {"_eq": cat(rng)}})),
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "filter_views_ix_between",
            "filter",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                let lo = rng.below(99_000) as i64;
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(json!({"views_ix": {"_between": [lo, lo + 100]}})),
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "filter_category_ix_count",
            "filter",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(json!({"category_ix": {"_eq": cat(rng)}})),
                        limit: 50,
                        total_count: true,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "sort_views_ix_desc",
            "sort",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |_| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        sort: vec![("views_ix", true)],
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "filter_category_ix_sort_views_ix",
            "sort",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(json!({"category_ix": {"_eq": cat(rng)}})),
                        sort: vec![("views_ix", true)],
                        limit: 20,
                        ..Default::default()
                    },
                )
            }),
        );

        // ---- keyset pagination: a page at a random position, like the
        // second page of a client that followed `next_cursor` (typed only) ----
        for proto in [Proto::Rest, Proto::Graphql, Proto::Soap] {
            add(
                "list_keyset_slug",
                "paging",
                proto,
                Principal::Admin,
                &all_clients,
                false,
                None,
                Arc::new(move |rng| {
                    let after = data::make_cursor(
                        &[("slug", false)],
                        &[json!(format!("slug-{}", 1 + rng.below(n))), json!(NIL)],
                    );
                    data::list(
                        proto,
                        store,
                        &ListSpec {
                            sort: vec![("slug", false)],
                            limit: 50,
                            after: Some(after),
                            next_cursor: true,
                            ..Default::default()
                        },
                    )
                }),
            );
        }
        add(
            "list_keyset_created_at_desc",
            "paging",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                let t = 1_767_225_600 - rng.below(n) as i64; // 2026-01-01 minus up to n seconds
                let after = data::make_cursor(
                    &[("created_at", true)],
                    &[json!(format!("{}", ts(t))), json!(NIL)],
                );
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        sort: vec![("created_at", true)],
                        limit: 50,
                        after: Some(after),
                        next_cursor: true,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "list_keyset_views_ix_desc",
            "paging",
            Proto::Rest,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                let after = data::make_cursor(
                    &[("views_ix", true)],
                    &[json!(rng.below(100_000) as i64), json!(NIL)],
                );
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        sort: vec![("views_ix", true)],
                        limit: 50,
                        after: Some(after),
                        next_cursor: true,
                        ..Default::default()
                    },
                )
            }),
        );
    }

    // ---- relation expansion (GraphQL) ----
    add(
        "expand_many_to_one_50",
        "expand",
        Proto::Graphql,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |_| data::expand_m2o(store, 50)),
    );
    add(
        "expand_one_to_many_20x5",
        "expand",
        Proto::Graphql,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |_| data::expand_o2m(store, 20, 5)),
    );

    // ---- permission overhead (REST): admin rows above, two roles here ----
    for principal in [Principal::Open, Principal::Scoped] {
        let c = ctx.clone();
        add(
            "get_by_id",
            "perm",
            Proto::Rest,
            principal,
            &perm_clients,
            false,
            None,
            Arc::new(move |rng| data::get(Proto::Rest, store, pick(&c.public_ids[s], rng))),
        );
        add(
            "list_first_page_50",
            "perm",
            Proto::Rest,
            principal,
            &perm_clients,
            false,
            None,
            Arc::new(move |_| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        add(
            "filter_category_eq",
            "perm",
            Proto::Rest,
            principal,
            &perm_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::list(
                    Proto::Rest,
                    store,
                    &ListSpec {
                        filter: Some(json!({"category": {"_eq": cat(rng)}})),
                        limit: 50,
                        ..Default::default()
                    },
                )
            }),
        );
        let c = ctx.clone();
        add(
            "create",
            "perm",
            Proto::Rest,
            principal,
            &perm_clients,
            true,
            Some(10_000),
            Arc::new(move |rng| {
                let a = new_article(rng, &c.author_ids[s], true);
                data::create(Proto::Rest, store, &a)
            }),
        );
        let c = ctx.clone();
        add(
            "update",
            "perm",
            Proto::Rest,
            principal,
            &perm_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::update(
                    Proto::Rest,
                    store,
                    pick(&c.public_ids[s], rng),
                    rng.below(100_000) as i64,
                    &format!("upd {}", rng.below(1_000_000)),
                )
            }),
        );
    }

    // ---- writes (admin), three protocols ----
    for proto in [Proto::Rest, Proto::Graphql, Proto::Soap] {
        let c = ctx.clone();
        add(
            "create",
            "write",
            proto,
            Principal::Admin,
            &all_clients,
            true,
            Some(20_000),
            Arc::new(move |rng| {
                let a = new_article(rng, &c.author_ids[s], false);
                data::create(proto, store, &a)
            }),
        );
        let c = ctx.clone();
        add(
            "update",
            "write",
            proto,
            Principal::Admin,
            &all_clients,
            false,
            None,
            Arc::new(move |rng| {
                data::update(
                    proto,
                    store,
                    pick(&c.ids[s], rng),
                    rng.below(100_000) as i64,
                    &format!("upd {}", rng.below(1_000_000)),
                )
            }),
        );
        let c = ctx.clone();
        add(
            "bulk_create_100",
            "write",
            proto,
            Principal::Admin,
            &all_clients,
            true,
            Some(300),
            Arc::new(move |rng| {
                let items: Vec<NewArticle> = (0..100)
                    .map(|_| new_article(rng, &c.author_ids[s], false))
                    .collect();
                data::create_many(proto, store, &items)
            }),
        );
    }
    let c = ctx.clone();
    add(
        "bulk_update_100_keys",
        "write",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            let keys: Vec<String> = (0..100).map(|_| pick(&c.ids[s], rng).to_string()).collect();
            data::update_many_rest(store, &keys, rng.below(100_000) as i64)
        }),
    );
    // the same, but every request takes one of 200 windows of 100 ids of the pool (two concurrent requests rarely share a key at 8 clients): the random variant
    // above overlaps with a concurrent request in about two cases in five (100 keys out of a pool of
    // 20 000) and measures row (typed) and advisory (flex) lock waits as much as the update itself
    let c = ctx.clone();
    add(
        "bulk_update_100_window",
        "write",
        Proto::Rest,
        Principal::Admin,
        &all_clients,
        false,
        None,
        Arc::new(move |rng| {
            let ids = &c.ids[s];
            let w = rng.below((ids.len() / 100).max(1) as u64) as usize;
            let keys: Vec<String> = ids.iter().skip(w * 100).take(100).cloned().collect();
            data::update_many_rest(store, &keys, rng.below(100_000) as i64)
        }),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::ts;

    #[test]
    fn unix_time_to_rfc3339() {
        assert_eq!(ts(0), "1970-01-01T00:00:00Z");
        assert_eq!(ts(1_767_225_600), "2026-01-01T00:00:00Z");
        assert_eq!(ts(1_767_225_600 - 1), "2025-12-31T23:59:59Z");
        assert_eq!(ts(951_782_400), "2000-02-29T00:00:00Z");
    }
}
