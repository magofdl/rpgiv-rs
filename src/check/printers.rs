//! Runtime file availability is independent of the compile-time DDS catalog.
use super::{
    Position,
    expand::Expanded,
    model::{Model, Type},
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Opening {
    ProgramEntry,
    ProcedureEntry,
    Explicit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Availability {
    Unverified,
    Available,
    Redirected,
    Missing,
}

#[derive(Debug, Serialize)]
pub struct Printer {
    pub name: String,
    pub opening: Opening,
    pub availability: Availability,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub risk: Option<&'static str>,
    #[serde(flatten)]
    pub at: Position,
}

impl Printer {
    /// Apply a caller-supplied simulation, without contacting a print service.
    pub fn assess(&mut self, state: Availability) {
        self.availability = state;
        self.risk = (state == Availability::Missing && self.opening != Opening::Explicit)
            .then_some("Implicit OPEN may fail before processing (possible CPF4101 reason 03 and RNX1216). Check the job library list and printer overrides.");
    }
}

pub(super) fn collect(e: &Expanded, model: &Model) -> Vec<Printer> {
    let mut printers = BTreeMap::new();
    let mut result = vec![];
    for file in model.defs.iter().filter(|d| d.kind == Type::File) {
        let inherited = file
            .key("LIKEFILE")
            .and_then(|k| k.args.first())
            .is_some_and(|base| {
                printers
                    .get(&(file.scope, base.text.as_str()))
                    .or_else(|| printers.get(&(None, base.text.as_str())))
                    .copied()
                    .unwrap_or(false)
            });
        let is_printer = file.has("PRINTER") || inherited;
        printers.insert((file.scope, file.name.as_str()), is_printer);
        if !is_printer || file.has("TEMPLATE") {
            continue;
        }
        let opening = if file.has("USROPN") {
            Opening::Explicit
        } else if file.scope.is_some() {
            Opening::ProcedureEntry
        } else {
            Opening::ProgramEntry
        };
        result.push(Printer {
            name: file.name.clone(),
            opening,
            availability: Availability::Unverified,
            risk: None,
            at: e.position(file.tok.at, file.tok.column),
        });
    }
    result
}
