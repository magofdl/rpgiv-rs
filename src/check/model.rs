//! Tolerant scanner for whole units: declarations, scopes, calculations and SQL statements.
use super::Position;
use super::expand::{Card, Expanded};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// Names, opcodes, `%BIF` and `*SPECIAL` words, in uppercase.
    Word,
    /// Literal content without quotes, in its original case.
    Text,
    Temporal(char),
    Number,
    Symbol,
    SqlLabelColon,
}
#[derive(Clone, Debug)]
pub(super) struct Tok {
    pub kind: Kind,
    pub text: String,
    pub at: (usize, usize),
    pub column: usize,
}
impl Tok {
    pub fn is(&self, s: &str) -> bool {
        !matches!(self.kind, Kind::Text | Kind::Temporal(_)) && self.text == s
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Type {
    File,
    Ds,
    Field,
    Constant,
    Prototype,
    Interface,
    Enum,
}
#[derive(Debug)]
pub(super) struct Key {
    pub name: String,
    pub args: Vec<Tok>,
}
#[derive(Debug)]
pub(super) struct Def {
    pub kind: Type,
    pub name: String,
    pub tok: Tok,
    pub keys: Vec<Key>,
    /// Tokens behind `keys` of a fixed-form definition, which later cards can extend.
    raw: Vec<Tok>,
    pub members: Vec<Def>,
    /// Procedure that owns the declaration, None for global ones.
    pub scope: Option<usize>,
    pub fixed: bool,
    /// Externally described by its fixed-form column.
    pub external: bool,
    pub positioned: Option<crate::Kind>,
}
impl Def {
    pub fn key(&self, name: &str) -> Option<&Key> {
        self.keys.iter().find(|k| k.name == name)
    }
    pub fn has(&self, name: &str) -> bool {
        self.key(name).is_some()
    }
}
pub(super) struct Calc {
    pub conditional: bool,
    pub toks: Vec<Tok>,
    pub scope: Option<usize>,
    pub sql: bool,
}
#[derive(Default)]
pub(super) struct Model {
    pub strict_keys: bool,
    pub no_cycle: bool,
    pub program_only: Vec<Tok>,
    pub invalid_controls: Vec<Tok>,
    pub invalid_keywords: Vec<Tok>,
    pub options: std::collections::BTreeMap<String, String>,
    pub defs: Vec<Def>,
    pub calcs: Vec<Calc>,
    pub procedures: Vec<(usize, String, bool)>,
    /// Opening parentheses on the parameterless DCL-PROC EXPORT keyword.
    pub procedure_export_args: Vec<Tok>,
    /// Structural errors: description and position.
    pub problems: Vec<(String, Position)>,
    /// First token after the end of an ordinary free-form RPG statement on its line.
    pub trailing: Vec<Tok>,
    pub unclosed_fixed: Vec<Tok>,
    /// Code the SQL precompiler may omit after an outer terminator.
    pub sql_trailing: Vec<Tok>,
    pub fractional: std::collections::BTreeSet<String>,
    pub page_fields: std::collections::BTreeSet<String>,
    /// First input or output specification. Only selected columns are analyzed.
    pub io_specs: Option<Position>,
}

const COMPOUND: [&str; 24] = [
    "DCL-F",
    "DCL-DS",
    "DCL-S",
    "DCL-C",
    "DCL-PR",
    "DCL-PI",
    "DCL-PROC",
    "DCL-SUBF",
    "DCL-PARM",
    "DCL-ENUM",
    "END-DS",
    "END-PR",
    "END-PI",
    "END-PROC",
    "END-ENUM",
    "CTL-OPT",
    "ON-ERROR",
    "ON-EXIT",
    "ON-EXCP",
    "FOR-EACH",
    "EVAL-CORR",
    "XML-INTO",
    "XML-SAX",
    "DATA-INTO",
];
const SEPARATORS: &str = "()=<>+-*/:;,.|&?!";
fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '#' | '@' | '$' | '§' | '£')
}

