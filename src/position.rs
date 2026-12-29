//! Global fixed-position fields share a byte backing record.
use super::*;
#[derive(Default)]
pub(super) struct Views {
    pub(super) occurrences: Map<String, (usize, Vec<Value>)>,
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
            let w = ty
                .storage_width()
                .filter(|_| !matches!(ty, Kind::Ind))
                .ok_or("invalid positional type")?;
            if *start == 0 || start - 1 + w > len {
                return Err("field exceeds positional layout".into());
            }
            if matches!(
                ty,
                Kind::Wide(_)
                    | Kind::Int20
                    | Kind::Float(_)
                    | Kind::BinaryDecimal(..)
                    | Kind::Decimal(..)
                    | Kind::Packed(..)
                    | Kind::Unsigned(_)
            ) {
                bytes[start - 1..start - 1 + w].copy_from_slice(&layout::encode(ty, &ty.init())?);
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
                if !self.field(field)?.0.same_value_type(ty) {
                    return Err(format!("incompatible shared field {field}"));
                }
                self.vars.get_mut(field).unwrap().0 = ty.clone();
                self.charge(name.len() + field.len() + 64)?;
                self.views
                    .mirrors
                    .entry(field.clone())
                    .or_default()
                    .push((name.into(), start - 1));
                let piece = layout::encode(ty, &self.field(field)?.1)?;
                bytes[start - 1..start - 1 + w].copy_from_slice(&piece);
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
        self.write_view(name, Value::image(bytes))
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
        let piece = layout::encode(ty, &value)?;
        if piece.len() != end - start {
            return Err("invalid positional bytes".into());
        }
        let mut bytes = self.vars[&group[0].0].1.bytes()?;
        bytes[*start..*end].copy_from_slice(&piece);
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
            let raw = &bytes[*a..*b];
            if matches!(t, Kind::Decimal(..)) && self.repair_zoned() {
                edits.push((key, Some(self.decode_local(t, key, raw)?)));
                continue;
            }
            if matches!(t, Kind::Decimal(..))
                && raw.contains(&b' ')
                && raw.iter().all(|b| *b == b' ' || b.is_ascii_digit())
            {
                edits.push((key, None));
                continue;
            }
            edits.push((key, Some(layout::decode(t, key, raw)?)));
        }
        // Commit only after every numeric overlay and the work budget validate.
        for (record, offset, raw) in mirrors {
            let buffer = &mut self.vars.get_mut(record).unwrap().1;
            let mut data = buffer.bytes()?;
            data[offset..offset + raw.len()].copy_from_slice(raw);
            *buffer = Value::image(data);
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

impl Machine<'_> {
    pub(super) fn create_occurrences(&mut self, k: &str, count: usize) -> Res<()> {
        let image = self.field(k)?.1.clone();
        let width = image.bytes()?.len();
        self.charge((width + std::mem::size_of::<Value>()) * count)?;
        self.remaining = self.remaining.checked_sub(count).ok_or("step limit")?;
        self.views
            .occurrences
            .insert(k.into(), (1, vec![image; count]));
        Ok(())
    }
    pub(super) fn select_occurrence(&mut self, k: &str, index: usize) -> Res<()> {
        let (current, images) = self
            .views
            .occurrences
            .get(k)
            .ok_or("expected multiple occurrence DS")?;
        if index == *current {
            return Ok(());
        }
        let next = images
            .get(index - 1)
            .ok_or("occurrence out of bounds")?
            .clone();
        let previous = self.field(k)?.1.clone();
        self.write_view(k, next)?;
        let (current, images) = self.views.occurrences.get_mut(k).unwrap();
        images[*current - 1] = previous;
        *current = index;
        Ok(())
    }
}
