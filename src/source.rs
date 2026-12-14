//! Source expansion is restricted to explicitly supplied in-memory members.
use super::*;
pub fn parse_with_members(src: &str, members: &Row) -> Res<Program> {
    fn expand(
        src: &str,
        members: &Row,
        out: &mut String,
        depth: u8,
        budget: &mut usize,
    ) -> Res<()> {
        if depth > 16 {
            return Err("copy nesting limit".into());
        }
        *budget = budget
            .checked_sub(src.len() + 1)
            .ok_or("expansion work limit")?;
        for line in src.lines() {
            let directive = if line
                .get(..6)
                .is_some_and(|s| s.trim().bytes().all(|b| b.is_ascii_digit()))
                && line.get(6..).is_some_and(|s| s.starts_with('/'))
            {
                &line[6..]
            } else {
                line
            };
            let mut words = directive.split_whitespace();
            match words.next().unwrap_or("").to_ascii_uppercase().as_str() {
                "/COPY" | "/INCLUDE" => {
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
                    let member = members
                        .get(&key)
                        .ok_or_else(|| format!("missing member {key}"))?;
                    expand(member, members, out, depth + 1, budget)?;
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
        Ok(())
    }
    let mut out = String::new();
    expand(src, members, &mut out, 0, &mut 2_000_000)?;
    parse(&out)
}
