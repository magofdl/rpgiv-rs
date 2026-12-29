//! Source expansion is restricted to explicitly supplied in-memory members.
use super::*;
pub fn parse_with_members(src: &str, members: &Row) -> Res<Program> {
    parse(&expand_members(src, members)?)
}
pub(crate) fn expand_members(src: &str, members: &Row) -> Res<String> {
    expand_source(src, members, false)
}
pub(crate) fn expand_source(src: &str, members: &Row, legacy: bool) -> Res<String> {
    expand_tracking(src, members, legacy, &mut |_, _| true)
}
pub(crate) fn expand_tracking(
    src: &str,
    members: &Row,
    legacy: bool,
    visit: &mut dyn FnMut(&str, bool) -> bool,
) -> Res<String> {
    fn expand(
        visit: &mut dyn FnMut(&str, bool) -> bool,
        data: &mut Option<bool>,
        src: &str,
        members: &Row,
        out: &mut String,
        depth: u8,
        state: &mut Expansion,
    ) -> Res<()> {
        if depth > state.limit.unwrap_or(16) {
            return Err("copy nesting limit".into());
        }
        let mut branches = Vec::<BranchState>::new();
        state.budget = state
            .budget
            .checked_sub(src.len() + 1)
            .ok_or("expansion work limit")?;
        for (i, line) in src.lines().enumerate() {
            if data.is_none() && depth > 0 && i == 0 && line.trim().eq_ignore_ascii_case("**free") {
                continue;
            }
            if line.get(..8).is_some_and(|s| {
                s.eq_ignore_ascii_case("**CTDATA") || s.eq_ignore_ascii_case("**FTRANS")
            }) && branches.is_empty()
            {
                *data = Some(true)
            }
            if data.is_some() && line.starts_with("**") {
                *data = Some(true)
            }
            let directive = if *data == Some(true) {
                ""
            } else if line.get(..6).is_some_and(|s| {
                s.is_ascii()
                    && s[..5].trim().bytes().all(|b| b.is_ascii_digit())
                    && matches!(
                        s.as_bytes()[5].to_ascii_uppercase(),
                        b' ' | b'C' | b'F' | b'I' | b'O'
                    )
            }) && line.get(6..).is_some_and(|s| s.starts_with('/'))
            {
                &line[6..]
            } else {
                line
            };
            let mut words = directive.split_whitespace();
            let word = words.next().unwrap_or("").to_ascii_uppercase();
            if data.is_none() && word.starts_with('/') && !word.starts_with("//") {
                let rest = directive.trim_start()[word.len()..]
                    .split("//")
                    .next()
                    .unwrap()
                    .trim()
                    .to_ascii_uppercase();
                match state
                    .directive(&word, &rest, &mut branches)
                    .map_err(|e| format!("line {}: {e}", i + 1))?
                {
                    Action::End => {
                        branches.clear();
                        break;
                    }
                    Action::Skip => {
                        out.push('\n');
                        continue;
                    }
                    Action::Keep => (),
                }
            }
            if branches.last().is_some_and(|b| !b.active) {
                out.push('\n');
                continue;
            }
            if data.is_none()
                && word == "CTL-OPT"
                && line.trim_start()[7..]
                    .trim_start()
                    .to_ascii_uppercase()
                    .starts_with("COPYNEST")
            {
                let code = line.split("//").next().unwrap().trim().to_ascii_uppercase();
                let n = code["CTL-OPT".len()..]
                    .trim()
                    .strip_prefix("COPYNEST")
                    .and_then(|s| s.trim().strip_prefix('('))
                    .and_then(|s| s.strip_suffix(");"))
                    .and_then(|s| s.trim().parse::<u8>().ok())
                    .filter(|n| (1..=16).contains(n))
                    .ok_or("expected standalone COPYNEST(1..16)")?;
                if depth != 0 || state.copied || state.limit.replace(n).is_some() {
                    return Err("late or duplicate COPYNEST".into());
                }
                out.push('\n');
                continue;
            }
            match word.as_str() {
                "/COPY" | "/INCLUDE" => {
                    state.copied = true;
                    let token = words.next().ok_or("missing member")?;
                    let key = if token.starts_with(['\'', '"']) {
                        token[1..]
                            .strip_suffix(&token[..1])
                            .ok_or("unclosed member name")?
                    } else {
                        token
                    }
                    .to_ascii_uppercase();
                    if key.is_empty() {
                        return Err("missing member".into());
                    }
                    if words.next().is_some_and(|s| !s.starts_with("//")) {
                        return Err("invalid copy directive".into());
                    }
                    if !visit(&key, members.contains_key(&key)) {
                        continue;
                    }
                    let member = members
                        .get(&key)
                        .ok_or_else(|| format!("missing member {key}"))?;
                    expand(visit, data, member, members, out, depth + 1, state)?;
                }
                _ => {
                    if out.len() + line.len() + 1 > 1_000_000 {
                        return Err("expanded source limit".into());
                    }
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
        if !branches.is_empty() {
            return Err("unterminated /IF".into());
        }
        if out.len() > 1_000_000 {
            return Err("expanded source limit".into());
        }
        Ok(())
    }
    let mut out = String::new();
    expand(
        visit,
        &mut legacy.then_some(false),
        src,
        members,
        &mut out,
        0,
        &mut Expansion {
            budget: 2_000_000,
            limit: None,
            copied: false,
            defined: Default::default(),
        },
    )?;
    Ok(out)
}

/// Assemble one main source and up to 31 NOMAIN service sources in memory.
/// Service helpers are scoped by unit. Global fields share a namespace.
pub fn link_modules(main: &str, modules: &[&str], members: &Row) -> Res<Program> {
    if modules.len() > 31 {
        return Err("module count limit".into());
    }
    let mut root = parser::parse_unit(&expand_members(main, members)?, Some(members), 0)?;
    let mut owners = Map::new();
    let mut private = std::collections::BTreeSet::new();
    let mut globals = vec![];
    let mut services = vec![];
    let mut prototypes = Map::new();
    let mut externals = Map::new();
    for (unit, src) in modules.iter().enumerate() {
        let mut p = parser::parse_unit(&expand_members(src, members)?, Some(members), unit + 1)
            .map_err(|e| format!("module {}: {e}", unit + 1))?;
        if p.edit != root.edit {
            return Err("mixed module edit options unsupported".into());
        }
        if p.user_nulls != root.user_nulls
            && p.body
                .iter()
                .any(|s| matches!(s.op, Op::File(_) | Op::QualifiedFile(_)))
        {
            return Err("conflicting ALWNULL modes for module files".into());
        }
        let mut duplicate = std::collections::BTreeSet::new();
        for (k, binding) in &p.shared.views {
            if root.shared.views.get(k) == Some(binding)
                && matches!(
                    p.shared.shapes.get(k),
                    Some(check::pointers::Shape::Scalar(Kind::Char(_)))
                )
                && root.shared.shapes.get(k) == p.shared.shapes.get(k)
            {
                duplicate.insert(k.clone());
            }
        }
        for k in &duplicate {
            p.shared.views.remove(k);
        }
        p.body
            .retain(|s| !matches!(&s.op,Op::Declare(k,_,_) if duplicate.remove(k)));
        root.shared.merge(p.shared)?;
        let entry = p
            .body
            .iter()
            .position(|s| matches!(s.op, Op::Entry(None)))
            .ok_or("service requires NOMAIN")?;
        // Inline layouts are private to the parser invocation that numbered them.
        for s in &mut p.body {
            if let Op::Declare(_, Kind::Record(id), _) = &mut s.op
                && id.starts_with("@inline:")
            {
                *id = format!("#{unit}:{id}");
            }
            if let Op::Begin(name, proc, _) = &mut s.op {
                if !*proc {
                    return Err("service subroutines unsupported".into());
                }
                if !p.exports.contains(name) {
                    private.insert(name.clone());
                    *name = format!("#{}:{name}", unit + 1)
                }
                owners.insert(name.clone(), unit + 1);
            }
        }
        for (mut name, layout) in p.templates {
            if name.starts_with("@inline:") {
                name = format!("#{unit}:{name}");
            }
            if let Some(old) = root.templates.insert(name.clone(), layout.clone())
                && old != layout
            {
                return Err(format!("conflicting template {name}"));
            }
        }
        root.modules.extend(p.modules);
        root.exports.extend(p.exports);
        services.extend(p.body.drain(entry + 1..));
        p.body.pop();
        globals.extend(p.body);
    }
    globals.extend(root.body);
    globals.extend(services);
    let mut body = vec![];
    let mut inside = false;
    for s in globals {
        match &s.op {
            Op::Begin(..) => inside = true,
            Op::End(..) => inside = false,
            Op::Prototype(name, ty, target, params) if !inside => {
                let signature = (
                    ty.clone(),
                    target.clone(),
                    params
                        .iter()
                        .map(|p| (p.kind.clone(), p.mode.clone()))
                        .collect::<Vec<_>>(),
                );
                if let Some(old) = prototypes.insert(name.clone(), signature.clone()) {
                    if old != signature {
                        return Err(format!("conflicting prototype {name}"));
                    }
                    continue;
                }
            }
            Op::ExternalDs(name, id, q, true) if !inside => {
                if let Some(old) = externals.insert(name.clone(), (id.clone(), *q)) {
                    if old != (id.clone(), *q) {
                        return Err(format!("conflicting template {name}"));
                    }
                    continue;
                }
            }
            _ => (),
        }
        body.push(s)
    }
    for s in &body {
        if let Op::Prototype(_, _, ptr, _) = &s.op
            && let Some(symbol) = ptr.strip_prefix("SYM:")
            && private.contains(symbol)
            && !root.exports.contains(symbol)
        {
            return Err(format!("procedure requires EXPORT: {symbol}"));
        }
    }
    let mut p = parser::link(body, root.templates, root.exports)?;
    let mut model = None;
    for module in &root.modules {
        if let Some(value @ ("*TERASPACE" | "*SNGLVL")) = module.first("STGMDL")
            && model.replace(value).is_some_and(|old| old != value)
        {
            return Err("conflicting module storage models".into());
        }
    }
    p.modules = root.modules;
    p.edit = root.edit;
    p.user_nulls = root.user_nulls;
    p.shared = root.shared;
    p.owners = owners;
    Ok(p)
}

// Symbols are shared across copies. Conditional blocks must balance in each member.
struct Expansion {
    limit: Option<u8>,
    copied: bool,
    budget: usize,
    defined: std::collections::BTreeSet<String>,
}
struct BranchState {
    parent: bool,
    active: bool,
    taken: bool,
    fallback: bool,
}
enum Action {
    Keep,
    Skip,
    End,
}
impl Expansion {
    fn symbol(name: &str) -> Res<&str> {
        if name.is_empty()
            || name.len() > 100
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_#$@".contains(&c))
            || name.as_bytes()[0].is_ascii_digit()
        {
            return Err("invalid condition name".into());
        }
        Ok(name)
    }
    fn condition(&self, expr: &str) -> Res<bool> {
        let (op, neg) = expr
            .strip_prefix("NOT ")
            .map_or((expr, false), |x| (x.trim(), true));
        let name = op
            .strip_prefix("DEFINED")
            .and_then(|x| x.trim().strip_prefix('('))
            .and_then(|x| x.strip_suffix(')'))
            .ok_or("unsupported compiler condition")?
            .trim();
        let found = name == "*ILERPG" || self.defined.contains(Self::symbol(name)?);
        Ok(found != neg)
    }
    fn directive(&mut self, word: &str, arg: &str, stack: &mut Vec<BranchState>) -> Res<Action> {
        let active = stack.last().is_none_or(|b| b.active);
        match word {
            "/IF" => {
                if stack.len() >= 64 {
                    return Err("conditional nesting limit".into());
                }
                let take = self.condition(arg)?;
                stack.push(BranchState {
                    parent: active,
                    active: active && take,
                    taken: take,
                    fallback: false,
                });
            }
            "/ELSEIF" | "/ELSE" => {
                let b = stack.last_mut().ok_or("unmatched conditional arm")?;
                if b.fallback {
                    return Err("conditional arm after /ELSE".into());
                }
                b.fallback = word == "/ELSE";
                if b.fallback && !arg.is_empty() {
                    return Err("unexpected /ELSE operand".into());
                }
                let take = b.fallback || self.condition(arg)?;
                b.active = b.parent && !b.taken && take;
                b.taken |= take;
            }
            "/ENDIF" => {
                if !arg.is_empty() || stack.pop().is_none() {
                    return Err("invalid /ENDIF".into());
                }
            }
            _ if !active => (),
            "/DEFINE" => {
                self.defined.insert(Self::symbol(arg)?.into());
            }
            "/UNDEFINE" => {
                self.defined.remove(Self::symbol(arg)?);
            }
            "/EOF" if arg.is_empty() => return Ok(Action::End),
            "/EJECT" if arg.is_empty() => (),
            "/TITLE" if !arg.is_empty() => (),
            "/SPACE" if arg.is_empty() || matches!(arg.parse::<u8>(), Ok(1..=9)) => (),
            _ => return Ok(Action::Keep),
        }
        Ok(Action::Skip)
    }
}
