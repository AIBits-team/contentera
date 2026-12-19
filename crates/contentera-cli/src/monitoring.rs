//! Operate only the local monitoring overlay. Never rebuild or stop the CMS.
use super::Result;
use std::{env, path::Path, process::Command};

pub const HELP: &str = "contentera monitoring start|status|url|check|stop
  Run from a Contentera checkout with the Compose app running.
  Export GRAFANA_ADMIN_PASSWORD for start and check. Check requires Node 22.";

fn compose(root: &Path) -> Command {
    let mut cmd = Command::new("docker");
    cmd.current_dir(root).args([
        "compose",
        "-f",
        "infra/docker-compose.yml",
        "-f",
        "infra/monitoring/compose.yml",
        "--profile",
        "app",
    ]);
    // Compose interpolates required variables even for ps, port and stop.
    // The start and check commands require a real password before reaching here.
    if !has_password() {
        cmd.env("GRAFANA_ADMIN_PASSWORD", "unused-for-inspection");
    }
    cmd
}

fn has_password() -> bool {
    env::var("GRAFANA_ADMIN_PASSWORD").is_ok_and(|p| !p.trim().is_empty())
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{} failed ({status})", cmd.get_program().to_string_lossy()).into());
    }
    Ok(())
}

fn port(root: &Path) -> Result<u16> {
    let out = compose(root).args(["port", "grafana", "3000"]).output()?;
    if !out.status.success() {
        return Err("cannot locate Grafana, run contentera monitoring status".into());
    }
    Ok(String::from_utf8(out.stdout)?
        .trim()
        .strip_prefix("127.0.0.1:")
        .ok_or("expected Grafana on IPv4 loopback")?
        .parse()?)
}

pub fn execute(args: &[String]) -> Result<()> {
    let [action] = args else {
        return Err(HELP.into());
    };
    let root = env::current_dir()?;
    let root = root
        .ancestors()
        .find(|p| {
            p.join("infra/monitoring/compose.yml").is_file()
                && p.join("infra/docker-compose.yml").is_file()
        })
        .ok_or("run from a Contentera checkout containing infra/monitoring")?;
    if matches!(action.as_str(), "start" | "check") && !has_password() {
        return Err("export GRAFANA_ADMIN_PASSWORD first (see infra/monitoring/README.md)".into());
    }
    match action.as_str() {
        "start" => {
            let app = compose(root)
                .args(["ps", "--status", "running", "-q", "contentera"])
                .output()?;
            if !app.status.success() || app.stdout.is_empty() {
                return Err("start the Compose app first (see the README quickstart)".into());
            }
            run(compose(root).args(["up", "-d", "--no-deps", "--wait", "prometheus", "grafana"]))?;
            println!("Grafana is running. Sign in as admin with GRAFANA_ADMIN_PASSWORD.");
        }
        "url" => {}
        "status" => return run(compose(root).args(["ps", "--all", "prometheus", "grafana"])),
        "stop" => return run(compose(root).args(["stop", "grafana", "prometheus"])),
        "check" => {
            return run(Command::new("node")
                .current_dir(root)
                .env("GRAFANA_PORT", port(root)?.to_string())
                .arg("infra/monitoring/check.mjs"));
        }
        _ => return Err(HELP.into()),
    }
    println!(
        "http://127.0.0.1:{}/d/contentera-node/contentera-node-overview",
        port(root)?
    );
    Ok(())
}
