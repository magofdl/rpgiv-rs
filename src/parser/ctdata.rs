//! Named, fixed-width compile-time data. Never tokenize data records as RPG.
use super::*;

#[derive(Default)]
pub(super) struct Data<'a> {
    records: Map<String, Vec<&'a str>>,
    specs: Map<String, (usize, Option<String>)>,
}
impl<'a> Data<'a> {
    pub fn split(src: &'a str) -> Res<(&'a str, Self)> {
        let mut data = Self::default();
        let mut code = src;
        let mut current = None;
        let mut offset = 0;
        for raw in src.split_inclusive('\n') {
            let line = raw.trim_end_matches(['\r', '\n']);
            if line
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("**CTDATA"))
            {
                if current.is_none() {
                    code = &src[..offset]
                }
                let mut parts = line.split_whitespace();
                let first = parts.next().unwrap();
                let name = parts
                    .next()
                    .ok_or("missing CTDATA name")?
                    .to_ascii_uppercase();
                if first.len() != 8
                    || parts.next().is_some()
                    || data.records.insert(name.clone(), vec![]).is_some()
                {
                    return Err("invalid or duplicate CTDATA".into());
                }
                current = Some(name);
            } else if let Some(key) = &current {
                if !line.is_ascii() || line.contains('\t') {
                    return Err("expected ASCII CTDATA record".into());
                }
                data.records.get_mut(key).unwrap().push(line);
            }
            offset += raw.len()
        }
        Ok((code, data))
    }
    pub fn options(&mut self, t: &mut Tokens) -> Res<()> {
        if t.peek() != "DCL-S" || !t.0.iter().any(|v| v == "DIM") {
            return Ok(());
        }
        let mut i = 3;
        let (mut per, mut alt, mut ct) = (None, None, false);
        while i < t.0.len() {
            if t.0[i - 1] == "(" {
                i += 1;
                continue;
            }
            match t.0[i].as_str() {
                "CTDATA" if !ct => {
                    t.0.remove(i);
                    ct = true
                }
                "PERRCD" | "ALT" => {
                    let mut rest = Tokens(t.0.split_off(i));
                    let key = rest.get()?;
                    rest.need("(")?;
                    if key == "ALT" && alt.is_none() {
                        alt = Some(rest.name()?)
                    } else if key == "PERRCD" && per.is_none() {
                        per = Some(rest.size()? as usize)
                    } else {
                        return Err("duplicate data option".into());
                    }
                    rest.need(")")?;
                    t.0.extend(rest.0)
                }
                _ => i += 1,
            }
        }
        if ct || alt.is_some() || per.is_some() {
            if ct == alt.is_some() || !ct && per.is_some() || per == Some(0) {
                return Err("invalid CTDATA options".into());
            }
            if self
                .specs
                .insert(t.0[1].clone(), (per.unwrap_or(1), alt))
                .is_some()
            {
                return Err("duplicate data declaration".into());
            }
        }
        Ok(())
    }
    pub fn load(mut self, body: &mut Block) -> Res<()> {
        if self.specs.is_empty() && self.records.is_empty() {
            return Ok(());
        }
        let mut fields = Map::new();
        let mut alternate = Map::new();
        let mut in_proc = false;
        for (index, s) in body.iter().enumerate() {
            match &s.op {
                Op::Begin(_, true, _) => in_proc = true,
                Op::End(true) => in_proc = false,
                Op::Array(k, ty, n) | Op::OrderedArray(k, ty, n, _)
                    if self.specs.contains_key(k) =>
                {
                    let Kind::Char(w) = ty else {
                        return Err("CTDATA requires CHAR elements".into());
                    };
                    if in_proc || fields.insert(k.clone(), (index, *w, *n as usize)).is_some() {
                        return Err("expected unique global CTDATA array".into());
                    }
                    if let Some(base) = &self.specs[k].1
                        && alternate.insert(base.clone(), k.clone()).is_some()
                    {
                        return Err("multiple ALT arrays".into());
                    }
                }
                _ => (),
            }
        }
        let mut budget = 65535usize;
        for (key, (per, alt)) in &self.specs {
            if alt.is_some() {
                continue;
            }
            let &(index, width, n) = fields.get(key).ok_or("missing CTDATA declaration")?;
            let mut columns = vec![(index, width)];
            if let Some(other) = alternate.remove(key) {
                let &(i, w, count) = fields.get(&other).ok_or("missing ALT declaration")?;
                if n != count || i < index {
                    return Err("invalid ALT dimensions or order".into());
                }
                columns.push((i, w));
            }
            budget = budget
                .checked_sub(n * columns.len())
                .ok_or("CTDATA element limit")?;
            let lines = self.records.remove(key).ok_or("missing CTDATA records")?;
            if lines.len() != n.div_ceil(*per) {
                return Err("CTDATA record count".into());
            }
            let stride = columns.iter().map(|c| c.1).sum::<usize>();
            if n.min(*per) * stride > 65535 {
                return Err("CTDATA record width".into());
            }
            let mut values = vec![Vec::new(); columns.len()];
            for (i, line) in lines.iter().enumerate() {
                let count = (n - i * per).min(*per);
                if line.len() < stride * count || line[stride * count..].trim() != "" {
                    return Err("CTDATA record length".into());
                }
                let mut pos = 0;
                for _ in 0..count {
                    for (out, (_, w)) in values.iter_mut().zip(&columns) {
                        out.push(line[pos..pos + w].to_owned());
                        pos += w;
                    }
                }
            }
            for ((i, _), rows) in columns.into_iter().zip(values) {
                let (name, order) = match &body[i].op {
                    Op::Array(k, ..) => (k.clone(), None),
                    Op::OrderedArray(k, _, _, desc) => (k.clone(), Some(*desc)),
                    _ => return Err("duplicate CTDATA ownership".into()),
                };
                if order.is_some_and(|desc| {
                    rows.windows(2)
                        .any(|w| if desc { w[0] < w[1] } else { w[0] > w[1] })
                }) {
                    return Err("CTDATA out of sequence".into());
                }
                body[i].op = Op::DataArray(name, rows, order);
            }
        }
        if !self.records.is_empty() || !alternate.is_empty() || self.specs.len() != fields.len() {
            return Err("unmatched CTDATA or ALT".into());
        }
        Ok(())
    }
}
