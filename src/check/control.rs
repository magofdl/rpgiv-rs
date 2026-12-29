//! Literal operand checks for controls and declarations. No compiler is invoked.
//! ILE RPG Reference SC09-2508, Specifications.
use super::model::{Kind, Tok};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum Context {
    Control,
    File,
    Definition,
    Procedure,
}
pub(super) fn inspect(mut tokens: &[Tok], errors: &mut Vec<Tok>, context: Context) {
    while let Some((key, rest)) = tokens.split_first() {
        tokens = rest;
        if !tokens.first().is_some_and(|t| t.is("(")) {
            continue;
        }
        let mut depth = 0;
        let Some(end) = tokens.iter().position(|t| {
            if t.is("(") {
                depth += 1
            }
            if t.is(")") {
                depth -= 1
            }
            depth == 0
        }) else {
            break;
        };
        let args = &tokens[1..end];
        tokens = &tokens[end + 1..];
        let ok = match context {
            Context::Control => valid(&key.text, args),
            Context::File => file(&key.text, args),
            Context::Definition => definition(&key.text, args),
            Context::Procedure => match key.text.as_str() {
                "PGMINFO" => matches!(args,[x] if x.is("*YES")||x.is("*NO")),
                "REQPROTO" => matches!(args,[x] if x.is("*NO")),
                "SERIALIZE" => false,
                _ => true,
            },
        };
        if key.kind == Kind::Word && !ok {
            errors.push(key.clone())
        }
    }
}
fn flags(args: &[Tok], choices: &[&str], negated: bool) -> bool {
    let mut seen = BTreeSet::new();
    args.len() % 2 == 1
        && args.iter().enumerate().all(|(i, a)| {
            if i % 2 == 1 {
                return a.is(":");
            }
            let Some(flag) = a.text.strip_prefix('*').filter(|_| a.kind == Kind::Word) else {
                return false;
            };
            let name = if negated {
                flag.strip_prefix("NO").unwrap_or(flag)
            } else {
                flag
            };
            choices.contains(&name) && seen.insert(name)
        })
}
fn valid(k: &str, args: &[Tok]) -> bool {
    let one = |values: &[&str]| matches!(args,[a] if values.iter().any(|v|a.is(v)));
    let literal = |max| matches!(args,[a] if a.kind==Kind::Text&&a.text.chars().count()<=max);
    match k {
        "ALLOC" => one(&["*STGMDL", "*TERASPACE", "*SNGLVL"]),
        "ALTSEQ" => one(&["*NONE", "*SRC", "*EXT"]),
        "ALWNULL" => one(&["*NO", "*INPUTONLY", "*USRCTL"]),
        "ALWUPD" | "FLTDIV" | "FORMSALIGN" | "TRUNCNBR" => one(&["*YES", "*NO"]),
        "AUT" => literal(10) || one(&["*LIBRCRTAUT", "*ALL", "*CHANGE", "*USE", "*EXCLUDE"]),
        "BNDDIR" => {
            args.len() % 2 == 1
                && args.iter().enumerate().all(|(i, t)| {
                    if i % 2 == 1 {
                        t.is(":")
                    } else {
                        t.kind == Kind::Text && !t.text.is_empty()
                    }
                })
        }
        "CCSID" => match args {
            [a] => a.is("*EXACT"),
            [a, colon, b] if colon.is(":") => {
                let extra: &[&str] = match a.text.as_str() {
                    "*CHAR" => &["*JOBRUN", "*JOBRUNMIX", "*UTF8", "*HEX"],
                    "*GRAPH" => &["*JOBRUN", "*SRC", "*HEX", "*IGNORE"],
                    "*UCS2" => &["*UTF16"],
                    _ => return false,
                };
                a.kind == Kind::Word
                    && (extra.iter().any(|v| b.is(v))
                        || b.kind == Kind::Number && b.text.parse::<u16>().is_ok())
            }
            _ => false,
        },
        "CCSIDCVT" => one(&["*EXCP", "*LIST"]),
        "CHARCOUNT" => one(&["*NATURAL", "*STDCHARSIZE"]),
        "CHARCOUNTTYPES" => flags(
            args,
            &["UTF8", "UTF16", "JOBRUN", "MIXEDEBCDIC", "MIXEDASCII"],
            false,
        ),
        "COPYRIGHT" => literal(256),
        "CVTOPT" => flags(
            args,
            &["DATETIME", "GRAPHIC", "VARCHAR", "VARGRAPHIC"],
            true,
        ),
        "DATEDIT" => matches!(args,[fmt]|[fmt,_] if fmt.is("*DMY")||fmt.is("*MDY")||fmt.is("*YMD")),
        "DATEYY" => one(&["*ALLOW", "*WARN", "*NOALLOW"]),
        "DCLOPT" => one(&["*NOCHGDSLEN"]),
        "DECPREC" => one(&["30", "31", "63"]),
        "DFTNAME" => matches!(args,[t] if t.kind==Kind::Word&&!t.text.starts_with(['*','%'])),
        "ENBPFRCOL" => one(&["*PEP", "*ENTRYEXIT", "*FULL"]),
        "FIXNBR" => flags(args, &["ZONED", "INPUTPACKED"], true),
        "FTRANS" => one(&["*NONE", "*SRC"]),
        "GENLVL" => {
            matches!(args,[n] if n.kind==Kind::Number&&n.text.parse::<u8>().is_ok_and(|x|x<=20))
        }
        "INDENT" => one(&["*NONE"]) || literal(2),
        "INTPREC" => one(&["10", "20"]),
        "LANGID" => one(&["*JOBRUN", "*JOB"]) || literal(3),
        "OPENOPT" => flags(args, &["INZOFL", "CVTDATA"], true),
        "OPTIMIZE" => one(&["*NONE", "*BASIC", "*FULL"]),
        "PGMINFO" => {
            one(&["*NO"])
                || flags(
                    args,
                    &["PCML", "MODULE", "DCLCASE", "V6", "V7", "V8"],
                    false,
                ) && args.iter().filter(|t| t.text.starts_with("*V")).count() <= 1
        }
        "PRFDTA" => one(&["*NOCOL", "*COL"]),
        "REQPREXP" => one(&["*NO", "*WARN", "*REQUIRE"]),
        "SRTSEQ" => literal(21) || one(&["*HEX", "*JOB", "*JOBRUN", "*LANGIDUNQ", "*LANGIDSHR"]),
        "STGMDL" => one(&["*INHERIT", "*SNGLVL", "*TERASPACE"]),
        "TEXT" => literal(50) || one(&["*SRCMBRTXT", "*BLANK"]),
        "THREAD" => one(&["*CONCURRENT", "*SERIALIZE"]),
        "VALIDATE" => one(&["*NODATETIME"]),
        _ => true,
    }
}

