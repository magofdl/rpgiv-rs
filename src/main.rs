mod generate;
mod preflight;
mod update;
mod verify;
use rpgiv_rs::{Fixture, convert_rpg3_with_members, parse_rpg3_with_members, parse_with_members};
use std::{env, fs, process::ExitCode};
const USAGE: &str = "usage: rpgiv approve SNAPSHOT REFERENCE.json | rpgiv update [--check | --rollback] | rpgiv verify --help | rpgiv check --help | rpgiv run FILE [fixture.json] | rpgiv run-rpg3 FILE [fixture.json] | rpgiv diff LEFT RIGHT [fixture.json] | rpgiv convert-rpg3 FILE [fixture.json] | rpgiv inspect-rpg3 FILE";
fn execute() -> Result<u8, String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "update"
    {
        return update::execute(rest);
    }
    if let [flag] = args.as_slice() {
        match flag.as_str() {
            "--version" | "-V" => {
                println!("rpgiv {}", env!("CARGO_PKG_VERSION"));
                return Ok(0);
            }
            "--help" | "-h" => {
                println!(
                    "Local RPG III and RPG IV interpreter\n{USAGE}\nRun rpgiv verify --help for test generation and coverage.\nRun rpgiv check --help to check units before compiling on IBM i."
                );
                return Ok(0);
            }
            _ => {}
        }
    }
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "approve"
    {
        let [snapshot, reference] = rest else {
            return Err(USAGE.into());
        };
        let report = rpgiv_rs::check::approval::audit(
            snapshot.as_ref(),
            reference.as_ref(),
            &env::var("RPGIV_APPROVED_SHA256").unwrap_or_default(),
            &env::var("RPGIV_ENVIRONMENT").unwrap_or_default(),
        );
        println!("{report}");
        return Ok(if report["approved"] == true { 0 } else { 3 });
    }
    if args.first().is_some_and(|s| s == "verify") {
        return verify::execute(&args[1..]);
    }
    if args.first().is_some_and(|s| s == "check") {
        return preflight::execute(&args[1..]);
    }
    if let [cmd, path] = args.as_slice()
        && cmd == "inspect-rpg3"
    {
        let raw = fs::read_to_string(path).map_err(|_| "cannot read UTF-8 source")?;
        let report = rpgiv_rs::inspect_rpg3(&raw)?;
        println!("{}", serde_json::to_string(&report).unwrap());
        return Ok(if report.parses { 0 } else { 2 });
    }
    if let [cmd, path, rest @ ..] = args.as_slice()
        && rest.len() <= 1
        && cmd == "convert-rpg3"
    {
        let source = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let fixture: Fixture = if let Some(f) = rest.first() {
            serde_json::from_str(&fs::read_to_string(f).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
        } else {
            Fixture::default()
        };
        print!("{}", convert_rpg3_with_members(&source, &fixture.members)?);
        return Ok(0);
    }
    let force_legacy = args.first().is_some_and(|c| c == "run-rpg3");
    let (a, b, f) = match args.as_slice() {
        [c, a, rest @ ..] if (c == "run" || force_legacy) && rest.len() <= 1 => {
            (a, None, rest.first())
        }
        [c, a, b, rest @ ..] if c == "diff" && rest.len() <= 1 => (a, Some(b), rest.first()),
        _ => {
            return Err(USAGE.into());
        }
    };
    let read = |path: &String| fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    let fixture: Fixture = if let Some(path) = f {
        serde_json::from_str(&read(path)?).map_err(|e| e.to_string())?
    } else {
        Fixture::default()
    };
    let run = |path: &String| {
        let src = read(path)?;
        if force_legacy || path.to_ascii_lowercase().ends_with(".rpg3") {
            parse_rpg3_with_members(&src, &fixture.members)
        } else {
            parse_with_members(&src, &fixture.members)
        }
        .map(|p| p.run(&fixture))
        .map_err(|e| format!("{path}: {e}"))
    };
    let left = run(a)?;
    if let Some(b) = b {
        let right = run(b)?;
        if [&left, &right].iter().any(|r| {
            fixture
                .observe
                .iter()
                .any(|key| !r.observed.contains_key(key))
        }) {
            return Err("missing observed field".into());
        }
        let equal = left == right;
        let first = left.first_effect_difference(&right);
        println!(
            "{}",
            serde_json::json!({"approved":false,"scope":"scenario_only","equal":equal,"first_effect_difference":first,"left":left,"right":right})
        );
        Ok(u8::from(!equal))
    } else {
        println!("{}", serde_json::to_string(&left).unwrap());
        Ok(if left.error.is_some() { 2 } else { 0 })
    }
}
fn main() -> ExitCode {
    match execute() {
        Ok(n) => n.into(),
        Err(e) => {
            eprintln!("{e}");
            2.into()
        }
    }
}
