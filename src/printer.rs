//! Program-described printer files. Each print effect preserves the physical
//! line number and trailing blanks. No spool file or device is opened.
use super::*;

#[derive(Debug)]
pub struct Printer {
    pub(crate) name: String,
    pub(crate) width: usize,
    pub(crate) length: usize,
    pub(crate) overflow: usize,
    pub(crate) flag: Option<String>,
    pub(crate) control: Option<String>,
}
#[derive(Debug, Default)]
pub(super) struct Forms {
    printers: Map<String, usize>,
    groups: Map<String, Vec<Record>>,
}
#[derive(Debug)]
struct Record {
    file: String,
    motion: Option<Motion>,
    fields: Vec<Column>,
}
#[derive(Debug)]
struct Column {
    name: String,
    literal: Option<String>,
    end: Option<usize>,
    blank: bool,
}
#[derive(Debug, Default, Clone, Copy)]
struct Motion {
    before: usize,
    after: usize,
    skip_before: usize,
    skip_after: usize,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Position {
    page: usize,
    line: usize,
}
fn number(s: &str, max: usize) -> Res<usize> {
    if s.is_empty() {
        return Ok(0);
    }
    if !s.bytes().all(|x| x.is_ascii_digit()) {
        return Err("invalid printer number".into());
    }
    s.parse()
        .ok()
        .filter(|&n| n <= max)
        .ok_or_else(|| "printer number out of range".into())
}
impl Motion {
    fn parse(s: &str) -> Res<Option<Self>> {
        if s.trim().is_empty() {
            return Ok(None);
        }
        let mut values = [0; 4];
        for (i, n) in values.iter_mut().enumerate() {
            let raw = s[3 * i..3 * i + 3].trim();
            *n = number(raw, 255)?;
            if i >= 2 && *n == 0 && !raw.is_empty() {
                return Err("skip line must be positive".into());
            }
        }
        Ok(Some(Self {
            before: values[0],
            after: values[1],
            skip_before: values[2],
            skip_after: values[3],
        }))
    }
}
fn page_name(id: &str) -> bool {
    matches!(
        id.as_bytes(),
        b"PAGE" | [b'P', b'A', b'G', b'E', b'1'..=b'7']
    )
}
fn identifier(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '#' | '@' | '$'))
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_#$@".contains(&b))
}

