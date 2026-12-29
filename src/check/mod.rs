//! Static checks to run before compiling on IBM i. Nothing is executed or contacted.
//!
//! The interpreter's parser stops at the first unsupported statement. This module reads whole
//! units with a tolerant scanner instead, so one missing copy does not hide later errors.
pub mod approval;
mod binding;
pub(crate) mod pointers;
pub use binding::{BindInventory, BindReport, Provider, Resolution, Symbols, assess_binding};
pub use pointers::{StorageLink, check_shared_storage, storage_links};
mod catalog;
mod control;
pub(crate) use control::module_option;
mod expand;
mod model;
mod operands;
mod printers;
mod programs;
mod sql_risks;
pub use programs::{ProgramAvailability, ProgramCall};
pub use sql_risks::SqlRisk;
mod rules;
pub use printers::{Availability, Opening, Printer};
mod warnings;
pub use catalog::Catalog;
pub use expand::{Copy, Resolver};
use serde::Serialize;
pub use warnings::Warning;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Site {
    pub file: String,
    pub line: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Position {
    pub file: String,
    pub line: usize,
    pub column: usize,
    /// Directives that brought the file in, innermost first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub included_from: Vec<Site>,
}
impl Position {
    fn expansion_order(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.included_from
            .iter()
            .rev()
            .map(|site| (site.line, 0))
            .chain([(self.line, self.column)])
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Certainty {
    /// The supplied source is enough to prove the violation.
    Definite,
    /// A missing input or an undocumented compiler decision could change the result.
    Conditional,
}
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Occurrence {
    #[default]
    Primary,
    Derived,
    Repeated,
}
#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub occurrence: Occurrence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_at: Option<Position>,
    pub rule: &'static str,
    /// Message IBM i is expected to issue, when public documentation or listings identify it.
    pub ibm_message: Option<&'static str>,
    pub certainty: Certainty,
    pub message: String,
    pub action: String,
    #[serde(flatten)]
    pub at: Position,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_at: Option<Position>,
}
/// Something that could not be checked with the supplied inputs. Never counted as an error.
#[derive(Clone, Debug, Serialize)]
pub struct Gap {
    pub check: &'static str,
    pub reason: String,
    pub action: String,
    pub items: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Position>,
}
impl Gap {
    fn new(
        check: &'static str,
        reason: String,
        action: &str,
        items: Vec<String>,
        at: Option<Position>,
    ) -> Self {
        Self {
            check,
            reason,
            action: action.into(),
            items,
            at,
        }
    }
}
/// RPG preprocessor option of CRTSQLRPGI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Preprocessor {
    None,
    Level1,
    Level2,
}
#[derive(Default)]
pub struct Options {
    pub defined: Vec<String>,
    pub preprocessor: Option<Preprocessor>,
}
/// Effective naming convention of the SQL precompiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    Sql,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectType {
    Module,
    Program,
}

/// Effective RPG compiler settings, independent of the local copy resolver.
#[derive(Default)]
pub struct Target {
    pub naming: Option<Naming>,
    /// None means unknown, including *JOB without an effective CCSID.
    pub ccsid: Option<u16>,
    /// Whether the RPG compiler has the matching search roots for relative IFS paths.
    pub matching_incdir: Option<bool>,
}
#[derive(Debug, Default, Serialize)]
pub struct KeyTrace {
    pub klist_mismatch_uses: usize,
    pub klist_additional_mismatches: usize,
    pub checks: Vec<KeyCheck>,
    pub omitted: usize,
}
#[derive(Debug, Serialize)]
pub struct KeyCheck {
    pub target_file: Option<String>,
    pub type_origin: Option<Position>,
    pub first_klist_mismatch: bool,
    pub like_source: Option<String>,
    pub parenthesized: bool,
    pub strict_keys: bool,
    pub operation: String,
    pub at: Position,
    pub target: String,
    pub key: String,
    pub component: Option<String>,
    pub ordinal: usize,
    pub actual: Option<String>,
    pub expected: Option<String>,
    pub declared_at: Option<Position>,
    pub status: &'static str,
}
#[derive(Debug, Serialize)]
pub struct CopyRequest {
    pub directive: &'static str,
    pub operand: String,
    pub resolved: Option<String>,
    pub at: Position,
}
#[derive(Debug, Serialize)]
pub struct Unit {
    #[serde(skip)]
    contracts: Vec<pointers::Contract>,
    pub key_trace: KeyTrace,
    pub source: String,
    pub sql: bool,
    pub findings: Vec<Finding>,
    pub warnings: Vec<Warning>,
    pub printers: Vec<Printer>,
    pub sql_risks: Vec<SqlRisk>,
    pub symbols: Symbols,
    pub programs: Vec<ProgramCall>,
    pub incomplete: Vec<Gap>,
    /// Whether the local interpreter could load the whole unit. This is not a compile result.
    pub interpreter: String,
    /// Files read through /COPY or /INCLUDE.
    pub copies: Vec<String>,
    pub copy_trace: Vec<CopyRequest>,
}

