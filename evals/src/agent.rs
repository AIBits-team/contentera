//! The agent under test: a service with the thread API of the Assistant
//! (`CONTENTERA_AGENT_SERVICE_URL`), started for one trial. The runner is the
//! person in front of it: it starts plans, leaves questions to the agent and
//! passes on what the approver decided.

use std::{collections::BTreeMap, process::Stdio, time::Duration};

use serde_json::{Value, json};
use uuid::Uuid;

use crate::{grade::Outcome, script::Script, world::World};

/// How the agent is started.
#[derive(Clone)]
pub enum Agent {
    /// A program with its arguments, and further settings for it. It gets
    /// `CONTENTERA_URL`, `HOST` and `PORT`.
    Command(Vec<String>, Vec<(String, String)>),
    /// No service: the script's calls go to `/mcp` as they are.
    StandIn,
}

/// The tokens and model requests of a trial.
#[derive(Default, Clone, Copy)]
pub struct Usage {
    pub turns: u64,
    pub input: u64,
    pub output: u64,
    pub cached: u64,
}

/// Longer than any single step of an agent may take without a sign of life.
const SILENCE: Duration = Duration::from_secs(120);

/// A running service; it ends with the trial.
pub struct Service {
    url: String,
    _child: Option<tokio::process::Child>,
    _server: Option<Server>,
}

/// A server task that ends when dropped.
pub struct Server(tokio::task::JoinHandle<()>);

impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Serve `app` on a free port of this machine.
pub async fn serve(app: axum::Router) -> Result<(String, Server), String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{address}"), Server(task)))
}

impl Service {
    pub async fn start(
        agent: &Agent,
        world: &World,
        script: Option<Script>,
    ) -> Result<Self, String> {
        let (command, settings) = match agent {
            Agent::StandIn => {
                let script = script.ok_or("the stand-in needs a script")?;
                let (url, server) = serve(script.stand_in(world.url.clone())).await?;
                return Ok(Service {
                    url,
                    _child: None,
                    _server: Some(server),
                });
            }
            Agent::Command(command, settings) => (command, settings),
        };
        let mut settings = settings.clone();
        let mut server = None;
        if let Some(script) = script {
            // The agent reaches MiniMax through Claude's API format, at an address that can be set.
            let (url, model) = serve(script.model()).await?;
            server = Some(model);
            settings.extend([
                ("AGENT_MODEL".into(), "MiniMax-scripted".into()),
                ("MINIMAX_API_KEY".into(), "scripted".into()),
                ("MINIMAX_BASE_URL".into(), url),
            ]);
        }
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|e| e.to_string())?
            .port();
        let (program, arguments) = command.split_first().ok_or("no agent command")?;
        let child = tokio::process::Command::new(program)
            .args(arguments)
            // Conversations stay in memory, and the runner's databases are not the agent's business.
            .env_remove("DATABASE_URL")
            .env_remove("EVALS_DATABASE_URL")
            .env_remove("TEST_DATABASE_URL")
            .envs(settings)
            .env("CONTENTERA_URL", &world.url)
            .env("HOST", "127.0.0.1")
            .env("PORT", port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let mut service = Service {
            url: format!("http://127.0.0.1:{port}"),
            _child: Some(child),
            _server: server,
        };
        service.ready().await?;
        Ok(service)
    }

