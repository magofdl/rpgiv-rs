//! `rpgiv check`: examine every unit of a directory, then optionally launch the local trial.
use rpgiv_rs::check::{
    Availability, BindInventory, Catalog, Certainty, Copy, Naming, ObjectType, Occurrence, Opening,
    Options, Preprocessor, ProgramAvailability, Target, Unit, assess_binding,
    check_with_object_type,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

const HELP: &str = "rpgiv check DIRECTORY [options] [-- PROGRAM ARGS...]
Check complete RPG units and their copies before compiling on IBM i. Nothing in the RPG runs.
  --unit PATH          Check only this unit, relative to DIRECTORY. Repeatable.
  --include DIR        Search DIR for copy members. Repeatable, in order.
  --member NAME=PATH   Supply a copy operand exactly as written, such as *LIBL/COPYSRC,DATES=dates.rpgleinc.
  --catalog DIR        External descriptions: NAME.pf, NAME.lf, NAME.dds or *.json. Repeatable.
  --bind-inventory FILE Compare selected strong providers with module exports and references.
  --program NAME=STATE Simulate a *PGM as available or missing. Repeatable.
  --printer NAME=STATE Simulate a printer file as available, redirected or missing. Repeatable.
  --define NAME        Condition defined by the compile command. Repeatable.
  --rpgppopt VALUE     none, lvl1 or lvl2, as passed to CRTSQLRPGI.
  --naming VALUE       Effective CRTSQLRPGI naming convention (sql or sys).
  --objtype TYPE       Native compile destination (module or pgm).
  --tgtccsid VALUE     Effective RPG CCSID (37, 273, 284, or *JOB if unknown).
  --compile-incdir V   RPG compiler search roots for relative SQL unit copies: matched or none.
  --report FILE        Write the JSON report to a new file.
  --json               Print the JSON report instead of the summary.
  --run-anyway         Run PROGRAM even when the check finds errors.
PROGRAM is the local trial. It starts without a shell, and its output goes to stderr.
Exit 0 = no errors and nothing incomplete, 1 = errors found, 2 = usage or read error,
3 = no errors, but some checks are incomplete, 4 = the trial failed.";
const UNITS: [&str; 2] = ["rpgle", "sqlrpgle"];
const COPIES: [&str; 6] = ["", ".rpgleinc", ".rpgle", ".sqlrpgle", ".inc", ".mbr"];
/// Console examples per rule and IBM message in one unit.
const SHOWN: usize = 5;

#[derive(Default)]
struct Arguments {
    root: PathBuf,
    units: Vec<String>,
    include: Vec<PathBuf>,
    members: BTreeMap<String, PathBuf>,
    catalogs: Vec<PathBuf>,
    binding: Option<BindInventory>,
    programs: BTreeMap<String, ProgramAvailability>,
    printers: BTreeMap<String, Availability>,
    options: Options,
    target: Target,
    object: Option<ObjectType>,
    report: Option<PathBuf>,
    json: bool,
    anyway: bool,
    trial: Vec<String>,
}
fn arguments(args: &[String]) -> Result<Arguments, String> {
    let mut out = Arguments::default();
    let mut root = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--unit" => out.units.push(value()?.replace('\\', "/")),
            "--include" => out.include.push(value()?.into()),
            "--catalog" => out.catalogs.push(value()?.into()),
            "--define" => out.options.defined.push(value()?),
            "--report" => out.report = Some(value()?.into()),
            "--bind-inventory" => {
                if out.binding.is_some() {
                    return Err("duplicate --bind-inventory".into());
                }
                let path = value()?;
                out.binding = Some(
                    serde_json::from_str(&read(Path::new(&path))?)
                        .map_err(|e| format!("{path}: {e}"))?,
                );
            }
            "--program" => {
                let pair = value()?;
                let (name, state) = pair.split_once('=').ok_or("--program needs NAME=STATE")?;
                let state = match state.to_ascii_lowercase().as_str() {
                    "missing" => ProgramAvailability::Missing,
                    "available" => ProgramAvailability::Available,
                    _ => return Err("--program state must be available or missing".into()),
                };
                if name.trim().is_empty()
                    || out
                        .programs
                        .insert(name.trim().to_uppercase(), state)
                        .is_some()
                {
                    return Err("empty or duplicate --program name".into());
                }
            }
            "--printer" => {
                let pair = value()?;
                let (name, state) = pair.split_once('=').ok_or("--printer needs NAME=STATE")?;
                let state = match state.to_ascii_lowercase().as_str() {
                    "missing" => Availability::Missing,
                    "available" => Availability::Available,
                    "redirected" => Availability::Redirected,
                    _ => {
                        return Err(
                            "--printer state must be available, redirected or missing".into()
                        );
                    }
                };
                if name.trim().is_empty()
                    || out.printers.insert(name.to_uppercase(), state).is_some()
                {
                    return Err("empty or duplicate --printer name".into());
                }
            }
            "--member" => {
                let pair = value()?;
                let (name, path) = pair.split_once('=').ok_or("--member needs NAME=PATH")?;
                out.members.insert(operand(name), path.into());
            }
            "--naming" => {
                out.target.naming = Some(match value()?.to_ascii_lowercase().as_str() {
                    "sql" | "*sql" => Naming::Sql,
                    "sys" | "*sys" => Naming::System,
                    _ => return Err("--naming must be sql or sys".into()),
                });
            }
            "--objtype" => {
                out.object = Some(match value()?.to_ascii_uppercase().as_str() {
                    "MODULE" | "*MODULE" => ObjectType::Module,
                    "PGM" | "*PGM" => ObjectType::Program,
                    _ => return Err("--objtype must be module or pgm".into()),
                });
            }
            "--tgtccsid" => {
                let v = value()?;
                out.target.ccsid = if v.eq_ignore_ascii_case("*JOB") {
                    None
                } else {
                    Some(
                        v.parse::<u16>()
                            .ok()
                            .filter(|n| *n != 0)
                            .ok_or("--tgtccsid needs a positive CCSID or *JOB")?,
                    )
                };
            }
            "--compile-incdir" => {
                out.target.matching_incdir = Some(match value()?.to_ascii_lowercase().as_str() {
                    "matched" => true,
                    "none" => false,
                    _ => return Err("--compile-incdir must be matched or none".into()),
                });
            }
            "--rpgppopt" => {
                out.options.preprocessor = Some(
                    match value()?.trim_start_matches('*').to_lowercase().as_str() {
                        "none" => Preprocessor::None,
                        "lvl1" => Preprocessor::Level1,
                        "lvl2" => Preprocessor::Level2,
                        _ => return Err("--rpgppopt must be none, lvl1 or lvl2".into()),
                    },
                );
            }
            "--json" => out.json = true,
            "--run-anyway" => out.anyway = true,
            "--" => {
                out.trial = rest.cloned().collect();
                if out.trial.is_empty() {
                    return Err("-- needs a program".into());
                }
                break;
            }
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}\n{HELP}")),
            _ if root.is_none() => root = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {arg}\n{HELP}")),
        }
    }
    out.root = root.ok_or(HELP)?;
    if !out.root.is_dir() {
        return Err(format!("{} is not a directory", out.root.display()));
    }
    Ok(out)
}
/// Copy operands compare without quotes and without regard to case.
fn operand(name: &str) -> String {
    name.trim_matches(['\'', '"'])
        .replace('\\', "/")
        .to_uppercase()
}

