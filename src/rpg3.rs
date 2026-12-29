//! Explicit RPG/400 dialect. Lower supported cards to the same free-form parser
//! used for the target, retaining original line numbers for execution.
use super::{Map, Program, Res, parse};

#[derive(Default)]
struct Draft {
    structure: Option<Structure>,
    date_order: String,
    input_format: Option<String>,
    defs: Map<String, String>,
    areas: Map<String, String>,
    pending: Option<Call>,
    entry_seen: bool,
    guard: String,
    case_open: bool,
    guarded_blocks: std::collections::BTreeSet<usize>,
    likes: Vec<(usize, String)>,
    area_expansion: usize,
    after_div: bool,
    indexed: Map<String, String>,
    arrays: Option<CompileData>,
    initial: Vec<(usize, String)>,
    data: bool,
    secondary: Option<String>,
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

struct Call {
    line: usize,
    target: String,
    error: String,
    before: String,
    after: String,
    args: Vec<String>,
    guard: String,
}
struct Structure {
    occurs: Option<usize>,
    name: String,
    line: usize,
    len: Option<usize>,
    end: usize,
    fields: Vec<(usize, String)>,
}
struct CompileData {
    scale: Option<usize>,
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
                let value = if let Some(scale) = self.scale.filter(|_| k == &self.fields[0].0) {
                    if !literal.bytes().all(|b| b.is_ascii_digit()) {
                        return Err("invalid numeric array data".into());
                    }
                    let (whole, fraction) = literal.split_at(width - scale);
                    if scale == 0 {
                        literal
                    } else {
                        format!("0{whole}.{fraction}")
                    }
                } else {
                    format!("'{literal}'")
                };
                initial.push((line, format!("{k}({})={value};", self.loaded)));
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
        || s.strip_suffix(')')
            .and_then(|v| v.split_once('('))
            .is_some_and(|(k, i)| name(k) && matches!(i.parse::<usize>(), Ok(1..=65535)))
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
            'I' if chars[16] == 'E' => &[(6, 14), (20, 30)],
            'I' => &[(6, 14), (20, 30), (52, 58)],
            'E' => {
                chars[57..].fill(' ');
                &[(26, 32), (45, 51)]
            }

