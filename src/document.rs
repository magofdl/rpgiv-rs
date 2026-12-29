//! Local document adapters. ROWJSON uses a flat map of string values so a
//! packed number never passes through a floating-point JSON representation.
use super::*;
use serde::de::{MapAccess, Visitor};

struct Flat;
impl<'de> Visitor<'de> for Flat {
    type Value = Row;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a flat object with unique text keys and values")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Row, A::Error> {
        let mut row = Row::new();
        while let Some((name, value)) = map.next_entry::<String, String>()? {
            if row.insert(name, value).is_some() {
                return Err(serde::de::Error::custom("duplicate field"));
            }
        }
        Ok(row)
    }
}
fn row_json(input: &str) -> Res<Row> {
    use serde::Deserializer;
    let mut reader = serde_json::Deserializer::from_str(input);
    let row = (&mut reader)
        .deserialize_map(Flat)
        .map_err(|_| "invalid ROWJSON object")?;
    reader.end().map_err(|_| "trailing ROWJSON input")?;
    Ok(row)
}

// Accept only exact, unqualified tags and plain ASCII text. No entities,
// attributes, namespaces, DTDs, declarations, comments, or filesystem access.
fn xml_row(input: &str, root: &str) -> Res<Row> {
    fn tag(name: &str) -> bool {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }
    if !tag(root)
        || input.contains(['&', '\r'])
        || input
            .bytes()
            .any(|b| !matches!(b, b' '..=b'~' | b'\n' | b'\t'))
    {
        return Err("unsupported XML text".into());
    }
    let mut body = input
        .trim()
        .strip_prefix(&format!("<{root}>"))
        .and_then(|s| s.strip_suffix(&format!("</{root}>")))
        .ok_or("expected matching XML root")?
        .trim();
    let mut row = Row::new();
    while !body.is_empty() {
        let (key, rest) = body
            .strip_prefix('<')
            .and_then(|s| s.split_once('>'))
            .ok_or("expected XML field")?;
        if !tag(key) {
            return Err("unsupported XML tag".into());
        }
        let (text, tail) = rest.split_once('<').ok_or("missing XML closing tag")?;
        if text.contains("]]>") || row.insert(key.into(), text.into()).is_some() {
            return Err("invalid XML field".into());
        }
        body = tail
            .strip_prefix(&format!("/{key}>"))
            .ok_or("unmatched XML field")?
            .trim_start();
    }
    Ok(row)
}
impl Machine<'_> {
    pub(super) fn document(&mut self, record: &str, document: &Expr, format: &str) -> Res<()> {
        let Kind::Record(layout) = &self.field(record)?.0 else {
            return Err("expected qualified document structure".into());
        };
        let fields = self.layout(layout).ok_or("missing document layout")?;
        if fields.iter().any(|(_, kind, n)| {
            *n != 0
                || matches!(
                    kind,
                    Kind::Pointer | Kind::HeapPointer | Kind::Record(_) | Kind::Void
                )
        }) {
            return Err("expected flat scalar fields".into());
        }
        self.charge(fields.len() * 128)?;
        if format == "DATA-GEN" {
            let Expr::Var(dest) = document else {
                return Err("expected document variable".into());
            };
            let (Kind::VarChar(capacity) | Kind::Char(capacity)) = self.field(dest)?.0 else {
                return Err("expected character output".into());
            };
            let mut row = Row::new();
            for (key, _, _) in fields {
                self.tick()?;
                let value = &self.field(&format!("{record}.{key}"))?.1;
                if matches!(value, Value::Bytes(_)) {
                    return Err("unsupported binary document field".into());
                }
                let text = value.render();
                self.charge(key.len() + text.len())?;
                row.insert(key.clone(), text);
            }
            let data = serde_json::to_string(&row).map_err(|_| "ROWJSON encoding failed")?;
            if data.len() > capacity {
                return Err("document output overflow".into());
            }
            self.charge(data.len())?;
            return self.assign(dest, Value::Text(data));
        }
        let Value::Text(input) = self.eval(document)? else {
            return Err("expected character input".into());
        };
        if !input.is_ascii() || input.len() > 65535 {
            return Err("document must be ASCII within 65535 bytes".into());
        }
        self.charge(input.len() * 2)?;
        let mut row = if format == "XML-INTO" {
            xml_row(&input, record)?
        } else {
            row_json(&input)?
        };
        if row.len() != fields.len() {
            return Err("document field count mismatch".into());
        }
        let mut updates = vec![];
        for (key, kind, _) in fields {
            self.tick()?;
            let raw = row.remove(key).ok_or("missing document field")?;
            if !raw.is_ascii() || matches!(kind,Kind::Char(n)|Kind::VarChar(n) if raw.len()>*n) {
                return Err("invalid document field width or encoding".into());
            }
            let name = format!("{record}.{key}");
            let value = self.convert(&name, &raw)?;
            updates.push((name, value))
        }
        for (name, value) in updates {
            self.assign(&name, value)?
        }
        Ok(())
    }
}

