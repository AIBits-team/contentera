use crate::Result;
use serde_json::json;
use std::{fs, path::Path};

pub fn create(name: &str, template: &str) -> Result<()> {
    if !contentera_plugin::valid_name(name) {
        return Err("use 1–64 lowercase letters, digits or hyphens for the plugin name".into());
    }
    let (language, kind, input, expected) = match template {
        "slug" => (
            "rust",
            "item_hook",
            json!({"title":"Hello, Contentera!"}),
            json!({"slug":"hello-contentera"}),
        ),
        "validator" => ("rust", "field_validator", json!("   "), json!(false)),
        "webhook" => (
            "javascript",
            "endpoint",
            json!({"id":42,"title":"News"}),
            json!({"event":"article.published","data":{"id":42,"title":"News"}}),
        ),
        _ => return Err("choose slug, validator or webhook".into()),
    };
    let root = Path::new(name);
    fs::create_dir(root).map_err(|e| format!("cannot create {name}: {e}"))?;
    let write = |path: &str, text: &str| fs::write(root.join(path), text);
    fs::create_dir(root.join("wit"))?;
    write(
        "wit/plugin.wit",
        include_str!("../../contentera-plugin/wit/plugin.wit"),
    )?;
    write(".gitignore", "/dist/\n/target/\n/node_modules/\n")?;
    write(
        "plugin.json",
        &serde_json::to_string_pretty(&json!({
            "name":name, "language":language, "extensions":[kind], "caller_id":false,
            "test":{"kind":kind,"input":input,"expected":expected}
        }))?,
    )?;
    if language == "rust" {
        fs::create_dir(root.join("src"))?;
        write("Cargo.toml", include_str!("../templates/rust/Cargo.toml"))?;
        write("Cargo.lock", include_str!("../templates/rust/Cargo.lock"))?;
        write("src/lib.rs", include_str!("../templates/rust/src/lib.rs"))?;
        write(
            "src/handler.rs",
            if template == "slug" {
                include_str!("../templates/rust/src/slug.rs")
            } else {
                include_str!("../templates/rust/src/validator.rs")
            },
        )?;
    } else {
        write(
            "plugin.js",
            include_str!("../templates/javascript/plugin.js"),
        )?;
        write(
            "package.json",
            include_str!("../templates/javascript/package.json"),
        )?;
        write(
            "package-lock.json",
            include_str!("../templates/javascript/package-lock.json"),
        )?;
        write(
            "build.mjs",
            include_str!("../templates/javascript/build.mjs"),
        )?;
    }
    write("README.md", include_str!("../templates/README.md"))?;
    println!("Created {name}. Run cd {name} && contentera plugin build && contentera plugin pack");
    Ok(())
}
