use serde_json::{Value, json};
use std::process::Command;
const PIN: &str = "f27bbe72bc29e2ad2bb8a3232bcbf85873a806c02f0e91afbbf36b3e98befb99";
fn cli(args: &[&str], pin: &str, environment: &str, code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_rpgiv"))
        .args(args)
        .env("RPGIV_APPROVED_SHA256", pin)
        .env("RPGIV_ENVIRONMENT", environment)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn only_pinned_reference_approves() {
    let args = [
        "approve",
        "examples/approval/candidate",
        "examples/approval/reference.json",
    ];
    let report = cli(&args, PIN, "LAB", 0);
    assert_eq!(report["approved"], true);
    assert_eq!(report["stable"], true);
    assert_eq!(report["native"], "not_run");
    assert_eq!(report["coverage"]["providers"], json!(["LAB/PARTS"]));
    assert_eq!(report["integrity"]["verified"], 3);
    assert_eq!(report["executable_sha256"].as_str().unwrap().len(), 64);
    for (pin, env) in [("", "LAB"), (PIN, "OTHER")] {
        let denied = cli(&args, pin, env, 3);
        assert_eq!(denied["approved"], false);
        assert_eq!(denied["rc"], 3)
    }
}
#[test]
fn alternatives_are_exploratory() {
    for args in [
        vec!["diff", "examples/price.rpgle", "examples/price.rpgle"],
        vec![
            "check",
            "examples/check/before",
            "--catalog",
            "examples/check/catalog",
            "--json",
        ],
    ] {
        let r = cli(&args, "", "", if args[0] == "diff" { 0 } else { 1 });
        assert_eq!(r["approved"], false)
    }
}