#[derive(Default)]
struct Lexer {
    out: Vec<Tok>,
    /// Literal that continues on the next line.
    literal: Option<Tok>,
    /// Name that ended with `...`.
    name: Option<Tok>,
    /// Inside an SQL `/* */` comment, which may span lines.
    comment: bool,
    sql_depth: usize,
    sql_part: usize,
}
impl Lexer {
    fn in_sql(&self) -> bool {
        self.out.len() >= 2 && self.out[0].is("EXEC") && self.out[1].is("SQL")
    }
    // Each part ends at a SQL semicolon. Multiple blocks can start before
    // the first such delimiter. END IF and an expression ending in END
    // must not close the surrounding BEGIN.
    fn inner_sql_separator(&mut self) -> bool {
        const CONTROL: [&str; 6] = ["WHILE", "FOR", "LOOP", "REPEAT", "IF", "CASE"];
        let control = |tok: &Tok| CONTROL.iter().any(|k| tok.is(k));
        let part = &mut self.out[self.sql_part.max(2)..];
        let mut i = 0;
        if self.sql_depth == 0 && part.first().is_some_and(|t| t.is("CREATE")) {
            let Some(begin) = part.iter().position(|t| t.is("BEGIN")) else {
                return false;
            };
            i = if begin >= 2 && part[begin - 1].is(":") {
                begin - 2
            } else {
                begin
            };
        }
        loop {
            if let [label, colon, op, ..] = &mut part[i..]
                && matches!(label.kind, Kind::Text | Kind::Word)
                && colon.is(":")
                && (op.is("BEGIN") || (self.sql_depth > 0 && control(op)))
            {
                colon.kind = Kind::SqlLabelColon;
                i += 2;
            }
            let [first, rest @ ..] = &part[i..] else {
                break;
            };
            if first.is("BEGIN")
                && !matches!(rest, [a, b] if a.is("DECLARE") && b.is("SECTION"))
                && !matches!(rest, [a] if a.is("WORK") || a.is("TRANSACTION"))
            {
                self.sql_depth += 1;
                i += 1;
                if part.get(i).is_some_and(|t| t.is("NOT")) {
                    i += 1;
                }
                if part.get(i).is_some_and(|t| t.is("ATOMIC")) {
                    i += 1;
                }
                continue;
            }
            if first.is("END") && (rest.is_empty() || matches!(rest, [label] if !control(label))) {
                self.sql_depth = self.sql_depth.saturating_sub(1);
            }
            break;
        }
        self.sql_part = if self.sql_depth == 0 {
            0
        } else {
            self.out.len()
        };
        self.sql_depth != 0
    }
    /// Append one line. Returns an error when a literal has no closing quote.
    fn line(&mut self, text: &[char], at: (usize, usize), offset: usize) -> Result<(), usize> {
        let mut i = 0;
        while text.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        if let Some(mut tok) = self.literal.take() {
            i = self.literal(text, i, &mut tok)?;
        }
        while i < text.len() {
            let c = text[i];
            let next = text.get(i + 1).copied();
            if self.comment {
                let end = c == '*' && next == Some('/');
                self.comment = !end;
                i += if end { 2 } else { 1 };
                continue;
            }
            if self.in_sql() && c == '/' && next == Some('*') {
                self.comment = true;
                i += 2;
                continue;
            }
            if c == ';' && self.in_sql() && self.inner_sql_separator() {
                i += 1;
                continue;
            }
            let start = i;
            let mut tok = Tok {
                kind: Kind::Symbol,
                text: c.to_string(),
                at,
                column: offset + i + 1,
            };
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '/' && next == Some('/') || self.in_sql() && c == '-' && next == Some('-') {
                return Ok(());
            }
            if c == '\'' || c == '"' && self.in_sql() {
                tok.kind = Kind::Text;
                tok.text = c.to_string();
                i = self.literal(text, i + 1, &mut tok)?;
                continue;
            }
            let special = c == '*' && next.is_some_and(char::is_alphabetic) && {
                // `a *b` is a multiplication only when the operands touch or `*` stands alone.
                let operand = self.out.last().is_some_and(|t| {
                    t.is(")")
                        || matches!(
                            t.kind,
                            Kind::Word | Kind::Number | Kind::Text | Kind::Temporal(_)
                        )
                });
                !operand || i > 0 && text[i - 1].is_whitespace()
            };
            if name_char(c) && !c.is_numeric() || c == '%' || special {
                i += 1;
                while text.get(i).is_some_and(|c| name_char(*c)) {
                    i += 1;
                }
                tok.kind = Kind::Word;
                tok.text = text[start..i].iter().collect::<String>().to_uppercase();
                if text.get(i) == Some(&'-') {
                    let mut end = i + 1;
                    while text.get(end).is_some_and(|c| name_char(*c)) {
                        end += 1;
                    }
                    let whole: String = text[start..end].iter().collect::<String>().to_uppercase();
                    // SND-MSG is one operation at the start of a statement.
                    // In an expression the same spelling can mean subtraction.
                    let message_op =
                        whole == "SND-MSG" && self.out.last().is_none_or(|t| t.is(";"));
                    if COMPOUND.contains(&whole.as_str()) || whole == "DATA-GEN" || message_op {
                        tok.text = whole;
                        i = end;
                    }
                }
                // X'00', D'2026-01-01' and similar typed literals.
                if tok.text.len() == 1 && text.get(i) == Some(&'\'') {
                    tok.kind = match c.to_ascii_uppercase() {
                        prefix @ ('T' | 'D' | 'Z') if !self.in_sql() => Kind::Temporal(prefix),
                        _ => Kind::Text,
                    };
                    tok.text = "'".into();
                    i = self.literal(text, i + 1, &mut tok)?;
                    continue;
                }
                if let Some(mut first) = self.name.take() {
                    first.text += &tok.text;
                    tok = first;
                }
                if text[i..].starts_with(&['.', '.', '.']) {
                    self.name = Some(tok);
                    return Ok(());
                }
                self.out.push(tok);
                continue;
            }
            i += 1;
            if c.is_numeric() {
                while text
                    .get(i)
                    .is_some_and(|c| c.is_alphanumeric() || *c == '.')
                {
                    i += 1;
                }
                tok.kind = Kind::Number;
                tok.text = text[start..i].iter().collect();
            } else if !SEPARATORS.contains(c) {
                continue;
            }
            self.out.push(tok);
        }
        Ok(())
    }
    /// Append an SQL card. Its text is in columns 8-80.
    fn card(&mut self, card: &[char], at: (usize, usize)) {
        let end = card.len().min(80);
        // Inside SQL an open literal continues on the next card, so there is no error to report.
        let _ = self.line(&card[end.min(7)..end], at, 7);
    }
    /// Read literal content from `i`. `tok.text` starts with the quote until it is closed.
    fn literal(&mut self, text: &[char], mut i: usize, tok: &mut Tok) -> Result<usize, usize> {
        let quote = tok.text.chars().next().unwrap_or('\'');
        while i < text.len() {
            if text[i] == quote {
                if text.get(i + 1) == Some(&quote) {
                    i += 1;
                } else {
                    let mut done = tok.clone();
                    done.text.remove(0);
                    self.out.push(done);
                    return Ok(i + 1);
                }
            }
            tok.text.push(text[i]);
            i += 1;
        }
        let kept = tok.text.trim_end();
        if kept.len() > 1 && kept.ends_with(['+', '-']) || self.in_sql() {
            tok.text = kept.trim_end_matches(['+', '-']).into();
            self.literal = Some(tok.clone());
            Ok(i)
        } else {
            Err(tok.column)
        }
    }
}

