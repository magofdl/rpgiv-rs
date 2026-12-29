//! Scenario-driven tests. The source and its members are compiled once per side.
use proptest::{
    prelude::*,
    strategy::ValueTree,
    test_runner::{Config, RngAlgorithm, RngSeed, TestRunner},
};
use rpgiv_rs::{Fixture, Program, Report, parse_rpg3_with_members, parse_with_members};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const HELP: &str = "rpgiv verify SOURCE [OTHER] PLAN.json [--cases N] [--seed N] [--save FILE] [--coverage] [--min-coverage PERCENT]
rpgiv verify --generate SOURCE NEW_DIRECTORY [--rows 0..100] [--key F03] [--fixture FILE]
    [--format FILE=RECORD] [--member NAME=PATH] [--module FILE]
Use --module FILE again when replaying a linked program.
rpgiv verify --discover SOURCE [FIXTURE.json]
rpgiv verify --init FIXTURE.json
rpgiv verify --schema
rpgiv verify --prompt
Use .rpg or .rpg3 for RPG III. Other extensions use RPG IV.
--coverage reports branch outcomes per source. --min-coverage checks each source (0..100).
Exit 0 = passed, 1 = runtime error during generation, counterexample, low coverage or missing dependencies, 2 = setup error.
--save creates a replay plan only for a counterexample.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    fixture: Value,
    cases: Option<u32>,
    seed: Option<u64>,
    #[serde(default)]
    vary: BTreeMap<String, Generator>,
    #[serde(default)]
    expect: BTreeMap<String, Value>,
    #[serde(default)]
    forbid: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Generator {
    Choose(Vec<Value>),
    Integer([i64; 2]),
    Decimal { min: i64, max: i64, scale: u8 },
    Prefix([i64; 2]),
}
struct Slot<'a> {
    path: String,
    generator: &'a Generator,
    lo: i64,
    hi: i64,
}

