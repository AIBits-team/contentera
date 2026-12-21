use std::process::Command;

#[test]
fn rotation_requires_explicit_mode_and_positive_expected_version() {
    for args in [
        &["--apply"][..],
        &["--from-version", "1"],
        &["--dry-run", "--from-version", "0"],
        &["--apply", "--from-version", "-1"],
        &["--apply", "--from-version", "1", "sensitive-test-value"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_contentera"))
            .args(["secrets", "rotate-root"])
            .args(args)
            .env_clear()
            .output()
            .unwrap();
        assert!(!output.status.success());
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains("rotate-root"));
        assert!(!err.contains("sensitive-test-value"));
    }
}
