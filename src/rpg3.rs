//! Explicit RPG/400 dialect. Lower supported cards to the same free-form parser
//! used for the target, retaining original line numbers for execution.
use super::{Map, Program, Res, parse};

#[derive(Default)]
struct Draft {
    structure: Option<Structure>,
    arrays: Option<CompileData>,
    initial: Vec<(usize, String)>,
    data: bool,
    primary: Option<(usize, String, bool)>,
    record: Option<(String, String)>,
    output_format: Option<String>,
    detail: Vec<(usize, String)>,
    station: bool,
    header: bool,
    condition: bool,
    aliases: Map<String, String>,
    used: std::collections::BTreeSet<String>,
    has_station: bool,
    files: Vec<(usize, String)>,
    fields: Vec<(usize, String)>,
    code: Vec<(usize, String)>,
    lists: Map<String, Vec<String>>,
    active: Option<String>,
    ends: Vec<&'static str>,
}

struct Structure {
    name: String,
    line: usize,
    len: Option<usize>,
    end: usize,
    fields: Vec<(usize, String)>,
}
struct CompileData {
    fields: Vec<(String, usize)>,
    per_line: usize,
    count: usize,
    loaded: usize,
}

impl CompileData {
    fn load(&mut self, line: usize, raw: &str, initial: &mut Vec<(usize, String)>) -> Res<()> {
        let stride: usize = self.fields.iter().map(|(_, w)| w).sum();
        let entries = self.per_line.min(self.count - self.loaded);
        let len = entries * stride;
        if entries == 0
            || !raw.is_ascii()
            || raw.contains('\t')
            || raw.get(len..).is_some_and(|s| !s.trim().is_empty())
        {
            return Err("invalid compile-time character data".into());
        }
        let text = format!("{raw:<len$}");
        let mut pos = 0;
        for _ in 0..entries {
            self.loaded += 1;
            for (k, width) in &self.fields {
                let literal = text[pos..pos + width].replace('\'', "''");
                initial.push((line, format!("{k}({})='{literal}';", self.loaded)));
                pos += width;
            }
        }
        Ok(())
    }
}
fn name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn indicator(s: &str) -> Res<String> {
    if super::indicator(&format!("*IN{s}")) {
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
            "*ON" | "*OFF" | "*HIVAL" | "*LOVAL" | "*BLANK" | "*BLANKS" | "*ZERO" | "*ZEROS"
        )
        || s.strip_prefix("*IN").is_some_and(|i| indicator(i).is_ok())
}

