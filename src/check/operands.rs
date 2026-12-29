//! Validate operand placement independently of external parsers and generators.
use super::model::{Kind, Tok};

/// Count top-level arguments without counting colons inside nested calls.
fn arity(t: &[Tok]) -> Option<usize> {
    if !t.first()?.is("(") {
        return None;
    }
    let mut depth = 0;
    let mut count = 0;
    let mut present = false;
    for tok in &t[1..] {
        if tok.is(")") && depth == 0 {
            return present.then_some(count + 1);
        }
        if tok.is(":") && depth == 0 {
            if !present {
                return None;
            }
            count += 1;
            present = false;
            continue;
        }
        if tok.is("(") {
            depth += 1
        }
        if tok.is(")") {
            depth -= 1
        }
        present = true;
    }
    None
}

pub(super) fn invalid(t: &[Tok]) -> Option<&Tok> {
    let first = t.first()?;
    let op = first.text.as_str();
    if !super::model::assigned(t) {
        let args = &t[if super::rules::extender(t).is_some() {
            4
        } else {
            1
        }..];
        match op {
            "FORCE" if !matches!(args,[f] if f.kind==Kind::Word) => return Some(first),
            "EXCEPT" if !args.is_empty() && !matches!(args,[n] if n.kind==Kind::Word) => {
                return Some(first);
            }
            "NEXT" if args.len() < 2 => return Some(first),
            _ => (),
        }
    }
    let mut depth = 0;
    let mut helpers = Vec::new();
    for (i, x) in t.iter().enumerate() {
        if x.is("(") {
            depth += 1;
            continue;
        }
        if x.is(")") {
            depth = usize::saturating_sub(depth, 1);
            continue;
        }
        if x.kind != Kind::Word {
            continue;
        }
        let name = x.text.as_str();
        let rest = &t[i + 1..];
        match name {
            "*ALLU" | "*ALLG" => {
                let Some(lit) = rest
                    .first()
                    .filter(|t| t.kind == Kind::Text && !t.text.is_empty())
                else {
                    return Some(x);
                };
                if name == "*ALLU"
                    && (!lit.text.len().is_multiple_of(4)
                        || !lit.text.bytes().all(|c| c.is_ascii_hexdigit()))
                {
                    return Some(x);
                }
                if name == "*ALLG" && !lit.text.starts_with(char::from(14)) {
                    return Some(x);
                }
                if name == "*ALLG"
                    && (!lit.text.ends_with(char::from(15))
                        || lit.text.len() < 4
                        || !lit.text.len().is_multiple_of(2))
                {
                    return Some(x);
                }
            }

            "%THIS" if rest.first().is_some_and(|s| s.is("(")) => return Some(x),
            "%UCS2" | "%GRAPH" => {
                if !matches!(arity(rest), Some(1 | 2)) {
                    return Some(x);
                }
            }
            "%DATA" | "%PARSER" | "%GEN" | "%XML" | "%HANDLER" | "%TARGET" => {
                if depth != 0
                    || !matches!(arity(rest), Some(1 | 2))
                    || name == "%HANDLER" && arity(rest) != Some(2)
                {
                    return Some(x);
                }
                if name == "%TARGET" {
                    if op != "SND-MSG" || i < 2 {
                        return Some(x);
                    }
                } else {
                    helpers.push((i, name))
                }
            }
            _ => (),
        }
    }
    let first_arg = if super::rules::extender(t).is_some() {
        4
    } else {
        1
    };
    let valid = match op {
        "DATA-INTO" => {
            matches!(helpers.as_slice(),[(n,"%DATA"),(_,"%PARSER")] if *n>first_arg)
                || matches!(helpers.as_slice(),[(n,"%HANDLER"),(_,"%DATA"),(_,"%PARSER")] if *n==first_arg)
        }
        "DATA-GEN" => matches!(helpers.as_slice(),[(n,"%DATA"),(_,"%GEN")] if *n>first_arg),
        "XML-INTO" => {
            matches!(helpers.as_slice(),[(n,"%XML")] if *n>first_arg)
                || matches!(helpers.as_slice(),[(n,"%HANDLER"),(_,"%XML")] if *n==first_arg)
        }
        "XML-SAX" => matches!(helpers.as_slice(),[(n,"%HANDLER"),(_,"%XML")] if *n==first_arg),
        _ => helpers.is_empty(),
    };
    (!valid).then_some(first)
}