/// UTF-8, or one character per byte so that columns stay aligned in single-byte code pages.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|e| e.into_bytes().iter().map(|b| char::from(*b)).collect())
}
fn read(path: &Path) -> Result<String, String> {
    fs::read(path)
        .map(decode)
        .map_err(|e| format!("{}: {e}", path.display()))
}
/// Relative path with `/` on every platform, so reports compare equal across machines.
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
fn files(directory: &Path, out: &mut Vec<PathBuf>, catalog: bool) -> Result<(), String> {
    let bad = |e: io::Error| format!("{}: {e}", directory.display());
    let mut entries = fs::read_dir(directory)
        .map_err(bad)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(bad)?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        // Links are not followed, which also rules out cycles.
        let kind = entry.file_type().map_err(bad)?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if kind.is_dir() {
            files(&entry.path(), out, catalog)?;
        } else if kind.is_file() {
            out.push(entry.path());
        } else if catalog
            && kind.is_symlink()
            && matches!(
                extension(&entry.path()).as_str(),
                "dds" | "pf" | "lf" | "dspf" | "prtf" | "json"
            )
        {
            eprintln!(
                "Skipping symbolic link in --catalog: {}. Supply a regular file instead.",
                entry.path().display()
            );
        }
    }
    Ok(())
}
fn extension(path: &Path) -> String {
    path.extension()
        .map_or(String::new(), |e| e.to_string_lossy().to_lowercase())
}