impl Draft {
    // Count source columns as characters before parsing. Never rewrite a literal.
    fn columns(&mut self, raw: &str) -> Res<String> {
        if raw.contains('\t') || raw.chars().count() > 80 {
            return Err("expected columns 1-80 without tabs".into());
        }
        let mut chars: Vec<char> = raw.chars().collect();
        chars.resize(80, ' ');
        let ranges: &[(usize, usize)] = match chars[5].to_ascii_uppercase() {
            'C' => {
                chars[59..].fill(' ');
                &[(17, 27), (32, 42), (42, 48)]
            }
            'F' if chars[52] == 'K'
                && chars[53..59].iter().collect::<String>().trim() == "INFDS" =>
            {
                &[(59, 67)]
            }
            'F' if chars[52] == 'K' => &[(46, 52)],
            'I' if chars[16] == 'E' => &[(6, 14)],
            'I' => &[(6, 14), (52, 58)],
            'E' => {
                chars[57..].fill(' ');
                &[(26, 32), (45, 51)]
            }

            _ => &[],
        };
        for &(start, end) in ranges {
            let token: String = chars[start..end].iter().collect();
            let k = token.trim();
            if name(k) {
                let id = k.to_ascii_uppercase();
                if id.starts_with("Q_") && self.aliases.values().any(|n| n == &id) {
                    return Err("identifier collides with local alias".into());
                }
                self.used.insert(id);
            } else if k
                .chars()
                .any(|c| !c.is_ascii() || matches!(c, '#' | '@' | '$'))
                && k.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '#' | '@' | '$' | '_'))
            {
                let id = k.to_uppercase();
                let next = self.aliases.len();
                if next >= 9999 {
                    return Err("alias limit".into());
                }
                let alias = self
                    .aliases
                    .entry(id)
                    .or_insert_with(|| format!("Q_{next:04}"));
                if self.used.contains(alias) {
                    return Err("identifier collides with local alias".into());
                }
                chars[start..end].fill(' ');
                for (dest, c) in chars[start..end].iter_mut().zip(alias.chars()) {
                    *dest = c
                }
            }
        }
        if !chars.iter().all(char::is_ascii) {
            return Err("unsupported non-ASCII literal or external name".into());
        }
        Ok(chars.into_iter().collect())
    }
    fn finish_structure(&mut self) -> Res<()> {
        if let Some(st) = self.structure.take() {
            let len = st.len.unwrap_or(st.end);
            if len == 0 || st.end > len || st.fields.is_empty() {
                return Err("invalid positional structure".into());
            }
            self.fields
                .push((st.line, format!("dcl-ds {} len({len});", st.name)));
            self.fields.extend(st.fields);
            self.fields.push((st.line, "end-ds;".into()));
        }
        Ok(())
    }
    fn card(&mut self, line: usize, raw: &str) -> Res<()> {
        if self.data {
            return self
                .arrays
                .as_mut()
                .ok_or("missing compile-time array")?
                .load(line, raw, &mut self.initial);
        }
        if raw.starts_with("**") {
            if self.arrays.is_none() {
                return Err("missing compile-time array".into());
            }
            self.data = true;
            return Ok(());
        }
        if raw.trim().is_empty() || raw.as_bytes().get(6) == Some(&b'*') {
            return Ok(());
        }
        if let Some(directive) = raw.get(6..).and_then(|s| s.split_whitespace().next())
            && raw.as_bytes().get(6) == Some(&b'/')
            && (directive.eq_ignore_ascii_case("/TITLE")
                || raw[6..].trim().eq_ignore_ascii_case("/EJECT"))
        {
            return Ok(());
        }
        let padded = self.columns(raw)?;
        let col = |i: usize, j: usize| padded[i - 1..j].trim();
        let spec = col(6, 6).to_ascii_uppercase();
        if spec == "E"
            && self.arrays.is_none()
            && col(7, 26).is_empty()
            && name(col(27, 32))
            && col(43, 45).is_empty()
            && col(55, 57).is_empty()
        {
            let number = |s: &str, limit| {
                s.parse::<usize>()
                    .ok()
                    .filter(|n| (1..=limit).contains(n))
                    .ok_or("bad array dimension")
            };
            let count = number(col(36, 39), 9999)?;
            let per_line = number(col(33, 35), 999)?;
            let mut fields = vec![(col(27, 32).to_owned(), number(col(40, 42), 256)?)];
            if !col(46, 54).is_empty() {
                if !name(col(46, 51)) {
                    return Err("invalid alternate array".into());
                }
                fields.push((col(46, 51).to_owned(), number(col(52, 54), 256)?));
            }
            if fields.iter().map(|(_, n)| n).sum::<usize>() * per_line > 256 {
                return Err("compile-time record width limit".into());
            }
            for (k, w) in &fields {
                self.fields
                    .push((line, format!("dcl-s {k} char({w}) dim({count});")));
            }
            self.arrays = Some(CompileData {
                fields,
                per_line,
                count,
                loaded: 0,
            });
            return Ok(());
        }
        if spec == "I"
            && col(7, 43).is_empty()
            && name(col(53, 58))
            && col(59, 74).is_empty()
            && let Some(st) = &mut self.structure
        {
            let start = col(44, 47)
                .parse::<usize>()
                .map_err(|_| "invalid field start")?;
            let end = col(48, 51)
                .parse::<usize>()
                .map_err(|_| "invalid field end")?;
            if start == 0 || start > end {
                return Err("invalid field range".into());
            }
            let width = end + 1 - start;
            let ty = if col(52, 52).is_empty() {
                format!("char({width})")
            } else {
                let d = col(52, 52).parse::<usize>().map_err(|_| "invalid scale")?;
                if d > width || width > 63 {
                    return Err("invalid positional decimal".into());
                }
                format!("zoned({width}:{d})")
            };
            st.end = st.end.max(end);
            st.fields
                .push((line, format!("{} {ty} pos({start});", col(53, 58))));
            return Ok(());
        }
        self.finish_structure()?;
        if spec == "I"
            && (col(7, 14).is_empty() || name(col(7, 14)))
            && col(15, 18).is_empty()
            && col(19, 20) == "DS"
            && col(21, 47).is_empty()
            && col(52, 74).is_empty()
        {
            let len = if col(48, 51).is_empty() {
                None
            } else {
                Some(
                    col(48, 51)
                        .parse::<usize>()
                        .map_err(|_| "invalid structure length")?,
                )
            };
            let id = if col(7, 14).is_empty() {
                format!("UnnamedDS{line}")
            } else {
                col(7, 14).to_owned()
            };
            self.structure = Some(Structure {
                name: id,
                len,
                line,
                end: 0,
                fields: vec![],
            });
            return Ok(());
        }
        if spec == "H"
            && !self.header
            && self.files.is_empty()
            && self.code.is_empty()
            && col(7, 18).is_empty()
            && col(20, 74).is_empty()
            && matches!(col(19, 19), "" | "Y" | "M" | "D")
        {
            self.header = true;
            if !col(19, 19).is_empty() {
                self.files.push((
                    line,
                    format!(
                        "// RPG/400 user date order {} (UDATE fields unsupported)",
                        col(19, 19)
                    ),
                ));
            }
            return Ok(());
        }
        if spec == "I"
            && name(col(7, 14))
            && col(15, 16).is_empty()
            && col(17, 20) == "E DS"
            && name(col(21, 30))
            && col(31, 74).is_empty()
        {
            self.fields.push((
                line,
                format!("dcl-ds {} extname('{}'); end-ds;", col(7, 14), col(21, 30)),
            ));
            return Ok(());
        }
        if spec == "I"
            && self.primary.is_some()
            && self.record.is_none()
            && name(col(7, 14))
            && col(15, 18).is_empty()
            && col(21, 74).is_empty()
            && col(19, 20) != "LR"
        {
            self.record = Some((col(7, 14).to_ascii_uppercase(), indicator(col(19, 20))?));
            return Ok(());
        }
        if spec == "O"
            && matches!(self.primary, Some((_, _, true)))
            && name(col(7, 14))
            && col(15, 15) == "D"
            && col(16, 22).is_empty()
            && col(26, 74).is_empty()
        {
            let fmt = col(7, 14);
            if self
                .output_format
                .replace(fmt.to_ascii_uppercase())
                .is_some()
                || self
                    .record
                    .as_ref()
                    .is_some_and(|(k, _)| !k.eq_ignore_ascii_case(fmt))
            {
                return Err("expected one primary detail format".into());
            }
            let mut stmt = format!("update {fmt};");
            if !col(23, 25).is_empty() {
                let neg = match col(23, 23) {
                    "" => "",
                    "N" => "not ",
                    _ => return Err("bad detail indicator".into()),
                };
                stmt = format!("if {neg}{}; {stmt} endif;", indicator(col(24, 25))?);
            }
            self.detail.push((line, stmt));
            return Ok(());
        }
        if spec == "F" {
            if col(7, 52).is_empty()
                && col(53, 53) == "K"
                && col(54, 59).eq_ignore_ascii_case("INFDS")
                && name(col(60, 67))
                && col(68, 74).is_empty()
            {
                let (_, stmt) = self
                    .files
                    .last_mut()
                    .filter(|(_, s)| s.starts_with("dcl-f ") && !s.contains(" infds("))
                    .ok_or("missing file or duplicate INFDS")?;
                stmt.pop();
                stmt.push_str(&format!(" infds({});", col(60, 67)));
                return Ok(());
            }
            if self.station
                && col(7, 46).is_empty()
                && name(col(47, 52))
                && col(53, 53) == "K"
                && col(54, 59).eq_ignore_ascii_case("SFILE")
                && name(col(60, 67))
                && col(68, 74).is_empty()
            {
                let (_, stmt) = self.files.last_mut().unwrap();
                stmt.pop();
                stmt.push_str(&format!(" sfile({}:{});", col(60, 67), col(47, 52)));
                return Ok(());
            }
            self.station = false;
            let file = col(7, 14);
            if name(file)
                && col(15, 19).eq_ignore_ascii_case("CF  E")
                && col(20, 39).is_empty()
                && col(40, 46).eq_ignore_ascii_case("WORKSTN")
                && col(47, 74).is_empty()
            {
                self.files.push((line, format!("dcl-f {file} workstn;")));
                self.station = true;
                self.has_station = true;
                return Ok(());
            }
            let primary = col(16, 19).eq_ignore_ascii_case("P  E");
            if !name(file)
                || !(primary || col(16, 19).eq_ignore_ascii_case("F  E"))
                || !col(20, 30).is_empty()
                || !col(32, 39).is_empty()
                || !col(40, 46).eq_ignore_ascii_case("DISK")
                || !col(47, 65).is_empty()
                || !matches!(col(66, 66), "" | "A")
                || !col(67, 74).is_empty()
            {
                return Err("expected externally described DISK or combined WORKSTN file".into());
            }
            let usage = match col(15, 15).to_ascii_uppercase().as_str() {
                "U" => "*update",
                "I" => "*input",
                _ => return Err("unsupported file usage".into()),
            };
            let add = if col(66, 66) == "A" { ":*output" } else { "" };
            let key = match col(31, 31).to_ascii_uppercase().as_str() {
                "K" => " keyed",
                "" => "",
                _ => return Err("unsupported file access".into()),
            };
            if primary
                && self
                    .primary
                    .replace((line, file.into(), usage == "*update"))
                    .is_some()
            {
                return Err("multiple primary files unsupported".into());
            }
            self.files
                .push((line, format!("dcl-f {file}{key} usage({usage}{add});")));
            return Ok(());
        }
        self.station = false;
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
        if matches!(op, "EXFMT" | "READC") && !self.has_station {
            return Err("missing WORKSTN file".into());
        }
        if matches!(op, "SETLL" | "SETGT" | "READE" | "READ" | "READP" | "CHAIN")
            && self
                .primary
                .as_ref()
                .is_some_and(|(_, file, _)| file.eq_ignore_ascii_case(b))
        {
            return Err("explicit access to cycle primary file".into());
        }
        let continuing = std::mem::take(&mut self.condition);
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
                "SETON"
                    | "SETOF"
                    | "READC"
                    | "READ"
                    | "READP"
                    | "READE"
                    | "CHAIN"
                    | "SETLL"
                    | "SETGT"
            )
        {
            return Err(format!("unsupported result indicators on {op}"));
        }
        if matches!(op, "MOVE" | "MOVEL") && !col(49, 52).is_empty() {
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
            _ if ["IF", "DOW", "DOU", "AND", "OR"]
                .iter()
                .any(|p| op.starts_with(p))
                && operand(a)
                && operand(b)
                && r.is_empty() =>
            {
                if !guards.is_empty() {
                    return Err("guarded block unsupported".into());
                }
                let (kind, test) = op.split_at(op.len() - 2);
                if !matches!(kind, "IF" | "DOW" | "DOU" | "AND" | "OR") {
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
                self.condition = true;
                if matches!(kind, "AND" | "OR") {
                    if !continuing {
                        return Err("orphan condition continuation".into());
                    }
                    let (_, stmt) = self.code.last_mut().ok_or("missing condition")?;
                    if stmt.len() > 1024 {
                        return Err("condition limit".into());
                    }
                    stmt.pop();
                    stmt.push_str(&format!(" {kind} {a} {cmp} {b};"));
                    return Ok(());
                }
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
            "MOVE" | "MOVEL"
                if a.is_empty()
                    && name(r)
                    && len.is_empty()
                    && (name(b) || (operand(b) && b.starts_with('\''))) =>
            {
                let width = if name(b) {
                    format!("%size({b})")
                } else {
                    b[1..b.len() - 1].replace("''", "'").len().to_string()
                };
                if op == "MOVEL" {
                    format!(
                        "if {width} < %size({r}); %subst({r}:1:{width})={b}; else; {r}={b}; endif;"
                    )
                } else {
                    format!(
                        "if {width} < %size({r}); %subst({r}:%size({r})-{width}+1:{width})={b}; else; {r}=%subst({b}:{width}-%size({r})+1:%size({r})); endif;"
                    )
                }
            }
            "MOVE" | "MOVEL"
                if len.is_empty()
                    && !matches!(
                        b,
                        "*ON" | "*OFF" | "*BLANK" | "*BLANKS" | "*ZERO" | "*ZEROS"
                    ) =>
            {
                return Err("unsupported move operand".into());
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
            "EXFMT" | "WRITE" if a.is_empty() && name(b) && r.is_empty() => format!("{op} {b};"),
            "READC" if a.is_empty() && name(b) && r.is_empty() && col(54, 57).is_empty() => {
                if flags[2].is_empty() {
                    format!("readc {b};")
                } else {
                    format!("readc {b}; {} = %eof;", indicator(flags[2])?)
                }
            }
            "DELET" if a.is_empty() && name(b) && r.is_empty() => format!("delete {b};"),
            "UNLCK" if a.is_empty() && name(b) && r.is_empty() => format!("unlock {b};"),
            "CLEAR" if a.is_empty() && b.is_empty() && name(r) => format!("clear {r};"),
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
    draft.finish_structure()?;
    if draft.arrays.is_some() && !draft.data {
        return Err("missing compile-time data".into());
    }
    if draft.lists.values().any(Vec::is_empty) {
        return Err("empty KLIST".into());
    }
    let primary = draft
        .primary
        .as_ref()
        .map(|(_, k, _)| k.to_ascii_uppercase());
    if let Some((line, file, _)) = draft.primary {
        let split = draft
            .code
            .iter()
            .position(|(_, s)| s.starts_with("begsr "))
            .unwrap_or(draft.code.len());
        let helpers = draft.code.split_off(split);
        let mut start =
            format!("dow not *inlr; read {file}; if %eof({file}); *inlr = *on; leave; endif;");
        if let Some((_, flag)) = &draft.record {
            start.push_str(&format!(" {flag} = *on;"));
        }
        draft.code.insert(0, (line, start));
        draft.code.extend(draft.detail);
        draft.code.push((line, "enddo;".into()));
        draft.code.extend(helpers);
    }
    let mut out = String::from("**free\n");
    let mut lines = vec![0, 0];
    for (name, alias) in draft.aliases {
        out.push_str(&format!("// Local alias {alias} = {name}\n"));
        lines.push(0);
    }
    for (line, s) in draft
        .files
        .into_iter()
        .chain(draft.fields)
        .chain(draft.initial)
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
    if let Some(fmt) = draft.record.map(|r| r.0).or(draft.output_format) {
        let file = primary.ok_or("missing primary")?;
        program.primary_format = Some((file, fmt));
    }
    for statement in &mut program.body {
        statement.line = lines[statement.line];
    }
    Ok((out, program))
}

/// Expand only the supplied RPG III members before conversion.
pub fn convert_rpg3_with_members(src: &str, members: &super::Row) -> Res<String> {
    convert_rpg3(&super::source::expand_source(src, members, true)?)
}
/// RPG III runtime diagnostics refer to expanded card numbers.
pub fn parse_rpg3_with_members(src: &str, members: &super::Row) -> Res<Program> {
    parse_rpg3(&super::source::expand_source(src, members, true)?)
}

/// Generate a reviewable free-form draft for the supported RPG/400 subset.
pub fn convert_rpg3(src: &str) -> Res<String> {
    lower(src).map(|(s, _)| s)
}

/// Interpret RPG/400 cards, retaining source line numbers for runtime errors.
pub fn parse_rpg3(src: &str) -> Res<Program> {
    lower(src).map(|(_, p)| p)
}

/// Offline inventory. No identifiers, source snippets, paths or literal values.
#[derive(serde::Serialize)]
pub struct Inspection {
    pub parses: bool,
    pub lines: usize,
    pub external_files: usize,
    pub call_sites: usize,
    pub first_rejected_card: Option<usize>,
    pub rejected_cards: Map<&'static str, usize>,
}

/// Count card-level obstacles independently of the full parse. A rejected
/// declaration can cause cascading errors. Only the full parser links blocks.
pub fn inspect_rpg3(src: &str) -> Res<Inspection> {
    if src.len() > 1_000_000 {
        return Err("RPG III source limit".into());
    }
    let mut result = Inspection {
        parses: parse_rpg3(src).is_ok(),
        lines: 0,
        external_files: 0,
        call_sites: 0,
        first_rejected_card: None,
        rejected_cards: Map::new(),
    };
    let mut draft = Draft::default();
    let mut data = false;
    for (i, s) in src.lines().enumerate() {
        result.lines += 1;
        if s.starts_with("**") {
            data = true
        }
        let spec = s.as_bytes().get(5).map(u8::to_ascii_uppercase);
        if !data && s.as_bytes().get(6) != Some(&b'*') {
            if spec == Some(b'F') && s.get(18..19) == Some("E") {
                result.external_files += 1
            }
            if spec == Some(b'C')
                && s.get(27..32)
                    .is_some_and(|op| op.trim().eq_ignore_ascii_case("CALL"))
            {
                result.call_sites += 1
            }
        }
        if draft.card(i + 1, s).is_err() {
            result.first_rejected_card.get_or_insert(i + 1);
            let category = if data {
                "compile_time_data"
            } else {
                match spec {
                    Some(b'H') => "header",
                    Some(b'F') => "file",
                    Some(b'I') => "input_or_structure",
                    Some(b'E') => "extension",
                    Some(b'O') => "output",
                    Some(b'C') => "calculation",
                    _ => "other",
                }
            };
            *result.rejected_cards.entry(category).or_default() += 1;
        }
    }
    Ok(result)
}