// Leave named constants and expressions to symbol resolution.
fn literal_range(args: &[Tok], min: u32, max: u32) -> bool {
    match args {
        [n] if n.kind == Kind::Number => n
            .text
            .parse::<u32>()
            .is_ok_and(|v| (min..=max).contains(&v)),
        [] => false,
        _ => true,
    }
}
fn names(args: &[Tok]) -> bool {
    args.len() % 2 == 1
        && args.iter().enumerate().all(|(i, t)| {
            if i % 2 == 1 {
                t.is(":")
            } else {
                t.kind == Kind::Word && !t.text.starts_with(['*', '%'])
            }
        })
}
fn file(k: &str, a: &[Tok]) -> bool {
    match k {
        "ALIAS" | "STATIC" => false,
        "DATFMT" => !matches!(a,[x,..] if x.is("*HMS")),
        "TIMFMT" => !matches!(a,[x,..] if ["*YMD","*MDY","*DMY","*JUL"].iter().any(|v|x.is(v))),
        "BLOCK" => matches!(a,[x] if x.is("*YES")||x.is("*NO")),
        "CHARCOUNT" => valid(k, a),
        "DATA" => matches!(a,[x] if x.is("*CVT")||x.is("*NOCVT")),
        "EXTMBR" => !matches!(a,[x] if x.is("*FIRST")||x.is("*ALL")),
        "FORMLEN" | "FORMOFL" => literal_range(a, 1, 255),
        "KEYLOC" | "SEQ" => literal_range(a, 1, 32766),
        "SPECIAL" => literal_range(a, 1, 99999),
        "MAXDEV" => matches!(a,[x] if x.is("*ONLY")||x.is("*FILE")),
        "PASS" => matches!(a,[x] if x.is("*NOIND")),
        "INCLUDE" | "IGNORE" => names(a),
        "RAFDATA" => a.len() == 1 && names(a),
        "HANDLER" | "PGMNAME" => !matches!(
            a,
            [] | [
                Tok {
                    kind: Kind::Number,
                    ..
                },
                ..
            ]
        ),
        _ => true,
    }
}
fn definition(k: &str, a: &[Tok]) -> bool {
    match k {
        "CCSID" => {
            !matches!(a,[x] if x.text.starts_with('*')&&!["*DFT","*EXACT","*NOEXACT","*HEX","*JOBRUN","*JOBRUNMIX","*UTF8","*UTF16"].iter().any(|v|x.is(v)))
        }
        "CLASS" => false,
        "EXT" | "PSDS" | "NOOPT" | "OPDESC" | "PACKEVEN" | "RTNPARM" => false,
        "REQPROTO" => matches!(a,[x] if x.is("*NO")),
        "ALTSEQ" => matches!(a,[x] if x.is("*NONE")),
        "FROMFILE" | "TOFILE" => a.len() == 1 && names(a),
        "OVERLOAD" => names(a),
        "OBJECT" => matches!(a,[java,c,..] if java.is("*JAVA")&&c.is(":")&&a.len()>2),
        "BINDEC" => match a {
            [p, c, s] if c.is(":") && p.kind == Kind::Number && s.kind == Kind::Number => {
                literal_range(&a[..1], 1, 9)
                    && literal_range(&a[2..], 0, p.text.parse().unwrap_or(0))
            }
            _ => literal_range(a, 1, 9),
        },
        "EXTFMT" => matches!(a,[x] if ["B","C","I","L","R","P","S","U","F"].iter().any(|v|x.is(v))),
        "FLOAT" => literal_range(a, 4, 4) || literal_range(a, 8, 8),
        "UCS2" | "GRAPH" => literal_range(a, 1, 8386552),
        "VARUCS2" | "VARGRAPH" => match a {
            [_, c, n] if c.is(":") => {
                literal_range(&a[..1], 1, 8386550)
                    && (n.kind != Kind::Number || n.is("2") || n.is("4"))
            }
            _ => literal_range(a, 1, 8386550),
        },
        _ => true,
    }
}

pub(crate) fn module_option(key: &str, raw: &[String]) -> bool {
    let tokens: Vec<_> = raw
        .iter()
        .map(|s| {
            let (kind, text) = if let Some(lit) = s.strip_prefix(char::from(39)) {
                (Kind::Text, lit)
            } else if s.bytes().all(|b| b.is_ascii_digit()) {
                (Kind::Number, s.as_str())
            } else {
                (Kind::Word, s.as_str())
            };
            Tok {
                kind,
                text: text.into(),
                at: (0, 0),
                column: 0,
            }
        })
        .collect();
    valid(key, &tokens)
}
