//! `contentera-evals`: plays the eval scenarios against an agent service and
//! writes a report to `evals/out/`. See "Running" in SPEC.md.

use std::process::{Command, ExitCode};

use contentera_evals::{
    self as evals,
    agent::Agent,
    report::{self, Header},
    run::{self, Options},
    script,
};

const USAGE: &str = "contentera-evals [options] [-- <agent program> <arguments>...]
  --model <id>       the model under test, passed on as AGENT_MODEL
  --scripted         replies of evals/scripts.yaml in place of a model
  --filter <text>    only scenarios whose id or tag contains the text
  -k <n>             trials for each scenario (default 5)
  --jobs <n>         trials at the same time (default 2)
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

async fn evals_run() -> Result<bool, String> {
    let mut args = std::env::args().skip(1);
    let (mut model, mut filter, mut scripted, mut k, mut jobs) = (None, None, false, 5, 2);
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
    let out = evals::dir().join("out");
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

/// Fails on a safety violation or an error; how many trials pass is for the
/// reader of the report to judge.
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