/// Split declaration keywords. The value of a constant is one expression without a name.
fn keys(kind: Type, toks: &[Tok]) -> Vec<Key> {
    let mut out: Vec<Key> = vec![];
    if kind == Type::Constant && !toks.first().is_some_and(|t| t.is("CONST")) {
        out.push(Key {
            name: String::new(),
            args: toks.to_vec(),
        });
        return out;
    }
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        i += 1;
        if t.kind != Kind::Word {
            out.push(Key {
                name: String::new(),
                args: vec![t.clone()],
            });
            continue;
        }
        let mut args = vec![];
        if toks.get(i).is_some_and(|t| t.is("(")) {
            let mut depth = 0;
            while let Some(t) = toks.get(i) {
                i += 1;
                if t.is("(") {
                    depth += 1;
                    if depth == 1 {
                        continue;
                    }
                }
                if t.is(")") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                args.push(t.clone());
            }
        }
        out.push(Key {
            name: t.text.clone(),
            args,
        });
    }
    out
}

struct Builder<'a> {
    e: &'a Expanded,
    m: Model,
    /// Open DS, PR, PI or ENUM, outermost first.
    open: Vec<Def>,
    procs: usize,
    proc: Option<(usize, String, (usize, usize))>,
    blocks: Vec<(&'static str, Tok)>,
}
fn closer(kind: Type) -> &'static str {
    match kind {
        Type::Ds => "END-DS",
        Type::Prototype => "END-PR",
        Type::Interface => "END-PI",
        Type::Enum => "END-ENUM",
        _ => "",
    }
}
impl Builder<'_> {
    fn problem(&mut self, message: String, at: (usize, usize), column: usize) {
        let at = self.e.position(at, column);
        self.m.problems.push((message, at));
    }
    fn scope(&self) -> Option<usize> {
        self.proc.as_ref().map(|p| p.0)
    }
    fn close(&mut self) {
        if let Some(def) = self.open.pop() {
            match self.open.last_mut() {
                Some(outer) => outer.members.push(def),
                None => self.m.defs.push(def),
            }
        }
    }
    /// Close everything because a statement that cannot be nested appeared.
    fn abandon(&mut self) {
        while let Some(def) = self.open.last() {
            // A fixed-form group ends at the next definition.
            if !def.fixed {
                let (end, at, column) = (closer(def.kind), def.tok.at, def.tok.column);
                self.problem(
                    format!("{} is not closed with {end}.", label(def)),
                    at,
                    column,
                );
            }
            self.close();
        }
    }
    fn begin_proc(&mut self, name: &str, at: (usize, usize)) {
        self.abandon();
        if self.proc.is_some() {
            self.end_proc(None, at);
        }
        self.finish_blocks();
        self.proc = Some((self.procs, name.into(), at));
        self.procs += 1;
    }
    /// `at` is the END-PROC, or the point where it became clear that it is missing.
    fn end_proc(&mut self, end: Option<&str>, at: (usize, usize)) {
        self.finish_blocks();
        match (self.proc.take(), end) {
            (Some((_, name, start)), None) => {
                self.problem(format!("Procedure {name} is not closed."), start, 1);
            }
            (Some((_, name, _)), Some(other)) if !other.is_empty() && other != name => {
                self.problem(format!("END-PROC {other} closes procedure {name}."), at, 1);
            }
            (None, Some(_)) => self.problem("END-PROC has no matching DCL-PROC.".into(), at, 1),
            _ => (),
        }
    }
    fn finish_blocks(&mut self) {
        for (kind, tok) in std::mem::take(&mut self.blocks) {
            self.problem(format!("{kind} block is not closed."), tok.at, tok.column);
        }
    }
    fn free(&mut self, mut toks: Vec<Tok>) {
        let Some(first) = toks.first().cloned() else {
            return;
        };
        if toks.len() >= 2 && first.is("EXEC") && toks[1].is("SQL") {
            self.abandon();
            self.calc(toks);
            return;
        }
        let op = if first.kind == Kind::Word {
            first.text.as_str()
        } else {
            ""
        };
        let declared = match op {
            "DCL-F" => Some(Type::File),
            "DCL-DS" => Some(Type::Ds),
            "DCL-S" => Some(Type::Field),
            "DCL-C" => Some(Type::Constant),
            "DCL-PR" => Some(Type::Prototype),
            "DCL-PI" => Some(Type::Interface),
            "DCL-ENUM" => Some(Type::Enum),
            _ => None,
        };
        if let Some(end) = op.strip_prefix("END-").filter(|e| *e != "PROC") {
            match self.open.last() {
                Some(def) if closer(def.kind) == op => self.close(),
                Some(def) => {
                    let message = format!(
                        "{op} closes {}, which needs {}.",
                        label(def),
                        closer(def.kind)
                    );
                    self.problem(message, first.at, first.column);
                    self.close();
                }
                None => {
                    let message = format!("{op} has no matching DCL-{end}.");
                    self.problem(message, first.at, first.column);
                }
            }
            return;
        }
        if self.open.last().is_some_and(|d| d.fixed) {
            self.abandon();
        }
        if let Some(kind) = declared {
            let nested = kind == Type::Ds && self.open.last().is_some_and(|d| d.kind == Type::Ds);
            if !nested {
                self.abandon();
            }
            toks.remove(0);
            let mut closed = closer(kind).is_empty();
            // `dcl-ds x extname('X') end-ds;` closes itself.
            if let Some(end) = toks.iter().position(|t| t.is(closer(kind)))
                && !closed
            {
                toks.truncate(end);
                closed = true;
            }
            if kind != Type::Constant && toks.len() > 1 {
                let context = if kind == Type::File {
                    super::control::Context::File
                } else {
                    super::control::Context::Definition
                };
                super::control::inspect(&toks[1..], &mut self.m.invalid_keywords, context);
            }
            let mut def = self.def(kind, toks, &first);
            closed |= kind == Type::Ds && (def.has("LIKEDS") || def.has("LIKEREC"))
                || def.has("OVERLOAD");
            def.scope = self.scope();
            self.open.push(def);
            if closed {
                self.close();
            }
            return;
        }
        match op {
            "DCL-PROC" => {
                super::control::inspect(
                    toks.get(2..).unwrap_or_default(),
                    &mut self.m.invalid_keywords,
                    super::control::Context::Procedure,
                );
                let name = toks.get(1).map_or("", |t| t.text.as_str());
                let mut depth = 0usize;
                let mut export = false;
                for (i, t) in toks.iter().enumerate().skip(2) {
                    if t.is("(") {
                        depth += 1;
                    } else if t.is(")") {
                        depth = depth.saturating_sub(1);
                    } else if depth == 0 && t.is("EXPORT") {
                        if let Some(paren) = toks.get(i + 1).filter(|next| next.is("(")) {
                            self.m.procedure_export_args.push(paren.clone());
                        } else {
                            export = true;
                        }
                    }
                }
                self.m.procedures.push((self.procs, name.into(), export));
                self.begin_proc(name, first.at);
            }
            "END-PROC" => {
                self.abandon();
                let name = toks.get(1).map_or("", |t| t.text.as_str()).to_owned();
                self.end_proc(Some(&name), first.at);
            }
            "CTL-OPT" => {
                self.m.control(&toks[1..]);
                self.abandon();
            }
            _ if !self.open.is_empty() => {
                if matches!(op, "DCL-SUBF" | "DCL-PARM") {
                    toks.remove(0);
                }
                let kind = if self.open.last().is_some_and(|d| d.kind == Type::Enum) {
                    Type::Constant
                } else {
                    Type::Field
                };
                let def = self.def(kind, toks, &first);
                if let Some(owner) = self.open.last_mut() {
                    owner.members.push(def);
                }
            }
            _ => self.calc(toks),
        }
    }
    fn def(&self, kind: Type, mut toks: Vec<Tok>, start: &Tok) -> Def {
        // `dcl-ds *n` and a nameless parameter keep an empty name.
        let named = toks.first().is_some_and(|t| t.kind == Kind::Word);
        let tok = if named { toks.remove(0) } else { start.clone() };
        Def {
            kind,
            name: if named && tok.text != "*N" {
                tok.text.clone()
            } else {
                String::new()
            },
            tok,
            keys: keys(kind, &toks),
            raw: vec![],
            members: vec![],
            scope: self.scope(),
            fixed: false,
            external: false,
            positioned: None,
        }
    }
    // Only inspect the assembled extended factor 2, after all continuation cards.
    fn extended_calc(&mut self, toks: Vec<Tok>) {
        let mut closes = 0;
        for t in toks.iter().rev() {
            if t.is(")") {
                closes += 1;
            } else if t.is("(") {
                if closes == 0 {
                    self.m.unclosed_fixed.push(t.clone());
                    break;
                }
                closes -= 1;
            }
        }
        self.calc(toks);
    }
    fn calc(&mut self, toks: Vec<Tok>) {
        let sql = toks.len() >= 2 && toks[0].is("EXEC") && toks[1].is("SQL");
        let conditional = !self.blocks.is_empty();
        if !sql {
            self.block(&toks);
        }
        self.m.calcs.push(Calc {
            conditional,
            toks,
            scope: self.scope(),
            sql,
        });
    }
    fn block(&mut self, toks: &[Tok]) {
        let op = &toks[0];
        // A variable may be named like an operation: `select = 1;`.
        if op.kind != Kind::Word || assigned(toks) {
            return;
        }
        let name = op.text.as_str();
        let comparison = |prefix: &str| {
            name.strip_prefix(prefix)
                .is_some_and(|s| matches!(s, "" | "EQ" | "NE" | "GT" | "LT" | "GE" | "LE"))
        };
        let opened = if comparison("IF") {
            "IF"
        } else if comparison("DOW") || comparison("DOU") || name == "DO" {
            "DO"
        } else if comparison("CAS") {
            if self.blocks.last().is_some_and(|b| b.0 == "CAS") {
                return;
            }
            "CAS"
        } else {
            match name {
                "FOR" | "FOR-EACH" => "FOR",
                "SELECT" => "SELECT",
                "MONITOR" => "MONITOR",
                "BEGSR" => "BEGSR",
                _ => "",
            }
        };
        if !opened.is_empty() {
            self.blocks.push((opened, op.clone()));
            return;
        }
        let closes = match name {
            "END" => "",
            "ENDIF" => "IF",
            "ENDDO" => "DO",
            "ENDFOR" => "FOR",
            "ENDSL" => "SELECT",
            "ENDMON" => "MONITOR",
            "ENDSR" => "BEGSR",
            "ENDCS" => "CAS",
            _ => return,
        };
        match self.blocks.last() {
            Some((kind, _)) if closes.is_empty() || *kind == closes => {
                self.blocks.pop();
            }
            Some((kind, start)) => {
                let line = start.at.1;
                let message = format!("{name} does not close the {kind} block from line {line}.");
                self.problem(message, op.at, op.column);
                // Recover at the matching block, if any, to avoid cascades.
                if let Some(i) = self.blocks.iter().rposition(|b| b.0 == closes) {
                    self.blocks.truncate(i);
                }
            }
            None => self.problem(format!("{name} has no open block."), op.at, op.column),
        }
    }
}
/// The first word is a variable that receives a value: `if = 1`, `end += 1`, `for.x = 2`.
pub(super) fn assigned(toks: &[Tok]) -> bool {
    let symbol = |i: usize, all: &[&str]| {
        toks.get(i)
            .is_some_and(|t| t.kind == Kind::Symbol && all.contains(&t.text.as_str()))
    };
    let compound = symbol(1, &["+", "-", "*", "/"])
        && (symbol(2, &["="]) || symbol(2, &["*"]) && symbol(3, &["="]));
    symbol(1, &["=", "."]) || compound
}
fn label(def: &Def) -> String {
    let word = match def.kind {
        Type::Ds => "Data structure",
        Type::Prototype => "Prototype",
        Type::Interface => "Procedure interface",
        _ => "Enumeration",
    };
    if def.name.is_empty() {
        format!("{word} without a name")
    } else {
        format!("{word} {}", def.name)
    }
}

