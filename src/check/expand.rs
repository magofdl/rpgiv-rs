//! Copy expansion and conditional compilation, keeping the origin of every line.
//! Unlike `source::expand_members`, a missing copy is recorded and expansion continues.
use super::{Gap, Position};
use std::collections::BTreeSet as Set;

/// One file inclusion. `parent` is the inclusion and line of its /COPY directive.
pub(super) struct Inclusion {
    pub file: String,
    pub parent: Option<(usize, usize)>,
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Card {
    Free,
    /// Specification letter of a column-limited line, blank for free text in columns 8-80.
    Spec(char),
}
pub(super) struct Line {
    pub at: (usize, usize),
    pub card: Card,
    /// Free text, or the whole card so that rules can address columns.
    pub text: String,
}
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(super) enum Directive {
    Copy,
    Include,
}
#[derive(Default)]
pub(super) struct Expanded {
    pub inclusions: Vec<Inclusion>,
    pub copy_trace: Vec<super::CopyRequest>,
    pub lines: Vec<Line>,
    /// Copies the resolver could not supply, with their position.
    pub missing: Vec<(String, Position)>,
    pub undecided: Vec<(String, Position)>,
    /// Column 7 directives that this module does not know.
    pub unknown: Vec<(String, Position)>,
    pub problems: Vec<(String, Position)>,
    /// How each inclusion was requested, to model what the SQL precompiler sees.
    pub relative_paths: Vec<(String, Position)>,
    pub requests: Vec<Option<Directive>>,
}
impl Expanded {
    pub fn position(&self, (mut at, line): (usize, usize), column: usize) -> Position {
        let mut from = vec![];
        let file = self.inclusions[at].file.clone();
        while let Some((parent, line)) = self.inclusions[at].parent {
            from.push(super::Site {
                file: self.inclusions[parent].file.clone(),
                line,
            });
            at = parent;
        }
        Position {
            file,
            line,
            column,
            included_from: from,
        }
    }
    pub fn gaps(&self) -> Vec<Gap> {
        let mut gaps = vec![];
        for (name, at) in &self.missing {
            gaps.push(Gap::new(
                "copy-member",
                format!("Copy member {name} was not found."),
                "Supply it with --include DIR or --member NAME=PATH, then repeat the check.",
                vec![name.clone()],
                Some(at.clone()),
            ));
        }
        for (name, at) in &self.undecided {
            gaps.push(Gap::new(
                "condition",
                format!("Condition {name} depends on the compile command or target release and was read as not defined."),
                "Pass --define NAME for each condition that the real compilation defines.",
                vec![name.clone()],
                Some(at.clone()),
            ));
        }
        for (name, at) in &self.unknown {
            gaps.push(Gap::new(
                "directive",
                format!("Directive {name} is not known and its line was ignored."),
                "Confirm that the target compiler accepts it.",
                vec![name.clone()],
                Some(at.clone()),
            ));
        }
        gaps
    }
}

/// Text of a copy member and the display name used in positions.
pub struct Copy {
    pub file: String,
    pub text: String,
}
/// Receives the copy operand exactly as written and the file that requests it.
pub type Resolver<'a> = dyn Fn(&str, &str) -> Option<Copy> + 'a;

struct Expander<'a> {
    out: Expanded,
    defined: Set<String>,
    resolve: &'a Resolver<'a>,
    budget: usize,
}
// Any deeper chain is almost certainly a cycle. The compiler default for COPYNEST is 32.
const DEPTH: usize = 32;
const LINES: usize = 1_000_000;

pub(super) fn expand(file: &str, text: &str, defined: &[String], resolve: &Resolver) -> Expanded {
    let mut e = Expander {
        out: Expanded::default(),
        defined: defined.iter().map(|s| s.to_uppercase()).collect(),
        resolve,
        budget: LINES,
    };
    e.file(file, text, None, None, 0);
    e.out
}

/// Text after the directive word. In column mode, only columns 7-80 count.
fn directive(line: &str, full: bool) -> Option<(String, String)> {
    let text = if full {
        line.trim()
    } else {
        let start = line.char_indices().nth(6)?.0;
        let end = line.char_indices().nth(80).map_or(line.len(), |x| x.0);
        line[start..end].trim()
    };
    let rest = text.strip_prefix('/')?;
    let end = rest
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
        .unwrap_or(rest.len());
    let word = rest[..end].to_ascii_uppercase();
    matches!(
        word.as_str(),
        "COPY"
            | "INCLUDE"
            | "DEFINE"
            | "UNDEFINE"
            | "IF"
            | "ELSEIF"
            | "ELSE"
            | "ENDIF"
            | "EOF"
            | "FREE"
            | "END-FREE"
            | "TITLE"
            | "EJECT"
            | "SPACE"
            | "SET"
            | "RESTORE"
            | "CHARCOUNT"
            | "OVERLOAD"
    )
    .then(|| (word, rest[end..].trim().to_owned()))
}
/// The operand ends at the first blank outside quotes. The rest is a comment.
fn operand(rest: &str) -> &str {
    let mut quote = None;
    for (i, c) in rest.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => (),
            None if c == '\'' || c == '"' => quote = Some(c),
            None if c.is_whitespace() => return &rest[..i],
            None => (),
        }
    }
    rest
}

