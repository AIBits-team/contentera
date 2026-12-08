//! `ochna-bench`: starts a real `ochna-server` against fresh PostgreSQL
//! databases, seeds N items and measures REST, GraphQL and SOAP.
//! See docs/performance.md.

mod cpu;
mod data;
mod http;
mod run;
mod scenarios;
mod server;
mod setup;
mod stats;

use std::{
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    data::Store,
    http::Conn,
    run::RunOpts,
    scenarios::Scenario,
    server::{Databases, ServerOpts, ServerProc},
    setup::Ctx,
    stats::Summary,
};

const USAGE: &str = "\
ochna-bench: benchmark of a real ochna-server process (docs/performance.md)

  cargo build --release -p ochna-server -p ochna-bench
  /path/to/target/release/ochna-bench --pg-url postgres://postgres@127.0.0.1:5484/ochna_test

  --pg-url URL       a PostgreSQL the harness may create databases on (default: TEST_DATABASE_URL)
  --server-bin PATH  the ochna-server binary (default: next to this executable)
  --scales A,B,C     items per collection (default 10000)
  --clients A,B,C    concurrent clients (default 1,8,64)
  --duration SECS    measured seconds per scenario and client count (default 4)
  --warmup SECS      unmeasured seconds before (default 1)
  --stores LIST      typed, flex (default typed,flex)
  --only WORDS       comma separated: keep scenarios whose id contains one of the words
                     (ids look like `typed/rest/get_by_id/admin`; groups: read paging filter sort expand perm write)
  --db-conns N       OCHNA_DB_MAX_CONNECTIONS of the server (default: the server's default, 10)
  --env K=V          extra environment variable for the server (repeatable)
  --label TEXT       free text stored in the result (for example `before`)
  --json PATH        write the results as JSON
  --md PATH          write the results as Markdown tables
  --workdir DIR      logs (default /tmp/ochna-bench)
  --fk-index         create the typed article's relation field `author_id` with `indexed: true`
  --keep             do not drop the databases at the end (their names are printed)
  --port N           first port to listen on (default 18090)
  --quiet-pct P      before each run wait (at most 90 s) until the whole machine uses less than P % CPU
                     (it is shared with other tenants); runs that started while busy are marked NOISY (default 20)
";

struct Args {
    pg_url: String,
    server_bin: PathBuf,
    scales: Vec<u64>,
    clients: Vec<usize>,
    duration: Duration,
    warmup: Duration,
    stores: Vec<Store>,
    only: Vec<String>,
    db_conns: u32,
    env: Vec<(String, String)>,
    label: String,
    json: Option<PathBuf>,
    md: Option<PathBuf>,
    workdir: PathBuf,
    port: u16,
    quiet_pct: f64,
    keep: bool,
    fk_index: bool,
}

fn parse_args() -> Result<Args, String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let default_bin = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ochna-server")))
        .unwrap_or_else(|| PathBuf::from("ochna-server"));
    let mut a = Args {
        pg_url: std::env::var("TEST_DATABASE_URL")
            .unwrap_or_else(|_| "postgres://postgres@127.0.0.1:5433/postgres".into()),
        server_bin: default_bin,
        scales: vec![10_000],
        clients: vec![1, 8, 64],
        duration: Duration::from_secs(4),
        warmup: Duration::from_secs(1),
        stores: vec![Store::Typed, Store::Flex],
        only: Vec::new(),
        db_conns: 0,
        env: Vec::new(),
        label: String::new(),
        json: None,
        md: None,
        workdir: PathBuf::from("/tmp/ochna-bench"),
        port: 18090,
        quiet_pct: 20.0,
        keep: false,
        fk_index: false,
    };
    let mut i = 0;
    while i < raw.len() {
        let flag = raw[i].as_str();
        if flag == "-h" || flag == "--help" {
            print!("{USAGE}");
            std::process::exit(0);
        }
        if flag == "--keep" {
            a.keep = true;
            i += 1;
            continue;
        }
        if flag == "--fk-index" {
            a.fk_index = true;
            i += 1;
            continue;
        }
        i += 1;
        let v = raw
            .get(i)
            .cloned()
            .ok_or_else(|| format!("{flag} needs a value"))?;
        let nums = |v: &str| -> Result<Vec<u64>, String> {
            v.split(',')
                .map(|x| x.trim().parse().map_err(|_| format!("bad number '{x}'")))
                .collect()
        };
        match flag {
            "--pg-url" => a.pg_url = v,
            "--server-bin" => a.server_bin = PathBuf::from(v),
            "--scales" => a.scales = nums(&v)?,
            "--clients" => a.clients = nums(&v)?.into_iter().map(|n| n as usize).collect(),
            "--duration" => {
                a.duration = Duration::from_secs_f64(v.parse().map_err(|_| "bad --duration")?)
            }
            "--warmup" => {
                a.warmup = Duration::from_secs_f64(v.parse().map_err(|_| "bad --warmup")?)
            }
            "--stores" => {
                a.stores = v
                    .split(',')
                    .map(|s| match s.trim() {
                        "typed" => Ok(Store::Typed),
                        "flex" => Ok(Store::Flex),
                        o => Err(format!("unknown store '{o}'")),
                    })
                    .collect::<Result<_, _>>()?
            }
            "--only" => a.only = v.split(',').map(|s| s.trim().to_string()).collect(),
            "--db-conns" => a.db_conns = v.parse().map_err(|_| "bad --db-conns")?,
            "--env" => {
                let (k, val) = v.split_once('=').ok_or("--env needs K=V")?;
                a.env.push((k.to_string(), val.to_string()));
            }
            "--label" => a.label = v,
            "--json" => a.json = Some(PathBuf::from(v)),
            "--md" => a.md = Some(PathBuf::from(v)),
            "--workdir" => a.workdir = PathBuf::from(v),
            "--quiet-pct" => a.quiet_pct = v.parse().map_err(|_| "bad --quiet-pct")?,
            "--port" => a.port = v.parse().map_err(|_| "bad --port")?,
            other => return Err(format!("unknown option {other}\n\n{USAGE}")),
        }
        i += 1;
    }
    Ok(a)
}

