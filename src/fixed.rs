//! Translate only checked, supported column layouts to the common grammar.
use super::Res;
pub fn normalize(raw: &str, in_ds: &mut bool) -> Res<String> {
    if !raw.is_ascii() || raw.contains('\t') || raw.get(80..).is_some_and(|s| !s.trim().is_empty())
    {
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
        "F" if !col(7, 16).is_empty()
            && col(17, 22) == "IR   F"
            && col(23, 27) == "4"
            && col(28, 34).is_empty()
            && col(35, 42) == "TDISK"
            && col(43, 43).is_empty() =>
        {
            let opt = col(44, 80).to_ascii_uppercase();
            let file = opt
                .strip_prefix("RAFDATA(")
                .and_then(|s| s.strip_suffix(')'))
                .ok_or("expected RAFDATA")?;
            if !file.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return Err("invalid RAFDATA".into());
            }
            Ok(format!("r3 raf({}:{file});", col(7, 16)))
        }
        "F" if !col(7, 16).is_empty()
            && col(17, 22).eq_ignore_ascii_case("O    F")
            && col(28, 35).is_empty()
            && col(36, 42).eq_ignore_ascii_case("PRINTER")
            && col(43, 43).is_empty() =>
        {
            Ok(format!(
                "dcl-f {} printer({}) {};",
                col(7, 16),
                col(23, 27),
                col(44, 80)
            ))
        }
        "F" if !col(7, 16).is_empty()
            && col(17, 22).eq_ignore_ascii_case("C    E")
            && col(23, 35).is_empty()
            && col(36, 42).eq_ignore_ascii_case("WORKSTN")
            && col(43, 43).is_empty() =>
        {
            Ok(format!("dcl-f {} workstn {};", col(7, 16), col(44, 80)))
        }
        "F" if !col(7, 16).is_empty()
            && (col(18, 21).is_empty() || matches!(col(17, 21), "IP" | "IS"))
            && col(22, 22).eq_ignore_ascii_case("E")
            && col(23, 33).is_empty()
            && col(35, 35).is_empty()
            && col(36, 42).eq_ignore_ascii_case("DISK")
            && (col(43, 80).is_empty()
                || col(44, 80).eq_ignore_ascii_case("qualified") && col(43, 43).is_empty()) =>
        {
            let usage = match col(17, 17).to_ascii_uppercase().as_str() {
                "I" => "*input",
                "U" => "*update",
                _ => return Err("unsupported F usage".into()),
            };
            let keyed = match col(34, 34).to_ascii_uppercase().as_str() {
                "K" => "keyed",
                "" => "",
                _ => return Err("unsupported F organization".into()),
            };
            Ok(format!(
                "dcl-f {} {keyed} usage({usage}) {};",
                col(7, 16),
                col(44, 80)
            ))
        }
        "H" => Ok(format!("ctl-opt {};", col(7, 80))),
        "P" if col(22, 23).is_empty() && col(25, 43).is_empty() => {
            match col(24, 24).to_ascii_uppercase().as_str() {
                "B" if !col(7, 21).is_empty() => {
                    Ok(format!("dcl-proc {} {};", col(7, 21), col(44, 80)))
                }
                "E" if col(44, 80).is_empty() => Ok("end-proc;".into()),
                _ => Err("unsupported procedure card".into()),
            }
        }
        "I" | "O" => Err("fixed I/O cycle specifications unsupported".into()),
        "D" if col(22, 23).is_empty()
            && col(24, 25).eq_ignore_ascii_case("S")
            && col(26, 39).is_empty()
            && col(40, 40) == "*"
            && col(41, 43).is_empty()
            && col(44, 80).eq_ignore_ascii_case("PROCPTR") =>
        {
            Ok(format!("dcl-s {} pointer(*proc);", col(7, 21)))
        }
        "D" if col(24, 25).eq_ignore_ascii_case("DS")
            && col(22, 23).is_empty()
            && col(26, 43).is_empty()
            && col(44, 80).to_ascii_uppercase().contains("EXTNAME(") =>
        {
            Ok(format!("dcl-ds {} {}; end-ds;", col(7, 21), col(44, 80)))
        }
        "D" if col(22, 23).is_empty()
            && (col(24, 25).eq_ignore_ascii_case("s") || *in_ds && col(24, 25).is_empty())
            && col(26, 32).is_empty()
            && col(43, 43).is_empty() =>
        {
            let (name, len, d) = (col(7, 21), col(33, 39), col(41, 42));
            let kind = match col(40, 40).to_ascii_uppercase().as_str() {
                "O" if len.is_empty() && d.is_empty() && !*in_ds => {
                    let spec = col(44, 80);
                    if !spec.to_ascii_uppercase().starts_with("CLASS(")
                        || !spec.ends_with(')')
                        || spec.contains(';')
                    {
                        return Err("expected CLASS".into());
                    }
                    return Ok(format!("dcl-s {name} object{};", &spec[5..]));
                }
                "U" if matches!(len, "3" | "5" | "10" | "20") && matches!(d, "" | "0") => {
                    format!("uns({len})")
                }
                ty @ ("D" | "T") if len.is_empty() && d.is_empty() => {
                    let (name_type, key) = if ty == "D" {
                        ("date", "DATFMT")
                    } else {
                        ("time", "TIMFMT")
                    };
                    let options = col(44, 80).to_ascii_uppercase();
                    let format = if options.is_empty() {
                        ""
                    } else {
                        options
                            .strip_prefix(key)
                            .filter(|s| s.starts_with('(') && s.ends_with(')'))
                            .ok_or("expected temporal format")?
                    };
                    return Ok(format!("dcl-s {name} {name_type}{format};"));
                }
                "I" if matches!(len, "3" | "10" | "20") && matches!(d, "" | "0") => {
                    format!("int({len})")
                }
                "F" if d.is_empty() => format!("float({len})"),
                "B" => format!("bindec({len}:{})", if d.is_empty() { "0" } else { d }),
                "" if len.is_empty()
                    && d.is_empty()
                    && col(44, 80).to_ascii_uppercase().starts_with("LIKE(") =>
                {
                    String::new()
                }
                "A" | "" if d.is_empty() => format!("char({len})"),
                "S" => format!("zoned({len}:{})", if d.is_empty() { "0" } else { d }),
                "P" | "" => format!("packed({len}:{})", if d.is_empty() { "0" } else { d }),
                "N" if d.is_empty() && matches!(len, "" | "1") => "ind".into(),
                _ => return Err("unsupported D type".into()),
            };
            Ok(format!("dcl-s {name} {kind} {};", col(44, 80)))
        }
        "C" if col(7, 8).is_empty() => {
            let cond = col(9, 11).to_ascii_uppercase();
            let guard = if cond.is_empty() {
                String::new()
            } else {
                let number = cond.strip_prefix('N').unwrap_or(&cond);
                if number.len() != 2 || !matches!(number.parse::<u8>(), Ok(1..=99)) {
                    return Err("invalid condition indicator".into());
                }
                format!(
                    "if {}*in{number};",
                    if cond.starts_with('N') { "not " } else { "" }
                )
            };
            let (a, op, b, r) = (
                col(12, 25),
                col(26, 35).to_ascii_uppercase(),
                col(36, 49),
                col(50, 63),
            );
            let body = match op.as_str() {
                "DEFINE"
                    if a.eq_ignore_ascii_case("*LIKE")
                        && !b.is_empty()
                        && !r.is_empty()
                        && cond.is_empty()
                        && col(64, 80).is_empty() =>
                {
                    format!("dcl-s {r} like({b})")
                }
                "FOR" | "RETURN" | "EVALR" | "EVAL-CORR" | "EVAL" | "IF" | "WHEN" | "DOW"
                | "DOU" | "CALLP"
                    if a.is_empty() =>
                {
                    format!("{op} {}", col(36, 80))
                }
                "FORCE" if a.is_empty() && !b.is_empty() && col(50, 80).is_empty() => {
                    format!("r3 force({b})")
                }
                "NEXT" if !a.is_empty() && !b.is_empty() && col(50, 80).is_empty() => {
                    format!("r3 next({b}:{a})")
                }
                "ACQ" | "REL" if !a.is_empty() && !b.is_empty() && r.is_empty() => {
                    format!("{op} {a} {b}")
                }
                "ON-EXIT" if a.is_empty() => format!("on-exit {}", col(36, 80)),
                "EXCEPT" if a.is_empty() && col(50, 80).is_empty() => format!("except {b}"),
                "DUMP" | "DUMP(A)" if a.is_empty() && col(36, 80).is_empty() => op.clone(),
                "OCCUR"
                    if !b.is_empty()
                        && (!a.is_empty() || !r.is_empty())
                        && col(64, 80).is_empty() =>
                {
                    let mut stmts = vec![];
                    if !a.is_empty() {
                        stmts.push(format!("%occur({b})={a}"))
                    }
                    if !r.is_empty() {
                        stmts.push(format!("{r}=%occur({b})"))
                    }
                    stmts.join("; ")
                }
                "ALLOC"
                    if a.is_empty() && !b.is_empty() && !r.is_empty() && col(64, 80).is_empty() =>
                {
                    format!("{r}=%alloc({b})")
                }
                "REALLOC"
                    if a.is_empty() && !b.is_empty() && !r.is_empty() && col(64, 80).is_empty() =>
                {
                    format!("{r}=%realloc({r}:{b})")
                }
                "DEALLOC" | "DEALLOC(N)"
                    if a.is_empty() && b.is_empty() && !r.is_empty() && col(64, 80).is_empty() =>
                {
                    format!("{op} {r}")
                }
                "COMMIT" | "ROLBK" if a.is_empty() && col(36, 80).is_empty() => op.clone(),
                "RESET"
                    if a.is_empty() && b.is_empty() && !r.is_empty() && col(64, 80).is_empty() =>
                {
                    format!("reset {r}")
                }
                "IN" | "OUT"
                    if matches!(a, "" | "*LOCK") && !b.is_empty() && col(50, 80).is_empty() =>
                {
                    format!("{op} {a} {b}")
                }
                "SHTDN"
                    if a.is_empty()
                        && col(36, 70).is_empty()
                        && col(73, 80).is_empty()
                        && col(71, 72).len() == 2
                        && matches!(col(71, 72).parse::<u8>(), Ok(1..=99)) =>
                {
                    format!("*in{}=%shtdn", col(71, 72))
                }
                "TESTZ"
                    if a.is_empty()
                        && b.is_empty()
                        && !r.is_empty()
                        && col(64, 70).is_empty()
                        && !col(71, 76).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let flags = &line[70..76];
                    if !flags.bytes().all(|v| v.is_ascii_digit() || v == b' ') {
                        return Err("invalid indicators".into());
                    }
                    format!("r3 testz({r}:'{flags}')")
                }
                "TESTB"
                    if a.is_empty()
                        && !b.is_empty()
                        && !r.is_empty()
                        && col(64, 70).is_empty()
                        && !col(71, 76).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let flags = &line[70..76];
                    if !flags.bytes().all(|v| v.is_ascii_digit() || v == b' ') {
                        return Err("invalid indicators".into());
                    }
                    format!("r3 testb({r}:{b}:'{flags}')")
                }
                "TESTN"
                    if a.is_empty()
                        && b.is_empty()
                        && !r.is_empty()
                        && col(64, 70).is_empty()
                        && col(73, 80).is_empty() =>
                {
                    let hi = col(71, 72);
                    if hi.len() != 2 || !matches!(hi.parse::<u8>(), Ok(1..=99)) {
                        return Err("expected numeric indicator".into());
                    }
                    format!("*in{hi} = %check('0123456789':{r}) = 0")
                }
                "CHAIN" | "CHAIN(N)" | "CHAIN(E)" | "CHAIN(NE)"
                    if !a.is_empty()
                        && !b.is_empty()
                        && col(64, 70).is_empty()
                        && col(75, 80).is_empty() =>
                {
                    let (miss, err) = (col(71, 72), col(73, 74));
                    for id in [miss, err] {
                        if !id.is_empty()
                            && (id.len() != 2 || !matches!(id.parse::<u8>(), Ok(1..=99)))
                        {
                            return Err("invalid lookup indicators".into());
                        }
                    }
                    let ext = match (
                        matches!(op.as_str(), "CHAIN(N)" | "CHAIN(NE)"),
                        !err.is_empty() || op.contains('E'),
                    ) {
                        (true, true) => "(ne)",
                        (true, false) => "(n)",
                        (false, true) => "(e)",
                        _ => "",
                    };
                    let mut stm = format!("chain{ext} {a} {b} {r}");
                    if !miss.is_empty() {
                        stm += &format!("; *in{miss}=not %found({b}) and not %error")
                    }
                    if !err.is_empty() {
                        stm += &format!("; *in{err}=%error")
                    }
                    stm
                }
                "LOOKUP"
                    if !a.is_empty()
                        && r.is_empty()
                        && col(64, 74).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let ind = col(75, 76);
                    let (array, index) = b
                        .strip_suffix(')')
                        .and_then(|s| s.split_once('('))
                        .ok_or("expected indexed array")?;
                    if ind.len() != 2 || !matches!(ind.parse::<u8>(), Ok(1..=99)) {
                        return Err("expected EQ indicator".into());
                    }
                    format!(
                        "{index} = %lookup({a}:{array}:{index}); *in{ind} = {index} <> 0; if not *in{ind}; {index} = 1; endif"
                    )
                }
                "READC"
                    if a.is_empty()
                        && !b.is_empty()
                        && col(50, 74).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let id = col(75, 76);
                    if id.is_empty() {
                        format!("readc {b}")
                    } else if id.len() == 2 && matches!(id.parse::<u8>(), Ok(1..=99)) {
                        format!("readc {b}; *in{id}=%eof")
                    } else {
                        return Err("invalid READC indicator".into());
                    }
                }
                "SETLL" | "SETGT" | "READE" | "READPE" | "READP" | "READ"
                    if r.is_empty()
                        && !b.is_empty()
                        && col(64, 70).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let (hi, lo, eq) = (col(71, 72), col(73, 74), col(75, 76));
                    for ind in [hi, lo, eq] {
                        if !ind.is_empty()
                            && (ind.len() != 2 || !matches!(ind.parse::<u8>(), Ok(1..=99)))
                        {
                            return Err("invalid I/O indicator".into());
                        }
                    }
                    let seek = op.starts_with("SET");
                    if (a.is_empty() != matches!(op.as_str(), "READ" | "READP"))
                        || (!seek && !hi.is_empty())
                        || (op == "SETGT" && !eq.is_empty())
                    {
                        return Err("unsupported I/O operands".into());
                    }
                    let mut stmt =
                        format!("{op}{} {a} {b}", if lo.is_empty() { "" } else { "(e)" });
                    if !hi.is_empty() {
                        stmt += &format!("; *in{hi}=not %found({b}) and not %error")
                    }
                    if !lo.is_empty() {
                        stmt += &format!("; *in{lo}=%error")
                    }
                    if !eq.is_empty() {
                        stmt += &format!("; *in{eq}=%{}({b})", if seek { "equal" } else { "eof" })
                    }
                    stmt
                }
                "CAB"
                    if !a.is_empty()
                        && !b.is_empty()
                        && !r.is_empty()
                        && col(64, 70).is_empty()
                        && col(77, 80).is_empty() =>
                {
                    let mut out = vec![];
                    for (pos, cmp) in [(71, ">"), (73, "<"), (75, "=")] {
                        let flag = col(pos, pos + 1);
                        if !flag.is_empty() {
                            if flag.len() != 2 || !matches!(flag.parse::<u8>(), Ok(1..=99)) {
                                return Err("invalid CAB indicator".into());
                            }
                            out.push(format!("*in{flag}=({a} {cmp} {b})"))
                        }
                    }
                    if out.is_empty() {
                        out.push(format!("if {a} = {b}; r3 goto {r}; endif"))
                    }
                    out.push(format!("r3 goto {r}"));
                    out.join("; ")
                }
                "COMP" | "SETON" | "SETOFF"
                    if col(64, 70).is_empty()
                        && col(77, 80).is_empty()
                        && !col(71, 76).is_empty()
                        && r.is_empty() =>
                {
                    if (op == "COMP" && (a.is_empty() || b.is_empty()))
                        || (op != "COMP" && (!a.is_empty() || !b.is_empty()))
                    {
                        return Err("invalid indicator operands".into());
                    }
                    let mut out = vec![];
                    for (n, cmp) in [(71, ">"), (73, "<"), (75, "=")] {
                        let flag = col(n, n + 1);
                        if flag.is_empty() {
                            continue;
                        }
                        if flag.len() != 2
                            || !(matches!(flag.parse::<u8>(), Ok(1..=99))
                                || flag.eq_ignore_ascii_case("LR"))
                        {
                            return Err("invalid indicator".into());
                        }
                        let expr = match op.as_str() {
                            "SETON" => "*on".into(),
                            "SETOFF" => "*off".into(),
                            _ => format!("({a} {cmp} {b})"),
                        };
                        out.push(format!("*in{flag}={expr}"))
                    }
                    out.join("; ")
                }
                _ if !col(64, 80).is_empty() => {
                    return Err("unsupported result attributes/indicators".into());
                }
                "CHECK" | "CHECKR" | "SCAN" if !a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    format!("{r} = %{op}({a}:{b})")
                }
                "XFOOT" if a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    format!("{r} = %xfoot({b})")
                }
                "CLEAR" | "SORTA" if a.is_empty() && b.is_empty() && !r.is_empty() => {
                    format!("{op} {r}")
                }
                "CAS" if a.is_empty() && b.is_empty() && !r.is_empty() => {
                    format!("other; exsr {r}")
                }
                "ENDCS" if a.is_empty() && b.is_empty() && r.is_empty() => "endsl".into(),
                "MOVEA" if a.is_empty() && b.eq_ignore_ascii_case("*IN") && !r.is_empty() => {
                    format!("r3 save({r})")
                }
                "MOVEA" if a.is_empty() && !b.is_empty() && r.eq_ignore_ascii_case("*IN") => {
                    format!("r3 flags({b}:1)")
                }
                "TIME" if a.is_empty() && b.is_empty() && !r.is_empty() => {
                    format!("r3 time({r}:'M')")
                }
                "SUBST" | "SUBST(P)" if !a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    let (src, start) = b.split_once(':').unwrap_or((b, "1"));
                    let pad = if op == "SUBST(P)" { "p" } else { "" };
                    format!("r3 movel{pad}({r}:%subst({src}:{start}:{a}))")
                }
                "CAT" | "CAT(P)" if !a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    let (src, space) = if b.starts_with(char::from(39)) {
                        (b, "'0'")
                    } else {
                        b.split_once(':').unwrap_or((b, "'0'"))
                    };
                    let pad = if op == "CAT(P)" { "p" } else { "" };
                    format!("r3 cat{pad}({r}:{a}:{src}:{space})")
                }
                "XLATE" if a.contains(':') && !b.is_empty() && !r.is_empty() => {
                    format!("r3 movel({r}:%xlate({a}:{b}))")
                }
                "TAG" if !a.is_empty() && b.is_empty() && r.is_empty() => format!("r3 tag {a}"),
                "GOTO" if a.is_empty() && !b.is_empty() && r.is_empty() => format!("r3 goto {b}"),
                "Z-SUB" if a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    format!("{r} = 0 - {b}")
                }
                _ if comparison(raw).is_some() && !a.is_empty() && !b.is_empty() => {
                    match comparison(raw).unwrap() {
                        ("CAS", cmp) if !r.is_empty() => format!("when {a} {cmp} {b}; exsr {r}"),
                        ("CAS", _) => return Err("missing subroutine".into()),
                        ("CAB", cmp) if !r.is_empty() => {
                            format!("if {a} {cmp} {b}; r3 goto {r}; endif")
                        }
                        ("CAB", _) => return Err("missing branch target".into()),
                        (head, cmp) if r.is_empty() => format!("{head} {a} {cmp} {b}"),
                        _ => return Err("unexpected comparison result".into()),
                    }
                }
                "OPEN" | "CLOSE" | "FEOD" | "POST"
                    if a.is_empty() && !b.is_empty() && r.is_empty() =>
                {
                    format!("{op} {b}")
                }
                "EXTRCT" if a.is_empty() && !r.is_empty() => {
                    let (source, unit) = b.split_once(':').ok_or("missing EXTRCT duration code")?;
                    let unit = match unit.to_ascii_uppercase().as_str() {
                        "*Y" | "*YEARS" => "years",
                        "*M" | "*MONTHS" => "months",
                        "*D" | "*DAYS" => "days",
                        "*H" | "*HOURS" => "hours",
                        "*MN" | "*MINUTES" => "minutes",
                        "*S" | "*SECONDS" => "seconds",
                        "*MS" | "*MSECONDS" => "mseconds",
                        _ => return Err("unsupported EXTRCT duration code".into()),
                    };
                    format!("{r}=%subdt({source}:*{unit})")
                }
                "ADDDUR" | "SUBDUR" if !r.is_empty() => {
                    let (amount, unit) = b.split_once(':').ok_or("missing duration unit")?;
                    let unit = match unit.to_ascii_uppercase().as_str() {
                        "*D" | "*DAYS" => "days",
                        "*M" | "*MONTHS" => "months",
                        "*Y" | "*YEARS" => "years",
                        "*H" | "*HOURS" => "hours",
                        "*MN" | "*MINUTES" => "minutes",
                        "*S" | "*SECONDS" => "seconds",
                        "*MS" | "*MSECONDS" => "mseconds",
                        _ => return Err("unsupported duration unit".into()),
                    };
                    format!(
                        "{r}={} {} %{unit}({amount})",
                        if a.is_empty() { r } else { a },
                        if op == "ADDDUR" { "+" } else { "-" }
                    )
                }
                "MHHZO" | "MHLZO" | "MLHZO" | "MLLZO" | "BITON" | "BITOFF"
                    if a.is_empty() && !b.is_empty() && !r.is_empty() =>
                {
                    format!("r3 {op}({r}:{b})")
                }
                "MVR" if a.is_empty() && b.is_empty() && !r.is_empty() => format!("r3 mvr({r})"),
                "SQRT" if a.is_empty() && !b.is_empty() && !r.is_empty() => {
                    format!("{r}=%sqrt({b})")
                }
                "DIV" if !r.is_empty() && !b.is_empty() => {
                    format!("r3 div({r}:{}:{b})", if a.is_empty() { r } else { a })
                }
                "ADD" | "SUB" | "MULT" if !r.is_empty() && !b.is_empty() => {
                    let sign = match op.as_str() {
                        "ADD" => "+",
                        "SUB" => "-",
                        "MULT" => "*",
                        _ => "/",
                    };
                    format!("{r} = {} {sign} {b}", if a.is_empty() { r } else { a })
                }
                "MOVEL(P)" | "MOVE(P)" if a.is_empty() && !r.is_empty() && !b.is_empty() => {
                    format!("r3 {}P({r}:{b})", op.trim_end_matches("(P)"))
                }
                "MOVEL" if a.is_empty() && !r.is_empty() && !b.is_empty() => {
                    format!("MOVEL {b} {r}")
                }
                "MOVE" if a.is_empty() && !r.is_empty() && !b.is_empty() => format!("MOVE {b} {r}"),
                "Z-ADD" if a.is_empty() && !r.is_empty() => format!("{r} = {b}"),
                "DSPLY" | "BEGSR" if b.is_empty() && r.is_empty() => format!("{op} {a}"),
                "CALL" | "CALLB" if a.is_empty() && !b.is_empty() && r.is_empty() => {
                    format!("{op} {b}")
                }
                "PLIST"
                    if !a.is_empty()
                        && !a.eq_ignore_ascii_case("*ENTRY")
                        && b.is_empty()
                        && r.is_empty() =>
                {
                    format!("deviceplist {a}")
                }
                "PLIST" if a.eq_ignore_ascii_case("*ENTRY") && b.is_empty() && r.is_empty() => {
                    "plist entry".into()
                }
                "KLIST" if !a.is_empty() && b.is_empty() && r.is_empty() => format!("klist {a}"),
                "KFLD" | "PARM" if a.is_empty() && b.is_empty() && !r.is_empty() => {
                    format!("{op} {r}")
                }
                "WRITE"
                    if a.is_empty() && !b.is_empty() && !r.is_empty() && col(64, 80).is_empty() =>
                {
                    format!("write {b} {r}")
                }
                "DELETE" | "UNLOCK" | "EXFMT" | "EXSR" | "WRITE" | "UPDATE" | "UPDATE(E)"
                    if a.is_empty() && r.is_empty() =>
                {
                    format!("{op} {b}")
                }
                "DO" if !b.is_empty() && !r.is_empty() => {
                    format!("for {r} = {} to {b}", if a.is_empty() { "1" } else { a })
                }
                "DO" if a.is_empty() && b == "*HIVAL" && r.is_empty() => "dow *on".into(),
                "END" if a.is_empty() && b.is_empty() && r.is_empty() => "enddo".into(),
                "ENDFOR" | "ITER" | "SELECT" | "ENDSL" | "OTHER" | "LEAVESR" | "MONITOR"
                | "ON-ERROR" | "ENDMON" | "LEAVE" | "ENDSR" | "ENDIF" | "ELSE" | "ENDDO"
                    if a.is_empty() && b.is_empty() && r.is_empty() =>
                {
                    op.clone()
                }
                _ => return Err(format!("unsupported fixed C operation or operands {op}")),
            };
            if !guard.is_empty() {
                if !matches!(
                    op.as_str(),
                    "Z-ADD" | "LOOKUP" | "EVAL" | "MOVEL" | "MOVE" | "MOVEL(P)" | "MOVE(P)"
                ) {
                    return Err("unsupported guarded operation".into());
                }
                Ok(format!("{guard} {body}; endif;"))
            } else {
                Ok(format!("{body};"))
            }
        }
        _ => Err("unsupported fixed layout".into()),
    }
}