// Local symbolic codes. Callers should use the RPG names, never numeric IDs.
const EVENTS: [&str; 5] = [
    "*XML_START_DOCUMENT",
    "*XML_START_ELEMENT",
    "*XML_CHARS",
    "*XML_END_ELEMENT",
    "*XML_END_DOCUMENT",
];
pub(super) fn event_id(name: &str) -> Option<usize> {
    EVENTS.iter().position(|s| *s == name).map(|i| i + 1)
}

impl Machine<'_> {
    pub(super) fn sax(&mut self, proc: &str, comm: &str, input: &Expr) -> Res<()> {
        let Value::Proc(target) = self.address(proc)? else {
            return Err("expected SAX procedure".into());
        };
        let (start, true) = self.program.routines[&target] else {
            return Err("expected SAX procedure".into());
        };
        let Op::Signature(Kind::Int, params) = &self.program.body[start].op else {
            return Err("expected INT(10) handler".into());
        };
        if params.len() != 5
            || params[0].mode != Mode::Ref
            || params[1..]
                .iter()
                .zip([Kind::Int, Kind::HeapPointer, Kind::Int20, Kind::Int])
                .any(|(p, k)| p.kind != k || p.mode != Mode::Value)
        {
            return Err("invalid XML-SAX handler signature".into());
        }
        let Value::Text(xml) = self.eval(input)? else {
            return Err("expected XML character input".into());
        };
        self.charge(xml.len())?;
        if xml.contains(['&', '\r'])
            || xml.contains("]]>")
            || xml
                .bytes()
                .any(|b| !matches!(b, b' '..=b'~' | b'\n' | b'\t'))
        {
            return Err("unsupported XML content".into());
        }
        let mut emit = |event: usize, text: Option<&str>| -> Res<bool> {
            self.tick()?;
            self.charge(text.map_or(0, str::len) * 2 + 64)?;
            let length = decimal(&text.map_or(-1, |s| s.len() as isize).to_string())?;
            let id = text.map_or(0, |s| self.heap.temporary(s.as_bytes().to_vec()));
            let result = self.apply(
                proc,
                &[
                    Expr::Var(comm.into()),
                    Expr::Lit(decimal(&event.to_string())?),
                    Expr::Lit(Value::Heap(id)),
                    Expr::Lit(length),
                    Expr::Lit(decimal("0")?),
                ],
            );
            if id != 0 {
                self.heap.discard(id)
            }
            Ok(result?.render() != "0")
        };
        if emit(1, None)? {
            return Ok(());
        }
        let mut rest = xml.trim();
        let mut stack = Vec::new();
        let mut seen = false;
        while !rest.is_empty() {
            if let Some(body) = rest.strip_prefix('<') {
                let (tag, tail) = body.split_once('>').ok_or("unterminated SAX tag")?;
                rest = tail;
                if let Some(end) = tag.strip_prefix('/') {
                    if stack.pop() != Some(end) {
                        return Err("mismatched SAX closing tag".into());
                    }
                    if emit(4, Some(end))? {
                        return Ok(());
                    }
                } else {
                    let name = tag.strip_suffix('/').unwrap_or(tag);
                    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                        || !name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                    {
                        return Err("unsupported SAX tag or attribute".into());
                    }
                    if stack.len() >= 64 {
                        return Err("XML depth limit".into());
                    }
                    if stack.is_empty() && seen {
                        return Err("multiple XML roots".into());
                    }
                    seen = true;
                    if emit(2, Some(name))? {
                        return Ok(());
                    }
                    if tag.ends_with('/') {
                        if emit(4, Some(name))? {
                            return Ok(());
                        }
                    } else {
                        stack.push(name)
                    }
                }
            } else {
                if stack.is_empty() {
                    return Err("unexpected XML text".into());
                }
                let (value, tail) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
                if emit(3, Some(value))? {
                    return Ok(());
                }
                rest = tail;
            }
        }
        if !seen || !stack.is_empty() {
            return Err("incomplete XML document".into());
        }
        emit(5, None)?;
        Ok(())
    }
}
