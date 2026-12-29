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