pub(super) fn fixture(v: &Value) -> Result<Fixture, String> {
    Fixture::deserialize(v).map_err(|e| format!("invalid fixture: {e}"))
}
pub(super) fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}
pub(super) fn compile(path: &str, f: &Fixture, modules: &[&String]) -> Result<Program, String> {
    let src = read(Path::new(path))?;
    let ext = path.to_ascii_lowercase();
    if ext.ends_with(".rpg") || ext.ends_with(".rpg3") {
        if !modules.is_empty() {
            return Err("modules require RPG IV".into());
        }
        parse_rpg3_with_members(&src, &f.members)
    } else if !modules.is_empty() {
        if modules.len() > 31 {
            return Err("module count limit".into());
        }
        let units = modules
            .iter()
            .map(|path| read(Path::new(path)))
            .collect::<Result<Vec<_>, _>>()?;
        rpgiv_rs::link_modules(
            &src,
            &units.iter().map(String::as_str).collect::<Vec<_>>(),
            &f.members,
        )
    } else {
        parse_with_members(&src, &f.members)
    }
    .map_err(|e| format!("{path}: {e}"))
}
fn escape(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}
fn template(file: &str) -> Result<u8, String> {
    let v: Value = serde_json::from_str(&read(Path::new(file))?).map_err(|e| e.to_string())?;
    let f = fixture(&v)?;
    let mut vary = BTreeMap::new();
    for (k, rows) in &f.tables {
        if !rows.is_empty() && f.workstations.is_empty() {
            vary.insert(
                format!("/tables/{}", escape(k)),
                json!({"prefix":[0,rows.len()]}),
            );
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"fixture":v,"vary":vary,"expect":{},"forbid":[]}))
            .unwrap()
    );
    Ok(0)
}
fn valid_pointer(s: &str) -> bool {
    s.starts_with('/') && s.split('~').skip(1).all(|t| t.starts_with(['0', '1']))
}
fn slots(plan: &Plan) -> Result<Vec<Slot<'_>>, String> {
    let mut out = vec![];
    for (path, generator) in &plan.vary {
        if !valid_pointer(path)
            || !matches!(
                path.split('/').nth(1),
                Some(
                    "tables"
                        | "calls"
                        | "context"
                        | "date"
                        | "deny"
                        | "indexed"
                        | "workstations"
                        | "feedback"
                        | "entry"
                        | "outputs"
                )
            )
        {
            return Err(format!("invalid input path {path}"));
        }
        let mut add = |p: String| -> Result<(), String> {
            if out.len() >= 1024 {
                return Err("generator limit (1024 expanded paths)".into());
            }
            let base = plan
                .fixture
                .pointer(&p)
                .ok_or_else(|| format!("missing input {p}"))?;
            let [lo, hi] = match generator {
                Generator::Choose(items) if !items.is_empty() => [0, items.len() as i64 - 1],
                Generator::Integer(range) if base.is_string() => *range,
                Generator::Decimal { min, max, scale } if base.is_string() && *scale <= 18 => {
                    [*min, *max]
                }
                Generator::Prefix([a, b])
                    if *a >= 0 && base.as_array().is_some_and(|v| *b <= v.len() as i64) =>
                {
                    [*a, *b]
                }
                _ => return Err(format!("invalid generator or input type at {p}")),
            };
            if hi < lo {
                return Err(format!("reversed range at {p}"));
            }
            out.push(Slot {
                path: p,
                generator,
                lo,
                hi,
            });
            Ok(())
        };
        if let Some((parent, tail)) = path.split_once("/*/") {
            let rows = plan
                .fixture
                .pointer(parent)
                .and_then(Value::as_array)
                .filter(|r| !r.is_empty())
                .ok_or_else(|| format!("expected nonempty array at {parent}"))?;
            for i in 0..rows.len() {
                add(format!("{parent}/{i}/{tail}"))?
            }
        } else {
            add(path.clone())?
        }
    }
    // Apply field generators before truncating the containing arrays.
    out.sort_by(|a, b| b.path.cmp(&a.path));
    for (i, s) in out.iter().enumerate() {
        for t in &out[..i] {
            if s.path == t.path
                || (!matches!(s.generator, Generator::Prefix(_))
                    && t.path
                        .strip_prefix(&s.path)
                        .is_some_and(|x| x.starts_with('/')))
            {
                return Err(format!("conflicting generators at {}", s.path));
            }
        }
    }
    Ok(out)
}
fn generate(base: &Value, slots: &[Slot<'_>], values: &[i64]) -> Value {
    let mut v = base.clone();
    for (slot, n) in slots.iter().zip(values) {
        let dest = v.pointer_mut(&slot.path).unwrap();
        match slot.generator {
            Generator::Choose(items) => *dest = items[*n as usize].clone(),
            Generator::Integer(_) => *dest = Value::String(n.to_string()),
            Generator::Decimal { scale, .. } => {
                let unit = 10u64.pow(*scale as u32);
                let x = n.unsigned_abs();
                *dest = Value::String(if *scale == 0 {
                    n.to_string()
                } else {
                    format!(
                        "{}{}.{:0w$}",
                        if *n < 0 { "-" } else { "" },
                        x / unit,
                        x % unit,
                        w = *scale as usize
                    )
                })
            }
            Generator::Prefix(_) => dest.as_array_mut().unwrap().truncate(*n as usize),
        }
    }
    v
}
fn check(plan: &Plan, input: &Value, report: &Report) -> Result<Option<String>, String> {
    if report.error.is_some() && !plan.expect.contains_key("/error") {
        return Ok(Some(format!(
            "execution: {}",
            report.error.as_deref().unwrap()
        )));
    }
    if !plan.expect.is_empty() || !plan.forbid.is_empty() {
        let result = serde_json::to_value(report).map_err(|e| e.to_string())?;
        for (path, value) in &plan.expect {
            let expected = if let Some(from) = value.get("from").and_then(Value::as_str)
                && value.as_object().is_some_and(|o| o.len() == 1)
            {
                input
                    .pointer(from)
                    .ok_or_else(|| format!("missing expectation input {from}"))?
            } else {
                value
            };
            if result.pointer(path) != Some(expected) {
                return Ok(Some(format!("expect {path}")));
            }
        }
        for kind in &plan.forbid {
            if result["effects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e.get(kind).is_some())
            {
                return Ok(Some(format!("forbidden effect {kind}")));
            }
        }
    }
    Ok(None)
}
struct Suite<'a> {
    plan: &'a Plan,
    left: Program,
    right: Option<Program>,
}
struct Failure {
    reason: String,
    left: Report,
    right: Option<Report>,
}
impl Suite<'_> {
    fn test(
        &self,
        input: &Value,
        coverage: Option<&mut Counters<'_>>,
    ) -> Result<Option<Failure>, String> {
        let f = fixture(input)?;
        let (left, right) = match coverage {
            Some(c) => (c.left.run(&f), c.right.as_mut().map(|p| p.run(&f))),
            None => (self.left.run(&f), self.right.as_ref().map(|p| p.run(&f))),
        };
        let reason = if right.as_ref().is_some_and(|r| *r != left) {
            Some("reports differ".to_string())
        } else if let Some(problem) = check(self.plan, input, &left)? {
            Some(problem)
        } else if let Some(r) = &right {
            check(self.plan, input, r)?
        } else {
            None
        };
        Ok(reason.map(|reason| Failure {
            reason,
            left,
            right,
        }))
    }
}
struct Counters<'p> {
    left: rpgiv_rs::Coverage<'p>,
    right: Option<rpgiv_rs::Coverage<'p>>,
}
fn finish(mut result: Value, coverage: Option<Counters<'_>>, minimum: u8) -> u8 {
    if let Some(c) = coverage {
        let left = c.left.report();
        let right = c.right.map(|r| r.report());
        if result["passed"] == true
            && std::iter::once(&left)
                .chain(right.iter())
                .any(|r| r.covered * 100 < r.total * usize::from(minimum))
        {
            result["passed"] = json!(false);
            result["reason"] = json!("branch coverage below minimum");
        }
        result["coverage"] = json!({"left":left,"right":right,"minimum":minimum});
    }
    result["approved"] = json!(false);
    result["scope"] = json!("scenario_only");
    println!("{result}");
    u8::from(result["passed"] != true)
}
pub fn execute(args: &[String]) -> Result<u8, String> {
    if let [cmd, rest @ ..] = args
        && cmd == "--generate"
    {
        return super::generate::execute(rest);
    }
    if args == ["--help"] {
        println!("{HELP}");
        return Ok(0);
    }
    if args == ["--prompt"] {
        print!("{}", include_str!("../docs/ai-test-prompt.md"));
        return Ok(0);
    }
    if args == ["--schema"] {
        print!("{}", include_str!("../verify.schema.json"));
        return Ok(0);
    }
    if let [cmd, path] = args
        && cmd == "--init"
    {
        return template(path);
    }
    if let [cmd, path, rest @ ..] = args
        && cmd == "--discover"
        && rest.len() <= 1
    {
        let f = if let Some(file) = rest.first() {
            fixture(&serde_json::from_str(&read(Path::new(file))?).map_err(|e| e.to_string())?)?
        } else {
            Fixture::default()
        };
        let src = read(Path::new(path))?;
        let ext = path.to_ascii_lowercase();
        let inventory =
            rpgiv_rs::discover(&src, ext.ends_with(".rpg") || ext.ends_with(".rpg3"), &f)?;
        println!("{}", serde_json::to_string_pretty(&inventory).unwrap());
        return Ok(u8::from(!inventory.missing.is_empty()));
    }
    let mut modules = vec![];
    let mut track = false;
    let mut minimum = 0u8;
    let mut pos = vec![];
    let mut seed = None;
    let mut cases = None;
    let mut save = None;
    let mut args = args.iter();
    while let Some(s) = args.next() {
        let mut next = || args.next().ok_or_else(|| format!("missing value for {s}"));
        match s.as_str() {
            "--module" => modules.push(next()?),
            "--coverage" => track = true,
            "--min-coverage" => {
                track = true;
                minimum = next()?
                    .parse()
                    .ok()
                    .filter(|v| *v <= 100)
                    .ok_or("coverage must be 0..100")?;
            }
            "--seed" => seed = Some(next()?.parse().map_err(|_| "invalid seed")?),
            "--cases" => cases = Some(next()?.parse().map_err(|_| "invalid case count")?),
            "--save" => save = Some(next()?),
            _ if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => pos.push(s),
        }
    }
    let (src, other, path) = match pos.as_slice() {
        [a, p] => (*a, None, *p),
        [a, b, p] => (*a, Some(*b), *p),
        _ => return Err(HELP.into()),
    };
    let path = Path::new(path);
    let mut plan: Plan =
        serde_json::from_str(&read(path)?).map_err(|e| format!("invalid plan: {e}"))?;
    if let Some(file) = plan.fixture.as_str() {
        let path = path.parent().unwrap().join(file);
        plan.fixture = serde_json::from_str(&read(&path)?).map_err(|e| e.to_string())?;
    }
    for k in &plan.forbid {
        if !matches!(
            k.as_str(),
            "display"
                | "update"
                | "delete"
                | "write"
                | "call"
                | "input"
                | "send"
                | "subfile"
                | "clear_subfile"
        ) {
            return Err(format!("unknown effect {k}"));
        }
    }
    for (k, v) in &plan.expect {
        if !valid_pointer(k)
            || !matches!(
                k.split('/').nth(1),
                Some("error" | "effects" | "observed" | "line")
            )
        {
            return Err(format!("invalid report path {k}"));
        }
        if k == "/error" && !v.is_null() && !v.is_string() {
            return Err("expected error string or null".into());
        }
    }
    let base = fixture(&plan.fixture)?;
    let suite = Suite {
        plan: &plan,
        left: compile(src, &base, &modules)?,
        right: other.map(|p| compile(p, &base, &modules)).transpose()?,
    };
    let slots = slots(&plan)?;
    let seed = seed.or(plan.seed).unwrap_or(1);
    let cases = cases
        .or(plan.cases)
        .unwrap_or(if slots.is_empty() { 1 } else { 100 });
    if !(1..=100000).contains(&cases) {
        return Err("cases must be 1..100000".into());
    }
    if slots.is_empty() && cases > 1 {
        return Err("add vary to generate multiple cases".into());
    }
    let mut runner = TestRunner::new(Config {
        rng_seed: RngSeed::Fixed(seed),
        rng_algorithm: RngAlgorithm::ChaCha,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy: Vec<_> = slots.iter().map(|s| s.lo..=s.hi).collect();
    let mut coverage = track.then(|| Counters {
        left: suite.left.coverage(),
        right: suite.right.as_ref().map(Program::coverage),
    });
    for case in 1..=cases {
        let mut tree = strategy.new_tree(&mut runner).map_err(|e| e.to_string())?;
        let mut input = generate(&plan.fixture, &slots, &tree.current());
        let Some(mut failure) = suite.test(&input, coverage.as_mut())? else {
            continue;
        };
        let mut attempts = 0;
        let mut more = tree.simplify();
        while more && attempts < 256 {
            attempts += 1;
            let candidate = generate(&plan.fixture, &slots, &tree.current());
            if let Ok(Some(fail)) = suite.test(&candidate, None)
                && fail.reason == failure.reason
                && fail.left.error == failure.left.error
                && fail.right.as_ref().map(|r| &r.error) == failure.right.as_ref().map(|r| &r.error)
            {
                input = candidate;
                failure = fail;
                more = tree.simplify();
            } else {
                more = tree.complicate()
            }
        }
        if let Some(file) = save {
            let out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file)
                .map_err(|e| format!("cannot save {file}: {e}"))?;
            serde_json::to_writer_pretty(
                out,
                &json!({"fixture":input,"expect":plan.expect,"forbid":plan.forbid}),
            )
            .map_err(|e| e.to_string())?;
        }
        return Ok(finish(
            json!({"passed":false,"seed":seed,"case":case,"reason":failure.reason,"shrink_attempts":attempts,"left":failure.left,"right":failure.right,"saved":save}),
            coverage,
            minimum,
        ));
    }
    Ok(finish(
        json!({"passed":true,"seed":seed,"cases":cases,"inputs":slots.len(),"differential":other.is_some()}),
        coverage,
        minimum,
    ))
}
