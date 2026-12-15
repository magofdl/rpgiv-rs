//! Explicit RPG/400 dialect. Lower supported cards to the same free-form parser
//! used for the target, retaining original line numbers for execution.
use super::{Map, Program, Res, parse};

#[derive(Default)]
struct Draft {
    files: Vec<(usize, String)>,
    fields: Vec<(usize, String)>,
    code: Vec<(usize, String)>,
    lists: Map<String, Vec<String>>,
    active: Option<String>,
    ends: Vec<&'static str>,
}

fn name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn indicator(s: &str) -> Res<String> {
    if s == "LR" || (s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()) && s != "00") {
        Ok(format!("*in{s}"))
    } else {
        Err(format!("unsupported indicator {s}"))
    }
}

fn operand(s: &str) -> bool {
    let n = s.strip_prefix('-').unwrap_or(s);
    name(s)
        || (s.len() >= 2
            && s.starts_with('\'')
            && s.ends_with('\'')
            && !s[1..s.len() - 1].replace("''", "").contains('\''))
        || (n.bytes().any(|b| b.is_ascii_digit())
            && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && n.matches('.').count() <= 1)
        || matches!(
            s,
            "*ON" | "*OFF" | "*HIVAL" | "*LOVAL" | "*BLANKS" | "*ZERO" | "*ZEROS"
        )
        || s.strip_prefix("*IN").is_some_and(|i| indicator(i).is_ok())
}