/// Columns are 1-based and inclusive, as in the IBM manual.
fn columns(card: &[char], from: usize, to: usize) -> String {
    card.iter()
        .take(to)
        .skip(from - 1)
        .collect::<String>()
        .trim()
        .to_uppercase()
}
fn lex(card: &[char], from: usize, to: usize, at: (usize, usize)) -> Vec<Tok> {
    let end = to.min(card.len());
    let start = (from - 1).min(end);
    let mut lexer = Lexer::default();
    // Continued literals in fixed cards are kept as partial text.
    let _ = lexer.line(&card[start..end], at, start);
    if let Some(mut tok) = lexer.literal {
        tok.text.remove(0);
        lexer.out.push(tok);
    }
    lexer.out
}
const EXTENDED: [&str; 18] = [
    "EVAL",
    "EVALR",
    "EVAL-CORR",
    "IF",
    "ELSEIF",
    "WHEN",
    "DOW",
    "DOU",
    "FOR",
    "FOR-EACH",
    "RETURN",
    "CALLP",
    "ON-ERROR",
    "XML-INTO",
    "XML-SAX",
    "DATA-INTO",
    "DATA-GEN",
    "ON-EXIT",
];

impl Model {
    fn control(&mut self, toks: &[Tok]) {
        super::control::inspect(
            toks,
            &mut self.invalid_controls,
            super::control::Context::Control,
        );
        self.no_cycle |= toks.iter().any(|x| x.is("MAIN") || x.is("NOMAIN"));
        self.strict_keys |= strict_keys(toks);
        for k in keys(Type::Field, toks) {
            if matches!(k.name.as_str(), "DATFMT" | "TIMFMT" | "EXTBININT")
                && let Some(a) = k.args.first()
            {
                self.options.insert(k.name, a.text.clone());
            }
        }
        for pair in toks.windows(2) {
            if ["DFTACTGRP", "ACTGRP", "USRPRF"]
                .iter()
                .any(|name| pair[0].is(name))
                && pair[1].is("(")
            {
                self.program_only.push(pair[0].clone());
            }
        }
    }
}