            _ => &[],
        };
        for &(start, end) in ranges {
            let token: String = chars[start..end].iter().collect();
            let text = token.trim();
            if text.starts_with('!') {
                return Err("invalid operand".into());
            }
            let (base, suffix) = if !text.starts_with(char::from(39))
                && text.contains(',')
                && !text.starts_with("*IN,")
            {
                let (base, idx) = text.split_once(',').unwrap();
                (base, Some(idx))
            } else {
                (text, None)
            };
            let k = base;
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
            if let Some(index) = suffix {
                let (index, spacing) = index
                    .split_once(':')
                    .map_or((index, String::new()), |(i, s)| (i, format!(":{s}")));
                if !matches!(index.parse::<usize>(), Ok(1..=65535)) {
                    return Err("invalid array subscript".into());
                }
                let id = self
                    .aliases
                    .get(&base.to_uppercase())
                    .map_or(base, String::as_str);
                if !name(id) {
                    return Err("invalid array".into());
                }
                let marker = format!("!{:05}", self.indexed.len());
                if marker.len() > end - start {
                    return Err("array reference limit".into());
                }
                self.indexed
                    .insert(marker.clone(), format!("{id}({index}){spacing}"));
                chars[start..end].fill(' ');
                for (dest, c) in chars[start..end].iter_mut().zip(marker.chars()) {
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
            if len > 0 && st.fields.is_empty() && st.occurs.is_none() {
                self.fields
                    .push((st.line, format!("dcl-s {} char({len});", st.name)));
                return Ok(());
            }
            if len == 0 || st.end > len || st.fields.is_empty() {
                return Err("invalid positional structure".into());
            }
            self.fields.push((
                st.line,
                format!(
                    "dcl-ds {} len({len}){};",
                    st.name,
                    st.occurs
                        .map(|n| format!(" occurs({n})"))
                        .unwrap_or_default()
                ),
            ));
            self.fields.extend(st.fields);
            self.fields.push((st.line, "end-ds;".into()));
        }
        Ok(())
    }
    fn finish_call(&mut self) -> Res<()> {
        if let Some(call) = self.pending.take() {
            if call.target.is_empty() {
                if call.args.is_empty() {
                    return Err("empty entry PLIST".into());
                }
                for k in call.args {
                    self.initial.push((
                        call.line,
                        format!("r3 input({k}:'ENTRY:{}');", k.to_ascii_uppercase()),
                    ))
                }
            } else {
                let mut stmt = format!(
                    "{} call {}({}); {}",
                    call.before,
                    call.target,
                    call.args.join(":"),
                    call.after
                );
                if !call.error.is_empty() {
                    stmt = handled(stmt, &call.error)?
                }
                if !call.guard.is_empty() {
                    stmt = format!("if {}; {stmt} endif;", call.guard)
                }
                self.code.push((call.line, stmt))
            }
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
        self.indexed.clear();
        let padded = self.columns(raw)?;
        let col = |i: usize, j: usize| padded[i - 1..j].trim();
        let spec = col(6, 6).to_ascii_uppercase();
        if spec != "C" || !col(28, 32).eq_ignore_ascii_case("PARM") {
            self.finish_call()?
        }
        if spec == "I" && name(col(7, 14)) && col(15, 74).is_empty() && self.primary.is_none() {
            self.input_format = Some(col(7, 14).into());
            self.fields
                .push((line, format!("r3 format({});", col(7, 14))));
            return Ok(());
        }
        if spec == "I"
            && col(7, 20).is_empty()
            && name(col(21, 30))
            && col(31, 52).is_empty()
            && name(col(53, 58))
            && col(59, 74).is_empty()
        {
            let fmt = self.input_format.as_ref().ok_or("missing input format")?;
            self.fields.push((
                line,
                format!("r3 rename({fmt}:{}:{});", col(21, 30), col(53, 58)),
            ));
            return Ok(());
        }
        self.input_format = None;
        if spec == "E"
            && self.arrays.is_none()
            && col(7, 26).is_empty()
            && name(col(27, 32))
            && col(43, 43).is_empty()
            && col(45, 45).is_empty()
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
            let scale = if col(44, 44).is_empty() {
                None
            } else {
                Some(
                    col(44, 44)
                        .parse::<usize>()
                        .map_err(|_| "invalid array scale")?,
                )
            };
            if scale.is_some_and(|s| s > fields[0].1 || fields[0].1 > 30) {
                return Err("invalid numeric array".into());
            }
            for (index, (k, w)) in fields.iter().enumerate() {
                let ty = match scale {
                    Some(s) if index == 0 => format!("zoned({w}:{s})"),
                    _ => format!("char({w})"),
                };
                self.fields
                    .push((line, format!("dcl-s {k} {ty} dim({count});")));
            }
            self.arrays = Some(CompileData {
                scale,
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
            && col(21, 43).is_empty()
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
            let occurs = if col(44, 47).is_empty() {
                None
            } else {
                Some(
                    col(44, 47)
                        .parse::<usize>()
                        .map_err(|_| "invalid DS occurrences")?,
                )
            };
            self.structure = Some(Structure {
                occurs,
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
            && col(7, 14).is_empty()
            && matches!(col(15, 15), "" | "1")
            && col(16, 18).is_empty()
            && col(20, 74).is_empty()
            && matches!(col(19, 19), "" | "Y" | "M" | "D")
        {
            self.header = true;
            if col(15, 15) == "1" {
                self.files.push((line, "ctl-opt debug(*yes);".into()));
            }
            self.date_order = col(19, 19).into();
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
            && matches!(col(17, 20), "E DS" | "ESDS")
            && name(col(21, 30))
            && col(31, 74).is_empty()
        {
            self.fields
                .push((line, format!("r3 layout({});", col(7, 14))));
            if col(18, 18) == "S" {
                self.initial
                    .push((line, format!("r3 status({});", col(7, 14))))
            }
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
        if spec == "O" && (col(15, 15).eq_ignore_ascii_case("E") || col(7, 14).is_empty()) {
            let mut card = String::from("     O");
            if name(col(7, 14))
                && col(16, 16).is_empty()
                && col(23, 31).is_empty()
                && col(38, 74).is_empty()
                && (col(32, 37).is_empty() || name(col(32, 37)))
            {
                card += &format!(
                    "{:10}E{:12}{:10}{:>3}{:>3}{:>3}{:>3}",
                    col(7, 14),
                    "",
                    col(32, 37),
                    col(17, 17),
                    col(18, 18),
                    col(19, 20),
                    col(21, 22)
                );
            } else if col(7, 31).is_empty()
                && col(38, 38).is_empty()
                && col(44, 45).is_empty()
                && col(70, 74).is_empty()
            {
                card += &format!(
                    "{:23}{:15}{:1} {:>5} {}",
                    "",
                    col(32, 37),
                    col(39, 39),
                    col(40, 43),
                    col(46, 69)
                );
            } else {
                return Err("unsupported RPG III printer card".into());
            }
            self.code.push((
                line,
                format!("r3 outputcard '{}';", card.replace(char::from(39), "''")),
            ));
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
        if spec == "F"
            && col(7, 52).is_empty()
            && col(53, 53) == "K"
            && col(54, 74).eq_ignore_ascii_case("COMIT")
        {
            let (_, stmt) = self
                .files
                .last_mut()
                .filter(|(_, s)| s.starts_with("dcl-f ") && !s.contains(" commit"))
                .ok_or("missing file or duplicate COMIT")?;
            stmt.pop();
            stmt.push_str(" commit;");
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
                && col(15, 19).eq_ignore_ascii_case("O   F")
                && col(20, 23).is_empty()
                && col(24, 27).parse::<u16>().is_ok()
                && col(28, 39).is_empty()
                && col(40, 46).eq_ignore_ascii_case("PRINTER")
                && col(47, 74).is_empty()
            {
                self.files
                    .push((line, format!("dcl-f {file} printer({});", col(24, 27))));
                return Ok(());
            }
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
            let secondary = col(16, 19).eq_ignore_ascii_case("S  E");
            if secondary && (col(15, 15) != "I" || self.secondary.replace(file.into()).is_some()) {
                return Err("expected one input secondary".into());
            }
            let primary = col(16, 19).eq_ignore_ascii_case("P  E");
            if !name(file)
                || !(secondary || primary || col(16, 19).eq_ignore_ascii_case("F  E"))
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
        if spec != "C"
            || !matches!(
                (col(7, 8), col(28, 32)),
                ("", _) | ("SR", "BEGSR" | "ENDSR") | ("OR" | "AN", _)
            )
        {
            return Err(format!("unsupported specification or control level {spec}"));
        }
        let (a, op, b, r) = (
            col(18, 27),
            col(28, 32).to_ascii_uppercase(),
            col(33, 42),
            col(43, 48),
        );
        let op = op.as_str();
        let resolve = |v: &str| self.indexed.get(v).cloned().unwrap_or_else(|| v.to_owned());
        let (a, b, r) = (resolve(a), resolve(b), resolve(r));
        let (a, b, r) = (a.as_str(), b.as_str(), r.as_str());
        let order = if self.date_order.is_empty() {
            "M"
        } else {
            &self.date_order
        };
        let after_div = std::mem::replace(&mut self.after_div, op == "DIV");
        if matches!(op, "EXFMT" | "READC") && !self.has_station {
            return Err("missing WORKSTN file".into());
        }
        if matches!(
            op,
            "FEOD" | "SETLL" | "SETGT" | "READE" | "READ" | "READP" | "REDPE" | "CHAIN"
        ) && self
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
        let mut guard = guards.join(" and ");
        if !self.guard.is_empty() {
            let logic = match col(7, 8) {
                "OR" => "or",
                "AN" => "and",
                _ => return Err("incomplete indicator continuation".into()),
            };
            if guard.is_empty() || self.guard.len() > 1024 {
                return Err("invalid continued guard".into());
            }
            guard = format!("{} {logic} {guard}", std::mem::take(&mut self.guard));
        } else if matches!(col(7, 8), "OR" | "AN") {
            return Err("orphan guard continuation".into());
        }
        if op.is_empty() && !guard.is_empty() && col(18, 59).is_empty() {
            self.guard = guard;
            return Ok(());
        }
        if !guard.is_empty()
            && matches!(
                op,
                "KLIST"
                    | "KFLD"
                    | "BEGSR"
                    | "ENDSR"
                    | "ELSE"
                    | "ENDIF"
                    | "ENDDO"
                    | "PARM"
                    | "PLIST"
                    | "TAG"
                    | "DEFN"
            )
        {
            return Err("unsupported guarded definition".into());
        }
        if !matches!(
            (op, ext),
            (_, "") | ("CHAIN", "N" | "n") | ("MOVE" | "MOVEL" | "CAT", "P")
        ) {
            return Err(format!("unsupported extender {ext} on {op}"));
        }
        if !col(54, 59).is_empty()
            && !matches!(
                op,
                "SETON"
                    | "SETOF"
                    | "TESTB"
                    | "TESTZ"
                    | "TESTN"
                    | "SHTDN"
                    | "READC"
                    | "READ"
                    | "READP"
                    | "REDPE"
                    | "READE"
                    | "CHAIN"
                    | "SETLL"
                    | "SETGT"
                    | "COMP"
                    | "LOKUP"
                    | "Z-ADD"
                    | "Z-SUB"
                    | "ADD"
                    | "SUB"
                    | "MULT"
                    | "DIV"
                    | "MOVE"
                    | "MOVEL"
                    | "CALL"
                    | "WRITE"
                    | "UNLCK"
                    | "DELET"
                    | "UPDAT"
            )
        {
            return Err(format!("unsupported result indicators on {op}"));
        }
        if matches!(op, "CALL" | "WRITE" | "UNLCK" | "DELET" | "UPDAT")
            && (!flags[0].is_empty() || !flags[2].is_empty())
        {
            return Err("invalid error indicator".into());
        }
        if !col(49, 52).is_empty() {
            let w = len.parse::<usize>().map_err(|_| "invalid result width")?;
            if !name(r) || !(1..=999).contains(&w) {
                return Err("invalid result name or width".into());
            }
            let ty = if scale.is_empty()
                && matches!(
                    op,
                    "MOVE" | "MOVEL" | "MOVEA" | "CAT" | "SUBST" | "PARM" | "DEFN"
                ) {
                if matches!(op, "MOVE" | "MOVEL")
                    && b.starts_with(char::from(39))
                    && operand(b)
                    && b[1..b.len() - 1].replace("''", "'").len() > w
                {
                    return Err("literal exceeds declared width".into());
                }
                format!("char({w})")
            } else if matches!(
                op,
                "Z-ADD"
                    | "Z-SUB"
                    | "ADD"
                    | "SUB"
                    | "MULT"
                    | "DIV"
                    | "DO"
                    | "SQRT"
                    | "MVR"
                    | "XFOOT"
                    | "OCUR"
                    | "TIME"
                    | "MOVE"
                    | "MOVEL"
                    | "PARM"
            ) && w <= 15
                && scale.parse::<usize>().is_ok_and(|d| d <= w)
            {
                format!("packed({w}:{scale})")
            } else {
                return Err("unsupported result definition".into());
            };
            match self.defs.insert(r.to_ascii_uppercase(), ty.clone()) {
                Some(old) if old != ty => return Err("incompatible result definitions".into()),
                None => self.fields.push((line, format!("r3 result {r} {ty};"))),
                _ => (),
            }
        }
        if self.case_open && !op.starts_with("CAS") && op != "END" {
            return Err("expected CAS or END".into());
        }
        if op != "KFLD" {
            self.active = None
        }
        let empty = a.is_empty() && b.is_empty() && r.is_empty();
        let mut stmt = match op {
            "PLIST" | "CALL"
                if r.is_empty()
                    && ((op == "PLIST" && a == "*ENTRY" && b.is_empty())
                        || (op == "CALL"
                            && a.is_empty()
                            && b.starts_with(char::from(39))
                            && operand(b))) =>
            {
                if op == "PLIST" && std::mem::replace(&mut self.entry_seen, true) {
                    return Err("duplicate entry PLIST".into());
                }
                self.pending = Some(Call {
                    line,
                    target: b.into(),
                    error: flags[1].into(),
                    before: String::new(),
                    after: String::new(),
                    args: vec![],
                    guard,
                });
                return Ok(());
            }
            "PARM" if name(r) && (a.is_empty() || name(a)) && (b.is_empty() || operand(b)) => {
                let call = self.pending.as_mut().ok_or("orphan PARM")?;
                if call.args.len() >= 32
                    || call.target.is_empty() && (!a.is_empty() || !b.is_empty())
                {
                    return Err("unsupported parameter list".into());
                }
                if !b.is_empty() {
                    call.before += &format!("{r}={b}; ")
                }
                if !a.is_empty() {
                    call.after += &format!("{a}={r}; ")
                }
                call.args.push(r.into());
                return Ok(());
            }
            "DEFN" if a == "*LIKE" && name(b) && name(r) && len.is_empty() => {
                self.likes.push((line, format!("dcl-s {r} like({b});")));
                return Ok(());
            }
            "DEFN" if a == "*NAMVAR" && name(b) && name(r) => {
                if self
                    .areas
                    .insert(r.to_ascii_uppercase(), b.to_ascii_uppercase())
                    .is_some()
                {
                    return Err("duplicate named data area".into());
                }
                self.likes.push((line, format!("r3 area({r}:'{b}');")));
                return Ok(());
            }
            "IN" | "OUT" if matches!(a, "" | "*LOCK") && r.is_empty() => {
                let mut inputs = String::new();
                self.area_expansion += self.areas.len();
                if self.area_expansion > 32768 {
                    return Err("area expansion limit".into());
                }
                for k in self.areas.keys() {
                    if b == "*NAMVAR" || b.eq_ignore_ascii_case(k) {
                        inputs += &format!("{op} {a} {k};")
                    }
                }
                if inputs.is_empty() {
                    return Err("undefined named data area".into());
                }
                inputs
            }
            "TIME" if a.is_empty() && b.is_empty() && name(r) => format!("r3 time({r}:'{order}');"),
            "SQRT" if a.is_empty() && operand(b) && name(r) => format!("{r}=%sqrt({b});"),
            "OPEN" | "CLOSE" if a.is_empty() && name(b) && r.is_empty() => format!("{op} {b};"),
            "MHHZO" | "MHLZO" | "MLHZO" | "MLLZO" | "BITON" | "BITOF"
                if a.is_empty() && operand(b) && name(r) =>
            {
                let op = if op == "BITOF" { "BITOFF" } else { op };
                format!("r3 {op}({r}:{b});")
            }
            "RESET" if a.is_empty() && b.is_empty() && name(r) => format!("reset {r};"),
            "COMIT" if empty => "commit;".into(),
            "ROLBK" if empty => "rolbk;".into(),
            "SHTDN" if empty && flags[1].is_empty() && flags[2].is_empty() => {
                format!("{}=%shtdn;", indicator(flags[0])?)
            }
            "TESTZ" | "TESTN"
                if a.is_empty() && b.is_empty() && name(r) && !col(54, 59).is_empty() =>
            {
                let flags = &padded[53..59];
                if !flags.bytes().all(|v| v.is_ascii_digit() || v == b' ') {
                    return Err("invalid indicators".into());
                }
                format!("r3 {op}({r}:'{flags}');")
            }
            "TESTB" if a.is_empty() && operand(b) && name(r) && !col(54, 59).is_empty() => {
                let flags = &padded[53..59];
                if !flags.bytes().all(|v| v.is_ascii_digit() || v == b' ') {
                    return Err("invalid indicators".into());
                }
                format!("r3 testb({r}:{b}:'{flags}');")
            }
            "MVR" if after_div && a.is_empty() && b.is_empty() && name(r) => {
                format!("r3 mvr({r});")
            }
            "MOVEA" if a.is_empty() && b == "*IN" && name(r) => format!("r3 save({r});"),
            "MOVEA" if a.is_empty() && name(b) && (r == "*IN" || r.starts_with("*IN,")) => {
                let n = r
                    .strip_prefix("*IN,")
                    .unwrap_or("1")
                    .parse::<usize>()
                    .map_err(|_| "invalid indicator start")?;
                if !(1..=99).contains(&n) {
                    return Err("invalid indicator start".into());
                }
                format!("r3 flags({b}:{n});")
            }
            "XLATE" if name(r) && operand(b) => {
                let (from, to) = a.split_once(':').ok_or("expected XLATE alphabets")?;
                if !operand(from) || !operand(to) {
                    return Err("invalid XLATE alphabets".into());
                }
                format!("r3 movel({r}:%xlate({from}:{to}:{b}));")
            }
            "SUBST" if operand(a) && name(r) => {
                let (src, pos) = b.split_once(':').unwrap_or((b, "1"));
                if !name(src) || !operand(pos) {
                    return Err("invalid SUBST".into());
                }
                format!("r3 movel({r}:%subst({src}:{pos}:{a}));")
            }
            "CAT" if operand(a) && name(r) => {
                let (value, space) = if b.starts_with(char::from(39)) {
                    (b, "'0'")
                } else {
                    b.split_once(':').unwrap_or((b, "'0'"))
                };
                if !operand(value) || !operand(space) {
                    return Err("invalid CAT".into());
                }
                format!("r3 cat{ext}({r}:{a}:{value}:{space});")
            }
            "LOKUP"
                if operand(a)
                    && name(b)
                    && b.to_ascii_uppercase().starts_with("TAB")
                    && flags[0].is_empty()
                    && flags[1].is_empty()
                    && !flags[2].is_empty() =>
            {
                let alt = if r.is_empty() {
                    String::new()
                } else if name(r) && r.to_ascii_uppercase().starts_with("TAB") {
                    format!(":{r}")
                } else {
                    return Err("expected alternate table".into());
                };
                format!("{}=%tlookup({a}:{b}{alt});", indicator(flags[2])?)
            }
            "COMP" if operand(a) && operand(b) && r.is_empty() && !col(54, 59).is_empty() => {
                comparisons(a, b, flags)?
            }
            "TAG" if name(a) && b.is_empty() && r.is_empty() => format!("r3 tag {a};"),
            "GOTO" if a.is_empty() && name(b) && r.is_empty() => format!("r3 goto {b};"),
            _ if op.starts_with("CAB") && operand(a) && operand(b) && name(r) => {
                format!("if {a} {} {b}; r3 goto {r}; endif;", comparison(&op[3..])?)
            }
            _ if op.starts_with("CAS") && name(r) => {
                let test = if op == "CAS" && a.is_empty() && b.is_empty() {
                    "*on".into()
                } else if operand(a) && operand(b) {
                    format!("{a} {} {b}", comparison(&op[3..])?)
                } else {
                    return Err("invalid CAS".into());
                };
                let test = if guard.is_empty() {
                    test
                } else {
                    format!("({guard}) and ({test})")
                };
                let keyword = if !self.case_open {
                    self.ends.push("CASE");
                    "if"
                } else {
                    "elseif"
                };
                self.case_open = true;
                self.code
                    .push((line, format!("{keyword} {test}; exsr {r};")));
                return Ok(());
            }
            "DO" if (a.is_empty() || operand(a))
                && operand(b)
                && b != "*HIVAL"
                && (r.is_empty() || name(r)) =>
            {
                let start = if a.is_empty() { "1" } else { a };
                let counter = if r.is_empty() {
                    let k = format!("RpgCounter{line}");
                    self.fields.push((line, format!("dcl-s {k} packed(15);")));
                    k
                } else {
                    r.to_owned()
                };
                self.ends.push("ENDFOR");
                format!("for {counter} = {start} to {b};")
            }
            "DO" if a.is_empty() && r.is_empty() && matches!(b, "" | "*HIVAL") => {
                if b.is_empty() {
                    self.ends.push("ENDIF");
                    "if *on;".into()
                } else {
                    self.ends.push("ENDDO");
                    "dow *on;".into()
                }
            }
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
            "SELEC" if empty && guard.is_empty() => {
                self.ends.push("ENDSL");
                "select;".into()
            }
            "OTHER" if empty && guard.is_empty() && self.ends.last() == Some(&"ENDSL") => {
                "other;".into()
            }
            _ if op.starts_with("WH")
                && op.len() == 4
                && operand(a)
                && operand(b)
                && r.is_empty()
                && guard.is_empty()
                && self.ends.last() == Some(&"ENDSL") =>
            {
                self.condition = true;
                format!("when {a} {} {b};", comparison(&op[2..])?)
            }
            "END" | "ENDDO" | "ENDIF" if empty => {
                let end = self.ends.pop().ok_or("unmatched END")?;
                if op != "END" && op != end && !(op == "ENDDO" && end == "ENDFOR") {
                    return Err("mismatched END".into());
                }
                if end == "CASE" {
                    if !guard.is_empty() {
                        return Err("guarded case end unsupported".into());
                    }
                    self.case_open = false;
                    "endif;".into()
                } else if !guard.is_empty() && matches!(end, "ENDDO" | "ENDFOR") {
                    format!("if not ({guard}); leave; endif; {end};")
                } else if !guard.is_empty() {
                    return Err("guard requires loop end".into());
                } else {
                    format!("{end};")
                }
            }
            _ if ["IF", "DOW", "DOU", "AND", "OR"]
                .iter()
                .any(|p| op.starts_with(p))
                && operand(a)
                && operand(b)
                && r.is_empty() =>
            {
                if !guard.is_empty() && ["AND", "OR", "DOU"].iter().any(|s| op.starts_with(s)) {
                    return Err("unsupported guarded continuation".into());
                }
                let (kind, test) = op.split_at(op.len() - 2);
                if !matches!(kind, "IF" | "DOW" | "DOU" | "AND" | "OR") {
                    return Err(format!("unsupported comparison {op}"));
                }
                let cmp = comparison(test)?;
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
            "FORCE"
                if a.is_empty()
                    && name(b)
                    && r.is_empty()
                    && (self
                        .primary
                        .as_ref()
                        .is_some_and(|(_, k, _)| k.eq_ignore_ascii_case(b))
                        || self
                            .secondary
                            .as_ref()
                            .is_some_and(|k| k.eq_ignore_ascii_case(b))) =>
            {
                format!("r3 force({b});")
            }
            "NEXT" if operand(a) && name(b) && r.is_empty() && self.has_station => {
                let (_, file) = self
                    .files
                    .iter_mut()
                    .find(|(_, s)| {
                        s.to_uppercase()
                            .starts_with(&format!("DCL-F {} WORKSTN", b.to_uppercase()))
                    })
                    .ok_or("unknown device file")?;
                if !file.contains("maxdev") {
                    file.pop();
                    file.push_str(" maxdev(*file);")
                }
                format!("r3 next({b}:{a});")
            }
            "FREE"
                if a.is_empty()
                    && r.is_empty()
                    && b.starts_with('\'')
                    && b.ends_with('\'')
                    && b.len() > 2
                    && name(&b[1..b.len() - 1]) =>
            {
                format!("r3 deact({});", &b[1..b.len() - 1])
            }
            "DEBUG" if a.is_empty() && b.is_empty() && r.is_empty() => "dump(a);".into(),
            "ACQ" | "REL"
                if operand(a) && name(b) && r.is_empty() && len.is_empty() && scale.is_empty() =>
            {
                format!("{op} {a} {b};")
            }
            "POST" | "FEOD"
                if a.is_empty()
                    && name(b)
                    && r.is_empty()
                    && len.is_empty()
                    && scale.is_empty() =>
            {
                format!("{op} {b};")
            }
            "READ" | "READP" | "REDPE" | "READE" | "CHAIN" | "SETLL" | "SETGT"
                if name(b) && r.is_empty() && (a.is_empty() || operand(a)) =>
            {
                let op = if op == "REDPE" {
                    "READPE"
                } else if ext.is_empty() {
                    op
                } else {
                    "CHAIN(N)"
                };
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
                    && (name(r) || super::indicator(r) || operand(r) && r.ends_with(')')) =>
            {
                match b {
                    "*BLANK" | "*BLANKS" | "*ZERO" | "*ZEROS" | "*ON" | "*OFF" => {
                        format!("{r}={b};")
                    }
                    "*DATE" if op == "MOVEL" => format!("r3 datel({r}:'{order}');"),
                    "*DATE" => format!("r3 date({r}:'{order}');"),
                    _ if b
                        .strip_prefix("*ALL")
                        .is_some_and(|s| s.starts_with(char::from(39)) && operand(s)) =>
                    {
                        format!("{r}={b};")
                    }
                    _ if operand(b)
                        && b.starts_with(char::from(39))
                        && scale.is_empty()
                        && len.parse::<usize>().ok()
                            == Some(b[1..b.len() - 1].replace("''", "'").len()) =>
                    {
                        format!("{r}={b};")
                    }
                    _ if operand(b) && r.ends_with(')') => format!("{r}={b};"),
                    _ if operand(b) => format!("r3 {op}{ext}({r}:{b});"),
                    _ => return Err("unsupported MOVE".into()),
                }
            }
            "Z-SUB" if a.is_empty() && operand(b) && name(r) => format!("{r} = 0 - {b};"),
            "SORTA" if a.is_empty() && b.is_empty() && name(r) => format!("sorta {r};"),
            "OCUR"
                if name(b)
                    && (a.is_empty() || operand(a))
                    && (r.is_empty() || name(r))
                    && (!a.is_empty() || !r.is_empty()) =>
            {
                let mut s = String::new();
                if !a.is_empty() {
                    s += &format!("%occur({b})={a};")
                }
                if !r.is_empty() {
                    s += &format!("{r}=%occur({b});")
                }
                s
            }
            "XFOOT" if a.is_empty() && name(b) && name(r) => format!("{r} = %xfoot({b});"),
            "CHECK" | "CHEKR" | "SCAN" if operand(a) && operand(b) && name(r) => {
                let f = if op == "CHEKR" { "CHECKR" } else { op };
                format!("{r} = %{f}({a}:{b});")
            }
            "Z-ADD" if a.is_empty() && operand(b) && name(r) => format!("{r} = {b};"),
            "DIV" if (a.is_empty() || operand(a)) && operand(b) && name(r) => {
                let lhs = if a.is_empty() { r } else { a };
                format!("r3 div({r}:{lhs}:{b});")
            }
            "ADD" | "SUB" | "MULT" if (a.is_empty() || operand(a)) && operand(b) && name(r) => {
                let lhs = if a.is_empty() { r } else { a };
                let sign = match op {
                    "ADD" => "+",
                    "SUB" => "-",
                    _ => "*",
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
            "CLEAR" if a.is_empty() && name(b) && r.is_empty() => format!("clear {b};"),
            "ENDSR" if name(a) && b.is_empty() && r.is_empty() => format!("r3 tag {a}; endsr;"),
            "CLEAR" if a.is_empty() && b.is_empty() && name(r) => format!("clear {r};"),
            "UPDAT" if a.is_empty() && name(b) && r.is_empty() => format!("update {b};"),
            "EXCPT" if a.is_empty() && (b.is_empty() || name(b)) && r.is_empty() => {
                format!("except {b};")
            }
            "DUMP" if a.is_empty() && b.is_empty() && r.is_empty() => "dump;".into(),
            "DSPLY" if operand(a) && b.is_empty() && r.is_empty() => format!("dsply {a};"),
            "EXSR" if a.is_empty() && name(b) && r.is_empty() => format!("exsr {b};"),
            "BEGSR" if name(a) && b.is_empty() && r.is_empty() => format!("begsr {a};"),
            "RETRN" if empty => "r3 retrn;".into(),
            "ELSE" | "ENDSR" | "LEAVE" | "ITER" if empty => format!("{op};"),
            _ => return Err(format!("unsupported operation or operands {op}")),
        };
        if matches!(
            op,
            "ADD" | "SUB" | "MULT" | "DIV" | "Z-ADD" | "Z-SUB" | "MOVE" | "MOVEL"
        ) && !col(54, 59).is_empty()
        {
            let zero = if matches!(op, "MOVE" | "MOVEL") {
                "*blank"
            } else {
                "0"
            };
            stmt += &comparisons(r, zero, flags)?;
        }
        if matches!(op, "WRITE" | "UNLCK" | "DELET" | "UPDAT") && !flags[1].is_empty() {
            stmt = handled(stmt, flags[1])?
        }
        if matches!(op, "END" | "ENDIF" | "ENDDO") {
            if self.guarded_blocks.remove(&(self.ends.len() + 1)) {
                stmt += " endif;"
            }
        } else if !guard.is_empty() {
            if op == "DO" || op.starts_with("IF") || op.starts_with("DOW") {
                self.guarded_blocks.insert(self.ends.len());
                stmt = format!("if {guard}; {stmt}")
            } else {
                stmt = format!("if {guard}; {stmt} endif;")
            }
        }
        self.code.push((line, stmt));
        Ok(())
    }
}

fn comparison(test: &str) -> Res<&'static str> {
    match test {
        "EQ" => Ok("="),
        "NE" => Ok("<>"),
        "GT" => Ok(">"),
        "GE" => Ok(">="),
        "LT" => Ok("<"),
        "LE" => Ok("<="),
        _ => Err("invalid comparison".into()),
    }
}
fn comparisons(a: &str, b: &str, flags: [&str; 3]) -> Res<String> {
    let mut text = String::new();
    for (flag, sign) in flags.into_iter().zip([">", "<", "="]) {
        if !flag.is_empty() {
            text += &format!(" {}=({a} {sign} {b});", indicator(flag)?)
        }
    }
    Ok(text)
}
fn handled(stmt: String, flag: &str) -> Res<String> {
    let ind = indicator(flag)?;
    Ok(format!(
        "monitor; {stmt} {ind}=*off; on-error; {ind}=*on; endmon;"
    ))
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
    draft.finish_call()?;
    if !draft.guard.is_empty() || !draft.ends.is_empty() {
        return Err("incomplete RPG III block".into());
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
    if draft.secondary.is_some()
        && (draft.primary.is_none() || draft.record.is_some() || draft.output_format.is_some())
    {
        return Err("secondary requires simple primary".into());
    }
    if let Some((line, file, _)) = draft.primary {
        let split = draft
            .code
            .iter()
            .position(|(_, s)| s.starts_with("begsr "))
            .unwrap_or(draft.code.len());
        let helpers = draft.code.split_off(split);
        let mut start =
            format!("dow not *inlr; read {file}; if %eof({file}); *inlr = *on; leave; endif;");
        if draft.secondary.is_some() || draft.code.iter().any(|(_, s)| s.contains("r3 force(")) {
            let extra = draft.secondary.map_or(String::new(), |k| format!(":{k}"));
            start = format!("dow not *inlr; r3 cycle({file}{extra}); if *inlr; leave; endif;")
        }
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
        .chain(draft.likes)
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
        if let super::Op::Invoke(k, false, _) = &statement.op
            && !program.routines.contains_key(k)
        {
            return Err(format!(
                "RPG III line {}: undefined subroutine",
                statement.line
            ));
        }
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
    /// Migration risks even when an earlier declaration blocks execution.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub migration: Vec<Migration>,
}

/// One-based line and a public diagnostic. No program identifiers are retained.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Migration {
    pub line: usize,
    pub operation: &'static str,
    pub reason: &'static str,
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
        migration: vec![],
    };
    let mut draft = Draft::default();
    let mut data = false;
    let mut devices = std::collections::BTreeSet::new();
    let mut cycle = std::collections::BTreeSet::new();
    for (i, s) in src.lines().enumerate() {
        result.lines += 1;
        if s.starts_with("**") {
            data = true
        }
        let spec = s.as_bytes().get(5).map(u8::to_ascii_uppercase);
        if !data && s.as_bytes().get(6) != Some(&b'*') {
            // Read only ASCII card positions. Never retain source text in the report.
            if s.is_ascii() {
                let col = |start: usize, end: usize| {
                    s.get(start - 1..end.min(s.len()))
                        .unwrap_or("")
                        .trim()
                        .to_ascii_uppercase()
                };
                if spec == Some(b'F') {
                    let file = col(7, 14);
                    if !file.is_empty() {
                        if col(40, 46) == "WORKSTN" {
                            devices.insert(file.clone());
                        }
                        if matches!(col(16, 16).as_str(), "P" | "S") {
                            cycle.insert(file);
                        }
                    }
                } else if spec == Some(b'C') {
                    let mut issue = |operation, reason| {
                        result.migration.push(Migration {
                            line: i + 1,
                            operation,
                            reason,
                        })
                    };
                    let target = col(33, 42);
                    match col(28, 32).as_str() {
                        "DEBUG" => issue(
                            "DEBUG",
                            "Replace the OPM debugging operation before ILE conversion.",
                        ),
                        "FREE" => issue(
                            "FREE",
                            if target.is_empty() {
                                "Missing program operand."
                            } else {
                                "Review program reinitialization and resource release before ILE conversion."
                            },
                        ),
                        "EXCPT" => issue(
                            "EXCPT",
                            if target.is_empty() {
                                "Review unnamed exception output records."
                            } else {
                                "Resolve the named exception output group before converting to EXCEPT."
                            },
                        ),
                        "NEXT" => issue(
                            "NEXT",
                            if col(18, 27).is_empty() {
                                "Missing program device."
                            } else if !devices.contains(&target) {
                                "No matching WORKSTN declaration in this source."
                            } else {
                                "Requires multiple-device input routing."
                            },
                        ),
                        "FORCE" => issue(
                            "FORCE",
                            if cycle.contains(&target) {
                                "Requires cycle file selection."
                            } else {
                                "No matching primary or secondary file in this source."
                            },
                        ),
                        _ => (),
                    }
                }
            }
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