/// Files under the root and each include directory, keyed by uppercase relative path.
/// The IBM i root file system ignores case, so Linux must not depend on it.
struct Library {
    root: PathBuf,
    places: Vec<BTreeMap<String, PathBuf>>,
    members: BTreeMap<String, PathBuf>,
    cache: RefCell<BTreeMap<PathBuf, String>>,
    failed: RefCell<Option<String>>,
}
impl Library {
    /// Follow `..` in the text only. Anything above the search directory is not found.
    fn normal(path: &str) -> Option<String> {
        let mut parts: Vec<String> = vec![];
        for part in Path::new(path).components() {
            match part {
                Component::Normal(s) => parts.push(s.to_string_lossy().to_uppercase()),
                Component::CurDir => (),
                Component::ParentDir => {
                    parts.pop()?;
                }
                _ => return None,
            }
        }
        Some(parts.join("/"))
    }
    fn find(&self, name: &str, from: &str) -> Option<PathBuf> {
        let name = operand(name);
        if let Some(path) = self.members.get(&name) {
            return Some(path.clone());
        }
        let mut candidates = vec![name.clone()];
        // LIB/FILE,MEMBER is stored locally as LIB/FILE/MEMBER or FILE/MEMBER.
        if let Some((file, member)) = name.split_once(',') {
            candidates.push(format!("{file}/{member}"));
            if let Some((_, file)) = file.split_once('/') {
                candidates.push(format!("{file}/{member}"));
            }
        } else if !name.contains('/') {
            candidates.push(format!("QRPGLESRC/{name}"));
        }
        let near = from.rsplit_once('/').map_or("", |x| x.0);
        for candidate in &candidates {
            for suffix in COPIES {
                let path = format!("{candidate}{suffix}");
                let found = Self::normal(&path)
                    .and_then(|key| self.places.iter().find_map(|place| place.get(&key)))
                    // Last, the directory of the file with the directive.
                    .or_else(|| self.places[0].get(&Self::normal(&format!("{near}/{path}"))?));
                if let Some(path) = found {
                    return Some(path.clone());
                }
            }
        }
        None
    }
    fn resolve(&self, name: &str, from: &str) -> Option<Copy> {
        let path = self.find(name, from)?;
        let mut cache = self.cache.borrow_mut();
        if !cache.contains_key(&path) {
            match read(&path) {
                Ok(text) => {
                    cache.insert(path.clone(), text);
                }
                Err(e) => {
                    self.failed.borrow_mut().get_or_insert(e);
                    return None;
                }
            }
        }
        Some(Copy {
            file: shown(&self.root, &path),
            text: cache[&path].clone(),
        })
    }
}
fn index(directory: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut found = vec![];
    files(directory, &mut found, false)?;
    let mut out: BTreeMap<String, PathBuf> = BTreeMap::new();
    for path in found {
        let key = shown(directory, &path).to_uppercase();
        if let Some(other) = out.insert(key, path.clone()) {
            return Err(format!(
                "{} and {} differ only in case",
                other.display(),
                path.display()
            ));
        }
    }
    Ok(out)
}
fn catalog(directories: &[PathBuf]) -> Result<Catalog, String> {
    let mut out = Catalog::default();
    for directory in directories {
        let mut found = vec![];
        files(directory, &mut found, true)?;
        for path in found {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let at = |e: String| format!("{}: {e}", path.display());
            match extension(&path).as_str() {
                "json" => out.add_json(&read(&path)?).map_err(at)?,
                "pf" | "lf" | "dds" | "dspf" | "prtf" => {
                    out.add_dds(&name, &read(&path)?).map_err(at)?;
                }
                _ => (),
            }
        }
    }
    Ok(out)
}