pub struct Row {
    pub scale: u64,
    pub store: Store,
    pub group: &'static str,
    pub name: String,
    pub proto: data::Proto,
    pub principal: setup::Principal,
    pub clients: usize,
    pub items_per_op: u32,
    pub s: Summary,
    /// The machine was quiet before the run started.
    pub quiet: bool,
    pub usage: cpu::Usage,
}

impl Row {
    fn id(&self) -> String {
        format!(
            "{}/{}/{}/{}",
            self.store.label(),
            self.proto.label(),
            self.name,
            self.principal.label()
        )
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if !args.server_bin.exists() {
        eprintln!(
            "ochna-server not found at {} (build it: cargo build --release -p ochna-server)",
            args.server_bin.display()
        );
        return ExitCode::from(2);
    }
    let _ = std::fs::create_dir_all(&args.workdir);
    let mut rows: Vec<Row> = Vec::new();
    let mut facts: Vec<Value> = Vec::new();
    for (k, &scale) in args.scales.iter().enumerate() {
        match run_scale(&args, scale, k as u16, &mut rows, &mut facts).await {
            Ok(()) => {}
            Err(e) => {
                eprintln!("scale {scale} failed: {e}");
                write_outputs(&args, &rows, &facts);
                return ExitCode::FAILURE;
            }
        }
    }
    write_outputs(&args, &rows, &facts);
    ExitCode::SUCCESS
}

async fn run_scale(
    args: &Args,
    scale: u64,
    k: u16,
    rows: &mut Vec<Row>,
    facts: &mut Vec<Value>,
) -> Result<(), String> {
    eprintln!("== scale {scale} ==");
    let tag = format!("{}_{scale}", std::process::id());
    let dbs = Databases::create(&args.pg_url, &tag).await?;
    let result = run_scale_inner(args, scale, k, &dbs, rows, facts).await;
    if args.keep {
        eprintln!("kept databases: {}  and  {}", dbs.main_url, dbs.flex_url);
    } else {
        dbs.drop_all().await;
    }
    result
}

async fn run_scale_inner(
    args: &Args,
    scale: u64,
    k: u16,
    dbs: &Databases,
    rows: &mut Vec<Row>,
    facts: &mut Vec<Value>,
) -> Result<(), String> {
    let mut extra = args.env.clone();
    if args.db_conns == 0 {
        // keep the server's default
    } else {
        extra.push(("OCHNA_DB_MAX_CONNECTIONS".into(), args.db_conns.to_string()));
    }
    let mut srv = ServerProc::start(&ServerOpts {
        bin: &args.server_bin,
        db: dbs,
        port: args.port + k,
        log: args.workdir.join(format!("server-{scale}.log")),
        db_conns: if args.db_conns == 0 {
            10
        } else {
            args.db_conns
        },
        extra_env: &extra,
    })
    .await?;
    let result = measure(args, scale, dbs, &srv, rows, facts).await;
    srv.stop().await;
    result
}

async fn measure(
    args: &Args,
    scale: u64,
    dbs: &Databases,
    srv: &ServerProc,
    rows: &mut Vec<Row>,
    facts: &mut Vec<Value>,
) -> Result<(), String> {
    let addr = srv.addr;
    let mut c = Conn::new(addr);
    let (email, password) = setup::admin_login_args();
    let admin = setup::login(&mut c, email, password).await?;
    for &s in &args.stores {
        setup::create_collections(&mut c, &admin, s, args.fk_index).await?;
    }
    let (open, scoped) = setup::create_principals(&mut c, &admin, &args.stores).await?;

    let mut ids: [Vec<String>; 2] = Default::default();
    let mut public_ids: [Vec<String>; 2] = Default::default();
    let mut author_ids: [Vec<String>; 2] = Default::default();
    for &s in &args.stores {
        let t = Instant::now();
        eprintln!("  seeding {} x {scale} ...", s.label());
        let (a, p, u) = match s {
            Store::Typed => setup::seed_typed(&dbs.main_url, scale).await?,
            Store::Flex => setup::seed_flex(addr, &admin, scale).await?,
        };
        let i = setup::idx(s);
        (ids[i], public_ids[i], author_ids[i]) = (a, p, u);
        eprintln!("  seeded in {:.1}s", t.elapsed().as_secs_f64());
    }
    let (typed_mib, flex_mib) = setup::sizes(&dbs.main_url, &dbs.flex_url).await;
    let ctx = Arc::new(Ctx {
        n: scale,
        addr,
        tokens: [admin.clone(), open, scoped],
        ids,
        public_ids,
        author_ids,
    });
    facts.push(json!({
        "scale": scale,
        "typed_article_table_with_indexes_mib": typed_mib,
        "flex_database_mib": flex_mib,
        "server_rss_mib_after_seed": srv.rss_mib(),
    }));

    let mut peak_rss = 0f64;
    let watch = cpu::Watch {
        server_pid: srv.pid(),
        pg_postmaster: postmaster_pid(&dbs.main_url).await,
        wait_budget_secs: std::sync::atomic::AtomicU64::new(1800),
    };
    for &store in &args.stores {
        let mut all = scenarios::build(&ctx, store, &args.clients);
        // reads first, writes last
        all.sort_by_key(|s| s.write || s.group == "write");
        for sc in all {
            let id = format!(
                "{}/{}/{}/{}",
                sc.store.label(),
                sc.proto.label(),
                sc.name,
                sc.principal.label()
            );
            let key = format!("{} {}", id, sc.group);
            if !args.only.is_empty() && !args.only.iter().any(|w| key.contains(w.as_str())) {
                continue;
            }
            for &clients in &sc.clients {
                let (s, quiet, usage) = measure_one(&ctx, &sc, clients, args, &watch).await;
                eprintln!(
                    "  {id:<58} c={clients:<3} {:>9.1} ops/s  p50 {:>8.2}  p95 {:>8.2}  p99 {:>8.2} ms  err {}  cpu srv {:.1} pg {:.1} cli {:.1} other {:.1}{}{}",
                    s.throughput,
                    s.p50_ms,
                    s.p95_ms,
                    s.p99_ms,
                    s.errors,
                    usage.server_cores,
                    usage.pg_cores,
                    usage.bench_cores,
                    usage.other_cores,
                    if quiet { "" } else { "  NOISY" },
                    s.first_error
                        .as_deref()
                        .map(|e| format!("  [{}]", e.chars().take(120).collect::<String>()))
                        .unwrap_or_default()
                );
                peak_rss = peak_rss.max(srv.rss_mib().unwrap_or(0.0));
                rows.push(Row {
                    scale,
                    store: sc.store,
                    group: sc.group,
                    name: sc.name.clone(),
                    proto: sc.proto,
                    principal: sc.principal,
                    clients,
                    items_per_op: sc.items_per_op,
                    s,
                    quiet,
                    usage,
                });
                if sc.write {
                    setup::cleanup_writes(&dbs.main_url, &dbs.flex_url, sc.store).await?;
                }
            }
        }
    }
    if let Some(Value::Object(m)) = facts.last_mut() {
        m.insert("server_rss_mib_peak".into(), json!(peak_rss));
    }
    Ok(())
}

async fn measure_one(
    ctx: &Arc<Ctx>,
    sc: &Scenario,
    clients: usize,
    args: &Args,
    watch: &cpu::Watch,
) -> (Summary, bool, cpu::Usage) {
    let o = RunOpts {
        clients,
        warmup: args.warmup,
        duration: args.duration,
        max_ops: sc.max_ops,
    };
    // Other tenants share this machine: wait for a quiet moment (at most
    // 90 s), and record whether there was one.
    let quiet = watch
        .wait_quiet(args.quiet_pct, Duration::from_secs(90))
        .await;
    let a = watch.snap();
    let s = run::run(ctx.addr, ctx.token(sc.principal), &o, &sc.maker).await;
    let u = cpu::usage(a, watch.snap());
    (s, quiet, u)
}

/// The postmaster of the PostgreSQL behind `url`, found through the parent
/// of one of its backends.
async fn postmaster_pid(url: &str) -> Option<u32> {
    use sqlx::Connection;
    let mut c = sqlx::PgConnection::connect(url).await.ok()?;
    let (pid,): (i32,) = sqlx::query_as("SELECT pg_backend_pid()")
        .fetch_one(&mut c)
        .await
        .ok()?;
    cpu::parent_of(u32::try_from(pid).ok()?)
}

fn write_outputs(args: &Args, rows: &[Row], facts: &[Value]) {
    if let Some(p) = &args.json {
        let results: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "scale": r.scale, "store": r.store.label(), "group": r.group,
                    "scenario": r.name, "protocol": r.proto.label(),
                    "principal": r.principal.label(), "clients": r.clients,
                    "items_per_op": r.items_per_op,
                    "ops": r.s.ops, "errors": r.s.errors, "seconds": r.s.secs,
                    "throughput_ops_s": r.s.throughput,
                    "mean_ms": r.s.mean_ms, "p50_ms": r.s.p50_ms, "p95_ms": r.s.p95_ms,
                    "p99_ms": r.s.p99_ms, "max_ms": r.s.max_ms,
                    "first_error": r.s.first_error,
                    "quiet_start": r.quiet,
                    "cpu_server_cores": r.usage.server_cores,
                    "cpu_postgres_cores": r.usage.pg_cores,
                    "cpu_bench_client_cores": r.usage.bench_cores,
                    "cpu_other_cores": r.usage.other_cores,
                    "sys_busy_pct": r.usage.sys_busy_pct,
                })
            })
            .collect();
        let doc = json!({
            "label": args.label,
            "clients": args.clients, "duration_s": args.duration.as_secs_f64(),
            "db_conns": args.db_conns, "server_env": args.env,
            "facts": facts, "results": results,
        });
        if let Err(e) = std::fs::write(p, serde_json::to_vec_pretty(&doc).unwrap_or_default()) {
            eprintln!("cannot write {}: {e}", p.display());
        }
    }
    if let Some(p) = &args.md {
        let md = markdown(args, rows);
        if let Err(e) = std::fs::write(p, md) {
            eprintln!("cannot write {}: {e}", p.display());
        }
    }
}

