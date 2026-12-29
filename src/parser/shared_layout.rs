//! Type-only files and consecutive fields of simple aligned scalar structures.
use super::*;
use crate::check::pointers::{Shape, linked_layout, temporal_format};
#[derive(Default)]
pub(super) struct Layout {
    options: Row,
    saved: Map<String, Vec<Option<String>>>,
    pub(super) type_files: std::collections::BTreeSet<String>,
    pub(super) fields: Map<String, Shape>,
    block: Option<(String, Option<String>)>,
}
pub(super) fn kind(s: &Shape) -> Kind {
    match s {
        Shape::Scalar(t) => t.clone(),
        Shape::Binary(5, true) => Kind::Int5,
        Shape::Binary(..) => Kind::Int,
        Shape::Temporal(_, n) => Kind::Char(*n),
    }
}
impl Layout {
    pub fn formats(&mut self, mut t: Tokens, set: bool) -> Res<()> {
        let mut used = std::collections::BTreeSet::new();
        while !t.0.is_empty() {
            let k = t.get()?;
            let code = match k.as_str() {
                "DATFMT" => 'L',
                "TIMFMT" => 'T',
                _ => return Err("unsupported format directive".into()),
            };
            if !used.insert(k.clone()) {
                return Err("duplicate format directive keyword".into());
            }
            let history = self.saved.entry(k.clone()).or_default();
            if set {
                t.need("(")?;
                let v = t.get()?;
                t.need(")")?;
                if history.len() >= 64 || temporal_format(code, Some(&v)).is_none() {
                    return Err("invalid format or nesting limit".into());
                }
                history.push(self.options.insert(k, v));
            } else if let Some(v) = history.pop().ok_or("unmatched /RESTORE")? {
                self.options.insert(k, v);
            } else {
                self.options.remove(&k);
            }
        }
        if used.is_empty() {
            return Err("missing format keyword".into());
        }
        Ok(())
    }
    pub fn finish(&self) -> Res<()> {
        if self.block.is_some() {
            return Err("unclosed aligned DS".into());
        }
        Ok(())
    }
    pub fn resolve(&self, a: &[&str]) -> Option<Shape> {
        match a {
            [
                "PACKED",
                "(",
                "%LEN",
                "(",
                a,
                ")",
                ":",
                "%DECPOS",
                "(",
                b,
                ")",
                ")",
            ] if a == b => match self.fields.get(*a)? {
                Shape::Scalar(Kind::Packed(p, s) | Kind::Decimal(p, s)) => {
                    Some(Shape::Scalar(Kind::Packed(*p, *s)))
                }
                _ => None,
            },
            ["LIKE", "(", field, ")"] => self.fields.get(*field).cloned(),
            ["DATE"] => temporal_format('L', self.options.get("DATFMT").map(String::as_str)),
            ["TIME"] => temporal_format('T', self.options.get("TIMFMT").map(String::as_str)),
            ["DATE", "(", fmt, ")"] => temporal_format('L', Some(fmt)),
            ["TIME", "(", fmt, ")"] => temporal_format('T', Some(fmt)),
            ["TIMESTAMP"] => temporal_format('Z', None),
            _ => None,
        }
    }
    pub fn adapt(
        &mut self,
        t: &mut Tokens,
        body: &mut Block,
        line: usize,
        members: &Row,
        shared: &mut shared::Shared,
    ) -> Res<bool> {
        if t.peek() == "CTL-OPT" {
            let mut rest = VecDeque::new();
            rest.push_back(t.get()?);
            while !t.0.is_empty() {
                let k = t.get()?;
                if matches!(k.as_str(), "EXTBININT" | "DATFMT" | "TIMFMT") {
                    t.need("(")?;
                    let v = t.get()?;
                    t.need(")")?;
                    let supported = match k.as_str() {
                        "DATFMT" => temporal_format('L', Some(&v)).is_some(),
                        "TIMFMT" => temporal_format('T', Some(&v)).is_some(),
                        _ => matches!(v.as_str(), "*YES" | "*NO"),
                    };
                    if !supported {
                        return Err("unsupported layout option".into());
                    }
                    self.options.insert(k, v);
                } else {
                    rest.push_back(k)
                }
            }
            t.0 = rest;
            return Ok(t.0.len() == 1);
        }
        if let Some((prefix, prev)) = &self.block {
            if t.0.len() == 1 && t.peek() == "END-DS" {
                self.block = None;
                return Ok(true);
            }
            let name = format!("{prefix}{}", t.name()?);
            let ty = if let Some(ty) =
                self.resolve(&t.0.iter().map(String::as_str).collect::<Vec<_>>())
            {
                ty
            } else {
                let k = t.kind()?;
                if !t.0.is_empty()
                    || !matches!(k, Kind::Char(_) | Kind::Packed(..) | Kind::Decimal(..))
                {
                    return Err("unsupported aligned member".into());
                }
                Shape::Scalar(k)
            };
            if let Some(prev) = prev {
                shared.next.insert(prev.clone(), name.clone());
            }
            body.push(Statement {
                line,
                op: Op::Declare(name.clone(), kind(&ty), None),
            });
            shared.shapes.insert(name.clone(), ty);
            self.block = Some((prefix.clone(), Some(name)));
            return Ok(true);
        }
        let args = t.0.iter().map(String::as_str).collect::<Vec<_>>();
        if let ["DCL-F", name, rest @ ..] = args.as_slice()
            && rest.contains(&"USROPN")
            && rest.contains(&"PREFIX")
        {
            let mut args = Tokens(t.0.iter().skip(2).cloned().collect());
            let mut source = name.to_string();
            let mut prefix = None;
            let mut skip = 0usize;
            while !args.0.is_empty() {
                match args.get()?.as_str() {
                    "USROPN" => (),
                    "USAGE" => {
                        args.need("(")?;
                        args.need("*INPUT")?;
                        args.need(")")?;
                    }
                    "EXTDESC" => {
                        args.need("(")?;
                        source = args.literal_name()?;
                        args.need(")")?;
                    }
                    "RENAME" => {
                        args.need("(")?;
                        args.name()?;
                        args.need(":")?;
                        args.name()?;
                        args.need(")")?;
                    }
                    "PREFIX" if prefix.is_none() => {
                        args.need("(")?;
                        prefix = Some(
                            args.get()?
                                .trim_start_matches(char::from(39))
                                .to_uppercase(),
                        );
                        if args.eat(":") {
                            skip = args.size()? as usize;
                        }
                        args.need(")")?;
                    }
                    _ => return Err("unsupported layout-only file keyword".into()),
                }
            }
            let dds = members
                .get(&format!("DDS:{source}"))
                .ok_or("missing prefixed DDS")?;
            let prefix = prefix.ok_or("missing prefix")?;
            for (n, ty) in linked_layout(&source, dds, true, &self.options)? {
                let key = format!(
                    "{prefix}{}",
                    n.get(skip..).ok_or("invalid prefix replacement")?
                );
                if self.fields.insert(key.clone(), ty).is_some() {
                    return Err(format!("ambiguous linked field {key}"));
                }
            }
            self.type_files.insert(name.to_string());
            return Ok(true);
        }
        let (file, disk) = match args.as_slice() {
            ["DCL-DS", name, "QUALIFIED", "ALIGN"] => {
                self.block = Some((format!("{name}."), None));
                return Ok(true);
            }
            ["DCL-DS", _, "ALIGN"] => {
                self.block = Some((String::new(), None));
                return Ok(true);
            }
            ["DCL-F", file, "USAGE", "(", "*INPUT", ")"] => (*file, true),
            ["DCL-DS", _, "EXTNAME", "(", id, ")", "TEMPLATE", "END-DS"] => (
                id.strip_prefix('\'')
                    .ok_or("expected external file literal")?,
                false,
            ),
            _ => return Ok(false),
        };
        let file = file.to_uppercase();
        let Some(dds) = members.get(&format!("DDS:{file}")) else {
            return Ok(false);
        };
        let Ok(fields) = linked_layout(&file, dds, disk, &self.options) else {
            return Ok(false);
        };
        let special = dds
            .lines()
            .any(|s| matches!(s.as_bytes().get(34), Some(b'B' | b'L' | b'T' | b'Z')));
        for (key, ty) in fields {
            if self.fields.insert(key.clone(), ty.clone()).is_some() {
                return Err(format!("ambiguous linked field {key}"));
            }
            if special && disk {
                body.push(Statement {
                    line,
                    op: Op::Declare(key, kind(&ty), None),
                });
            }
        }
        Ok(special)
    }
}
