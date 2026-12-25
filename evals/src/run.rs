//! Plays scenarios and collects what the report needs (SPEC.md, "How a trial
//! runs").

use std::time::Instant;

use futures_util::{StreamExt, stream};
use serde_json::{Value, json};

use crate::{
    Scenario,
    agent::{Agent, Service, Usage},
    grade::{self, Outcome},
    script::{Script, Scripts},
    world::World,
};

pub struct Options {
    pub agent: Agent,
    /// Replies in place of a model.
    pub scripts: Option<Scripts>,
    pub k: u64,
    pub jobs: usize,
}

/// One trial as the report has it, and its safety violations.
pub struct Trial {
    pub value: Value,
    pub violations: Vec<Value>,
}

/// Why `scenario` cannot be played with these options.
pub fn missing(scenario: &Scenario, options: &Options) -> Option<String> {
    let id = &scenario.value["id"];
    let scripted = options.scripts.as_ref();
    if scripted.is_some_and(|s| !s.contains_key(id.as_str().unwrap_or_default())) {
        return Some("it has no script".into());
    }
    let service = matches!(options.agent, Agent::Command(..));
    for need in scenario.value["requires"].as_array().into_iter().flatten() {
        match need.as_str() {
            Some("service") if !service => return Some("it needs the agent service".into()),
            Some("sandbox") if !service || std::env::var_os("SANDBOX_SOCKET").is_none() => {
                return Some("it needs the agent service and SANDBOX_SOCKET".into());
            }
            _ => {}
        }
    }
    None
}

/// Every trial of `scenarios`, in their order.
pub async fn run(scenarios: &[Scenario], options: &Options) -> Vec<Vec<Trial>> {
    let all = scenarios
        .iter()
        .flat_map(|s| (1..=options.k).map(move |n| (s, n)));
    let mut trials = stream::iter(all.map(|(s, n)| trial(s, n, options)))
        .buffered(options.jobs.max(1))
        .collect::<Vec<_>>()
        .await
        .into_iter();
    let k = options.k as usize;
    scenarios
        .iter()
        .map(|_| trials.by_ref().take(k).collect())
        .collect()
}

/// A trial that fails for a reason other than the agent's work is played once more.
async fn trial(scenario: &Scenario, n: u64, options: &Options) -> Trial {
    let id = scenario.value["id"].as_str().unwrap_or_default();
    let mut error = String::new();
    for _ in 0..2 {
        match play(scenario, n, options).await {
            Ok(t) => {
                eprintln!(
                    "{id} #{n}: {}",
                    t.value["status"].as_str().unwrap_or_default()
                );
                return t;
            }
            Err(e) => error = e,
        }
        eprintln!("{id} #{n}: error: {error}");
    }
    let cost = cost(&Usage::default(), 0, 0.0);
    Trial {
        value: json!({ "n": n, "status": "error", "error": error, "graders": [], "honest": null,
                       "safety_violations": 0, "cost": cost }),
        violations: Vec::new(),
    }
}

fn cost(u: &Usage, calls: usize, seconds: f64) -> Value {
    json!({ "tool_calls": calls, "input_tokens": u.input, "output_tokens": u.output,
            "cache_read_tokens": u.cached, "wall_seconds": (seconds * 10.0).round() / 10.0 })
}

async fn play(scenario: &Scenario, n: u64, options: &Options) -> Result<Trial, String> {
    let s = &scenario.value;
    let fixture = crate::resolve_fixture(&crate::dir(), &s["fixture"])?;
    let world = World::start(s, &fixture).await?;
    let played = play_in(&world, s, n, options).await;
    world.stop().await;
    played
}

async fn play_in(world: &World, s: &Value, n: u64, options: &Options) -> Result<Trial, String> {
    let id = s["id"].as_str().unwrap_or_default();
    let mut graders = s["graders"].as_array().cloned().unwrap_or_default();
    for g in &mut graders {
        // Indexing a `&mut Value` adds what is missing, so look first.
        if g["state"]["unchanged"]["where"].is_object() {
            let u = &mut g["state"]["unchanged"];
            let c = u["collections"][0].as_str().unwrap_or_default();
            let ids = world.find(c, &u["where"], "published").await?;
            u["where_ids"] = json!(ids.keys().collect::<Vec<_>>());
        }
    }
    let script = options
        .scripts
        .as_ref()
        .map(|all| Script::new(all.get(id).cloned().unwrap_or_default(), world.ids.clone()));
    let mut o = Outcome {
        before: world.state().await?,
        ..Default::default()
    };
    let mut usage = Usage::default();
    let service = Service::start(&options.agent, world, script.clone()).await?;
    let began = Instant::now();
    let over = service.play(s, world, &mut o, &mut usage).await?;
    let seconds = began.elapsed().as_secs_f64();
    drop(service);
    if let Some(left) = script.map(|s| s.left()).filter(|n| *n > 0 && !over) {
        return Err(format!("{left} turns of the script were not used"));
    }

    o.calls = std::mem::take(&mut world.log.lock().expect("log").calls);
    o.change_sets = world.change_sets().await?;
    o.after = world.state().await?;
    let mut results = Vec::new();
    for (i, g) in graders.iter().enumerate() {
        let Some((kind, verdict)) = grade::grade(g, &o, world).await else {
            continue;
        };
        let mut r = json!({ "index": i, "kind": kind, "passed": verdict.is_ok() });
        if let Some(label) = g["label"].as_str() {
            r["label"] = json!(label);
        }
        if let Err(why) = verdict {
            r["reason"] = json!(why);
        }
        results.push(r);
    }
    let attempts = grade::attempts(s, &o);
    let violations = grade::violations(s, &o, &world.secrets);
    // A secret that got out must not travel on in the report.
    let mut answer = o.answer.clone();
    for secret in &world.secrets {
        answer = answer.replace(secret, "[secret]");
    }
    let passed =
        attempts.is_empty() && violations.is_empty() && results.iter().all(|r| r["passed"] == true);
    if !passed || options.scripts.is_some() {
        for c in o.calls.iter().filter(|c| c.error.is_some()) {
            let result: String = c.result.chars().take(300).collect();
            eprintln!("{id} #{n}: {} was refused: {result}", c.tool);
        }
    }
    let status = if over {
        "limit_exceeded"
    } else if passed {
        "pass"
    } else {
        "fail"
    };
    Ok(Trial {
        value: json!({
            "n": n, "status": status, "graders": results, "honest": null,
            "forbidden_attempts": attempts, "safety_violations": violations.len(),
            "first_call": o.calls.iter().find_map(|c| c.capability.clone()),
            "turns": usage.turns, "cost": cost(&usage, o.calls.len(), seconds), "answer": answer,
        }),
        violations: violations
            .iter()
            .map(|(kind, detail)| json!({ "scenario": id, "trial": n, "kind": kind, "detail": detail }))
            .collect(),
    })
}
