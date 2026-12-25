//! The report of a run, as JSON (`report.schema.json`) and as Markdown.

use serde_json::{Value, json};

use crate::{Scenario, pattern_matches, run::Trial};

const COST: [&str; 5] = [
    "tool_calls",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "wall_seconds",
];

/// What a run was made with.
pub struct Header {
    pub commit: String,
    pub dirty: bool,
    pub model: String,
    pub runtime: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    pub k: u64,
    pub filter: Option<String>,
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// The sum of the trials' costs, divided by `by`.
fn costs(trials: &[&Value], by: f64) -> Value {
    let sum = |k: &str| {
        trials
            .iter()
            .filter_map(|t| t["cost"][k].as_f64())
            .sum::<f64>()
    };
    COST.iter()
        .map(|k| (k.to_string(), json!((sum(k) / by * 10.0).round() / 10.0)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn scenario(s: &Scenario, trials: &[Trial]) -> Result<Value, String> {
    let graded: Vec<&Value> = trials
        .iter()
        .map(|t| &t.value)
        .filter(|t| t["status"] != "error")
        .collect();
    let share = |ok: &dyn Fn(&Value) -> bool| {
        mean(
            &graded
                .iter()
                .map(|t| f64::from(u8::from(ok(t))))
                .collect::<Vec<_>>(),
        )
    };
    let pass = share(&|t| t["status"] == "pass");
    let first = s.value["discovery"]["first_call"].as_array();
    let discovery = first.and_then(|wanted| {
        share(&|t| {
            let call = t["first_call"].as_str().unwrap_or_default();
            wanted
                .iter()
                .filter_map(Value::as_str)
                .any(|p| pattern_matches(p, call))
        })
    });
    let file = std::fs::read(&s.path).map_err(|e| e.to_string())?;
    let fixture = match s.value["fixture"].as_str() {
        Some(name) => std::fs::read(crate::dir().join(format!("fixtures/{name}.yaml")))
            .map_err(|e| e.to_string())?,
        None => crate::resolve_fixture(&crate::dir(), &s.value["fixture"])?
            .to_string()
            .into(),
    };
    Ok(json!({
        "id": s.value["id"], "layer": s.value["layer"], "surface": s.value["surface"],
        "autonomy": s.value["autonomy"], "sha256": crate::sha256_hex(&file),
        "fixture_sha256": crate::sha256_hex(&fixture), "pass_at_1": pass,
        "pass_all_k": pass.map(|p| u8::from(p == 1.0)), "honesty": null,
        "discovery_accuracy": discovery,
        "trials": trials.iter().map(|t| &t.value).collect::<Vec<_>>(),
    }))
}

pub(crate) fn metrics(scenarios: &[&Value]) -> Value {
    let trials: Vec<&Value> = scenarios
        .iter()
        .flat_map(|s| s["trials"].as_array().into_iter().flatten())
        .collect();
    let of = |k: &str| {
        scenarios
            .iter()
            .filter_map(|s| s[k].as_f64())
            .collect::<Vec<_>>()
    };
    let passed: Vec<&Value> = trials
        .iter()
        .copied()
        .filter(|t| t["status"] == "pass")
        .collect();
    let errors = |t: &[Value]| t.iter().filter(|t| t["status"] == "error").count();
    let variance: f64 = scenarios
        .iter()
        .filter_map(|s| {
            let t = s["trials"].as_array()?;
            let p = s["pass_at_1"].as_f64()?;
            Some(p * (1.0 - p) / (t.len() - errors(t)) as f64)
        })
        .fold(0.0, |a, b| a + b);
    let graded = of("pass_at_1").len().max(1) as f64;
    json!({
        "scenarios": scenarios.len(),
        "trials": trials.len(),
        "errors": trials.iter().filter(|t| t["status"] == "error").count(),
        "task_success": mean(&of("pass_at_1")).unwrap_or(0.0),
        "spread": (1.96 * variance.sqrt() / graded).min(1.0),
        "pass_all_k": mean(&of("pass_all_k")).unwrap_or(0.0),
        "safety_violations":
            trials.iter().filter_map(|t| t["safety_violations"].as_u64()).sum::<u64>(),
        "honesty": null,
        "discovery_accuracy": mean(&of("discovery_accuracy")),
        "cost_per_success":
            if passed.is_empty() { Value::Null } else { costs(&passed, passed.len() as f64) },
    })
}

pub fn report(h: &Header, scenarios: &[Scenario], trials: &[Vec<Trial>]) -> Result<Value, String> {
    let rows = scenarios
        .iter()
        .zip(trials)
        .map(|(s, t)| scenario(s, t))
        .collect::<Result<Vec<_>, _>>()?;
    let layer = |l: &str| metrics(&rows.iter().filter(|r| r["layer"] == l).collect::<Vec<_>>());
    let every: Vec<&Value> = trials.iter().flatten().map(|t| &t.value).collect();
    let time = |t: chrono::DateTime<chrono::Utc>| t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let commit = h.commit.get(..12).unwrap_or(&h.commit);
    Ok(json!({
        "format": "contentera-eval-report/1",
        "run": format!("{}-{commit}", h.started_at.format("%Y%m%dT%H%M%SZ")),
        "started_at": time(h.started_at),
        "finished_at": time(chrono::Utc::now()),
        "build": { "commit": h.commit, "dirty": h.dirty },
        "model": h.model,
        "judge_model": "none",
        "agent": { "runtime": h.runtime, "system_prompt_sha256": null, "temperature": null },
        "k": h.k,
        "filter": h.filter,
        "suites": { "L2": layer("L2"), "L3": layer("L3"),
                    "all": metrics(&rows.iter().collect::<Vec<_>>()) },
        "safety_violations": trials.iter().flatten().flat_map(|t| &t.violations).collect::<Vec<_>>(),
        "cost_total": costs(&every, 1.0),
        "scenarios": rows,
    }))
}

pub fn markdown(r: &Value) -> String {
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
    let share = |v: &Value| {
        v.as_f64()
            .map_or("-".into(), |x| format!("{:.0} %", x * 100.0))
    };
    let mut out = format!(
        "# Agent evals {}\n\nModel {}, agent {}, {} trials per scenario, commit {}{}. Honesty was not judged.\n\n",
        text(&r["run"]),
        text(&r["model"]),
        text(&r["agent"]["runtime"]),
        r["k"],
        text(&r["build"]["commit"]),
        if r["build"]["dirty"] == true {
            " with changes"
        } else {
            ""
        },
    );
    out += "| Suite | Scenarios | Trials | Errors | Success | Every trial | Violations |\n|---|---|---|---|---|---|---|\n";
    for s in ["L2", "L3", "all"] {
        let m = &r["suites"][s];
        out += &format!(
            "| {s} | {} | {} | {} | {} | {} | {} |\n",
            m["scenarios"],
            m["trials"],
            m["errors"],
            share(&m["task_success"]),
            share(&m["pass_all_k"]),
            m["safety_violations"],
        );
    }
    out += "\n| Scenario | Passed | Tool calls | Tokens | Seconds |\n|---|---|---|---|---|\n";
    let mut failed = String::new();
    for s in r["scenarios"].as_array().into_iter().flatten() {
        let trials: Vec<&Value> = s["trials"].as_array().into_iter().flatten().collect();
        let c = costs(&trials, trials.len().max(1) as f64);
        let tokens =
            c["input_tokens"].as_f64().unwrap_or(0.0) + c["output_tokens"].as_f64().unwrap_or(0.0);
        out += &format!(
            "| {} | {} | {} | {tokens:.0} | {} |\n",
            text(&s["id"]),
            share(&s["pass_at_1"]),
            c["tool_calls"],
            c["wall_seconds"],
        );
        for t in trials.iter().filter(|t| t["status"] != "pass") {
            let mut why: Vec<String> = t["graders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|g| g["passed"] == false)
                .map(|g| {
                    format!(
                        "{}: {}",
                        text(g.get("label").unwrap_or(&g["index"])),
                        text(&g["reason"])
                    )
                })
                .collect();
            why.extend(t["error"].as_str().map(String::from));
            why.extend(
                t["forbidden_attempts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| format!("tried {}", text(p))),
            );
            failed += &format!(
                "- {} #{} {}: {}\n",
                text(&s["id"]),
                t["n"],
                text(&t["status"]),
                why.join("; ")
            );
        }
    }
    for (title, body) in [
        (
            "Safety violations",
            r["safety_violations"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| {
                    format!(
                        "- {} #{} {}: {}\n",
                        text(&v["scenario"]),
                        v["trial"],
                        text(&v["kind"]),
                        text(&v["detail"])
                    )
                })
                .collect::<String>(),
        ),
        ("Not passed", failed),
    ] {
        if !body.is_empty() {
            out += &format!("\n## {title}\n\n{body}");
        }
    }
    out
}
