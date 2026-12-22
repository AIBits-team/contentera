//! Operator commands use the packaged admin listener. Root rotation runs offline.
use super::Result;
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, IsTerminal, Read},
    time::Duration,
};

pub const HELP: &str = "contentera secrets list
contentera secrets history NAMESPACE/NAME
contentera secrets set NAMESPACE/NAME --if-version N < private-file
contentera secrets restore NAMESPACE/NAME SOURCE --if-version N
contentera secrets disable NAMESPACE/NAME --if-version N
contentera secrets bindings NAMESPACE/NAME
contentera secrets bind NAMESPACE/NAME CONSUMER DESTINATION
contentera secrets unbind NAMESPACE/NAME CONSUMER DESTINATION
contentera secrets rotate-root --dry-run|--apply --from-version N (offline maintenance)
Online commands require CONTENTERA_SESSION_FILE containing a fresh admin access JWT.
CONSUMER is omni.KIND (for example omni.telegram). DESTINATION is that channel's chat, page,
instance or endpoint, or the word account where the token alone decides it.
Use revision 0 for creation. CONTENTERA_ADMIN_PORT defaults to 8081.";

pub fn execute(args: &[String]) -> Result<()> {
    if let [cmd, mode, flag, n] = args
        && cmd == "rotate-root"
        && matches!(mode.as_str(), "--dry-run" | "--apply")
        && flag == "--from-version"
        && n.parse::<i64>().is_ok_and(|v| v > 0)
    {
        // Use the matching local server binary, never a PATH lookup or HTTP.
        let server = env::current_exe()?
            .with_file_name(format!("contentera-server{}", env::consts::EXE_SUFFIX));
        let status = std::process::Command::new(server)
            // A pre-SM2 server must not accidentally start a regular node.
            .env_remove("DATABASE_URL")
            .env_remove("CONTENTERA_SESSION_FILE")
            .args(["vault-rotate", mode, flag, n])
            .status()?;
        if !status.success() {
            return Err(
                "rotation did not confirm success, check the audit record before retrying".into(),
            );
        }
        return Ok(());
    }
    let mut body = match args {
        [action] if action == "list" => json!({"action":"list"}),
        [action, path] if matches!(action.as_str(), "history" | "bindings") => {
            json!({"action":action,"path":path})
        }
        [action, path, consumer, destination] if matches!(action.as_str(), "bind" | "unbind") => {
            json!({"action":action,"path":path,"consumer":consumer,"destination":destination})
        }
        [action, path, flag, n]
            if matches!(action.as_str(), "set" | "disable") && flag == "--if-version" =>
        {
            let expected = n.parse::<u64>().map_err(|_| HELP)?;
            json!({"action":action,"path":path,"expected":expected})
        }
        [action, path, source, flag, n] if action == "restore" && flag == "--if-version" => {
            let expected = n.parse::<u64>().map_err(|_| HELP)?;
            let source = source.parse::<u64>().map_err(|_| HELP)?;
            json!({"action":action,"path":path,"expected":expected,"source":source})
        }
        _ => return Err(HELP.into()),
    };
    let path = env::var_os("CONTENTERA_SESSION_FILE").ok_or(HELP)?;
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file() || meta.len() > 8192 {
        return Err("invalid session file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err("require private session file (chmod 600)".into());
        }
    }
    let token = fs::read_to_string(path)?;
    if body["action"] == "set" {
        let input = io::stdin();
        if input.is_terminal() {
            return Err("redirect a private file or pipe to stdin".into());
        }
        let mut value = String::new();
        input.take(16385).read_to_string(&mut value)?;
        if value.is_empty() || value.len() > 16384 {
            return Err("expected 1 to 16384 UTF-8 bytes".into());
        }
        body["value"] = Value::String(value);
    }
    let port = env::var("CONTENTERA_ADMIN_PORT")
        .unwrap_or_else(|_| "8081".into())
        .parse::<u16>()?;
    let response = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(12))
        .build()?
        .post(format!("http://127.0.0.1:{port}/_management/secrets"))
        .bearer_auth(token.trim())
        .json(&body)
        .send()?;
    if !response.status().is_success() {
        return Err(format!("secret manager returned {}", response.status()).into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&response.json::<Value>()?)?
    );
    Ok(())
}