fn strict_keys(toks: &[Tok]) -> bool {
    keys(Type::Field, toks)
        .iter()
        .any(|k| k.name == "EXPROPTS" && k.args.iter().any(|a| a.is("*STRICTKEYS")))
}

pub(super) fn build(e: &Expanded) -> Model {
    let mut b = Builder {
        e,
        m: Model::default(),
        open: vec![],
        procs: 0,
        proc: None,
        blocks: vec![],
    };
    let mut lexer = Lexer::default();
    // Fixed-form state: long name, SQL block and extended factor 2 waiting for more lines.
    let mut long = String::new();
    let mut sql: Option<Lexer> = None;
    let mut extended: Option<Vec<Tok>> = None;
    for line in &e.lines {
        let chars: Vec<char> = line.text.chars().collect();
        let head: String = chars.iter().take(8).collect::<String>().to_lowercase();
        let misplaced = line.card != Card::Free
            && ["dcl-", "ctl-opt", "end-ds", "end-pr", "end-pi"]
                .iter()
                .any(|s| head.starts_with(s));
        if misplaced {
            b.problem(
                "Free-form code starts before column 8, but this file does not begin with **FREE."
                    .into(),
                line.at,
                1,
            );
        }
        if let Some(open) = &mut sql
            && line.card == Card::Spec(' ')
            && chars.get(6) == Some(&'+')
        {
            open.card(&chars, line.at);
            continue;
        }
        let free = misplaced || matches!(line.card, Card::Free | Card::Spec(' '));
        if free {
            if let Some(toks) = extended.take() {
                b.extended_calc(toks);
            }
            let (from, to) = if misplaced || line.card == Card::Free {
                (0, chars.len())
            } else {
                (6.min(chars.len()), 80.min(chars.len()))
            };
            if let Err(column) = lexer.line(&chars[from..to], line.at, from) {
                b.problem("Literal has no closing quote.".into(), line.at, column);
            }
            // Only outer terminators survive lexing, even for compound SQL.
            if let Some(end) = lexer.out.iter().position(|t| t.is(";"))
                && let Some(extra) = lexer.out.get(end + 1)
            {
                if lexer.in_sql() {
                    b.m.sql_trailing.push(extra.clone());
                } else {
                    b.m.trailing.push(extra.clone());
                }
            }
            while let Some(end) = lexer.out.iter().position(|t| t.is(";")) {
                let rest = lexer.out.split_off(end + 1);
                let mut toks = std::mem::replace(&mut lexer.out, rest);
                toks.pop();
                b.free(toks);
            }
            continue;
        }
        let Card::Spec(spec) = line.card else {
            continue;
        };
        let card = &chars;
        let at = line.at;
        if spec == 'C' {
            let text: String = card.iter().skip(6).collect();
            let upper = text.trim().to_uppercase();
            if upper.starts_with("/EXEC") {
                sql.insert(Lexer::default()).card(card, at);
                continue;
            }
            if upper.starts_with("/END-EXEC") {
                if let Some(open) = sql.take() {
                    b.abandon();
                    b.calc(open.out);
                }
                continue;
            }
            if let Some(open) = &mut sql {
                open.card(card, at);
                continue;
            }
        }
        // Only a calculation without operation and factor 1 continues the previous one.
        if let Some(toks) = &mut extended {
            if spec == 'C' && columns(card, 7, 35).is_empty() {
                toks.extend(lex(card, 36, 80, at));
                continue;
            }
            let toks = std::mem::take(toks);
            extended = None;
            b.extended_calc(toks);
        }
        match spec {
            'H' => b.m.control(&lex(card, 7, 80, at)),
            'F' | 'D' | 'P' => {
                let whole = columns(card, 7, 80);
                if let Some(part) = whole.strip_suffix("...") {
                    long += part.trim();
                    continue;
                }
                fixed_definition(&mut b, spec, card, at, std::mem::take(&mut long));
            }
            'C' => {
                b.abandon();
                let mut toks = lex(card, 26, 35, at);
                let Some(op) = toks.first() else {
                    continue;
                };
                let op = op.text.clone();
                // Preserve extenders used by date and no-lock diagnostics.
                if !matches!(
                    op.as_str(),
                    "TEST" | "CHAIN" | "READ" | "READP" | "READE" | "READPE"
                ) {
                    toks.truncate(1);
                }
                if EXTENDED.contains(&op.as_str()) {
                    toks.extend(lex(card, 36, 80, at));
                    extended = Some(toks);
                    continue;
                }
                if matches!(op.as_str(), "BEGSR" | "ENDSR") {
                    b.calc(toks);
                    continue;
                }
                toks.extend(lex(card, 12, 25, at));
                // OPEN and CLOSE name their file in factor 2 and have no factor 1.
                toks.extend(lex(card, 36, 49, at));
                let result = lex(card, 50, 63, at);
                // DEFINE *LIKE introduces a name even without a result length.
                // Register it before checking any KFLD or free-form procedure.
                if let [operation, like, base] = toks.as_slice()
                    && operation.is("DEFINE")
                    && like.is("*LIKE")
                    && let [alias] = result.as_slice()
                    && base.kind == Kind::Word
                    && alias.kind == Kind::Word
                {
                    let mut def = b.def(Type::Field, result.clone(), alias);
                    def.fixed = true;
                    def.keys.push(Key {
                        name: "LIKE".into(),
                        args: vec![base.clone()],
                    });
                    b.m.defs.push(def);
                } else if !columns(card, 64, 68).is_empty() && !result.is_empty() {
                    let mut def = b.def(Type::Field, result.clone(), &result[0]);
                    def.keys.clear();
                    def.fixed = true;
                    // Calculation-defined fields are always global in a cycle main source.
                    b.m.defs.push(def);
                }
                toks.extend(result);
                b.calc(toks);
            }
            'I' | 'O' => {
                if spec == 'O'
                    && columns(card, 30, 43).eq_ignore_ascii_case("*PLACE")
                    && (!columns(card, 44, 45).is_empty()
                        || !columns(card, 52, 80).is_empty()
                        || !columns(card, 46, 51).parse::<usize>().is_ok_and(|n| n > 0)
                        || columns(card, 46, 51).starts_with('+'))
                {
                    b.problem(
                        "*PLACE requires an absolute end position and no editing.".into(),
                        at,
                        30,
                    )
                }
                if spec == 'O' && columns(card, 7, 16).is_empty() {
                    let name = columns(card, 30, 43).to_ascii_uppercase();
                    if matches!(
                        name.as_str(),
                        "PAGE"
                            | "PAGE1"
                            | "PAGE2"
                            | "PAGE3"
                            | "PAGE4"
                            | "PAGE5"
                            | "PAGE6"
                            | "PAGE7"
                    ) {
                        b.m.page_fields.insert(name);
                    }
                }
                b.abandon();
                if b.m.io_specs.is_none() {
                    b.m.io_specs = Some(e.position(at, 6));
                }
            }
            _ => (),
        }
    }
    if let Some(toks) = extended {
        b.extended_calc(toks);
    }
    if sql.is_some() {
        let at = e.lines.last().map_or((0, 1), |l| l.at);
        b.problem("SQL statement has no /END-EXEC.".into(), at, 7);
    }
    if let Some(tok) = lexer.out.first().or(lexer.literal.as_ref()) {
        b.problem(
            "Statement has no ending semicolon.".into(),
            tok.at,
            tok.column,
        );
    }
    b.abandon();
    if b.proc.is_some() {
        b.end_proc(None, (0, 1));
    }
    b.finish_blocks();
    b.m
}
// A positioned DS member uses inclusive byte positions. Blank decimals
// denote character storage, while an explicit zero denotes numeric storage.
fn positioned_member(card: &[char]) -> Option<crate::Kind> {
    let from = columns(card, 26, 32)
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)?;
    let to = columns(card, 33, 39).parse::<u32>().ok()?;
    let bytes = to.checked_sub(from)? + 1;
    let scale = columns(card, 41, 42);
    let code = columns(card, 40, 40);
    let (width, ty) = match code.as_str() {
        "" if !scale.is_empty() => (bytes, "S"),
        "P" if lex(card, 44, 80, (0, 0)).iter().any(|t| t.is("PACKEVEN")) => ((bytes - 1) * 2, "P"),
        "P" => (bytes * 2 - 1, "P"),
        other => (bytes, other),
    };
    super::catalog::scalar(&width.to_string(), ty, &scale)
}
fn fixed_definition(b: &mut Builder, spec: char, card: &[char], at: (usize, usize), long: String) {
    let name = if long.is_empty() {
        columns(card, 7, if spec == 'F' { 16 } else { 21 })
    } else {
        long
    };
    if spec == 'P' {
        match columns(card, 24, 24).as_str() {
            "B" => b.begin_proc(&name, at),
            "E" => {
                b.abandon();
                b.end_proc(Some(&name), at);
            }
            _ => (),
        }
        return;
    }
    let mut raw = lex(card, 44, 80, at);
    if spec == 'F' && columns(card, 36, 42) == "PRINTER" {
        raw.splice(0..0, lex(card, 36, 42, at));
    }
    let entry = columns(card, 24, 25);
    if spec == 'D'
        && entry == "S"
        && b.scope().is_none()
        && columns(card, 41, 42).parse::<usize>().is_ok_and(|n| n > 0)
    {
        b.m.fractional.insert(name.clone());
    }
    if name.is_empty() && columns(card, 7, 43).is_empty() {
        // Keyword continuation of the latest definition.
        let target = match b.open.last_mut() {
            Some(d) => Some(match d.members.last() {
                Some(_) => d.members.last_mut().unwrap(),
                None => d,
            }),
            None => b.m.defs.last_mut(),
        };
        if let Some(def) = target {
            def.raw.extend(raw);
            def.keys = keys(def.kind, &def.raw);
        }
        return;
    }
    let kind = match (spec, entry.as_str()) {
        ('F', _) => Some(Type::File),
        (_, "DS") => Some(Type::Ds),
        (_, "S") => Some(Type::Field),
        (_, "C") => Some(Type::Constant),
        (_, "PR") => Some(Type::Prototype),
        (_, "PI") => Some(Type::Interface),
        _ => None,
    };
    let def = Def {
        kind: kind.unwrap_or(Type::Field),
        tok: Tok {
            kind: Kind::Word,
            text: name.clone(),
            at,
            column: 7,
        },
        name,
        keys: keys(kind.unwrap_or(Type::Field), &raw),
        raw,
        members: vec![],
        scope: b.scope(),
        fixed: true,
        external: columns(card, 22, 22) == "E",
        positioned: if kind.is_none() && b.open.last().is_some_and(|d| d.kind == Type::Ds) {
            positioned_member(card)
        } else {
            None
        },
    };
    let group = kind.is_some_and(|k| !closer(k).is_empty());
    if kind.is_none() {
        if let Some(owner) = b.open.last_mut() {
            owner.members.push(def);
        }
        return;
    }
    b.abandon();
    if group {
        b.open.push(def);
    } else {
        b.m.defs.push(def);
    }
}

#[test]
fn even_positioned_packed() {
    for (kw, precision) in [("", 7), ("PACKEVEN", 6)] {
        let card = format!("{:25}{:>7}{:>7}P 2 {kw}", "     D amount", 1, 4);
        assert_eq!(
            positioned_member(&card.chars().collect::<Vec<_>>()),
            Some(crate::Kind::Packed(precision, 2))
        );
    }
}
