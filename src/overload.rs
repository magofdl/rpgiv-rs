//! Resolve a call from declarations and literals without invoking arguments twice.
use super::*;
use std::collections::BTreeSet;
#[derive(Debug, Default)]
pub(crate) struct Calls {
    pub groups: Map<String, (Kind, Vec<String>)>,
    pub descriptors: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
    pub returns: BTreeSet<String>,
    pub listing: Vec<String>,
}
impl ModuleInfo {
    pub fn overload_listing(&self) -> &[String] {
        &self.calls.listing
    }
}
impl Calls {
    pub fn validate(&self, p: &Program) -> Res<()> {
        let mut types = Map::new();
        for stmt in &p.body {
            if let Op::Prototype(name, ty, target, _) = &stmt.op {
                if self.descriptors.contains(name) || self.returns.contains(name) {
                    let sym = target
                        .strip_prefix("SYM:")
                        .ok_or("calling attributes require local subprocedure")?;
                    if !p.routines.contains_key(sym)
                        || self.hidden.contains(sym) != self.returns.contains(name)
                    {
                        return Err("incompatible local calling convention".into());
                    }
                }
                types.insert(name.clone(), ty);
            }
        }
        for (name, (i, proc)) in &p.routines {
            if !proc {
                continue;
            }
            let ty = match &p.body[*i].op {
                Op::Signature(ty, _) => ty,
                _ => &Kind::Void,
            };
            if self.hidden.contains(name) && *ty == Kind::Void {
                return Err("RTNPARM requires return type".into());
            }
            types.entry(name.clone()).or_insert(ty);
        }
        for (name, (ty, names)) in &self.groups {
            if types.contains_key(name) || names.iter().any(|k| types.get(k).copied() != Some(ty)) {
                return Err(format!("unresolved or incompatible OVERLOAD {name}"));
            }
        }
        Ok(())
    }
}
impl Machine<'_> {
    pub(super) fn overload_target(&self, name: &str, args: &[Expr]) -> Res<Option<String>> {
        let Some((_, list)) = self.current_module().calls.groups.get(name) else {
            return Ok(None);
        };
        let mut selected = None;
        for key in list {
            let params: &[Parameter] = if let Some((_, _, ps)) = self.prototypes.get(key) {
                ps
            } else {
                let resolved = self.private_symbol(key);
                let &(i, true) = self
                    .program
                    .routines
                    .get(resolved.as_ref().unwrap_or(key))
                    .ok_or("missing candidate")?
                else {
                    return Err("expected procedure".into());
                };
                match &self.program.body[i].op {
                    Op::Signature(_, ps) => ps,
                    _ => &[],
                }
            };
            if args.len() > params.len() || params[args.len()..].iter().any(|p| !p.mode.nopass()) {
                continue;
            }
            if args.iter().zip(params).all(|(arg, p)| {
                if p.mode.reference() {
                    return self.reference(arg, p).is_ok();
                }
                if self.check_exact(p, arg).is_err() {
                    return false;
                }
                let val = match arg {
                    Expr::Var(k) => match self.slot(k) {
                        Ok((ty, _)) => ty.init(),
                        Err(_) => return false,
                    },
                    Expr::Lit(v) => v.clone(),
                    _ => return false,
                };
                matches!(
                    (&p.kind, val),
                    (
                        Kind::Char(_) | Kind::VarChar(_),
                        Value::Text(_) | Value::Bytes(_)
                    ) | (Kind::Ind, Value::Flag(_))
                        | (
                            Kind::Decimal(..)
                                | Kind::Packed(..)
                                | Kind::Int
                                | Kind::Int3
                                | Kind::Int20
                                | Kind::Unsigned(_)
                                | Kind::Float(_),
                            Value::Small(_) | Value::Num(_)
                        )
                )
            }) && selected.replace(key.clone()).is_some()
            {
                return Err(format!("ambiguous OVERLOAD {name}"));
            }
        }
        selected
            .map(Some)
            .ok_or_else(|| format!("no matching OVERLOAD {name}"))
    }
}
