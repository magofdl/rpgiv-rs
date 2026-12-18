//! Global fixed-position fields share a synthetic ASCII backing record.
use super::*;
#[derive(Default)]
pub(super) struct Views {
    pub(super) owner: Map<String, usize>,
    pub(super) incomplete: std::collections::BTreeSet<String>,
    // External layouts are sequential. Mirror a shared field into each backing
    // record at its own offset, without recursively assigning the other views.
    mirrors: Map<String, Vec<(String, usize)>>,
    groups: Vec<Vec<(String, usize, usize)>>,
}
impl Machine<'_> {
    pub(super) fn positioned(
        &mut self,
        name: &str,
        len: usize,
        fields: &[(String, Kind, usize)],
        external_file: Option<&str>,
    ) -> Res<()> {
        if !(1..=65535).contains(&len) || fields.is_empty() {
            return Err("invalid positional layout".into());
        }
        let mut group = vec![(name.into(), 0, len)];
        let mut bytes = vec![b' '; len];
        self.declare(name.into(), &Kind::Char(len), Value::Text(" ".repeat(len)))?;
        for (field, ty, start) in fields {
            let w = match ty {
                Kind::Char(w) => *w,
                Kind::Decimal(w, _) => *w as usize,
                _ => return Err("invalid positional type".into()),
            };
            if *start == 0 || start - 1 + w > len {
                return Err("field exceeds positional layout".into());
            }
            if matches!(ty, Kind::Decimal(..)) {
                bytes[start - 1..start - 1 + w].fill(b'0')
            }
            // A legacy external DS can also bind an existing display field.
            if external_file.is_some_and(|id| {
                self.terminal.declared.remove(field)
                    || self
                        .db
                        .unqualified_fields
                        .get(field)
                        .is_some_and(|files| files.contains(id))
            }) {
                if self.field(field)?.0 != *ty {
                    return Err(format!("incompatible shared field {field}"));
                }
                self.charge(name.len() + field.len() + 64)?;
                self.views
                    .mirrors
                    .entry(field.clone())
                    .or_default()
                    .push((name.into(), start - 1));
                let raw = self.formatted(field)?;
                let piece = if matches!(ty, Kind::Decimal(..)) {
                    super::layout::encode_decimal(&raw, w)?
                } else {
                    raw
                };
                if !piece.is_ascii() || piece.len() != w {
                    return Err("invalid shared field width".into());
                }
                bytes[start - 1..start - 1 + w].copy_from_slice(piece.as_bytes());
            } else {
                self.declare(field.clone(), ty, ty.init())?;
            }
            group.push((field.clone(), start - 1, start - 1 + w));
        }
        for (k, _, _) in &group {
            self.views
                .owner
                .entry(k.clone())
                .or_insert(self.views.groups.len());
        }
        self.views.groups.push(group);
        self.write_view(name, Value::Text(String::from_utf8(bytes).unwrap()))
    }
    pub(super) fn write_view(&mut self, k: &str, value: Value) -> Res<()> {
        let group = &self.views.groups[self.views.owner[k]];
        self.remaining = self
            .remaining
            .checked_sub(group.len())
            .ok_or("step limit")?;
        let (_, start, end) = group.iter().find(|(key, _, _)| key == k).unwrap();
        let ty = &self.vars[k].0;
        let value = ty.cast(value)?;
        let piece = if let Kind::Decimal(p, scale) = ty {
            let raw = match value {
                Value::Small(n) => n.render(true),
                Value::Num(n) => format_num(&n, *scale),
                _ => return Err("expected decimal".into()),
            };
            super::layout::encode_decimal(&raw, *p as usize)?
        } else {
            value.render()
        };
        if !piece.is_ascii() || piece.len() != end - start {
            return Err("invalid positional bytes".into());
        }
        let mut bytes = self.vars[&group[0].0].1.render();
        bytes.replace_range(*start..*end, &piece);
        let mut edits = Vec::new();
        let mut mirrors = Vec::new();
        for (key, a, b) in group {
            if *a >= *end || *b <= *start {
                continue;
            }
            if let Some(peers) = self.views.mirrors.get(key) {
                self.remaining = self
                    .remaining
                    .checked_sub(peers.len())
                    .ok_or("step limit")?;
                for (record, offset) in peers {
                    if record != &group[0].0 {
                        mirrors.push((record, *offset, &bytes[*a..*b]));
                    }
                }
            }
            let t = &self.vars[key].0;
            let mut raw = bytes[*a..*b].to_owned();
            if let Kind::Decimal(_, scale) = t {
                // A character write can temporarily blank a numeric overlay.
                // Preserve its bytes until the program fills in all digits.
                if raw.contains(' ') && raw.bytes().all(|b| b == b' ' || b.is_ascii_digit()) {
                    edits.push((key, None));
                    continue;
                }
                super::layout::decode_decimal(&mut raw, *scale)?;
            }
            edits.push((key, Some(Self::convert_as(t, key, &raw)?)));
        }
        // Commit only after every numeric overlay and the work budget validate.
        for (record, offset, raw) in mirrors {
            let Value::Text(buffer) = &mut self.vars.get_mut(record).unwrap().1 else {
                return Err("invalid external record".into());
            };
            buffer.replace_range(offset..offset + raw.len(), raw);
        }
        for (key, v) in edits {
            if let Some(value) = v {
                self.views.incomplete.remove(key);
                self.vars.get_mut(key).unwrap().1 = value;
            } else {
                self.views.incomplete.insert(key.clone());
            }
        }
        Ok(())
    }
}
