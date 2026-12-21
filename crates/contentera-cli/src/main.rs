//! Scaffold plugins, compile components and prepare reviewable change sets.
mod monitoring;
mod scaffold;
mod secrets;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use contentera_plugin::{Kind, MAX_ARTIFACT_BYTES, MAX_BYTES, Package, digest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "contentera plugin new NAME [--template slug|validator|webhook]\ncontentera plugin build\ncontentera plugin pack";
const WASM: &str = "dist/plugin.wasm";
const INSTALL: &str = "dist/install.json";

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    Rust,
    Javascript,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    language: Language,
    extensions: Vec<Kind>,
    caller_id: bool,
    test: Test,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    kind: Kind,
    input: Value,
    expected: Value,
}

fn run(command: &mut Command) -> Result<()> {
    if !command.status()?.success() {
        return Err(format!("{} failed", command.get_program().to_string_lossy()).into());
    }
    Ok(())
}

fn build(language: Language) -> Result<()> {
    fs::create_dir_all("dist")?;
    clear(WASM)?;
    match language {
        Language::Rust => {
            run(Command::new("cargo").args([
                "build",
                "--locked",
                "--release",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                "target",
            ]))?;
            let module = fs::read("target/wasm32-unknown-unknown/release/plugin.wasm")?;
            let component = wit_component::ComponentEncoder::default()
                .module(&module)?
                .validate(true)
                .encode()?;
            fs::write(WASM, component)?;
        }
        Language::Javascript => {
            run(
                Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" }).args([
                    "ci",
                    "--no-audit",
                    "--no-fund",
                ]),
            )?;
            run(Command::new("node").arg("build.mjs"))?;
        }
    }
    println!("Built {WASM} ({} bytes)", fs::metadata(WASM)?.len());
    Ok(())
}

fn clear(file: &str) -> Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn pack(manifest: Manifest) -> Result<()> {
    if fs::metadata(WASM)
        .map_err(|_| "run contentera plugin build first")?
        .len()
        > MAX_ARTIFACT_BYTES as u64
    {
        return Err("component exceeds the 16 MiB artifact limit".into());
    }
    let bytes = fs::read(WASM)?;
    let hash = digest(&bytes);
    let component = if bytes.len() <= MAX_BYTES {
        STANDARD.encode(&bytes)
    } else {
        let file = format!("dist/{hash}.wasm");
        fs::write(&file, &bytes)?;
        println!(
            "Operator provisioning required. Place {file} in CONTENTERA_PLUGIN_ARTIFACT_DIR on every server before submitting."
        );
        format!("sha256:{hash}")
    };
    let plugin = Package {
        name: manifest.name,
        extensions: manifest.extensions,
        caller_id: manifest.caller_id,
        component,
    };
    let test = manifest.test;
    let result = plugin.invoke_in(
        test.kind,
        &test.input,
        "00000000-0000-0000-0000-000000000000",
        Some(Path::new("dist")),
    )?;
    if result != test.expected {
        return Err(format!("sample failed: expected {}, got {}", test.expected, result).into());
    }
    let proposal = json!({"title":format!("Install {}",plugin.name),"ops":[{"kind":"plugin_install","package":plugin}]});
    fs::write(INSTALL, serde_json::to_vec_pretty(&proposal)?)?;
    println!(
        "Host test passed. SHA-256 {hash}\nReview {INSTALL} before submitting to POST /change-sets."
    );
    Ok(())
}

fn plugin(args: &[String]) -> Result<()> {
    match args {
        [cmd, name] if cmd == "new" => scaffold::create(name, "slug"),
        [cmd, name, flag, template] if cmd == "new" && flag == "--template" => {
            scaffold::create(name, template)
        }
        [cmd] if cmd == "build" || cmd == "pack" => {
            let file = fs::read("plugin.json")
                .map_err(|_| "run this command in a plugin directory containing plugin.json")?;
            let manifest: Manifest = serde_json::from_slice(&file)?;
            clear(INSTALL)?;
            if cmd == "build" {
                build(manifest.language)
            } else {
                pack(manifest)
            }
        }
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.last().is_some_and(|s| s == "--help" || s == "-h") {
        println!("{HELP}\n{}\n{}", monitoring::HELP, secrets::HELP);
        return ExitCode::SUCCESS;
    }
    let result = if args[0] == "secrets" {
        secrets::execute(&args[1..])
    } else if args[0] == "plugin" {
        plugin(&args[1..])
    } else if args[0] == "monitoring" {
        monitoring::execute(&args[1..])
    } else {
        Err(HELP.into())
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("contentera: {e}");
            ExitCode::FAILURE
        }
    }
}