/// Check one compilation unit. `resolve` supplies copy members by their written operand.
pub fn check(
    file: &str,
    text: &str,
    resolve: &Resolver,
    catalog: &Catalog,
    options: &Options,
) -> Unit {
    check_with_target(file, text, resolve, catalog, options, &Target::default())
}

/// Check with known native settings. No native command is run.
pub fn check_with_target(
    file: &str,
    text: &str,
    resolve: &Resolver,
    catalog: &Catalog,
    options: &Options,
    target: &Target,
) -> Unit {
    check_with_object_type(file, text, resolve, catalog, options, target, None)
}

/// Supply the effective compile target without changing existing Target literals.
pub fn check_with_object_type(
    file: &str,
    text: &str,
    resolve: &Resolver,
    catalog: &Catalog,
    options: &Options,
    target: &Target,
    object: Option<ObjectType>,
) -> Unit {
    let mut expanded = expand::expand(file, text, &options.defined, resolve);
    if object == Some(ObjectType::Module) {
        expanded.undecided.retain(|(name, _)| name != "*CRTBNDRPG");
    }
    let model = model::build(&expanded);
    let (mut findings, mut incomplete, key_trace) =
        rules::run(&expanded, &model, catalog, options, target, object);
    let contracts = pointers::collect(&expanded, &model, catalog, &mut findings);
    for (message, at) in &expanded.problems {
        findings.push(Finding {
            occurrence: Occurrence::Primary,
            used_at: None,
            rule: "directive",
            ibm_message: None,
            certainty: Certainty::Definite,
            message: message.clone(),
            action: "Correct the compiler directives.".into(),
            at: at.clone(),
            declared_at: None,
        });
    }
    // The result name precedes LIKE in source. Show the missing base first
    // while preserving the exact column of each identifier in the report.
    fn order_at(f: &Finding) -> &Position {
        if f.rule == "based-like" {
            f.declared_at.as_ref().unwrap_or(&f.at)
        } else {
            &f.at
        }
    }
    findings.sort_by(|a, b| {
        order_at(a)
            .expansion_order()
            .cmp(order_at(b).expansion_order())
            .then((a.rule == "based-like").cmp(&(b.rule == "based-like")))
            .then(a.rule.cmp(b.rule))
    });
    incomplete.extend(expanded.gaps());
    // Report missing inputs before dependent checks such as unresolved LIKE.
    incomplete.sort_by_cached_key(|gap| {
        let dependency = matches!(gap.check, "copy-member" | "external-description");
        (
            !dependency,
            if dependency {
                gap.at
                    .as_ref()
                    .map(|at| at.expansion_order().collect::<Vec<_>>())
            } else {
                None
            },
        )
    });
    let mut copies: Vec<_> = expanded.inclusions[1..]
        .iter()
        .map(|i| i.file.clone())
        .collect();
    copies.sort();
    copies.dedup();
    Unit {
        key_trace,
        source: file.into(),
        sql: model.calcs.iter().any(|c| c.sql),
        findings,
        warnings: warnings::collect(&expanded, &model, catalog),
        printers: printers::collect(&expanded, &model),
        sql_risks: sql_risks::collect(&expanded, &model),
        contracts,
        symbols: binding::collect(&model),
        programs: programs::collect(&expanded, &model),
        incomplete,
        interpreter: interpreter(&expanded),
        copies,
        copy_trace: expanded.copy_trace,
    }
}
fn interpreter(e: &expand::Expanded) -> String {
    if !e.missing.is_empty() {
        return "not attempted: missing copy members".into();
    }
    let free = e.lines.iter().all(|l| l.card == expand::Card::Free);
    if !free && e.lines.iter().any(|l| l.card == expand::Card::Free) {
        return "not attempted: mixed column modes across copies".into();
    }
    let mut text = String::from(if free { "**free\n" } else { "" });
    for l in &e.lines {
        text.push_str(&l.text);
        text.push('\n');
    }
    match crate::parse(&text) {
        Ok(_) => "supported".into(),
        // Line numbers in the parser message refer to expanded text, not to a user file.
        Err(e) => match e.strip_prefix("line ").and_then(|s| s.split_once(": ")) {
            Some((_, reason)) => format!("unsupported: {reason}"),
            None => format!("unsupported: {e}"),
        },
    }
}
