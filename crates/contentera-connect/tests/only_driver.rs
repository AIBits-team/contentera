//! Every database is reached through Database Connect (ADR-036). This test
//! fails when a database driver turns up in any other crate.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// Names in code that reach a database directly.
const DRIVERS: [&str; 3] = ["sqlx::", "contentera_db::", "tokio_postgres::"];

/// Where they belong, under `crates/`.
const ALLOWED: [&str; 7] = [
    // Database Connect and the helpers it is made of.
    "contentera-connect/",
    "contentera-db/",
    "contentera-flex/",
    "contentera-query/",
    // Turns the driver's errors into neutral ones.
    "contentera-core/src/database.rs",
    // The Secret Manager keeps its own private connection.
    "contentera-server/src/vault/",
    // A test tool that looks at the tables from outside.
    "contentera-chaos/",
];

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn only_database_connect_contains_a_driver() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 100, "the crates were not found");
    let mut wrong = Vec::new();
    for file in files {
        let name = file.strip_prefix(crates).unwrap().to_str().unwrap();
        if ALLOWED.iter().any(|a| name.starts_with(a)) {
            continue;
        }
        let text = fs::read_to_string(&file).unwrap();
        for (i, line) in text.lines().enumerate() {
            if DRIVERS.iter().any(|d| line.contains(d)) {
                wrong.push(format!("crates/{name}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "reach the database through contentera-connect instead:\n{}",
        wrong.join("\n")
    );
}