fn units(a: &Arguments, library: &Library) -> Result<Vec<Unit>, String> {
    let catalog = catalog(&a.catalogs)?;
    let resolve = |name: &str, from: &str| library.resolve(name, from);
    let inspect = |path: &Path| -> Result<Unit, String> {
        let mut unit = check_with_object_type(
            &shown(&a.root, path),
            &read(path)?,
            &resolve,
            &catalog,
            &a.options,
            &a.target,
            a.object,
        );
        for call in &mut unit.programs {
            if let Some(state) = call.name.as_ref().and_then(|name| a.programs.get(name)) {
                call.assess(*state);
            }
        }
        for printer in &mut unit.printers {
            if let Some(state) = a.printers.get(&printer.name) {
                printer.assess(*state);
            }
        }
        library.failed.borrow_mut().take().map_or(Ok(unit), Err)
    };
    let place = &library.places[0];
    if !a.units.is_empty() {
        return a
            .units
            .iter()
            .map(|name| {
                let key = Library::normal(name).unwrap_or_default();
                let path = place.get(&key).ok_or(format!("unit {name} not found"))?;
                inspect(path)
            })
            .collect();
    }
    let mut out = vec![];
    let mut copies = BTreeSet::new();
    for path in place.values() {
        if UNITS.contains(&extension(path).as_str()) {
            let unit = inspect(path)?;
            copies.extend(unit.copies.iter().cloned());
            out.push(unit);
        }
    }
    // A .rpgle file that another unit copies is a member, not a compilation unit.
    out.retain(|u| !copies.contains(&u.source));
    if out.is_empty() {
        return Err("no .rpgle or .sqlrpgle units found".into());
    }
    Ok(out)
}

