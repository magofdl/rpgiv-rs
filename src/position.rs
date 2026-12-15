//! Global fixed-position fields share a synthetic ASCII backing record.
use super::*;
#[derive(Default)]
pub(super) struct Views {
    pub(super) owner: Map<String, usize>,
    groups: Vec<Vec<(String, usize, usize)>>,
}
impl Machine<'_> {
    pub(super) fn positioned(
        &mut self,
        name: &str,
        len: usize,
        fields: &[(String, Kind, usize)],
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
            self.declare(field.clone(), ty, ty.init())?;
            group.push((field.clone(), start - 1, start - 1 + w));
        }
        for (k, _, _) in &group {
            self.views.owner.insert(k.clone(), self.views.groups.len());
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
        for (key, a, b) in group {
            if *a >= *end || *b <= *start {
                continue;
            }
            let t = &self.vars[key].0;
            let mut raw = bytes[*a..*b].to_owned();
            if let Kind::Decimal(_, scale) = t {
                super::layout::decode_decimal(&mut raw, *scale)?;
            }
            edits.push((key, Self::convert_as(t, key, &raw)?));
        }
        for (key, v) in edits {
            self.vars.get_mut(key).unwrap().1 = v
        }
        Ok(())
    }
}
