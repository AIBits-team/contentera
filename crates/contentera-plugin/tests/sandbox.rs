use base64::{Engine as _, engine::general_purpose::STANDARD};
use contentera_plugin::{Error, Kind, Package};
use serde_json::json;
const ECHO: &str = include_str!("../examples/echo.wat");

fn package(wat: &str) -> Package {
    Package {
        name: "echo".into(),
        component: STANDARD.encode(wat::parse_str(wat).unwrap()),
        extensions: vec![Kind::Endpoint],
        caller_id: false,
    }
}

#[test]
fn fresh_store_and_extension_grants() {
    let mut p = package(ECHO);
    p.validate().unwrap();
    let input = json!({"title":"hello"});
    assert_eq!(p.invoke(Kind::Endpoint, &input, "alice").unwrap(), input);
    assert!(matches!(
        p.invoke(Kind::ItemHook, &input, "alice"),
        Err(Error::Denied)
    ));
    p.extensions = vec![
        Kind::FieldValidator,
        Kind::ItemHook,
        Kind::CapabilityProvider,
    ];
    assert!(matches!(
        p.invoke(Kind::FieldValidator, &input, "alice"),
        Err(Error::Data)
    ));
    for kind in p.extensions.clone() {
        assert_eq!(p.invoke(kind, &json!(true), "alice").unwrap(), json!(true));
    }
}

#[test]
fn fuel_and_memory_traps() {
    for body in ["(loop br 0)", "i32.const 500 memory.grow drop"] {
        let p = package(&ECHO.replace(";; Copy", &format!("{body}\n ;; Copy")));
        p.validate().unwrap();
        assert!(matches!(
            p.invoke(Kind::Endpoint, &json!(true), "a"),
            Err(Error::Trap)
        ));
    }
}

#[test]
fn only_granted_host_calls_reach_the_caller() {
    let wat = include_str!("caller.wat");
    let mut p = package(wat);
    p.validate().unwrap();
    assert!(matches!(
        p.invoke(Kind::Endpoint, &json!(0), "123"),
        Err(Error::Trap)
    ));
    p.caller_id = true;
    assert_eq!(
        p.invoke(Kind::Endpoint, &json!(0), "123").unwrap(),
        json!(123)
    );
    assert_eq!(
        p.invoke(Kind::Endpoint, &json!(0), "456").unwrap(),
        json!(456)
    );
}

#[test]
fn reject_unknown_imports_invalid_manifests_and_oversized_input() {
    let wat = include_str!("caller.wat").replace("caller-id", "filesystem");
    assert!(matches!(package(&wat).validate(), Err(Error::Interface)));
    let mut p = package(ECHO);
    assert!(matches!(
        p.invoke(Kind::Endpoint, &json!("a".repeat(65536)), "alice"),
        Err(Error::Data)
    ));
    p.extensions.push(Kind::Endpoint);
    assert!(matches!(p.validate(), Err(Error::Invalid)));
    let mut p = package(ECHO);
    p.component = STANDARD.encode(vec![0; 512 * 1024 + 1]);
    assert!(matches!(p.validate(), Err(Error::Invalid)));
}

#[test]
fn external_artifacts_require_a_verified_file_on_every_load() {
    use contentera_plugin::digest;
    let dir = tempfile::tempdir().unwrap();
    let bytes = wat::parse_str(ECHO).unwrap();
    let hash = digest(&bytes);
    let path = dir.path().join(format!("{hash}.wasm"));
    let mut p = package(ECHO);
    p.component = format!("sha256:{hash}");
    let call = |p: &Package, root: Option<&std::path::Path>| {
        p.invoke_in(Kind::Endpoint, &json!(42), "user", root)
    };
    let root = Some(dir.path());
    assert!(matches!(call(&p, None), Err(Error::Artifact)));
    assert!(matches!(call(&p, root), Err(Error::Artifact)));
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(call(&p, root).unwrap(), json!(42));
    std::fs::write(&path, b"replacement").unwrap();
    assert!(matches!(call(&p, root), Err(Error::Artifact)));
    p.component = "sha256:../untrusted".into();
    assert!(matches!(call(&p, root), Err(Error::Artifact)));
}
