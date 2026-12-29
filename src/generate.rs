//! Store local artifacts separately from the source tree.
use rpgiv_rs::GenerateOptions;
use serde_json::json;
use std::{fs, path::Path};

fn write(dir: &Path, name: &str, v: impl serde::Serialize) -> Result<(), String> {
    let mut file = fs::OpenOptions::new();
    file.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let file = file
        .open(dir.join(name))
        .map_err(|e| format!("cannot create {name}: {e}"))?;
    serde_json::to_writer_pretty(file, &v).map_err(|e| e.to_string())
}

pub fn execute(args: &[String]) -> Result<u8, String> {
    let [source, dir, rest @ ..] = args else {
        return Err("expected SOURCE NEW_DIRECTORY, see verify --help".into());
    };
    let dir = Path::new(dir);
    if dir.try_exists().map_err(|e| e.to_string())? {
        return Err("choose a new output directory".into());
    }
    let mut options = GenerateOptions::default();
    let mut raw = json!({});
    let mut modules = vec![];
    let mut members = std::collections::BTreeMap::new();
    let mut fixture = None;
    let mut args = rest.iter();
    while let Some(flag) = args.next() {
        let v = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--rows" => options.rows = v.parse().map_err(|_| "invalid row count")?,
            "--key" => options.key = v.to_ascii_uppercase(),
            "--fixture" if fixture.is_none() => fixture = Some(v),
            "--module" => modules.push(v),
            "--format" | "--member" => {
                let (k, value) = v
                    .split_once('=')
                    .filter(|(a, b)| !a.is_empty() && !b.is_empty())
                    .ok_or("expected NAME=VALUE")?;
                let k = k.to_ascii_uppercase();
                let previous = if flag == "--format" {
                    options.formats.insert(k, value.to_ascii_uppercase())
                } else {
                    members.insert(k, super::verify::read(Path::new(value))?)
                };
                if previous.is_some() {
                    return Err(format!("duplicate {flag}"));
                }
            }
            _ => return Err(format!("unknown or repeated option {flag}")),
        }
    }
    if let Some(file) = fixture {
        raw = serde_json::from_str(&super::verify::read(Path::new(file))?)
            .map_err(|e| e.to_string())?;
        if !raw.is_object() {
            return Err("expected a fixture object".into());
        }
        super::verify::fixture(&raw)?;
    }
    for (key, value) in members {
        if raw["members"].get(&key).is_some() {
            return Err(format!("duplicate member {key}"));
        }
        raw["members"][key] = json!(value);
    }
    let p = super::verify::compile(source, &super::verify::fixture(&raw)?, &modules)?;
    let generated = p.generate(raw, &options)?;
    let mut builder = fs::DirBuilder::new();
    builder.recursive(false); // Require a fresh leaf directory on every platform.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .map_err(|e| format!("cannot create output directory: {e}"))?;
    let success = generated.spy.error.is_none();
    let mut expected = json!({"/error":null});
    if success {
        expected["/effects"] = json!(generated.spy.effects);
        if !generated.spy.observed.is_empty() {
            expected["/observed"] = json!(generated.spy.observed);
        }
    }
    write(dir, "fixture.json", &generated.fixture)?;
    write(dir, "spy.json", &generated.spy)?;
    write(
        dir,
        "plan.json",
        json!({"fixture":"fixture.json","expect":expected}),
    )?;
    write(dir, "coverage.json", &generated.coverage)?;
    let summary = json!({
        "approved":false,"scope":"synthetic_only","executed":success, "attempts":generated.attempts,
        "error":generated.spy.error, "line":generated.spy.line,
        "effects":generated.spy.effects.len(), "output":dir,
        "assumptions":generated.assumptions, "modules":modules,
        "inventory":generated.inventory
    });
    write(dir, "manifest.json", &summary)?;
    println!("{summary}");
    Ok(u8::from(!success))
}