/// Run the trial without a shell. Only its exit code is interpreted.
fn trial(a: &Arguments, errors: usize) -> Result<Value, String> {
    let Some((program, args)) = a.trial.split_first() else {
        return Ok(json!({"status": "not_requested"}));
    };
    if errors > 0 && !a.anyway {
        return Ok(json!({
            "status": "not_run",
            "reason": "The static check found errors. Use --run-anyway to run the trial.",
        }));
    }
    let status = Command::new(program)
        .args(args)
        .stdout(Stdio::from(io::stderr()))
        .status()
        .map_err(|e| format!("cannot start {program}: {e}"))?;
    Ok(json!({
        "status": if status.success() { "passed" } else { "failed" },
        "exit_code": status.code(),
    }))
}
fn summary(units: &[Unit], report: &Value) {
    for unit in units {
        println!(
            "{}: {} errors, {} warnings, {} incomplete",
            unit.source,
            unit.findings.len(),
            unit.warnings.len(),
            unit.incomplete.len()
        );
        if let Some(g) = unit.incomplete.first()
            && matches!(g.check, "copy-member" | "external-description")
            && let Some(at) = &g.at
        {
            println!(
                "  First missing dependency at {}:{}:{} — {}",
                at.file, at.line, at.column, g.reason
            );
        }
        // A rule can predict several IBM messages. Preserve first appearance
        // without letting frequent messages consume another code's examples.
        let mut indices = BTreeMap::new();
        let mut groups = Vec::new();
        for f in &unit.findings {
            let index = *indices.entry((f.rule, f.ibm_message)).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[index].push(f);
        }
        for group in groups {
            let rule = group[0].rule;
            for f in group.iter().take(SHOWN) {
                println!(
                    "  ERROR {}:{}:{} [{rule}{}{}{}] {}",
                    f.at.file,
                    f.at.line,
                    f.at.column,
                    f.ibm_message.map_or(String::new(), |m| format!(", {m}")),
                    match f.certainty {
                        Certainty::Definite => "",
                        Certainty::Conditional => ", conditional",
                    },
                    if f.occurrence == Occurrence::Derived {
                        ", derived"
                    } else {
                        ""
                    },
                    f.message
                );
                if matches!(
                    rule,
                    "duplicate-declaration" | "external-subfield-collision"
                ) && let Some(first) = &f.declared_at
                {
                    println!(
                        "    first declared at {}:{}:{}",
                        first.file, first.line, first.column
                    );
                    for site in &first.included_from {
                        println!("      included from {}:{}", site.file, site.line);
                    }
                }
                for site in &f.at.included_from {
                    println!("    included from {}:{}", site.file, site.line);
                }
            }
            if group.len() > SHOWN {
                println!(
                    "  ... {} more {} errors in the JSON report",
                    group.len() - SHOWN,
                    group[0].ibm_message.unwrap_or(rule)
                );
            }
            println!("    Action: {}", group[0].action);
        }
        for w in &unit.warnings {
            println!(
                "  WARNING {}:{}:{} [{}, {}, severity {}] {}",
                w.at.file, w.at.line, w.at.column, w.rule, w.ibm_message, w.severity, w.message
            );
            println!("    Action: {}", w.action);
        }
        for risk in &unit.sql_risks {
            println!(
                "  RUNTIME {}:{} possible {} if SUM returns NULL for :{} without an indicator. Supply a null indicator or an appropriate COALESCE default.",
                risk.at.file, risk.at.line, risk.ibm_message, risk.target
            );
        }
        for call in &unit.programs {
            let state = match call.availability {
                ProgramAvailability::Unverified => "unverified",
                ProgramAvailability::Available => "simulated available",
                ProgramAvailability::Missing => "simulated missing",
            };
            let target = call.name.clone().unwrap_or_else(|| {
                format!(
                    "dynamic ({})",
                    call.dynamic_target.as_deref().unwrap_or("?")
                )
            });
            let path = if call.conditional {
                ", conditional"
            } else {
                ""
            };
            let procedure = if call.in_procedure {
                ", in procedure"
            } else {
                ""
            };
            println!(
                "  RUNTIME {}:{} *PGM {target} ({state}{path}{procedure})",
                call.at.file, call.at.line
            );
            if let Some(risk) = call.risk {
                println!("    {risk}");
            }
        }
        for p in &unit.printers {
            let opening = match p.opening {
                Opening::ProgramEntry => "implicit OPEN at program entry",
                Opening::ProcedureEntry => "implicit OPEN at procedure entry",
                Opening::Explicit => "USROPN, explicit OPEN only",
            };
            let state = match p.availability {
                Availability::Unverified => "unverified",
                Availability::Available => "simulated available",
                Availability::Redirected => "simulated redirection",
                Availability::Missing => "simulated missing",
            };
            println!(
                "  RUNTIME {}:{} PRINTER {} ({opening}, {state})",
                p.at.file, p.at.line, p.name
            );
            if let Some(risk) = p.risk {
                println!("    {risk}");
            }
        }
        for g in &unit.incomplete {
            println!("  INCOMPLETE [{}] {} {}", g.check, g.reason, g.action);
            if let Some(at) = &g.at {
                println!("    at {}:{}:{}", at.file, at.line, at.column);
                for site in &at.included_from {
                    println!("    included from {}:{}", site.file, site.line);
                }
            }
            if !g.items.is_empty() {
                let more = g.items.len().saturating_sub(SHOWN);
                let list = g.items[..g.items.len() - more].join(", ");
                let rest = if more > 0 {
                    format!(", and {more} more")
                } else {
                    String::new()
                };
                println!("    {list}{rest}");
            }
        }
    }
    let counts = &report["static_check"]["occurrences"];
    if counts["derived"] != 0
        || counts["repeated"] != 0
        || report["static_check"]["klist_mismatch_sites"] != 0
    {
        println!(
            "Findings: {} primary, {} derived, {} repeated. Distinct rule locations: {}. KLIST mismatch sites: {}.",
            counts["primary"],
            counts["derived"],
            counts["repeated"],
            report["static_check"]["errors"]["locations"],
            report["static_check"]["klist_mismatch_sites"]
        );
    }
    let binding = &report["binding"];
    println!(
        "Binding inventory: {}",
        binding["status"].as_str().unwrap_or_default()
    );
    if let Some(symbols) = binding["symbols"].as_object() {
        for (name, item) in symbols {
            if item["status"] == "duplicate_strong" {
                println!(
                    "  BIND possible CPD5D03 for {name:?}, duplicate strong definitions in {}",
                    item["providers"]
                );
            } else if item["status"] == "unresolved" {
                println!("  BIND unresolved reference {name:?} in supplied inventory");
            }
        }
    }
    println!(
        "Static check: {}. Trial: {}. IBM i precompile, compile and bind: not run.",
        report["static_check"]["status"].as_str().unwrap_or(""),
        report["trial"]["status"].as_str().unwrap_or(""),
    );
}

