//! Translate only checked, supported column layouts to the common grammar.
use super::Res;
pub fn normalize(raw: &str, in_ds: &mut bool) -> Res<String> {
    if raw.contains('\t') || raw.get(80..).is_some_and(|s| !s.trim().is_empty()) {
        return Err("invalid fixed width".into());
    }
    let line = format!("{raw:<80}");
    let col = |a: usize, b: usize| line[a - 1..b].trim();
    if col(6, 6).eq_ignore_ascii_case("D") {
        let decl = col(24, 25);
        if decl.eq_ignore_ascii_case("DS") && col(26, 80).is_empty() && !col(7, 21).is_empty() {
            *in_ds = true;
            return Ok(String::new());
        }
        if !decl.is_empty() {
            *in_ds = false
        }
    } else {
        *in_ds = false
    }
    match col(6, 6).to_ascii_uppercase().as_str() {
        "H" if col(7, 80).eq_ignore_ascii_case("DEBUG(*YES)")
            || col(7, 80).eq_ignore_ascii_case("DEBUG(*NO)") =>
        {
            Ok(format!("ctl-opt {};", col(7, 80)))
        }
        "D" if col(22, 23).is_empty()
            && (col(24, 25).eq_ignore_ascii_case("s") || *in_ds && col(24, 25).is_empty())
            && col(26, 32).is_empty()
            && col(43, 43).is_empty() =>
        {
            let (name, len, d) = (col(7, 21), col(33, 39), col(41, 42));
            let kind = match col(40, 40).to_ascii_uppercase().as_str() {
                "A" | "" if d.is_empty() => format!("char({len})"),
                "P" | "S" | "" => format!("packed({len}:{})", if d.is_empty() { "0" } else { d }),
                "N" if d.is_empty() && matches!(len, "" | "1") => "ind".into(),
                _ => return Err("unsupported D type".into()),
            };
            Ok(format!("dcl-s {name} {kind} {};", col(44, 80)))
        }
        "C" if col(7, 11).is_empty() => {
            let (a, op, b, r) = (
                col(12, 25),
                col(26, 35).to_ascii_uppercase(),
                col(36, 49),
                col(50, 63),
            );
            let body = match op.as_str() {
                "EVAL" | "IF" | "DOW" | "DOU" | "CALLP" if a.is_empty() => {
                    format!("{op} {}", col(36, 80))
                }
                _ if !col(64, 80).is_empty() => {
                    return Err("unsupported result attributes/indicators".into());
                }
                "ADD" | "SUB" | "MULT" | "DIV" if !r.is_empty() && !b.is_empty() => {
                    let sign = match op.as_str() {
                        "ADD" => "+",
                        "SUB" => "-",
                        "MULT" => "*",
                        _ => "/",
                    };
                    format!("{r} = {} {sign} {b}", if a.is_empty() { r } else { a })
                }
                "MOVE" if a.is_empty() && !r.is_empty() && !b.is_empty() => format!("MOVE {b} {r}"),
                "Z-ADD" if a.is_empty() && !r.is_empty() => format!("{r} = {b}"),
                "DSPLY" | "BEGSR" if b.is_empty() && r.is_empty() => format!("{op} {a}"),
                "EXSR" | "READ" | "WRITE" if a.is_empty() && r.is_empty() => format!("{op} {b}"),
                "MONITOR" | "ON-ERROR" | "ENDMON" | "LEAVE" | "ENDSR" | "ENDIF" | "ELSE"
                | "ENDDO" | "RETURN"
                    if a.is_empty() && b.is_empty() && r.is_empty() =>
                {
                    op
                }
                _ => return Err(format!("unsupported fixed C operation or operands {op}")),
            };
            Ok(format!("{body};"))
        }
        _ => Err("unsupported fixed layout".into()),
    }
}
