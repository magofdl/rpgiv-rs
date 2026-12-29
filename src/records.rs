//! Record fields use qualified names. References point at an existing frame,
//! including when forwarded through several procedure calls.
use super::*;
pub(super) enum NullIndicator {
    Named(String),
    Anonymous(bool),
}
pub(super) struct Target {
    depth: usize,
    key: String,
    readonly: bool,
}
impl Machine<'_> {
    pub(super) fn bind_null(&mut self, k: &str, id: Option<&str>) -> Res<()> {
        let frame = self.frames.last().filter(|f| f.locals.is_some());
        if let Some(id) = id {
            let fields = frame.and_then(|f| f.locals.as_ref()).unwrap_or(&self.vars);
            if !matches!(fields.get(id), Some((Kind::Ind, _))) || self.readonly(id) {
                return Err("NULLIND requires a writable indicator in the same scope".into());
            }
        }
        self.charge(64 + k.len() + id.map_or(0, str::len))?;
        self.frames
            .last_mut()
            .filter(|f| f.locals.is_some())
            .map(|f| &mut f.nulls)
            .unwrap_or(&mut self.nulls)
            .insert(
                k.to_owned(),
                id.map_or(NullIndicator::Anonymous(false), |id| {
                    NullIndicator::Named(id.to_owned())
                }),
            );
        Ok(())
    }
    pub(super) fn null_flag(&mut self, k: &str, write: Option<bool>) -> Res<bool> {
        let mut t = if let Some(target) = self.resolve(k) {
            if !self.frames.last().is_some_and(|f| f.null_refs.contains(k)) {
                return Err("parameter lacks OPTIONS(*NULLIND)".into());
            }
            target
        } else {
            let local = self
                .frames
                .last()
                .is_some_and(|f| f.locals.as_ref().is_some_and(|vars| vars.contains_key(k)));
            Target {
                depth: if local { self.frames.len() } else { 0 },
                key: k.to_owned(),
                readonly: self.readonly(k),
            }
        };
        if write.is_some() && t.readonly {
            return Err("read-only null indicator".into());
        }
        if t.depth == 0
            && let Some(flag) = self.db.null_flags.get(&t.key)
        {
            if write.is_some() {
                return Err("read-only input null indicator".into());
            }
            return Ok(*flag);
        }
        let map = if t.depth == 0 {
            &mut self.nulls
        } else {
            &mut self.frames[t.depth - 1].nulls
        };
        match map.get_mut(&t.key).ok_or("field is not null-capable")? {
            NullIndicator::Anonymous(flag) => {
                if let Some(v) = write {
                    *flag = v
                }
                Ok(*flag)
            }
            NullIndicator::Named(id) => {
                t.key = id.clone();
                if let Some(v) = write {
                    self.store_bound(&t, Value::Flag(v))?
                }
                Ok(matches!(self.bound(&t)?.1, Value::Flag(true)))
            }
        }
    }
    pub(super) fn resolve(&self, k: &str) -> Option<Target> {
        let frame = self.frames.last()?;
        if let Some((root, field)) = k.split_once('.')
            && let Some(file) = frame.files.get(root)
        {
            return Some(Target {
                depth: 0,
                key: format!("{file}.{field}"),
                readonly: true,
            });
        }
        if frame.aliases.is_empty() {
            return None;
        }
        let root = k.split(['.', '(']).next()?;
        let t = frame.aliases.get(root)?;
        Some(Target {
            depth: t.depth,
            key: format!("{}{}", t.key, &k[root.len()..]),
            readonly: t.readonly,
        })
    }
    pub(super) fn bound(&self, t: &Target) -> Res<&(Kind, Value)> {
        if t.depth == 0 && self.views.incomplete.contains(&t.key) {
            return Err("invalid ASCII decimal".into());
        }
        let vars = if t.depth == 0 {
            &self.vars
        } else {
            self.frames[t.depth - 1]
                .locals
                .as_ref()
                .ok_or("invalid reference scope")?
        };
        vars.get(&t.key)
            .ok_or_else(|| format!("unknown target {}", t.key))
    }
    pub(super) fn store_bound(&mut self, t: &Target, v: Value) -> Res<()> {
        if t.readonly {
            return Err("assignment to CONST reference".into());
        }
        if t.depth == 0 && self.views.owner.contains_key(&t.key) {
            return self.write_view(&t.key, v);
        }
        let vars = if t.depth == 0 {
            &mut self.vars
        } else {
            self.frames[t.depth - 1]
                .locals
                .as_mut()
                .ok_or("invalid reference scope")?
        };
        let (ty, target) = vars.get_mut(&t.key).ok_or("unknown target")?;
        *target = ty.cast(v)?;
        Ok(())
    }
    pub(super) fn reference(&self, expr: &Expr, param: &Parameter) -> Res<Target> {
        let Expr::Var(k) = expr else {
            return Err("reference requires a field".into());
        };
        if matches!(param.mode, Mode::VarSize(_)) {
            if !matches!(self.field(k)?.0, Kind::Char(_)) {
                return Err("*VARSIZE requires fixed character field".into());
            }
        } else if !self.compatible_fields(&self.field(k)?.0, &param.kind) {
            return Err(format!("incompatible reference {k}"));
        }
        let mut t = self.resolve(k).unwrap_or_else(|| {
            let local = self
                .frames
                .last()
                .is_some_and(|f| f.locals.as_ref().is_some_and(|l| l.contains_key(k)));
            Target {
                depth: if local { self.frames.len() } else { 0 },
                key: k.clone(),
                readonly: self.readonly(k),
            }
        });
        if param.mode.constant() {
            t.readonly = true
        } else if t.readonly {
            return Err("mutable reference to CONST".into());
        }
        self.bound(&t)?;
        Ok(t)
    }
    pub(super) fn declare_record(&mut self, k: &str, t: &Kind, level: u8) -> Res<()> {
        if level > 16 {
            return Err("record depth limit".into());
        }
        self.declare(k.to_owned(), t, t.init())?;
        if let Kind::Record(layout) = t {
            let fields = self
                .layout(layout)
                .ok_or_else(|| format!("unknown template {layout}"))?;
            for (name, ty, n) in fields {
                let path = format!("{k}.{name}");
                if *n == 0 {
                    self.declare_record(&path, ty, level + 1)?
                } else {
                    for i in 1..=*n {
                        self.declare_record(&format!("{path}({i})"), ty, level + 1)?
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn reset(&mut self, k: &str, src: Option<&str>) -> Res<()> {
        let ty = &self.field(k)?.0;
        if let Some(s) = src
            && !self.compatible_fields(&self.field(s)?.0, ty)
        {
            return Err("incompatible record assignment".into());
        }
        if let Kind::Record(layout) = ty {
            let fields = self.layout(layout).ok_or("unknown template")?;
            for (name, _, n) in fields {
                for idx in 1..=(*n).max(1) {
                    let suffix = if *n == 0 {
                        format!(".{name}")
                    } else {
                        format!(".{name}({idx})")
                    };
                    self.reset(
                        &format!("{k}{suffix}"),
                        src.map(|s| format!("{s}{suffix}")).as_deref(),
                    )?
                }
            }
            Ok(())
        } else {
            let v = if let Some(from) = src {
                self.field(from)?.1.clone()
            } else {
                let defaults = self
                    .frames
                    .last()
                    .filter(|f| f.locals.as_ref().is_some_and(|vars| vars.contains_key(k)))
                    .map(|f| &f.defaults)
                    .unwrap_or(&self.defaults);
                defaults.get(k).cloned().unwrap_or_else(|| ty.init())
            };
            self.assign(k, v)
        }
    }
    pub(super) fn lookup(&mut self, args: &[Expr]) -> Res<Value> {
        let target = self.eval(&args[0])?;
        let Expr::Var(k) = &args[1] else {
            return Err("expected array".into());
        };
        let start = if let Some(e) = args.get(2) {
            functions::positive(self.eval(e)?)?
        } else {
            1
        };
        let count = if let Some(e) = args.get(3) {
            Some(functions::positive(self.eval(e)?)?)
        } else {
            None
        };
        let end = count
            .map_or(Some(65535), |n| start.checked_add(n - 1))
            .ok_or("array index out of bounds")?;
        if end > 65535
            || start > end
            || self.field(&format!("{k}({start})")).is_err()
            || count.is_some() && self.field(&format!("{k}({end})")).is_err()
        {
            return Err("array index out of bounds".into());
        }
        for idx in start..=end {
            self.tick()?;
            let Ok((_, val)) = self.field(&format!("{k}({idx})")) else {
                break;
            };
            if matches!(binary("=", val.clone(), target.clone())?, Value::Flag(true)) {
                return decimal(&idx.to_string());
            }
        }
        Ok(Value::Small(Compact::ZERO))
    }
}

impl Machine<'_> {
    pub(super) fn copy_argument(&mut self, src: &str, dest: &str, out: &mut Fields) -> Res<()> {
        let (ty, value) = self.field(src)?.clone();
        self.charge(match ty {
            Kind::Char(w) | Kind::VarChar(w) => w,
            _ => 64,
        })?;
        if out.insert(dest.to_owned(), (ty.clone(), value)).is_some() {
            return Err("duplicate argument".into());
        }
        if let Kind::Record(layout) = ty {
            for (field, _, n) in self.layout(&layout).ok_or("unknown record layout")? {
                for i in 1..=(*n).max(1) {
                    let suffix = if *n == 0 {
                        format!(".{field}")
                    } else {
                        format!(".{field}({i})")
                    };
                    self.copy_argument(&format!("{src}{suffix}"), &format!("{dest}{suffix}"), out)?
                }
            }
        }
        Ok(())
    }
}

impl Machine<'_> {
    /// Stage all conversions before writing. A failed cast cannot leave half a record.
    pub(super) fn correspond(&mut self, dest: &str, src: &str) -> Res<()> {
        for name in [dest, src] {
            if !matches!(self.field(name)?.0, Kind::Record(_)) {
                return Err(format!("EVAL-CORR requires a record: {name}"));
            }
        }
        let mut fields = vec![];
        self.leaves(dest, &mut fields)?;
        let mut writes = vec![];
        for field in fields {
            self.tick()?;
            let source = format!("{src}{}", &field[dest.len()..]);
            let Ok((_, value)) = self.field(&source) else {
                continue;
            };
            let kind = &self.field(&field)?.0;
            let converted = kind
                .cast(value.clone())
                .map_err(|e| format!("EVAL-CORR {field}: {e}"))?;
            writes.push((field, converted))
        }
        if writes.is_empty() {
            return Err("EVAL-CORR has no common fields".into());
        }
        for (field, value) in writes {
            self.assign(&field, value)?
        }
        Ok(())
    }
}

impl Machine<'_> {
    pub(super) fn check_exact(&self, p: &Parameter, e: &Expr) -> Res<()> {
        if matches!(p.mode, Mode::Adjusted { exact: true, .. })
            && let Kind::Char(max) | Kind::VarChar(max) = p.kind
        {
            let width = match e {
                Expr::Var(k) => match self.field(k)?.0 {
                    Kind::Char(w) | Kind::VarChar(w) => w,
                    _ => return Err("*EXACT requires character data".into()),
                },
                Expr::Lit(Value::Text(v)) => v.len(),
                _ => return Err("*EXACT requires a field or literal".into()),
            };
            if width > max {
                return Err("*EXACT argument exceeds parameter width".into());
            }
        }
        Ok(())
    }
}
impl Parameter {
    pub(super) fn input(&self, value: Value) -> Res<Value> {
        let Mode::Adjusted { trim, right, .. } = self.mode else {
            return self.kind.cast(value);
        };
        let bytes = value.bytes()?;
        let part = if trim { trim_blanks(&bytes) } else { &bytes };
        if right && let Kind::Char(width) = self.kind {
            let n = width.min(part.len());
            let mut out = vec![b' '; width];
            out[width - n..].copy_from_slice(&part[part.len() - n..]);
            return Ok(Value::image(out));
        }
        self.kind.cast(Value::image(part.to_vec()))
    }
}
impl Machine<'_> {
    pub(super) fn bind_static(
        &mut self,
        pc: usize,
        k: &str,
        t: &Kind,
        init: Option<&Expr>,
    ) -> Res<()> {
        let key = format!(":static:{pc}");
        if !self.vars.contains_key(&key) {
            let value = if let Some(expr) = init {
                t.cast(self.for_target(t, expr)?)?
            } else {
                t.init()
            };
            self.charge(128 + value.render().len())?;
            if self.reset_targets.contains(k) {
                self.initial.insert(key.clone(), value.clone());
            }
            self.vars.insert(key.clone(), (t.clone(), value));
        }
        let frame = self.frames.last_mut().ok_or("STATIC outside procedure")?;
        if frame.locals.as_ref().is_none_or(|l| l.contains_key(k)) || frame.aliases.contains_key(k)
        {
            return Err(format!("duplicate {k}"));
        }
        if let Some(v) = self.initial.get(&key) {
            frame.initial.insert(k.into(), v.clone());
        }
        frame.aliases.insert(
            k.to_owned(),
            Target {
                depth: 0,
                key,
                readonly: false,
            },
        );
        Ok(())
    }
}
