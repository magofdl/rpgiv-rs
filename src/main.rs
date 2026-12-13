use rpgiv_rs::{Fixture, parse_with_members};
use std::{env, fs, process::ExitCode};
fn execute() -> Result<u8, String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (a, b, f) = match args.as_slice() {
        [c, a, rest @ ..] if c == "run" && rest.len() <= 1 => (a, None, rest.first()),
        [c, a, b, rest @ ..] if c == "diff" && rest.len() <= 1 => (a, Some(b), rest.first()),
        _ => {
            return Err(
                "usage: rpgiv run FILE [fixture.json] | rpgiv diff LEFT RIGHT [fixture.json]"
                    .into(),
            );
        }
    };
    let read = |path: &String| fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    let fixture: Fixture = if let Some(path) = f {
        serde_json::from_str(&read(path)?).map_err(|e| e.to_string())?
    } else {
        Fixture::default()
    };
    let run = |path: &String| {
        parse_with_members(&read(path)?, &fixture.members)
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
            serde_json::json!({"equal":equal,"first_effect_difference":first,"left":left,"right":right})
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