pub fn interface(raw: &str, parameter: bool) -> Res<String> {
    if !raw.is_ascii() || raw.contains('\t') || raw.len() > 80 {
        return Err("invalid interface card".into());
    }
    let line = format!("{raw:<80}");
    let decl = line[23..25].trim().to_ascii_uppercase();
    let name = line[6..21].trim();
    let keywords = line[43..].trim();
    if !line[21..23].trim().is_empty()
        || !line[25..32].trim().is_empty()
        || !line[42..43].trim().is_empty()
    {
        return Err("unsupported interface attributes".into());
    }
    let prefix = match decl.as_str() {
        "PI" if !parameter => "dcl-pi *n".into(),
        "PR" if !parameter && !name.is_empty() => format!("dcl-pr {name}"),
        "" if parameter && !name.is_empty() => name.to_owned(),
        _ => return Err("invalid interface".into()),
    };
    let len = line[32..39].trim();
    let d = line[40..42].trim();
    let kind = match line[39..40].to_ascii_uppercase().as_str() {
        " " if len.is_empty() && d.is_empty() => String::new(),
        "I" if len == "10" && matches!(d, "" | "0") => "int(10)".into(),
        "N" if matches!(len, "" | "1") && d.is_empty() => "ind".into(),
        "A" | " " if d.is_empty() => format!("char({len})"),
        "S" => format!("zoned({len}:{})", if d.is_empty() { "0" } else { d }),
        "P" | " " => format!("packed({len}:{})", if d.is_empty() { "0" } else { d }),
        _ => return Err("unsupported fixed interface type".into()),
    };
    Ok(format!("{prefix} {kind} {keywords};"))
}

