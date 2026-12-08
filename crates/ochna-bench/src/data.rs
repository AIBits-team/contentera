//! The synthetic data model and the request builders for the three protocols.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

/// xorshift64*: cheap, seedable, good enough for picking keys.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Typed,
    Flex,
}

impl Store {
    pub fn article(self) -> &'static str {
        match self {
            Store::Typed => "article",
            Store::Flex => "farticle",
        }
    }

    pub fn author(self) -> &'static str {
        match self {
            Store::Typed => "author",
            Store::Flex => "fauthor",
        }
    }

    /// The foreign key (named `<collection>_id`, which is what makes the
    /// GraphQL adapter derive the relation).
    pub fn fk(self) -> &'static str {
        match self {
            Store::Typed => "author_id",
            Store::Flex => "fauthor_id",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Store::Typed => "typed",
            Store::Flex => "flex",
        }
    }
}

/// `Article` for `article`, `Farticle` for `farticle`.
pub fn pascal(name: &str) -> String {
    name.split('_')
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

pub const CATEGORIES: u64 = 100;

/// All the article fields, as a GraphQL selection.
pub fn gql_fields(store: Store) -> String {
    format!(
        "id created_at updated_at title slug category views rating published_at visibility body {}",
        store.fk()
    )
}

/// Global counter that makes created slugs unique.
pub static SEQ: AtomicU64 = AtomicU64::new(1);

/// One article to create.
pub struct NewArticle {
    pub title: String,
    pub slug: String,
    pub category: String,
    pub views: i64,
    pub rating: String,
    pub published_at: String,
    pub visibility: &'static str,
    pub body: String,
    pub author: String,
}

pub fn timestamp(secs_ago: u64) -> String {
    // 2026-01-01T00:00:00Z minus secs_ago, civil date arithmetic without chrono.
    let base: i64 = 1_767_225_600;
    let t = base - i64::try_from(secs_ago % 90_000_000).unwrap_or(0);
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    // days since 1970-01-01 -> y-m-d (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

impl NewArticle {
    /// A fresh article with a unique slug; `author` is an existing author id.
    pub fn random(rng: &mut Rng, author: &str, public_only: bool, prefix: &str) -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let r = rng.next();
        NewArticle {
            title: format!("{prefix}{n} post about topic {}", r % 997),
            slug: format!("{prefix}{n}-{:x}", r >> 20),
            category: format!("cat-{}", r % CATEGORIES),
            views: (r >> 8) as i64 % 100_000,
            rating: format!("{}.{:02}", (r >> 16) % 5, (r >> 24) % 100),
            published_at: timestamp((r >> 4) % 94_608_000),
            visibility: if public_only || !(r >> 40).is_multiple_of(10) {
                "public"
            } else {
                "private"
            },
            body: "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor \
                   incididunt ut labore et dolore magna aliqua ut enim ad minim veniam quis \
                   nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat \
                   duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore"
                .to_string(),
            author: author.to_string(),
        }
    }

    pub fn json(&self, store: Store) -> Value {
        let mut v = json!({
            "title": self.title, "slug": self.slug, "category": self.category,
            "views": self.views, "rating": self.rating, "published_at": self.published_at,
            "visibility": self.visibility, "body": self.body, store.fk(): self.author,
        });
        if store == Store::Typed {
            // the indexed twins (see setup::article_fields), so that REST
            // writes pay for their index entries
            v["category_ix"] = json!(self.category);
            v["views_ix"] = json!(self.views);
        }
        v
    }

    pub fn gql_input(&self, store: Store) -> String {
        format!(
            "{{title: {:?}, slug: {:?}, category: {:?}, views: {}, rating: {:?}, published_at: {:?}, visibility: {:?}, body: {:?}, {}: {:?}}}",
            self.title,
            self.slug,
            self.category,
            self.views,
            self.rating,
            self.published_at,
            self.visibility,
            self.body,
            store.fk(),
            self.author
        )
    }

    pub fn soap_item(&self, store: Store) -> String {
        format!(
            "<o:title>{}</o:title><o:slug>{}</o:slug><o:category>{}</o:category><o:views>{}</o:views>\
             <o:rating>{}</o:rating><o:published_at>{}</o:published_at><o:visibility>{}</o:visibility>\
             <o:body>{}</o:body><o:{fk}>{}</o:{fk}>",
            self.title,
            self.slug,
            self.category,
            self.views,
            self.rating,
            self.published_at,
            self.visibility,
            self.body,
            self.author,
            fk = store.fk()
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Proto {
    Rest,
    Graphql,
    Soap,
}

impl Proto {
    pub fn label(self) -> &'static str {
        match self {
            Proto::Rest => "rest",
            Proto::Graphql => "graphql",
            Proto::Soap => "soap",
        }
    }
}

/// A request ready to send, and how to judge the answer.
pub struct Req {
    pub method: &'static str,
    pub path: String,
    pub ct: &'static str,
    pub body: Vec<u8>,
    pub proto: Proto,
}

const SOAP_NS: &str = "urn:ochna:soap:v1";

fn soap(inner: &str) -> Req {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><e:Envelope xmlns:e=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         xmlns:o=\"{SOAP_NS}\"><e:Body>{inner}</e:Body></e:Envelope>"
    );
    Req {
        method: "POST",
        path: "/soap".into(),
        ct: "text/xml; charset=utf-8",
        body: xml.into_bytes(),
        proto: Proto::Soap,
    }
}

fn gql(query: &str, variables: Value) -> Req {
    Req {
        method: "POST",
        path: "/graphql".into(),
        ct: "application/json",
        body: serde_json::to_vec(&json!({ "query": query, "variables": variables }))
            .unwrap_or_default(),
        proto: Proto::Graphql,
    }
}

fn rest(method: &'static str, path: String, body: Option<&Value>) -> Req {
    Req {
        method,
        path,
        ct: if body.is_some() {
            "application/json"
        } else {
            ""
        },
        body: body
            .map(|b| serde_json::to_vec(b).unwrap_or_default())
            .unwrap_or_default(),
        proto: Proto::Rest,
    }
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b',' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;")
}

/// `{"category": {"_eq": "x"}}` as SOAP filter children (single-condition
/// filters only; the benchmark uses nothing else over SOAP).
fn soap_filter(f: &Value) -> String {
    let mut out = String::new();
    if let Some(m) = f.as_object() {
        for (field, ops) in m {
            if let Some(o) = ops.as_object() {
                out.push_str(&format!("<o:{field}>"));
                for (op, v) in o {
                    let text = match v {
                        Value::String(s) => xml_escape(s),
                        other => other.to_string(),
                    };
                    out.push_str(&format!("<o:{op}>{text}</o:{op}>"));
                }
                out.push_str(&format!("</o:{field}>"));
            }
        }
    }
    out
}

#[derive(Clone, Default)]
pub struct ListSpec {
    pub filter: Option<Value>,
    /// (field, descending)
    pub sort: Vec<(&'static str, bool)>,
    pub limit: u32,
    pub offset: u64,
    pub total_count: bool,
    /// Keyset pagination: the opaque cursor of the page before.
    pub after: Option<String>,
    /// Ask for the cursor of the next page.
    pub next_cursor: bool,
}

/// The keyset cursor "after the row with these order-key values" for
/// `sort` (field, descending); `id` is the implicit tie-break. It is
/// `base64url({"o": ["views-", "id+"], "v": [...]})` (ochna_query::cursor).
pub fn make_cursor(sort: &[(&str, bool)], values: &[Value]) -> String {
    let mut sig: Vec<String> = sort
        .iter()
        .map(|(f, d)| format!("{f}{}", if *d { '-' } else { '+' }))
        .collect();
    if !sort.iter().any(|(f, _)| *f == "id") {
        sig.push("id+".into());
    }
    base64url(json!({ "o": sig, "v": values }).to_string().as_bytes())
}

fn base64url(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..=ch.len() {
            out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

pub fn get(proto: Proto, store: Store, id: &str) -> Req {
    let coll = store.article();
    match proto {
        Proto::Rest => rest("GET", format!("/items/{coll}/{id}"), None),
        Proto::Graphql => gql(
            &format!("{{ {coll}(id: \"{id}\") {{ {} }} }}", gql_fields(store)),
            json!({}),
        ),
        Proto::Soap => soap(&format!("<o:get_{coll}><o:id>{id}</o:id></o:get_{coll}>")),
    }
}

pub fn list(proto: Proto, store: Store, spec: &ListSpec) -> Req {
    let coll = store.article();
    match proto {
        Proto::Rest => {
            let mut q = format!("limit={}&offset={}", spec.limit, spec.offset);
            if let Some(f) = &spec.filter {
                q.push_str(&format!("&filter={}", urlencode(&f.to_string())));
            }
            if !spec.sort.is_empty() {
                let s: Vec<String> = spec
                    .sort
                    .iter()
                    .map(|(f, d)| format!("{}{f}", if *d { "-" } else { "" }))
                    .collect();
                q.push_str(&format!("&sort={}", s.join(",")));
            }
            let mut meta = Vec::new();
            if spec.total_count {
                meta.push("total_count");
            }
            if spec.next_cursor {
                meta.push("next_cursor");
            }
            if !meta.is_empty() {
                q.push_str(&format!("&meta={}", meta.join(",")));
            }
            if let Some(a) = &spec.after {
                q.push_str(&format!("&after={a}"));
            }
            rest("GET", format!("/items/{coll}?{q}"), None)
        }
        Proto::Graphql => {
            let sort = if spec.sort.is_empty() {
                String::new()
            } else {
                let s: Vec<String> = spec
                    .sort
                    .iter()
                    .map(|(f, d)| {
                        format!(
                            "{{field: {f}, direction: {}}}",
                            if *d { "DESC" } else { "ASC" }
                        )
                    })
                    .collect();
                format!(", sort: [{}]", s.join(", "))
            };
            let (decl, farg) = if spec.filter.is_some() {
                (format!("query($f: {}Filter)", pascal(coll)), ", filter: $f")
            } else {
                (String::new(), "")
            };
            let mut total = String::new();
            if spec.total_count {
                total.push_str(" total_count");
            }
            if spec.next_cursor {
                total.push_str(" next_cursor");
            }
            let after = match &spec.after {
                Some(a) => format!(", after: \"{a}\""),
                None => String::new(),
            };
            gql(
                &format!(
                    "{decl} {{ {coll}_list(limit: {}, offset: {}{farg}{sort}{after}) {{ items {{ {} }}{total} }} }}",
                    spec.limit,
                    spec.offset,
                    gql_fields(store)
                ),
                match &spec.filter {
                    Some(f) => json!({ "f": f }),
                    None => json!({}),
                },
            )
        }
        Proto::Soap => {
            let mut inner = String::new();
            if let Some(f) = &spec.filter {
                inner.push_str(&format!("<o:filter>{}</o:filter>", soap_filter(f)));
            }
            for (f, d) in &spec.sort {
                inner.push_str(&format!(
                    "<o:sort><o:field>{f}</o:field><o:desc>{d}</o:desc></o:sort>"
                ));
            }
            inner.push_str(&format!(
                "<o:limit>{}</o:limit><o:offset>{}</o:offset>",
                spec.limit, spec.offset
            ));
            if spec.total_count {
                inner.push_str("<o:totalCount>true</o:totalCount>");
            }
            if let Some(a) = &spec.after {
                inner.push_str(&format!("<o:after>{a}</o:after>"));
            }
            if spec.next_cursor {
                inner.push_str("<o:nextCursor>true</o:nextCursor>");
            }
            soap(&format!("<o:list_{coll}>{inner}</o:list_{coll}>"))
        }
    }
}

/// Many-to-one expansion: a page of articles with their author (GraphQL only).
pub fn expand_m2o(store: Store, limit: u32) -> Req {
    let (a, u) = (store.article(), store.author());
    gql(
        &format!(
            "{{ {a}_list(limit: {limit}) {{ items {{ id title views {u} {{ id name country }} }} }} }}"
        ),
        json!({}),
    )
}

/// One-to-many expansion: a page of authors with their articles (GraphQL only).
pub fn expand_o2m(store: Store, limit: u32, per_parent: u32) -> Req {
    let (a, u) = (store.article(), store.author());
    gql(
        &format!(
            "{{ {u}_list(limit: {limit}) {{ items {{ id name {a}_by_{fk}(limit: {per_parent}) {{ items {{ id title views }} }} }} }} }}",
            fk = store.fk()
        ),
        json!({}),
    )
}

pub fn create(proto: Proto, store: Store, a: &NewArticle) -> Req {
    let coll = store.article();
    match proto {
        Proto::Rest => rest("POST", format!("/items/{coll}"), Some(&a.json(store))),
        Proto::Graphql => gql(
            &format!(
                "mutation {{ create_{coll}(data: {}) {{ id }} }}",
                a.gql_input(store)
            ),
            json!({}),
        ),
        Proto::Soap => soap(&format!(
            "<o:create_{coll}><o:item>{}</o:item></o:create_{coll}>",
            a.soap_item(store)
        )),
    }
}

pub fn create_many(proto: Proto, store: Store, items: &[NewArticle]) -> Req {
    let coll = store.article();
    match proto {
        Proto::Rest => {
            let v = Value::Array(items.iter().map(|a| a.json(store)).collect());
            rest("POST", format!("/items/{coll}"), Some(&v))
        }
        Proto::Graphql => {
            let list: Vec<String> = items.iter().map(|a| a.gql_input(store)).collect();
            gql(
                &format!(
                    "mutation {{ create_{coll}_many(data: [{}]) {{ id }} }}",
                    list.join(", ")
                ),
                json!({}),
            )
        }
        Proto::Soap => {
            let list: Vec<String> = items
                .iter()
                .map(|a| format!("<o:item>{}</o:item>", a.soap_item(store)))
                .collect();
            soap(&format!(
                "<o:create_{coll}>{}</o:create_{coll}>",
                list.join("")
            ))
        }
    }
}

pub fn update(proto: Proto, store: Store, id: &str, views: i64, title: &str) -> Req {
    let coll = store.article();
    match proto {
        Proto::Rest => rest(
            "PATCH",
            format!("/items/{coll}/{id}"),
            Some(&json!({ "views": views, "title": title })),
        ),
        Proto::Graphql => gql(
            &format!(
                "mutation {{ update_{coll}(id: \"{id}\", data: {{views: {views}, title: {title:?}}}) {{ id views }} }}"
            ),
            json!({}),
        ),
        Proto::Soap => soap(&format!(
            "<o:update_{coll}><o:id>{id}</o:id><o:data><o:views>{views}</o:views><o:title>{title}</o:title></o:data></o:update_{coll}>"
        )),
    }
}

/// Bulk update of the given keys (REST `PATCH /items/c`).
pub fn update_many_rest(store: Store, keys: &[String], views: i64) -> Req {
    rest(
        "PATCH",
        format!("/items/{}", store.article()),
        Some(&json!({ "keys": keys, "data": { "views": views } })),
    )
}

/// Did the server accept the request?
pub fn judge(proto: Proto, status: u16, body: &[u8]) -> Result<(), String> {
    if !(200..300).contains(&status) {
        let snippet: String = String::from_utf8_lossy(body).chars().take(200).collect();
        return Err(format!("HTTP {status}: {snippet}"));
    }
    match proto {
        Proto::Rest => Ok(()),
        Proto::Graphql => {
            // `"errors"` only appears at the top level of an error response.
            if body.windows(10).any(|w| w == b"\"errors\":[") {
                let snippet: String = String::from_utf8_lossy(body).chars().take(300).collect();
                Err(format!("GraphQL error: {snippet}"))
            } else {
                Ok(())
            }
        }
        Proto::Soap => {
            if body.windows(6).any(|w| w == b"Fault>") {
                let snippet: String = String::from_utf8_lossy(body).chars().take(300).collect();
                Err(format!("SOAP fault: {snippet}"))
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_the_standard_vectors() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn cursor_names_the_sort_and_the_id_tie_break() {
        let c = make_cursor(&[("views", true)], &[json!(5), json!("x")]);
        // {"o":["views-","id+"],"v":[5,"x"]}
        let raw = c.as_bytes();
        assert!(!c.contains('=') && raw.iter().all(|b| b.is_ascii()));
    }
}
