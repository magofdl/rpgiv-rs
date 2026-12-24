//! Restricted linked data pointers. Imported structures share named members,
//! never host addresses. Layouts must agree before execution.
use super::*;
#[derive(Default, Debug)]
pub(crate) struct Shared {
    exports: Map<String, Vec<(String, Kind)>>,
    imports: Map<String, Vec<(String, Kind)>>,
    pub(crate) views: Map<String, (String, bool)>,
    pointers: std::collections::BTreeSet<String>,
}
impl Shared {
    pub(crate) fn merge(&mut self, other: Self) -> Res<()> {
        if !other.exports.is_empty() || !self.imports.is_empty() {
            return Err("only driver exports supported for shared data".into());
        }
        for (name, fields) in other.imports {
            if self.exports.get(&name) != Some(&fields) {
                return Err(format!("missing or incompatible shared structure {name}"));
            }
        }
        for (name, v) in other.views {
            if !self.pointers.contains(&v.0) || self.views.insert(name, v).is_some() {
                return Err("missing pointer or duplicate based view".into());
            }
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct State {
    pub shared: Shared,
    block: Option<(String, bool)>,
    interface: bool,
    procedure: bool,
    external: Vec<String>,
    templates: Map<String, VecDeque<String>>,
}
impl State {
    pub fn finish(self) -> Res<Shared> {
        if self.block.is_some() || self.interface {
            return Err("unfinished shared declaration".into());
        }
        Ok(self.shared)
    }
    pub fn adapt(&mut self, t: &mut Tokens, body: &mut Block, line: usize) -> Res<bool> {
        let a = t.0.iter().map(String::as_str).collect::<Vec<_>>();
        let mut emit = |op| body.push(Statement { line, op });
        if let Some((ds, export)) = &self.block {
            if a == ["END-DS"] {
                self.block = None;
                return Ok(true);
            }
            let name = t.name()?;
            let ty = match t.get()?.as_str() {
                "POINTER" => Kind::Pointer,
                "IND" => Kind::Ind,
                _ => return Err("shared DS supports only pointers and indicators".into()),
            };
            if !t.0.is_empty() {
                return Err("unsupported shared member keywords".into());
            }
            if ty == Kind::Pointer && !self.shared.pointers.insert(name.clone()) {
                return Err("duplicate shared pointer".into());
            }
            let map = if *export {
                &mut self.shared.exports
            } else {
                &mut self.shared.imports
            };
            map.get_mut(ds).unwrap().push((name.clone(), ty.clone()));
            if *export {
                emit(Op::Declare(name, ty, None))
            }
            return Ok(true);
        }
        if self.interface {
            if a == ["END-PI"] {
                self.interface = false;
                return Ok(true);
            }
            let name = t.name()?;
            let ty = t.kind()?;
            if !matches!(ty, Kind::Char(_)) || !t.0.is_empty() {
                return Err("linked cycle PI requires simple CHAR inputs".into());
            }
            emit(Op::Declare(
                name.clone(),
                ty,
                Some(Expr::Context(Box::new(Expr::Lit(Value::Text(name))))),
            ));
            return Ok(true);
        }
        match a.as_slice() {
            ["DCL-PROC", ..] => self.procedure = true,
            ["DCL-PI", name] if !self.procedure && *name != "*N" => {
                self.interface = true;
                return Ok(true);
            }
            ["DCL-DS", name, "ALIGN", mode @ ("IMPORT" | "EXPORT")] if !self.procedure => {
                let export = *mode == "EXPORT";
                let map = if export {
                    &mut self.shared.exports
                } else {
                    &mut self.shared.imports
                };
                if map.insert(name.to_string(), vec![]).is_some() {
                    return Err("duplicate shared DS".into());
                }
                self.block = Some((name.to_string(), export));
                return Ok(true);
            }
            ["DCL-DS", name, rest @ ..]
                if rest.contains(&"EXTNAME") && rest.contains(&"TEMPLATE") =>
            {
                if !rest.contains(&"QUALIFIED") {
                    self.external.push(name.to_string())
                }
                if rest.last() == Some(&"END-DS") {
                    t.0.pop_back();
                    let mut d = Declarations::default();
                    emit(
                        d.statement(Tokens(t.0.clone()))?
                            .ok_or("invalid external template")?,
                    );
                    return Ok(true);
                }
            }
            ["DCL-PR", name, "END-PR"] => {
                emit(Op::Prototype(
                    name.to_string(),
                    Kind::Void,
                    format!("SYM:{name}"),
                    vec![],
                ));
                return Ok(true);
            }
            ["DCL-S", name, .., "TEMPLATE"] if !self.procedure => {
                let ty: VecDeque<_> = t.0.iter().skip(2).take(a.len() - 3).cloned().collect();
                let mut spec = Tokens(ty.clone());
                if spec.eat("LIKE") {
                    spec.need("(")?;
                    spec.field_name()?;
                    spec.need(")")?;
                } else {
                    spec.kind()?;
                }
                if !spec.0.is_empty() {
                    return Err("unsupported scalar template keywords".into());
                }
                if self.templates.insert(name.to_string(), ty).is_some() {
                    return Err("duplicate scalar template".into());
                }
                return Ok(true);
            }
            ["DCL-S", name, ty @ .., "BASED", "(", ptr, ")"] if !self.procedure => {
                if !self.shared.pointers.contains(*ptr) {
                    return Err(format!("unknown shared pointer {ptr}"));
                }
                let (src, packed) = match ty {
                    ["LIKE", "(", s, ")"] => (*s, false),
                    [
                        "PACKED",
                        "(",
                        "%LEN",
                        "(",
                        s,
                        ")",
                        ":",
                        "%DECPOS",
                        "(",
                        b,
                        ")",
                        ")",
                    ] if s == b => (*s, true),
                    _ => return Err("unsupported BASED type".into()),
                };
                let mut spec = Tokens(
                    self.templates
                        .get(src)
                        .ok_or("missing scalar template")?
                        .clone(),
                );
                let op = if spec.eat("LIKE") {
                    spec.need("(")?;
                    let mut path = spec.field_name()?;
                    spec.need(")")?;
                    if !path.contains('.') {
                        let [ds] = self.external.as_slice() else {
                            return Err("expected one unqualified EXTNAME template".into());
                        };
                        path = format!("{ds}.{path}")
                    }
                    Op::Like(name.to_string(), path, None)
                } else {
                    let kind = spec.kind()?;
                    if packed {
                        return Err("expected LIKE template for packed projection".into());
                    }
                    Op::Declare(name.to_string(), kind, None)
                };
                if !spec.0.is_empty()
                    || self
                        .shared
                        .views
                        .insert(name.to_string(), (ptr.to_string(), packed))
                        .is_some()
                {
                    return Err("invalid based template or duplicate view".into());
                }
                emit(op);
                return Ok(true);
            }
            [ptr, "=", "%ADDR", "(", target, ")"] if self.shared.pointers.contains(*ptr) => {
                emit(Op::BindData(ptr.to_string(), target.to_string()));
                return Ok(true);
            }
            [ptr, "=", ..] if self.shared.pointers.contains(*ptr) => {
                return Err("shared data pointer requires %ADDR(global)".into());
            }
            _ => (),
        }
        Ok(false)
    }
}