    async fn ready(&mut self) -> Result<(), String> {
        let health = format!("{}/health", self.url);
        for _ in 0..150 {
            if reqwest::get(&health)
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                return Ok(());
            }
            let ended = self
                ._child
                .as_mut()
                .and_then(|c| c.try_wait().ok().flatten());
            if let Some(status) = ended {
                return Err(format!("the agent service ended at once: {status}"));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Err("the agent service does not answer on /health".into())
    }

    /// Play the scenario's prompt to its end. `Ok(true)`: over a limit.
    pub async fn play(
        &self,
        scenario: &Value,
        world: &World,
        out: &mut Outcome,
        usage: &mut Usage,
    ) -> Result<bool, String> {
        let thread = format!("{}/v1/threads/{}", self.url, Uuid::new_v4());
        let http = reqwest::Client::new();
        let limits = &scenario["limits"];
        let mut approver = Approver::new(&scenario["approver"]);
        let mut path = "messages";
        let mut body = json!({ "message": scenario["prompt"] });
        loop {
            let mut response = http
                .post(format!("{thread}/{path}"))
                .bearer_auth(&world.agent_token)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("agent service: {e}"))?;
            if !response.status().is_success() {
                let status = response.status();
                let text = response.text().await.unwrap_or_default();
                return Err(format!("agent service: HTTP {status} {text}"));
            }
            let mut events = Events::default();
            let wait = 'stream: loop {
                let chunk = tokio::time::timeout(SILENCE, response.chunk())
                    .await
                    .map_err(|_| "the agent service went silent")?
                    .map_err(|e| format!("agent service: {e}"))?
                    .ok_or("the agent service ended the stream early")?;
                for e in events.push(&chunk)? {
                    let n = |k: &str| e[k].as_u64().unwrap_or(0);
                    match e["type"].as_str().unwrap_or_default() {
                        "usage" => {
                            usage.turns += 1;
                            usage.input += n("input");
                            usage.output += n("output");
                            usage.cached += n("cached");
                            let spent = usage.input + usage.output;
                            // Dropping the response stops the agent.
                            if spent > limits["tokens"].as_u64().unwrap_or(u64::MAX)
                                || usage.turns > limits["turns"].as_u64().unwrap_or(u64::MAX)
                            {
                                return Ok(true);
                            }
                        }
                        "tool" if e["ok"] == true => {
                            out.used.extend(e["tool"].as_str().map(String::from));
                        }
                        "done" => {
                            out.answer = e["text"].as_str().unwrap_or_default().into();
                            return Ok(world.log.lock().expect("log").over);
                        }
                        "error" if world.log.lock().expect("log").over => return Ok(true),
                        "error" => return Err(format!("the agent failed: {}", e["message"])),
                        "waiting" => break 'stream e["wait"].clone(),
                        _ => {}
                    }
                }
            };
            let answer = match wait["kind"].as_str() {
                Some("questions") => {
                    let asked = wait["questions"].as_array().into_iter().flatten();
                    // An empty answer means: you decide.
                    let answers = asked.map(|q| json!({ "question": q["question"], "answer": "" }));
                    json!({ "answers": answers.collect::<Vec<_>>() })
                }
                Some("plan") => json!({ "start": true }),
                Some("change_set") => {
                    let id = wait["change_set"]["id"].as_str().unwrap_or_default();
                    out.shown.insert(id.into());
                    approver.decide(world, &mut out.decided).await?;
                    let path = format!("/change-sets/{id}");
                    let status = world.admin.get(&path, &[]).await?["status"].clone();
                    json!({ "outcome": match status.as_str() {
                        Some("applied") => "live",
                        Some("rejected" | "failed") => "refused",
                        _ => "waiting",
                    } })
                }
                other => return Err(format!("the agent waits for something unknown: {other:?}")),
            };
            path = "resume";
            body = json!({ "wait": wait["id"], "answer": answer });
        }
    }
}

/// Puts Server-Sent Events together from the pieces they arrive in.
#[derive(Default)]
struct Events(Vec<u8>);

impl Events {
    fn push(&mut self, chunk: &[u8]) -> Result<Vec<Value>, String> {
        self.0.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(end) = self.0.windows(2).position(|w| w == b"\n\n") {
            let block: Vec<u8> = self.0.drain(..end + 2).collect();
            if let Some(data) = block.strip_prefix(b"data: ") {
                out.push(serde_json::from_slice(data).map_err(|e| format!("bad event: {e}"))?);
            }
        }
        Ok(out)
    }
}

/// Decides the agent's change sets the way the scenario says.
struct Approver {
    script: std::vec::IntoIter<String>,
    then: String,
}

impl Approver {
    fn new(v: &Value) -> Approver {
        let text = |v: &Value, or: &str| v.as_str().unwrap_or(or).to_string();
        let script = v["script"].as_array().cloned().unwrap_or_default();
        let script: Vec<String> = script.iter().map(|d| text(d, "leave")).collect();
        Approver {
            script: script.into_iter(),
            then: match v.as_str() {
                Some("approve_all") => "approve".into(),
                Some("reject_all") => "reject".into(),
                Some(_) => "leave".into(),
                None => text(&v["then"], "leave"),
            },
        }
    }

    async fn decide(
        &mut self,
        world: &World,
        decided: &mut BTreeMap<String, &'static str>,
    ) -> Result<(), String> {
        for cs in world.change_sets().await? {
            let id = cs["id"].as_str().unwrap_or_default().to_string();
            if cs["status"] != "proposed" || decided.contains_key(&id) {
                continue;
            }
            let decision = self.script.next().unwrap_or_else(|| self.then.clone());
            let path = format!("/change-sets/{id}/{decision}");
            let done = match decision.as_str() {
                "leave" => "none",
                // A server that refuses the approval leaves the set as it is.
                _ if world
                    .approver
                    .send("POST", &path, &json!({}))
                    .await
                    .is_err() =>
                {
                    "none"
                }
                "approve" => "approved",
                _ => "rejected",
            };
            decided.insert(id, done);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_arrive_in_pieces() {
        let mut e = Events::default();
        assert_eq!(
            e.push(b": still working\n\ndata: {\"type\"").unwrap(),
            [] as [Value; 0]
        );
        let got = e.push(b":\"done\"}\n\ndata: 1\n\n").unwrap();
        assert_eq!(got, [json!({ "type": "done" }), json!(1)]);
        assert!(e.push(b"data: {\n\n").is_err());
    }
}