impl Draft {
    fn card(&mut self, line: usize, raw: &str) -> Res<()> {
        if raw.trim().is_empty() || raw.as_bytes().get(6) == Some(&b'*') {
            return Ok(());
        }
        if !raw.is_ascii() || raw.contains('\t') || raw.len() > 80 {
            return Err("expected ASCII columns 1-80 without tabs".into());
        }
        let padded = format!("{raw:<80}");
        let col = |i: usize, j: usize| padded[i - 1..j].trim();
        let spec = col(6, 6).to_ascii_uppercase();
        if spec == "F" {
            let file = col(7, 14);
            if !name(file)
                || !col(16, 19).eq_ignore_ascii_case("F  E")
                || !col(20, 30).is_empty()
                || !col(32, 39).is_empty()
                || !col(40, 46).eq_ignore_ascii_case("DISK")
                || !col(47, 74).is_empty()
            {
                return Err(
                    "expected externally described full-procedural DISK file (WORKSTN unsupported)"
                        .into(),
                );
            }
            let usage = match col(15, 15).to_ascii_uppercase().as_str() {
                "U" => "*update",
                "I" => "*input",
                _ => return Err("unsupported file usage".into()),
            };
            let key = match col(31, 31).to_ascii_uppercase().as_str() {
                "K" => " keyed",
                "" => "",
                _ => return Err("unsupported file access".into()),
            };
            self.files
                .push((line, format!("dcl-f {file}{key} usage({usage});")));
            return Ok(());
        }
        if spec != "C" || !col(7, 8).is_empty() {
            return Err(format!("unsupported specification or control level {spec}"));
        }
        let (a, op, b, r) = (
            col(18, 27),
            col(28, 32).to_ascii_uppercase(),
            col(33, 42),
            col(43, 48),
        );
        let op = op.as_str();
        let (len, scale, ext) = (col(49, 51), col(52, 52), col(53, 53));
        let flags = [col(54, 55), col(56, 57), col(58, 59)];
        let mut guards = vec![];
        for i in [9, 12, 15] {
            if !col(i, i + 2).is_empty() {
                let negate = match col(i, i).to_ascii_uppercase().as_str() {
                    "N" => "not ",
                    "" => "",
                    _ => return Err("invalid guard".into()),
                };
                guards.push(format!("{negate}{}", indicator(col(i + 1, i + 2))?));
            }
        }
        if !guards.is_empty()
            && matches!(
                op,
                "KLIST" | "KFLD" | "BEGSR" | "ENDSR" | "ELSE" | "END" | "ENDIF" | "ENDDO"
            )
        {
            return Err("unsupported guarded block or definition".into());
        }
        if !(ext.is_empty() || op == "CHAIN" && ext.eq_ignore_ascii_case("N")) {
            return Err(format!("unsupported extender {ext} on {op}"));
        }
        if !col(54, 59).is_empty()
            && !matches!(
                op,
                "SETON" | "SETOF" | "READ" | "READP" | "READE" | "CHAIN" | "SETLL" | "SETGT"
            )
        {
            return Err(format!("unsupported result indicators on {op}"));
        }
        if matches!(op, "MOVE" | "MOVEL") {
            // Equal-width literal moves overwrite every byte, unlike partial moves.
            if !a.is_empty()
                || !name(r)
                || !scale.is_empty()
                || !operand(b)
                || !b.starts_with('\'')
                || !len.bytes().all(|v| v.is_ascii_digit())
                || len.parse::<usize>().ok() != Some(b[1..b.len() - 1].replace("''", "'").len())
            {
                return Err("MOVE requires a literal matching the declared CHAR width".into());
            }
            self.fields.push((line, format!("dcl-s {r} char({len});")));
        } else if !col(49, 52).is_empty() {
            if !matches!(op, "Z-ADD" | "ADD" | "SUB" | "MULT" | "DIV")
                || !name(r)
                || !len.bytes().all(|b| b.is_ascii_digit())
                || !matches!(len.parse::<usize>(), Ok(1..=15))
                || !matches!(scale.parse::<usize>(), Ok(0..=9))
            {
                return Err("unsupported result definition".into());
            }
            self.fields
                .push((line, format!("dcl-s {r} packed({len}:{scale});")));
        }
        if op != "KFLD" {
            self.active = None
        }
        let empty = a.is_empty() && b.is_empty() && r.is_empty();
        let stmt = match op {
            "KLIST" if name(a) && b.is_empty() && r.is_empty() => {
                let key = a.to_ascii_uppercase();
                if self.lists.insert(key.clone(), vec![]).is_some() {
                    return Err("duplicate KLIST".into());
                }
                self.active = Some(key);
                return Ok(());
            }
            "KFLD" if a.is_empty() && b.is_empty() && name(r) => {
                let key = self.active.as_ref().ok_or("orphan KFLD")?;
                let list = self.lists.get_mut(key).unwrap();
                if list.len() >= 16 {
                    return Err("key field limit".into());
                }
                list.push(r.into());
                return Ok(());
            }
            "SETON" | "SETOF" if empty && !col(54, 59).is_empty() => {
                let value = if op == "SETON" { "*on" } else { "*off" };
                let mut assignments = vec![];
                for f in flags.into_iter().filter(|s| !s.is_empty()) {
                    assignments.push(format!("{} = {value};", indicator(f)?));
                }
                assignments.join(" ")
            }
            "END" | "ENDDO" | "ENDIF" if empty => {
                let end = self.ends.pop().ok_or("unmatched END")?;
                if op != "END" && op != end {
                    return Err("mismatched END".into());
                }
                format!("{end};")
            }
            _ if ["IF", "DOW", "DOU"].iter().any(|p| op.starts_with(p))
                && operand(a)
                && operand(b)
                && r.is_empty() =>
            {
                if !guards.is_empty() {
                    return Err("guarded block unsupported".into());
                }
                let (kind, test) = op.split_at(op.len() - 2);
                if !matches!(kind, "IF" | "DOW" | "DOU") {
                    return Err(format!("unsupported comparison {op}"));
                }
                let cmp = match test {
                    "EQ" => "=",
                    "NE" => "<>",
                    "GT" => ">",
                    "GE" => ">=",
                    "LT" => "<",
                    "LE" => "<=",
                    _ => return Err(format!("unsupported comparison {op}")),
                };
                self.ends.push(if kind == "IF" { "ENDIF" } else { "ENDDO" });
                format!("{kind} {a} {cmp} {b};")
            }
            "READ" | "READP" | "READE" | "CHAIN" | "SETLL" | "SETGT"
                if name(b) && r.is_empty() && (a.is_empty() || operand(a)) =>
            {
                let op = if ext.is_empty() { op } else { "CHAIN(N)" };
                // Share the checked RPG IV lowering for HI, LO and EQ indicators.
                let list = self.lists.get(&a.to_ascii_uppercase());
                let factor = if list.is_some() { "KEYLIST" } else { a };
                let card = format!("     C     {factor:14}{op:10}{b:35}{}", &padded[53..59]);
                let mut text = crate::fixed::normalize(&card, &mut false)?;
                if flags[1].is_empty() {
                    text = text.replace(" and not %error;", ";");
                }
                if let Some(keys) = list {
                    if keys.is_empty() {
                        return Err("empty KLIST".into());
                    }
                    text = text.replacen("KEYLIST", &format!("({})", keys.join(":")), 1);
                }
                text
            }
            "MOVE" | "MOVEL" | "Z-ADD" if a.is_empty() && operand(b) && name(r) => {
                format!("{r} = {b};")
            }
            "ADD" | "SUB" | "MULT" | "DIV"
                if (a.is_empty() || operand(a)) && operand(b) && name(r) =>
            {
                let lhs = if a.is_empty() { r } else { a };
                let sign = match op {
                    "ADD" => "+",
                    "SUB" => "-",
                    "MULT" => "*",
                    _ => "/",
                };
                format!("{r} = {lhs} {sign} {b};")
            }
            "UPDAT" if a.is_empty() && name(b) && r.is_empty() => format!("update {b};"),
            "DSPLY" if operand(a) && b.is_empty() && r.is_empty() => format!("dsply {a};"),
            "EXSR" if a.is_empty() && name(b) && r.is_empty() => format!("exsr {b};"),
            "BEGSR" if name(a) && b.is_empty() && r.is_empty() => format!("begsr {a};"),
            "RETRN" if empty => "return;".into(),
            "ELSE" | "ENDSR" | "LEAVE" | "ITER" if empty => format!("{op};"),
            _ => return Err(format!("unsupported operation or operands {op}")),
        };
        let stmt = if guards.is_empty() {
            stmt
        } else {
            format!("if {}; {stmt} endif;", guards.join(" and "))
        };
        self.code.push((line, stmt));
        Ok(())
    }
}

