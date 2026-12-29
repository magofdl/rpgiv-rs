//! Exercise only the public CLI and JSON wire format.
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};
struct Temp(PathBuf);
impl Temp {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rpgiv-{}-{label}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, file: &str) -> String {
        self.0.join(file).to_str().unwrap().to_owned()
    }
    fn write(&self, file: &str, data: &str) -> String {
        let name = self.path(file);
        fs::write(&name, data).unwrap();
        name
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(args: &[&str], code: i32) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_rpgiv"))
        .arg("verify")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    if code == 2 {
        assert!(!out.stderr.is_empty());
        return Value::Null;
    }
    serde_json::from_slice(&out.stdout).unwrap()
}
const OLD: &str = "examples/edit-scan.rpg3";
const NEW: &str = "examples/edit-scan.rpgle";
const PLAN: &str = "examples/scan.verify.json";
#[test]
fn generated_plans_schema_and_examples() {
    assert_eq!(cli(&["--schema"], 0)["required"], json!(["fixture"]));
    cli(
        &[
            "examples/edit-cycle.rpg3",
            "examples/edit-cycle.rpgle",
            "examples/cancel.verify.json",
        ],
        0,
    );
    let tmp = Temp::new("init");
    let init = cli(&["--init", "examples/keyed.json"], 0);
    assert_eq!(init["vary"]["/tables/BINS"]["prefix"], json!([0, 3]));
    let file = tmp.write("plan.json", &init.to_string());
    assert_eq!(cli(&[OLD, NEW, &file], 0)["cases"], 100);
    let r = cli(&[OLD, NEW, PLAN, "--cases", "500", "--seed", "42"], 0);
    assert_eq!(
        r,
        json!({"approved":false,"scope":"scenario_only","cases":500,"inputs":4,"passed":true,"seed":42,"differential":true})
    );
    assert_eq!(
        cli(&["examples/paint.rpg", "examples/paint.verify.json"], 0)["passed"],
        true
    );
}
#[test]
fn mutation_shrinks_and_replays_without_the_base_fixture() {
    let tmp = Temp::new("mutant");
    let mutant = tmp.write(
        "changed.rpgle",
        &include_str!("../examples/edit-scan.rpgle").replace("qty += 1", "qty += 2"),
    );
    let saved = tmp.path("failure.json");
    let r = cli(&[OLD, &mutant, PLAN, "--save", &saved], 1);
    assert!(r["shrink_attempts"].as_u64().unwrap() > 0);
    let before = fs::read_to_string(&saved).unwrap();
    let plan: Value = serde_json::from_str(&before).unwrap();
    assert_eq!(
        plan["fixture"]["tables"]["BINS"].as_array().unwrap().len(),
        1
    );
    assert_eq!(plan["fixture"]["tables"]["BINS"][0]["QTY"], "0");
    let replay = cli(&[OLD, &mutant, &saved], 1);
    for k in ["reason", "left", "right"] {
        assert_eq!(r[k], replay[k]);
    }
    assert_eq!(cli(&[OLD, NEW, &saved], 0)["cases"], 1);
    cli(&[OLD, &mutant, PLAN, "--save", &saved], 2);
    assert_eq!(before, fs::read_to_string(saved).unwrap());
}
#[test]
fn equal_errors_fail_unless_explicitly_expected() {
    let tmp = Temp::new("error");
    let p = tmp.write("missing.rpgle", "**free\ndsply %ctx('NOPE');");
    let plan = tmp.write("plan.json", r#"{"fixture":{}}"#);
    assert_eq!(
        cli(&[&p, &p, &plan], 1)["reason"],
        "execution: missing context NOPE"
    );
    let expected = tmp.write(
        "expected.json",
        r#"{"fixture":{},"expect":{"/error":"missing context NOPE"}}"#,
    );
    assert_eq!(cli(&[&p, &expected], 0)["passed"], true);
}
#[test]
fn decimal_strings_effect_bans_and_wrong_observations() {
    let tmp = Temp::new("decimal");
    let p = tmp.write("score.rpgle", "**free\ndsply %ctx('VALUE');");
    let mut plan = json!({"fixture":{"context":{"VALUE":"0"}},"vary":{"/context/VALUE":{"decimal":{"min":-7,"max":-7,"scale":2}}},"expect":{"/effects/0/display":"-0.07"}});
    let file = tmp.write("score.json", &plan.to_string());
    cli(&[&p, &file], 0);
    plan["forbid"] = json!(["display"]);
    tmp.write("score.json", &plan.to_string());
    assert_eq!(cli(&[&p, &file], 1)["reason"], "forbidden effect display");
    plan["expect"]["/effects/0/display"] = json!("0.07");
    tmp.write("score.json", &plan.to_string());
    assert_eq!(cli(&[&p, &file], 1)["reason"], "expect /effects/0/display");
}
#[test]
fn invalid_plans_fail_before_reporting_success() {
    let tmp = Temp::new("invalid");
    for extra in [
        json!({"cases":0}),
        json!({"vary":{"/tables/MISSING":{"prefix":[0,1]}}}),
        json!({"vary":{"/tables/BINS":{"prefix":[0,4]}}}),
        json!({"vary":{"/tables/BINS/*/QTY":{"integer":[2,1]}}}),
        json!({"vary":{"/tables/BINS":{"choose":[[]]},"/tables/BINS/0/QTY":{"integer":[0,5]}}}),
        json!({"forbid":["unknown"]}),
        json!({"expects":{}}),
        json!({"vary":{"/members/DDS:BINS":{"choose":["invalid"]}}}),
    ] {
        let mut plan = extra;
        plan["fixture"] = serde_json::from_str(include_str!("../examples/keyed.json")).unwrap();
        let path = tmp.write("bad.json", &plan.to_string());
        cli(&[OLD, &path], 2);
    }
}

#[test]
fn discovery_compares_the_fixture_without_exposing_responses() {
    let paint = cli(&["--discover", "examples/paint.rpg"], 1);
    assert_eq!(
        paint["missing"],
        json!(["calls/TINT", "context/ENTRY:SHADE"])
    );
    let ready = cli(
        &["--discover", "examples/paint.rpg", "examples/paint.json"],
        0,
    );
    assert_eq!(paint["dependencies"], ready["dependencies"]);
    assert_eq!(paint["response_slots"]["TINT"], json!(["$1"]));
    assert!(!ready.to_string().contains("sky"));
    let rows = cli(
        &["--discover", "examples/rows.rpgle", "examples/fixture.json"],
        0,
    );
    assert_eq!(rows["dependencies"]["calls"], json!(["RATE"]));
    assert_eq!(rows["operations"]["send"], json!(["SEND"]));
    let screen = cli(
        &[
            "--discover",
            "examples/edit-cycle.rpg3",
            "examples/edit-cycle.json",
        ],
        0,
    );
    assert_eq!(screen["dependencies"]["screen_formats"], json!(["EDIT"]));
    assert_eq!(screen["operations"]["update"], json!(["BINREC"]));
    let keyed = cli(
        &["--discover", "examples/keyed.rpgle", "examples/keyed.json"],
        0,
    );
    assert_eq!(
        keyed["dependencies"]["members"].as_array().unwrap().len(),
        2
    );
    assert_eq!(keyed["keys"]["BINS"], json!(["AREA", "NUM"]));
}
#[test]
fn coverage_threshold_is_per_program_and_excludes_shrinking() {
    let full = cli(&[OLD, NEW, PLAN, "--min-coverage", "100"], 0);
    for side in ["left", "right"] {
        assert_eq!(full["coverage"][side]["covered"], 4);
        assert_eq!(full["coverage"][side]["total"], 4);
    }
    let tmp = Temp::new("coverage");
    let plan = tmp.write("plain.json", r#"{"fixture":{}}"#);
    let left = tmp.write("left.rpgle", "**free\ndsply 'A';");
    let right = tmp.write("right.rpgle", "**free\nif *on; dsply 'A'; endif;");
    let below = cli(&[&left, &right, &plan, "--min-coverage", "51"], 1);
    assert_eq!(below["coverage"]["left"]["percent"], Value::Null);
    assert_eq!(below["coverage"]["right"]["percent"], 50.0);
    assert_eq!(below["reason"], "branch coverage below minimum");
    cli(&[&left, &right, &plan, "--min-coverage", "50"], 0);
    cli(&[&left, &plan, "--min-coverage", "101"], 2);
    let bad=tmp.write("bad.json",r#"{"fixture":{"context":{"x":"1"}},"vary":{"/context/x":{"integer":[100,999]}},"forbid":["display"]}"#);
    let failure = cli(&[&right, &bad, "--coverage"], 1);
    assert!(failure["shrink_attempts"].as_u64().unwrap() > 0);
    assert_eq!(failure["coverage"]["left"]["branches"][0]["true_hits"], 1);
}

#[test]
fn generate_and_replay_example_programs() {
    let t = Temp::new("all-examples");
    for entry in fs::read_dir("examples").unwrap() {
        let path = entry.unwrap().path();
        if !matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rpg" | "rpg3" | "rpgle")
        ) {
            continue;
        }
        let src = path.to_str().unwrap();
        if path.ends_with("service.rpgle") {
            continue;
        } // linked below
        let out = t.path(path.file_name().unwrap().to_str().unwrap());
        let plan = format!("{out}/plan.json");
        let mut generate = vec!["--generate", src, &out];
        let mut replay = vec![src, &plan];
        if path.ends_with("driver.rpgle") {
            generate.extend([
                "--member",
                "LAB/SRC,API=examples/interface.rpgleinc",
                "--module",
                "examples/service.rpgle",
            ]);
            replay.extend(["--module", "examples/service.rpgle"]);
        }
        if path.ends_with("keyed.rpgle") {
            generate.extend(["--fixture", "examples/keyed.json"]);
        }
        let summary = cli(&generate, 0);
        assert_eq!(summary["inventory"]["missing"], json!([]), "{src}");
        assert_eq!(cli(&replay, 0)["passed"], true);
        for file in ["fixture", "plan", "spy", "coverage", "manifest"] {
            let _: Value =
                serde_json::from_slice(&fs::read(format!("{out}/{file}.json")).unwrap()).unwrap();
        }
    }
}
#[test]
fn generated_snapshot_detects_mutation_and_never_accepts_a_failed_probe() {
    let t = Temp::new("generation");
    let src = t.write("toy.rpgle", "**free\ncallp logitem('red');");
    let out = t.path("ok");
    cli(&["--generate", &src, &out], 0);
    cli(&["--generate", &src, &out], 2);
    t.write("toy.rpgle", "**free\ncallp logitem('blue');");
    let mismatch = cli(&[&src, &format!("{out}/plan.json")], 1);
    assert_eq!(mismatch["reason"], "expect /effects");
    let bad = t.write("bad.rpgle", "**free\ndsply 1/0;");
    let fail = t.path("bad");
    let report = cli(&["--generate", &bad, &fail], 1);
    assert_eq!(report["error"], "division by zero");
    cli(&[&bad, &format!("{fail}/plan.json")], 1);
    cli(&["--generate", &src, &t.path("large"), "--rows", "101"], 2);
    cli(&["--generate", &src, &t.path("badkey"), "--key", "F99"], 2);
    cli(
        &["--generate", "examples/keyed.rpgle", &t.path("no-member")],
        2,
    );
}

#[test]
fn windows_line_endings_and_paths_with_spaces() {
    let t = Temp::new("portable");
    let crlf = |s: &str| s.lines().collect::<Vec<_>>().join("\r\n") + "\r\n";
    let left = t.write(
        "old file.rpg3",
        &crlf(include_str!("../examples/edit-scan.rpg3")),
    );
    let right = t.write(
        "new file.rpgle",
        &crlf(include_str!("../examples/edit-scan.rpgle")),
    );
    let out = t.path("test plan");
    cli(&["--generate", &left, &out], 0);
    assert_eq!(
        cli(&[&left, &right, &t.path("test plan/plan.json")], 0)["passed"],
        true
    );
}