/// The named table sections are data records. Do not apply RPG tokenization
/// or conditional compilation to them.
fn translation_error(line: &str, section: &str, files: &mut bool) -> bool {
    let bad_pairs = |s: &str| {
        s.is_empty() || !s.len().is_multiple_of(4) || !s.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let prefix = line.get(..10).unwrap_or("");
    let content = line
        .get(10..)
        .unwrap_or("")
        .split_whitespace()
        .next()
        .unwrap_or("");
    match section {
        "**ALTSEQ" => !prefix.eq_ignore_ascii_case("ALTSEQ    ") || bad_pairs(content),
        "**FTRANS" if line.to_ascii_uppercase().starts_with("*EQUATE") => {
            if !prefix.eq_ignore_ascii_case("*EQUATE   ") {
                return true;
            }
            if *files {
                *files = content.ends_with(',');
                content
                    .trim_end_matches(',')
                    .split(',')
                    .any(|name| name.is_empty() || name.len() > 10)
            } else {
                bad_pairs(content)
            }
        }
        "**FTRANS" => !prefix.ends_with("  ") || prefix.trim().is_empty() || bad_pairs(content),
        _ => false,
    }
}

impl Expander<'_> {
    fn condition(&mut self, text: &str, at: (usize, usize)) -> bool {
        let text = text.to_uppercase();
        let (negated, rest) = match text.strip_prefix("NOT ") {
            Some(rest) => (true, rest.trim_start()),
            None => (false, text.as_str()),
        };
        let name = rest
            .strip_prefix("DEFINED")
            .and_then(|s| s.trim_start().strip_prefix('('))
            .and_then(|s| s.split_once(')'))
            .map(|(name, _)| name.trim());
        let Some(name) = name else {
            let at = self.out.position(at, 1);
            self.out
                .problems
                .push((format!("Unsupported condition {text}."), at));
            return false;
        };
        let known = self.defined.contains(name) || name == "*ILERPG";
        if !known && name.starts_with('*') {
            let at = self.out.position(at, 1);
            self.out.undecided.push((name.to_owned(), at));
        }
        known != negated
    }
    fn file(
        &mut self,
        file: &str,
        text: &str,
        parent: Option<(usize, usize)>,
        request: Option<Directive>,
        depth: usize,
    ) {
        let me = self.out.inclusions.len();
        self.out.inclusions.push(Inclusion {
            file: file.into(),
            parent,
        });
        self.out.requests.push(request);
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let full = text
            .lines()
            .next()
            .is_some_and(|l| l.trim().eq_ignore_ascii_case("**free"));
        // Each entry: (branch active, some branch already taken, enclosing active, line).
        let mut stack: Vec<(bool, bool, bool, usize)> = vec![];
        let mut data = String::new();
        let mut equate_files = true;
        for (i, raw) in text.lines().enumerate() {
            let at = (me, i + 1);
            let raw = raw.trim_end_matches(['\r', '\u{1a}']);
            if full && i == 0 {
                continue;
            }
            // Compile-time data ends the program source.
            if raw.starts_with("**") {
                data = raw
                    .split_whitespace()
                    .next()
                    .unwrap_or("**")
                    .to_ascii_uppercase();
                equate_files = true;
                continue;
            }
            if !data.is_empty() {
                if !raw.trim().is_empty() && translation_error(raw, &data, &mut equate_files) {
                    let pos = self.out.position(at, 1);
                    self.out
                        .problems
                        .push((format!("Invalid {data} translation record."), pos));
                }
                continue;
            }
            let active = stack.last().is_none_or(|s| s.0);
            if !full && raw.chars().nth(6) == Some('*') {
                continue;
            }
            if let Some((word, rest)) = directive(raw, full) {
                match word.as_str() {
                    "IF" => {
                        let yes = active && self.condition(&rest, at);
                        stack.push((yes, yes, active, i + 1));
                    }
                    "ELSEIF" | "ELSE" => {
                        let Some((_, taken, outer, line)) = stack.pop() else {
                            let at = self.out.position(at, 1);
                            self.out
                                .problems
                                .push((format!("/{word} has no matching /IF."), at));
                            continue;
                        };
                        let yes = outer && !taken && (word == "ELSE" || self.condition(&rest, at));
                        stack.push((yes, taken || yes, outer, line));
                    }
                    "ENDIF" => {
                        if stack.pop().is_none() {
                            let at = self.out.position(at, 1);
                            self.out
                                .problems
                                .push(("/ENDIF has no matching /IF.".into(), at));
                        }
                    }
                    _ if !active => (),
                    "EOF" => {
                        // The rest of this file is ignored, including open /IF groups.
                        stack.clear();
                        break;
                    }
                    "OVERLOAD" | "CHARCOUNT" => {
                        let option = operand(&rest).to_ascii_uppercase();
                        if !matches!(
                            (word.as_str(), option.as_str()),
                            ("OVERLOAD", "DETAIL" | "NODETAIL")
                                | ("CHARCOUNT", "NATURAL" | "STDCHARSIZE")
                        ) {
                            let pos = self.out.position(at, if full { 1 } else { 7 });
                            self.out
                                .problems
                                .push((format!("Invalid /{word} operand."), pos));
                        }
                    }
                    "DEFINE" => {
                        self.defined.insert(operand(&rest).to_uppercase());
                    }
                    "UNDEFINE" => {
                        self.defined.remove(&operand(&rest).to_uppercase());
                    }
                    "COPY" | "INCLUDE" => {
                        let name = operand(&rest);
                        let kind = if word == "COPY" {
                            Directive::Copy
                        } else {
                            Directive::Include
                        };
                        let column = if full {
                            raw.chars().take_while(|c| c.is_whitespace()).count() + 1
                        } else {
                            7
                        };
                        let position = self.out.position(at, column);
                        let resolved = if depth >= DEPTH {
                            None
                        } else {
                            (self.resolve)(name, file)
                        };
                        self.out.copy_trace.push(super::CopyRequest {
                            directive: if kind == Directive::Copy {
                                "COPY"
                            } else {
                                "INCLUDE"
                            },
                            operand: name.to_owned(),
                            resolved: resolved.as_ref().map(|c| c.file.clone()),
                            at: position.clone(),
                        });
                        if depth >= DEPTH {
                            let at = self.out.position(at, 1);
                            self.out.problems.push((
                                format!("Copy nesting exceeds {DEPTH} levels at {name}."),
                                at,
                            ));
                        } else if let Some(copy) = resolved {
                            let path = name.trim_matches(['\'', '"']);
                            if path.contains('/') && !path.starts_with('/') && !path.contains(',') {
                                let position = self.out.position(at, if full { 1 } else { 7 });
                                self.out.relative_paths.push((path.to_owned(), position));
                            }
                            self.file(&copy.file, &copy.text, Some(at), Some(kind), depth + 1);
                        } else {
                            self.out.missing.push((name.to_owned(), position));
                        }
                    }
                    _ => (),
                }
                continue;
            }
            if !active || raw.trim().is_empty() {
                continue;
            }
            // Free-form text starts in column 8, so a slash in column 7 is always a directive.
            if !full && raw.chars().nth(6) == Some('/') {
                let word: String = raw
                    .chars()
                    .skip(6)
                    .take_while(|c| !c.is_whitespace())
                    .collect();
                let upper = word.to_uppercase();
                let sql = upper.starts_with("/EXEC") || upper.starts_with("/END-EXEC");
                if !sql && upper.chars().nth(1).is_some_and(char::is_alphabetic) {
                    let at = self.out.position(at, 7);
                    self.out.unknown.push((word, at));
                    continue;
                }
            }
            if self.budget == 0 {
                if self.out.problems.last().is_none_or(|p| p.0 != LIMIT) {
                    let at = self.out.position(at, 1);
                    self.out.problems.push((LIMIT.into(), at));
                }
                return;
            }
            self.budget -= 1;
            let card = if full {
                Card::Free
            } else {
                Card::Spec(
                    raw.chars()
                        .nth(5)
                        .filter(|c| !c.is_whitespace())
                        .map_or(' ', |c| c.to_ascii_uppercase()),
                )
            };
            self.out.lines.push(Line {
                at,
                card,
                text: raw.into(),
            });
        }
        for (.., line) in stack {
            let at = self.out.position((me, line), 1);
            self.out
                .problems
                .push(("/IF has no matching /ENDIF in this file.".into(), at));
        }
    }
}
const LIMIT: &str = "Expanded source exceeds 1,000,000 lines.";