pub fn execute(args: &[String]) -> Result<u8, String> {
    if args.is_empty()
        || args
            .iter()
            .take_while(|a| *a != "--")
            .any(|a| a == "--help")
    {
        println!("{HELP}");
        return Ok(0);
    }
    let a = arguments(args)?;
    let mut places = vec![index(&a.root)?];
    for directory in &a.include {
        places.push(index(directory)?);
    }
    let library = Library {
        root: a.root.clone(),
        places,
        members: a.members.clone(),
        cache: RefCell::default(),
        failed: RefCell::default(),
    };
    let mut units = units(&a, &library)?;
    rpgiv_rs::check::check_shared_storage(&mut units);
    let count = |c: Certainty| {
        units
            .iter()
            .flat_map(|u| &u.findings)
            .filter(|f| f.certainty == c)
            .count()
    };
    let (definite, conditional) = (count(Certainty::Definite), count(Certainty::Conditional));
    let errors = definite + conditional;
    // A shared copy repeats its errors in every unit. This counts each source position once.
    let locations = units
        .iter()
        .flat_map(|u| &u.findings)
        .map(|f| (f.rule, &f.at.file, f.at.line, f.at.column))
        .collect::<BTreeSet<_>>()
        .len();
    let incomplete = units.iter().map(|u| u.incomplete.len()).sum::<usize>();
    let status = match (errors, incomplete) {
        (1.., _) => "errors",
        (_, 1..) => "incomplete",
        _ => "clean",
    };
    let mut counts = [0usize; 3];
    let mut uses = BTreeSet::new();
    let mut source_sites = BTreeSet::new();
    for f in units.iter().flat_map(|unit| &unit.findings) {
        counts[match f.occurrence {
            Occurrence::Primary => 0,
            Occurrence::Derived => 1,
            Occurrence::Repeated => 2,
        }] += 1;
        if let Some(at) = &f.used_at {
            uses.insert(at);
            source_sites.insert((&at.file, at.line, at.column));
        }
    }
    let mut report = json!({
        "approved":false,"scope":"exploratory", "schema": 1,
        "tool": format!("rpgiv {}", env!("CARGO_PKG_VERSION")),
        "static_check": {
            "status": status,
            "units": units.len(),
            "occurrences":{"primary":counts[0],"derived":counts[1],"repeated":counts[2]},
            "klist_mismatch_sites":uses.len(),
            "klist_source_sites":source_sites.len(),
            "klist_mismatch_uses":units.iter().map(|u|u.key_trace.klist_mismatch_uses).sum::<usize>(),
            "klist_additional_mismatches":units.iter().map(|u|u.key_trace.klist_additional_mismatches).sum::<usize>(),
            "errors": {"definite": definite, "conditional": conditional, "locations": locations},
            "warnings": units.iter().map(|u| u.warnings.len()).sum::<usize>(),
            "incomplete": incomplete,
        },
        "binding": assess_binding(&units,a.binding.as_ref())?,
        "units": units,
        "native": {"sql_precompile": "not_run", "compile": "not_run", "bind": "not_run"},
    });
    // Reserve the report before the trial, so a bad path fails first and nothing is replaced.
    let target = match &a.report {
        Some(path) => {
            Some(fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?)
        }
        None => None,
    };
    let outcome = trial(&a, errors);
    report["trial"] = match &outcome {
        Ok(value) => value.clone(),
        Err(e) => json!({"status": "not_started", "reason": e}),
    };
    if let Some(file) = target {
        serde_json::to_writer_pretty(file, &report).map_err(|e| e.to_string())?;
    }
    if a.json {
        println!("{report}");
    } else {
        eprintln!("Exploratory check only. Use rpgiv approve for the local migration gate.");
        summary(&units, &report);
    }
    outcome?;
    Ok(if errors > 0 {
        1
    } else if report["trial"]["status"] == "failed" {
        4
    } else if incomplete > 0 {
        3
    } else {
        0
    })
}