/// One table per (scale, store): a row per scenario, per client count
/// `rps / p50 / p95 / p99`.
fn markdown(args: &Args, rows: &[Row]) -> String {
    let mut out = String::new();
    let mut scales: Vec<u64> = rows.iter().map(|r| r.scale).collect();
    scales.dedup();
    for scale in scales {
        for store in [Store::Typed, Store::Flex] {
            let sel: Vec<&Row> = rows
                .iter()
                .filter(|r| r.scale == scale && r.store == store)
                .collect();
            if sel.is_empty() {
                continue;
            }
            out.push_str(&format!(
                "\n#### {} collection, {scale} items{}\n\n",
                store.label(),
                if args.label.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", args.label)
                }
            ));
            out.push_str("| scenario | protocol | role |");
            for c in &args.clients {
                out.push_str(&format!(" c={c}: ops/s | p50 ms | p95 ms | p99 ms |"));
            }
            out.push('\n');
            out.push_str("| --- | --- | --- |");
            for _ in &args.clients {
                out.push_str(" ---: | ---: | ---: | ---: |");
            }
            out.push('\n');
            let mut seen: Vec<String> = Vec::new();
            for r in &sel {
                let id = r.id();
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id.clone());
                out.push_str(&format!(
                    "| {} | {} | {} |",
                    r.name,
                    r.proto.label(),
                    r.principal.label()
                ));
                for c in &args.clients {
                    match sel.iter().find(|x| x.id() == id && x.clients == *c) {
                        Some(x) => {
                            let per = f64::from(x.items_per_op);
                            let rate = x.s.throughput * per;
                            let err = if x.s.errors > 0 {
                                format!(" ({} err)", x.s.errors)
                            } else {
                                String::new()
                            };
                            out.push_str(&format!(
                                " {rate:.0}{}{err} | {:.2} | {:.2} | {:.2} |",
                                if x.items_per_op > 1 { " items" } else { "" },
                                x.s.p50_ms,
                                x.s.p95_ms,
                                x.s.p99_ms
                            ));
                        }
                        None => out.push_str(" - | - | - | - |"),
                    }
                }
                out.push('\n');
            }
        }
    }
    out
}
