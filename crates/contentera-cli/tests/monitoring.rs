use std::process::Command;

fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_contentera"));
    cmd.arg("monitoring").env_remove("GRAFANA_ADMIN_PASSWORD");
    cmd
}

#[test]
fn help_lists_monitoring_and_plugins() {
    let out = cli().arg("--help").output().unwrap();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(help.contains("monitoring start|status|url|check|stop"));
    assert!(help.contains("plugin new"));
}

#[test]
fn credentials_required_before_start_or_check() {
    for action in ["start", "check"] {
        let out = cli().arg(action).env("PATH", "").output().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("GRAFANA_ADMIN_PASSWORD"));
    }
}

#[test]
fn rejects_extra_compose_flags() {
    let out = cli().args(["stop", "contentera"]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("monitoring start"));
}