pub(super) fn comparison(card: &str) -> Option<(&'static str, &'static str)> {
    if !card.as_bytes().get(5)?.eq_ignore_ascii_case(&b'C') {
        return None;
    }
    let op = card.get(25..35)?.trim().to_ascii_uppercase();
    for head in ["IF", "DOW", "DOU", "WHEN", "AND", "OR", "CAB", "CAS"] {
        if let Some(suffix) = op.strip_prefix(head) {
            let cmp = match suffix {
                "EQ" => "=",
                "NE" => "<>",
                "GT" => ">",
                "GE" => ">=",
                "LT" => "<",
                "LE" => "<=",
                _ => return None,
            };
            return Some((head, cmp));
        }
    }
    None
}

/// A sequence of explicit From/To subfields determines the DS extent.
/// Leave name-only structures and implicit-position layouts to normalize.
pub(super) fn from_to<'a>(
    header: &str,
    lines: &mut std::iter::Peekable<impl Iterator<Item = (usize, &'a str)>>,
) -> Res<Option<String>> {
    if !header.is_ascii()
        || !header
            .get(23..25)
            .is_some_and(|d| d.eq_ignore_ascii_case("DS"))
        || !header[21..23].trim().is_empty()
        || !header[25..].trim().is_empty()
    {
        return Ok(None);
    }
    let mut fields = String::new();
    let mut extent = 0;
    while let Some(&(i, raw)) = lines.peek() {
        if !raw.is_ascii()
            || !raw.get(5..6).is_some_and(|d| d.eq_ignore_ascii_case("D"))
            || !raw.get(21..25).is_some_and(|s| s.trim().is_empty())
            || raw.get(25..32).is_none_or(|s| s.trim().is_empty())
        {
            break;
        }
        let invalid = || format!("invalid From/To subfield at line {}", i + 1);
        if raw.contains('\t') || raw.len() > 80 {
            return Err(invalid());
        }
        let padded = format!("{raw:80}");
        let name = padded[6..21].trim();
        let start = padded[25..32]
            .trim()
            .parse::<usize>()
            .map_err(|_| invalid())?;
        let end = padded[32..39]
            .trim()
            .parse::<usize>()
            .map_err(|_| invalid())?;
        let d = padded[40..42].trim();
        let extra = padded[42..].trim().to_ascii_uppercase();
        if start == 0
            || end < start
            || end > 65535
            || name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_#@$".contains(&c))
        {
            return Err(invalid());
        }
        let n = end - start + 1;
        let scale = if d.is_empty() {
            0
        } else {
            d.parse::<usize>().map_err(|_| invalid())?
        };
        let ty = match (padded.as_bytes()[39].to_ascii_uppercase(), extra.as_str()) {
            (b'A' | b' ', "") if d.is_empty() => format!("char({n})"),
            (b'P', "" | "PACKEVEN") => {
                let digits = 2 * n - 1 - usize::from(!extra.is_empty());
                if !(1..=63).contains(&digits) || scale > digits {
                    return Err(invalid());
                }
                format!("packed({digits}:{scale})")
            }
            (b'S' | b' ', "") => format!("zoned({n}:{scale})"),
            (b'B', "") if matches!(n, 2 | 4) => {
                format!("bindec({}:{scale})", if n == 2 { 4 } else { 9 })
            }
            (b'F', "") if d.is_empty() => format!("float({n})"),
            _ => return Err(invalid()),
        };
        extent = extent.max(end);
        fields += &format!("{name} {ty} pos({start});");
        if fields.len() > 65535 {
            return Err("fixed subfield limit".into());
        }
        lines.next();
    }
    if extent == 0 {
        return Ok(None);
    }
    let name = header[6..21].trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_#@$".contains(&c))
    {
        return Err("expected named From/To DS".into());
    }
    Ok(Some(format!("dcl-ds {name} len({extent});{fields}end-ds;")))
}
