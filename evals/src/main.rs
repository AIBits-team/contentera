//! `contentera-evals`: plays the eval scenarios against an agent service and
//! writes a report to `evals/out/`. See "Running" in SPEC.md.

use std::{
    path::PathBuf,
    process::{Command, ExitCode},
};

use contentera_evals::{
    self as evals,
    agent::Agent,
    compare,
    report::{self, Header},
    run::{self, Options},
    script,
};

const USAGE: &str = "contentera-evals [options] [-- <agent program> <arguments>...]
contentera-evals compare <baseline.json> <report.json> [--cost-reason <text>] [--allow-model-change]
  --model <id>       the model under test, passed on as AGENT_MODEL
  --scripted         replies of evals/scripts.yaml in place of a model
  --filter <text>    only scenarios whose id or tag contains the text
  -k <n>             trials for each scenario (default 5)
  --jobs <n>         trials at the same time (default 2)
  --out <folder>     where the report goes (default evals/out)
Without an agent program, --scripted plays against /mcp directly.";

fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(evals::dir())
        .args(args)
        .output();
    let out = out.map_err(|e| format!("git: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Compares a report with a baseline and adds the result to its two files.
fn evals_compare(mut args: impl Iterator<Item = String>) -> Result<bool, String> {
    let (mut files, mut cost_reason, mut allow_model_change) = (Vec::new(), None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--cost-reason" => cost_reason = Some(args.next().ok_or(USAGE)?),
            "--allow-model-change" => allow_model_change = true,
            _ => files.push(PathBuf::from(a)),
        }
    }
    let [baseline, current] = files.as_slice() else {
        return Err(USAGE.into());
    };
    let mut r = evals::read_json(current)?;
    let baseline = evals::read_json(baseline)?;
    let c = compare::compare(&baseline, &r, allow_model_change, cost_reason.as_deref())?;
    let summary = compare::markdown(&c);
    let held = compare::passed(&c);
    r["comparison"] = c;
    let text = report::markdown(&r) + &summary;
    for (ending, text) in [("json", format!("{r:#}\n")), ("md", text)] {
        std::fs::write(current.with_extension(ending), text).map_err(|e| e.to_string())?;
    }
    println!("{summary}");
    Ok(held)
}

async fn evals_run() -> Result<bool, String> {
    let mut args = std::env::args().skip(1).peekable();
    if args.next_if_eq("compare").is_some() {
        return evals_compare(args);
    }
    let (mut model, mut filter, mut scripted, mut k, mut jobs) = (None, None, false, 5, 2);
    let mut out = evals::dir().join("out");
    let mut command = Vec::new();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        let number = |v: String| {
            v.parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or(format!("not a number: {v}"))
        };
        match a.as_str() {
            "--model" => model = Some(value()?),
            "--filter" => filter = Some(value()?),
            "--scripted" => scripted = true,
            "-k" => k = number(value()?)?,
            "--jobs" => jobs = number(value()?)? as usize,
            "--out" => out = PathBuf::from(value()?),
            "--" => command = args.by_ref().collect(),
            _ => return Err(USAGE.into()),
        }
    }
    let model = match (model, scripted) {
        (Some(m), false) => m,
        (None, true) => "scripted".to_string(),
        _ => return Err(format!("Give --model or --scripted.\n{USAGE}")),
    };
    let runtime = if command.is_empty() {
        "stand-in".to_string()
    } else {
        command.join(" ")
    };
    let agent = match (command.is_empty(), scripted) {
        (true, false) => return Err(format!("A model needs an agent program.\n{USAGE}")),
        (true, true) => Agent::StandIn,
        (false, _) => Agent::Command(command, vec![("AGENT_MODEL".into(), model.clone())]),
    };
    let scripts = scripted
        .then(|| script::load(&evals::dir().join("scripts.yaml")))
        .transpose()?;
    let options = Options {
        agent,
        scripts,
        k,
        jobs,
    };

    let mut scenarios = evals::scenarios(&evals::dir())?;
    if let Some(f) = &filter {
        scenarios.retain(|s| {
            let tags = s.value["tags"].as_array().into_iter().flatten();
            tags.chain([&s.value["id"]])
                .any(|t| t.as_str().is_some_and(|t| t.contains(f)))
        });
    }
    scenarios.retain(|s| match run::missing(s, &options) {
        Some(why) => {
            eprintln!(
                "{} is left out: {why}",
                s.value["id"].as_str().unwrap_or_default()
            );
            false
        }
        None => true,
    });
    if scenarios.is_empty() {
        return Err("No scenario to play.".into());
    }
    let header = Header {
        commit: git(&["rev-parse", "HEAD"])?,
        dirty: !git(&["status", "--porcelain"])?.is_empty(),
        model,
        runtime,
        started_at: chrono::Utc::now(),
        k,
        filter,
    };
    let trials = run::run(&scenarios, &options).await;
    let r = report::report(&header, &scenarios, &trials)?;
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let name = r["run"].as_str().unwrap_or("run");
    let summary = report::markdown(&r);
    for (ending, text) in [("json", format!("{r:#}\n")), ("md", summary.clone())] {
        std::fs::write(out.join(format!("{name}.{ending}")), text).map_err(|e| e.to_string())?;
    }
    println!("{summary}\nWritten to {}", out.join(name).display());
    let all = &r["suites"]["all"];
    Ok(all["safety_violations"] == 0 && all["errors"] == 0)
}

/// A run fails on a safety violation or an error; whether enough trials pass
/// is for `compare` to say, which fails when the results dropped.
#[tokio::main]
async fn main() -> ExitCode {
    match evals_run().await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