impl Forms {
    pub(super) fn compile(body: &Block) -> Res<Self> {
        let mut forms = Self::default();
        let mut active = None;
        let mut files = std::collections::BTreeSet::new();
        for (i, s) in body.iter().enumerate() {
            match &s.op {
                Op::Printer(p) => {
                    if !files.insert(&p.name) {
                        return Err("duplicate printer file".into());
                    }
                    forms.printers.insert(p.name.clone(), i);
                }
                Op::File(spec) | Op::QualifiedFile(spec)
                    if !files.insert(&spec.name) && forms.printers.contains_key(&spec.name) =>
                {
                    return Err("duplicate printer file".into());
                }
                Op::PrintCard(raw) => forms
                    .card(raw, &mut active)
                    .map_err(|e| format!("line {}: {e}", s.line))?,
                _ => active = None,
            }
        }
        for s in body {
            if let Op::PrintBuffer(k, _) = &s.op
                && !forms.printers.contains_key(k)
            {
                return Err(format!(
                    "line {}: expected printer for buffer WRITE",
                    s.line
                ));
            }
            if let Op::Write(k) = &s.op
                && forms.printers.contains_key(k)
            {
                return Err("printer WRITE requires a record buffer".into());
            }
            if let Op::Except(group) = &s.op
                && !forms.groups.contains_key(group)
            {
                return Err(format!("line {}: missing EXCEPT group {group}", s.line));
            }
        }
        Ok(forms)
    }
    fn card(&mut self, raw: &str, active: &mut Option<String>) -> Res<()> {
        if raw.len() > 80 || !raw.is_ascii() || raw.contains('\t') {
            return Err("invalid output card".into());
        }
        let raw = format!("{raw:80}");
        let col = |i: usize, j: usize| raw[i - 1..j].trim();
        if !col(6, 6).eq_ignore_ascii_case("O") {
            return Err("expected O card".into());
        }
        if !col(7, 16).is_empty() {
            let file = col(7, 16).to_ascii_uppercase();
            let mut group = col(30, 39).to_ascii_uppercase();
            let header = col(17, 17) == "H"
                && col(18, 21).is_empty()
                && col(22, 23) == "1P"
                && col(24, 39).is_empty();
            if !self.printers.contains_key(&file)
                || !header && (!col(17, 17).eq_ignore_ascii_case("E") || !col(18, 29).is_empty())
                || !col(52, 80).is_empty()
                || !group.is_empty() && !identifier(&group)
            {
                return Err("unsupported output cycle or invalid printer exception record".into());
            }
            if header {
                group = format!("*1P:{file}")
            }
            let motion = Motion::parse(&raw[39..51])?;
            self.groups.entry(group.clone()).or_default().push(Record {
                file,
                motion,
                fields: vec![],
            });
            *active = Some(group);
            return Ok(());
        }
        let key = active.as_ref().ok_or("orphan printer output field")?;
        let record = self.groups.get_mut(key).unwrap().last_mut().unwrap();
        if !col(17, 29).is_empty()
            || !col(44, 44).is_empty()
            || !matches!(col(45, 45), "" | "B" | "b")
            || !col(46, 46).is_empty()
            || !col(52, 52).is_empty()
        {
            return Err("unsupported printer field control".into());
        }
        let name = col(30, 43).to_ascii_uppercase();
        let blank = !col(45, 45).is_empty();
        let end = if col(47, 51).is_empty() {
            None
        } else {
            Some(number(col(47, 51), 32766)?)
        };
        let literal = if name.is_empty() {
            let text = col(53, 80)
                .strip_prefix('\'')
                .and_then(|x| x.strip_suffix('\''))
                .ok_or("expected printer literal")?;
            if blank || text.replace("''", "").contains('\'') {
                return Err("invalid printer literal".into());
            }
            Some(text.replace("''", "'"))
        } else {
            if !col(53, 80).is_empty()
                || if name == "*PLACE" {
                    end.is_none() || blank
                } else {
                    !identifier(&name)
                }
            {
                return Err("unsupported printer field".into());
            }
            None
        };
        record.fields.push(Column {
            name,
            literal,
            end,
            blank,
        });
        Ok(())
    }
}
impl Position {
    fn advance(&mut self, skip: usize, space: usize, p: &Printer) -> Res<bool> {
        if skip > p.length {
            return Err("printer skip beyond form".into());
        }
        if skip > 0 {
            self.page += usize::from(skip < self.line);
            self.line = skip;
        }
        let overflow = self.line >= p.overflow || self.line + space >= p.overflow;
        let absolute = self.line - 1 + space;
        self.page += absolute / p.length;
        self.line = absolute % p.length + 1;
        Ok(overflow)
    }
}
impl Machine<'_> {
    fn print_motion(&self, p: &Printer, record: &Record) -> Res<(Motion, Option<String>)> {
        let Some(control) = &p.control else {
            return Ok((
                record.motion.ok_or("printer requires spacing or PRTCTL")?,
                None,
            ));
        };
        let Kind::Record(layout) = &self.field(control)?.0 else {
            return Err("expected PRTCTL structure".into());
        };
        let fields = self.layout(layout).ok_or("missing PRTCTL layout")?;
        if fields.len() != 5
            || fields[..4]
                .iter()
                .any(|(_, ty, n)| *ty != Kind::Char(3) || *n != 0)
            || fields[4].1 != Kind::Decimal(3, 0)
            || fields[4].2 != 0
        {
            return Err("expected PRTCTL with four CHAR(3) and ZONED(3:0)".into());
        }
        let motion = if let Some(motion) = record.motion {
            motion
        } else {
            let mut data = String::new();
            for (key, _, _) in &fields[..4] {
                let Value::Text(value) = &self.field(&format!("{control}.{key}"))?.1 else {
                    return Err("invalid printer motion".into());
                };
                if value.len() != 3 || !value.is_ascii() {
                    return Err("invalid printer motion".into());
                }
                data.push_str(value);
            }
            Motion::parse(&data)?.unwrap_or(Motion {
                after: 1,
                ..Default::default()
            })
        };
        Ok((motion, Some(format!("{control}.{}", fields[4].0))))
    }
    pub(super) fn first_page(&mut self, file: &str) -> Res<()> {
        let group = format!("*1P:{file}");
        let Some(records) = self.program.forms.groups.get(&group) else {
            return Ok(());
        };
        for (i, r) in records.iter().enumerate() {
            let copies = if i == 0 && self.current_module().first("FORMSALIGN") == Some("*YES") {
                self.fixture
                    .context
                    .get(&format!("ALIGN:{file}"))
                    .map_or(Ok(1), |n| n.parse::<usize>())
                    .map_err(|_| "invalid alignment count")?
            } else {
                1
            };
            if !(1..=100).contains(&copies) {
                return Err("alignment count outside 1..100".into());
            }
            for _ in 0..copies {
                self.tick()?;
                self.print_record(r, None)?
            }
        }
        Ok(())
    }
    pub(super) fn print_group(&mut self, group: &str) -> Res<()> {
        let program = self.program;
        let forms = &program.forms;
        let records = forms.groups.get(group).ok_or("unknown printer group")?;
        for record in records {
            self.print_record(record, None)?;
        }
        Ok(())
    }
    pub(super) fn print_buffer(&mut self, file: &str, ds: &str) -> Res<()> {
        self.print_record(
            &Record {
                file: file.to_owned(),
                motion: None,
                fields: vec![],
            },
            Some(ds),
        )
    }
    fn print_record(&mut self, record: &Record, buffer: Option<&str>) -> Res<()> {
        let program = self.program;
        let forms = &program.forms;
        self.tick()?;
        let file = &record.file;
        self.permit("WRITE", file)?;
        let Op::Printer(p) = &program.body[forms.printers[file]].op else {
            unreachable!()
        };
        self.charge(p.width + file.len() + 96)?;
        let (motion, count) = if buffer.is_some() && p.control.is_none() {
            (
                Motion {
                    after: 1,
                    ..Default::default()
                },
                None,
            )
        } else {
            self.print_motion(p, record)?
        };
        let mut pos = self
            .print_positions
            .get(file)
            .copied()
            .unwrap_or(Position { page: 1, line: 1 });
        let before = pos.advance(motion.skip_before, motion.before, p)?;
        let (page, line) = (pos.page, pos.line);
        let mut text = if let Some(ds) = buffer {
            if !matches!(self.field(ds)?.0, Kind::Record(_)) || self.size(ds)? != p.width {
                return Err("printer requires a matching data structure".into());
            }
            let data = self.pack(ds)?;
            if !data.is_ascii() {
                return Err("expected ASCII printer record".into());
            }
            String::from_utf8(data).map_err(|_| "invalid printer buffer")?
        } else {
            " ".repeat(p.width)
        };
        let mut previous = 0;
        let mut highest = 0;
        for field in &record.fields {
            self.tick()?;
            let k = &field.name;
            if k == "*PLACE" {
                let end = field.end.ok_or("missing *PLACE end")?;
                if highest == 0 || end < 2 * highest || end > p.width {
                    return Err("invalid *PLACE span".into());
                }
                self.charge(end)?;
                let repeat = text[..highest].repeat(end.div_ceil(highest));
                text.replace_range(..end, &repeat[..end]);
                highest = end;
                previous = end;
                continue;
            }
            let value = if let Some(lit) = &field.literal {
                lit.clone()
            } else if page_name(k) && !self.vars.contains_key(k) {
                let counter = self.pages.entry(k.clone()).or_default();
                *counter += 1;
                if *counter > 9999 {
                    return Err("page number overflow".into());
                }
                let value = format!("{counter:4}");
                if field.blank {
                    *counter = 0
                }
                value
            } else {
                let (Kind::Char(_), Value::Text(s)) = self.field(k)? else {
                    return Err("expected printer CHAR field".into());
                };
                s.clone()
            };
            let end = field.end.unwrap_or(previous + value.len());
            if !value.is_ascii() || end > p.width || end < value.len() {
                return Err("printer field outside record".into());
            }
            text.replace_range(end - value.len()..end, &value);
            highest = highest.max(end);
            previous = end;
            if field.blank && !self.pages.contains_key(k) {
                self.reset(k, None)?
            }
        }
        let overflow = pos.advance(motion.skip_after, motion.after, p)? || before;
        if let Some(flag) = &p.flag {
            if self.field(flag)?.0 != Kind::Ind {
                return Err("expected indicator for OFLIND".into());
            }
            if overflow {
                self.assign(flag, Value::Flag(true))?
            }
        }
        if let Some(field) = count {
            self.assign(&field, decimal(&pos.line.to_string())?)?
        }
        self.print_positions.insert(file.clone(), pos);
        self.report.effects.push(Effect::Print {
            file: file.clone(),
            page,
            line,
            text,
        });
        Ok(())
    }
}