fn lower(src: &str) -> Res<(String, Program)> {
    if src.len() > 1_000_000 {
        return Err("RPG III source limit".into());
    }
    let mut draft = Draft::default();
    for (i, raw) in src.lines().enumerate() {
        draft
            .card(i + 1, raw)
            .map_err(|e| format!("RPG III line {}: {e}", i + 1))?;
    }
    if draft.lists.values().any(Vec::is_empty) {
        return Err("empty KLIST".into());
    }
    let mut out = String::from("**free\n");
    let mut lines = vec![0, 0];
    for (line, s) in draft
        .files
        .into_iter()
        .chain(draft.fields)
        .chain(draft.code)
    {
        out.push_str(&s);
        out.push('\n');
        lines.push(line);
        if out.len() > 1_000_000 {
            return Err("expanded RPG III source limit".into());
        }
    }
    let mut program = parse(&out).map_err(|e| format!("generated free-form source: {e}"))?;
    for statement in &mut program.body {
        statement.line = lines[statement.line];
    }
    Ok((out, program))
}

/// Generate a reviewable free-form draft for the supported RPG/400 subset.
pub fn convert_rpg3(src: &str) -> Res<String> {
    lower(src).map(|(s, _)| s)
}

/// Interpret RPG/400 cards, retaining source line numbers for runtime errors.
pub fn parse_rpg3(src: &str) -> Res<Program> {
    lower(src).map(|(_, p)| p)
}
