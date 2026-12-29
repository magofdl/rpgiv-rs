use super::*;
use std::collections::VecDeque;
struct Tokens(VecDeque<String>);
impl Tokens {
    fn peek(&self) -> &str {
        self.0.front().map(String::as_str).unwrap_or("")
    }
    fn get(&mut self) -> Res<String> {
        self.0.pop_front().ok_or("unexpected end".into())
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.0.pop_front();
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Res<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(format!("expected {s}, got {}", self.peek()))
        }
    }
    fn name(&mut self) -> Res<String> {
        let k = self.get()?;
        if k.chars().count() <= 64 && k.starts_with(name_start) && k.chars().all(name_char)
            || indicator(&k)
        {
            Ok(k)
        } else {
            Err(format!("invalid name {k}"))
        }
    }
    fn field_name(&mut self) -> Res<String> {
        let mut key = self.name()?;
        while self.eat(".") {
            key.push('.');
            key.push_str(&self.name()?)
        }
        Ok(key)
    }
    fn args(&mut self) -> Res<Vec<Expr>> {
        let mut args = vec![];
        if !self.eat(")") {
            loop {
                args.push(self.expr(0)?);
                if !self.eat(":") {
                    break;
                }
            }
            self.need(")")?
        }
        Ok(args)
    }
    fn size(&mut self) -> Res<u32> {
        self.get()?.parse().map_err(|_| "invalid size".into())
    }
    fn parameter(&mut self, previous: &[Parameter]) -> Res<Parameter> {
        let name = self.name()?;
        if self.eat("LIKEFILE") {
            self.need("(")?;
            let file = self.name()?;
            self.need(")")?;
            return Ok(Parameter {
                name,
                kind: Kind::Void,
                mode: Mode::File(file),
            });
        }
        let kind = self.kind()?;
        let mode = if self.eat("CONST") {
            Mode::Const
        } else if self.eat("VALUE") {
            Mode::Value
        } else {
            Mode::Ref
        };
        let mode = if self.eat("OPTIONS") {
            self.need("(")?;
            if self.eat("*VARSIZE") {
                if mode == Mode::Value || !matches!(kind, Kind::Char(_)) {
                    return Err("*VARSIZE requires CHAR by reference".into());
                }
                self.need(")")?;
                Mode::VarSize(mode == Mode::Const)
            } else if self.eat("*NULLIND") {
                if mode == Mode::Value || matches!(kind, Kind::Record(_)) {
                    return Err("NULLIND requires a scalar reference".into());
                }
                self.need(")")?;
                Mode::NullRef(mode == Mode::Const)
            } else if kind == Kind::HeapPointer && mode == Mode::Value {
                let mut convert = None;
                let mut trim = false;
                loop {
                    match self.get()?.as_str() {
                        "*STRING" if convert.is_none() => convert = Some(false),
                        "*CONVERT" if convert.is_none() => convert = Some(true),
                        "*TRIM" if !trim => trim = true,
                        _ => return Err("invalid pointer option".into()),
                    }
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?;
                Mode::CString {
                    convert: convert.ok_or("missing pointer conversion")?,
                    trim,
                }
            } else if matches!(self.peek(), "*TRIM" | "*RIGHTADJ" | "*EXACT") {
                if mode == Mode::Ref || !matches!(kind, Kind::Char(_) | Kind::VarChar(_)) {
                    return Err("character options require CONST or VALUE".into());
                }
                let (mut trim, mut right, mut exact) = (false, false, false);
                loop {
                    match self.get()?.as_str() {
                        "*TRIM" if !trim => trim = true,
                        "*EXACT" if !trim && !right && !exact => exact = true,
                        "*RIGHTADJ" if !right && matches!(kind, Kind::Char(_)) => right = true,
                        _ => return Err("invalid character parameter option".into()),
                    }
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?;
                if exact && (trim || right) {
                    return Err("unsupported combination with *EXACT".into());
                }
                Mode::Adjusted {
                    exact,
                    constant: mode == Mode::Const,
                    trim,
                    right,
                }
            } else {
                if mode == Mode::Value || matches!(kind, Kind::Record(_)) {
                    return Err("OPTIONS requires scalar reference".into());
                }
                let (mut omit, mut nopass) = (false, false);
                loop {
                    match self.get()?.as_str() {
                        "*NOPASS" if !nopass => nopass = true,
                        "*OMIT" if !omit => omit = true,
                        _ => return Err("unsupported or duplicate parameter option".into()),
                    }
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?;
                Mode::Optional {
                    constant: mode == Mode::Const,
                    omit,
                    nopass,
                }
            }
        } else {
            mode
        };
        if previous.last().is_some_and(|p| p.mode.nopass()) && !mode.nopass() {
            return Err("required parameter after *NOPASS".into());
        }
        Ok(Parameter { name, kind, mode })
    }
    fn java_literal(&mut self) -> Res<String> {
        let raw = self.get()?;
        let s = raw
            .strip_prefix(char::from(39))
            .filter(|v| {
                !v.is_empty()
                    && v.len() <= 255
                    && v.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._$".contains(&c))
            })
            .ok_or("expected Java name literal")?;
        Ok(s.into())
    }
    fn kind(&mut self) -> Res<Kind> {
        let t = self.get()?;
        if matches!(t.as_str(), "DATE" | "TIME") {
            self.need("(")?;
            let kind = if t == "DATE" {
                self.need("*ISO")?;
                Temporal::IsoDate
            } else {
                self.need("*HMS")?;
                Temporal::HmsTime
            };
            self.need(")")?;
            return Ok(Kind::Temporal(kind));
        }
        if t == "LIKEDS" {
            self.need("(")?;
            let name = self.name()?;
            self.need(")")?;
            return Ok(Kind::Record(name));
        }
        if matches!(t.as_str(), "UCS2" | "VARUCS2" | "GRAPH" | "VARGRAPH") {
            self.need("(")?;
            let capacity = self.size()? as usize;
            self.need(")")?;
            if !(1..=32766).contains(&capacity) {
                return Err("invalid double-byte capacity".into());
            }
            let mut encoding = if t.ends_with("GRAPH") {
                Encoding::Graphic
            } else {
                Encoding::Ucs2
            };
            if self.eat("CCSID") {
                self.need("(")?;
                if encoding == Encoding::Ucs2 && self.eat("1200") {
                    encoding = Encoding::Utf16
                } else {
                    self.need("13488")?;
                }
                self.need(")")?
            }
            return Ok(Kind::Wide(Wide {
                capacity,
                encoding,
                varying: t.starts_with("VAR"),
            }));
        }
        if t == "OBJECT" {
            self.need("(")?;
            self.need("*JAVA")?;
            self.need(":")?;
            let class = self.java_literal()?;
            self.need(")")?;
            return Ok(Kind::Object(class));
        }
        if t == "UNS" {
            self.need("(")?;
            let width = self.size()?;
            self.need(")")?;
            if !matches!(width, 3 | 5 | 10 | 20) {
                return Err("invalid unsigned precision".into());
            }
            return Ok(Kind::Unsigned(width));
        }
        if t == "INT" {
            self.need("(")?;
            let ty = match self.get()?.as_str() {
                "3" => Kind::Int3,
                "5" => Kind::Int5,
                "10" => Kind::Int,
                "20" => Kind::Int20,
                width => return Err(format!("unsupported INT({width})")),
            };
            self.need(")")?;
            return Ok(ty);
        }
        if t == "TIMESTAMP" {
            if self.eat("(") {
                self.need("6")?;
                self.need(")")?
            }
            return Ok(Kind::Timestamp);
        }
        if t == "POINTER" && self.peek() != "(" {
            return Ok(Kind::HeapPointer);
        }
        if t == "POINTER" {
            self.need("(")?;
            self.need("*PROC")?;
            self.need(")")?;
            return Ok(Kind::Pointer);
        }
        if t == "IND" {
            return Ok(Kind::Ind);
        }
        self.need("(")?;
        let p = self.size()?;
        let scale = if t != "CHAR" && t != "FLOAT" && self.eat(":") {
            self.size()?
        } else {
            0
        };
        self.need(")")?;
        match t.as_str() {
            "FLOAT" if matches!(p, 4 | 8) => Ok(Kind::Float(p)),
            "BINDEC" if (1..=9).contains(&p) && scale <= p => Ok(Kind::BinaryDecimal(p, scale)),
            "PACKED" | "ZONED" if (1..=63).contains(&p) && scale <= p => Ok(if t == "PACKED" {
                Kind::Packed(p, scale)
            } else {
                Kind::Decimal(p, scale)
            }),
            "VARCHAR" if (1..=65535).contains(&p) && scale == 0 => Ok(Kind::VarChar(p as usize)),
            "CHAR" if (1..=65535).contains(&p) && scale == 0 => Ok(Kind::Char(p as usize)),
            _ => Err(format!("unsupported type or size {t}")),
        }
    }
    fn collection(&mut self) -> Res<Expr> {
        let arity = match self.peek() {
            "%LIST" => 1..=128,
            "%SUBARR" => 2..=3,
            "%SPLIT" => 1..=2,
            _ => return Ok(Expr::Var(self.field_name()?)),
        };
        let name = self.get()?;
        self.need("(")?;
        let args = self.args()?;
        if !arity.contains(&args.len()) {
            return Err(format!("invalid {name} operands"));
        }
        Ok(Expr::Apply(name, args))
    }
    fn membership(&mut self, value: Expr) -> Res<Expr> {
        if !matches!(self.peek(), "%LIST" | "%RANGE") {
            return Ok(Expr::Apply(
                "%INARRAY".into(),
                vec![value, self.collection()?],
            ));
        }
        let op = self.get()?;
        if !matches!(op.as_str(), "%RANGE" | "%LIST") {
            return Err("IN requires %LIST or %RANGE".into());
        }
        self.need("(")?;
        let mut args = self.args()?;
        if args.is_empty() || op == "%RANGE" && args.len() != 2 {
            return Err(format!("invalid {op} operands"));
        }
        args.insert(0, value);
        Ok(Expr::Apply(op, args))
    }
    fn expr(&mut self, min: u8) -> Res<Expr> {
        use Expr::*;
        let mut x = match self.peek() {
            "(" => {
                self.get()?;
                let e = self.expr(0)?;
                self.need(")")?;
                e
            }
            "-" => {
                self.get()?;
                Binary(
                    "-".into(),
                    Box::new(Lit(Value::Small(Compact::ZERO))),
                    Box::new(self.expr(9)?),
                )
            }
            "NOT" => {
                self.get()?;
                Binary(
                    "=".into(),
                    Box::new(self.expr(3)?),
                    Box::new(Lit(Value::Flag(false))),
                )
            }
            "UDATE" | "UDAY" | "UMONTH" | "UYEAR" | "*DATE" | "*DAY" | "*MONTH" | "*YEAR" => {
                Apply(format!("%{}", self.get()?), vec![])
            }
            id if document::event_id(id).is_some() => Lit(decimal(
                &document::event_id(&self.get()?).unwrap().to_string(),
            )?),
            "*OMIT" => Fill(self.get()?),
            "*HIVAL" | "*LOVAL" => Fill(self.get()?),
            "*ALL" => {
                self.get()?;
                let s = self.get()?;
                if !s.starts_with(char::from(39)) || s.len() < 2 {
                    return Err("expected *ALL literal".into());
                }
                Fill(s)
            }
            "U" | "G" | "*ALLU" | "*ALLG"
                if self.0.get(1).is_some_and(|s| s.starts_with(char::from(39))) =>
            {
                let op = self.get()?;
                let enc = if op.ends_with('U') {
                    Encoding::Ucs2
                } else {
                    Encoding::Graphic
                };
                let txt = wide::literal(&self.get()?, enc)?;
                if op.starts_with('*') {
                    Fill(format!("{op}{txt}"))
                } else {
                    Lit(Value::Wide(enc, txt))
                }
            }
            "*ALLX" => {
                self.get()?;
                let hex = self.get()?;
                if !hex.starts_with(char::from(39))
                    || hex.len() < 3
                    || hex.len() % 2 == 0
                    || !hex[1..].bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return Err("expected complete hexadecimal bytes".into());
                }
                Fill(format!("*ALLX{}", &hex[1..]))
            }
            "%INFO" => {
                self.get()?;
                self.need("(")?;
                let item = self.get()?;
                self.need(")")?;
                if !matches!(
                    item.as_str(),
                    "*PGM"
                        | "*LIB"
                        | "*OBJ"
                        | "*OBJTYPE"
                        | "*MODULE"
                        | "*ACTGRP"
                        | "*JOB"
                        | "*USER"
                        | "*JOBTYPE"
                ) {
                    return Err("unsupported %INFO item".into());
                }
                Apply("%INFO".into(), vec![Lit(Value::Text(item[1..].into()))])
            }
            "%STATUS" | "%PROC" | "%SHTDN" | "%PARMS" => {
                let name = self.get()?;
                if self.eat("(") {
                    self.need(")")?
                }
                Apply(name, vec![])
            }
            "%SIZE" | "%ELEM" => {
                let op = self.get()?;
                self.need("(")?;
                let k = self.field_name()?;
                self.need(")")?;
                if op == "%SIZE" { Size(k) } else { Elem(k) }
            }
            "*ON" | "*OFF" => Lit(Value::Flag(self.get()? == "*ON")),
            s if s.starts_with('\'') => Lit(Value::Text(self.get()?[1..].into())),
            s if s.starts_with(|c: char| c.is_ascii_digit()) => Lit(decimal(&self.get()?)?),
            "%EOF" | "%EQUAL" => {
                let equal = self.get()? == "%EQUAL";
                let k = if self.eat("(") {
                    let k = self.name()?;
                    self.need(")")?;
                    k
                } else {
                    String::new()
                };
                if equal { Equal(k) } else { Eof(k) }
            }
            "%DATE" => {
                self.get()?;
                self.need("(")?;
                if self.eat(")") {
                    Date
                } else {
                    let x = self.expr(0)?;
                    self.need(":")?;
                    self.need("*ISO")?;
                    self.need(")")?;
                    IsoDate(Box::new(x))
                }
            }
            "%DIFF" => {
                self.get()?;
                self.need("(")?;
                let a = self.expr(0)?;
                self.need(":")?;
                let b = self.expr(0)?;
                self.need(":")?;
                self.need("*YEARS")?;
                self.need(")")?;
                DiffYears(Box::new(a), Box::new(b))
            }
            "%CTX" => {
                self.get()?;
                self.need("(")?;
                let key = self.expr(0)?;
                self.need(")")?;
                Context(Box::new(key))
            }
            "Z" if self.0.get(1).is_some_and(|x| x.starts_with(char::from(39))) => {
                self.get()?;
                Apply(
                    "%TIMESTAMP".into(),
                    vec![Lit(Value::Text(self.get()?[1..].into()))],
                )
            }
            "D" if self.0.get(1).is_some_and(|x| x.starts_with(char::from(39))) => {
                self.get()?;
                Lit(Value::Text(self.get()?[1..].into()))
            }
            "*BLANKS" | "*BLANK" => {
                self.get()?;
                Lit(Value::Text(String::new()))
            }
            "%THIS" => {
                self.get()?;
                Apply("%THIS".into(), vec![])
            }
            "*NULL" => {
                self.get()?;
                Lit(Value::Proc(String::new()))
            }
            "%CHAR" => {
                self.get()?;
                self.need("(")?;
                let e = self.expr(0)?;
                if self.eat(":") {
                    let fmt = self.get()?;
                    self.need(")")?;
                    match (&e, fmt.as_str()) {
                        (Var(field), "*HMS" | "*HMS0" | "*ISO0") => {
                            TemporalText(field.clone(), fmt)
                        }
                        _ => Apply("%DATECHAR".into(), vec![e, Lit(Value::Text(fmt))]),
                    }
                } else {
                    self.need(")")?;
                    AsText(Box::new(e))
                }
            }
            "%LOOKUP" => {
                self.get()?;
                self.need("(")?;
                let args = self.args()?;
                if !(2..=4).contains(&args.len()) {
                    return Err("invalid lookup".into());
                }
                Lookup(args)
            }
            "%SUBST" | "%SUBST NATURAL" => {
                let natural = self.get()? == "%SUBST NATURAL";
                self.need("(")?;
                let a = self.args()?;
                if !(2..=3).contains(&a.len()) {
                    return Err("invalid substring".into());
                }
                if natural {
                    NaturalSubstring(a)
                } else {
                    Substring(a)
                }
            }
            "%TRIM" | "%TRIMR" => {
                let both = self.get()? == "%TRIM";
                self.need("(")?;
                let e = self.expr(0)?;
                self.need(")")?;
                Trim(Box::new(e), both)
            }
            "*ZERO" | "*ZEROS" => Fill(self.get()?),
            "%ERROR" => {
                self.get()?;
                IoError
            }
            "%FOUND" => {
                self.get()?;
                let file = if self.eat("(") {
                    let f = self.name()?;
                    self.need(")")?;
                    Some(f)
                } else {
                    None
                };
                Found(file)
            }
            "%DIV" | "%REM" => {
                let op = self.get()?;
                self.need("(")?;
                let left = self.expr(0)?;
                self.need(":")?;
                let right = self.expr(0)?;
                self.need(")")?;
                Binary(op, Box::new(left), Box::new(right))
            }
            name if crate::scalar::arity(name).is_some() => {
                let name = self.get()?;
                self.need("(")?;
                let blank = matches!(name.as_str(), "%CONCAT" | "%CONCATARR")
                    && matches!(self.peek(), "*BLANK" | "*BLANKS")
                    && self.0.get(1).is_some_and(|s| s == ":");
                let mut args = self.args()?;
                if blank {
                    args[0] = Lit(Value::Text(" ".into()))
                }
                if !crate::scalar::arity(&name).unwrap().contains(&args.len()) {
                    return Err(format!("invalid {name} arguments"));
                }
                Apply(name, args)
            }
            "%DEC" | "%DECH" => {
                let name = self.get()?;
                self.need("(")?;
                let e = self.expr(0)?;
                self.need(":")?;
                if name == "%DEC" && self.peek().starts_with('*') {
                    let fmt = self.get()?;
                    self.need(")")?;
                    Apply("%DATEDEC".into(), vec![e, Lit(Value::Text(fmt))])
                } else {
                    let p = self.size()?;
                    self.need(":")?;
                    let s = self.size()?;
                    self.need(")")?;
                    if !(1..=63).contains(&p) || s > p {
                        return Err("invalid %DEC precision".into());
                    }
                    if name == "%DEC" {
                        Dec(Box::new(e), p, s)
                    } else {
                        Apply(
                            name,
                            vec![
                                e,
                                Lit(Value::Num(Number::from_integer(p.into()))),
                                Lit(Value::Num(Number::from_integer(s.into()))),
                            ],
                        )
                    }
                }
            }
            "%EDITC" => {
                self.get()?;
                self.need("(")?;
                let value = self.expr(0)?;
                self.need(":")?;
                let code = self.get()?;
                if !code.starts_with(char::from(39)) || code.len() != 2 {
                    return Err("expected single edit code".into());
                }
                let currency = self.eat(":");
                if currency {
                    self.need("*CURSYM")?
                }
                self.need(")")?;
                Apply(
                    "%EDITC".into(),
                    vec![
                        value,
                        Lit(Value::Text(code[1..].to_ascii_uppercase())),
                        Lit(Value::Flag(currency)),
                    ],
                )
            }
            "%XLATE" => {
                self.get()?;
                self.need("(")?;
                let args = self.args()?;
                if !(3..=4).contains(&args.len()) {
                    return Err("invalid %XLATE arguments".into());
                }
                Xlate(args)
            }
            "%TESTN" => {
                self.get()?;
                self.need("(")?;
                let operand = self.expr(0)?;
                self.need(")")?;
                TestNumeric(Box::new(operand))
            }
            "%CHECK" => {
                self.get()?;
                self.need("(")?;
                let args = self.args()?;
                if !(2..=3).contains(&args.len()) {
                    return Err("invalid %CHECK arguments".into());
                }
                Check(args)
            }
            "%SUBDT" => {
                self.get()?;
                self.need("(")?;
                let e = self.expr(0)?;
                self.need(":")?;
                let unit = self.get()?;
                self.need(")")?;
                Subdt(Box::new(e), unit)
            }
            "%PADDR" => {
                self.get()?;
                self.need("(")?;
                let name = self.name()?;
                self.need(")")?;
                Address(name)
            }
            _ => {
                let name = self.field_name()?;
                if self.eat("(") {
                    Apply(name, self.args()?)
                } else {
                    Var(name)
                }
            }
        };
        loop {
            let p = match self.peek() {
                "OR" => 1,
                "AND" => 2,
                "IN" | "=" | "<>" | "<" | ">" | "<=" | ">=" => 3,
                "+" | "-" => 5,
                "*" | "/" => 6,
                _ => break,
            };
            if p < min {
                break;
            }
            let op = self.get()?;
            if op == "IN" {
                x = self.membership(x)?;
            } else if matches!(op.as_str(), "+" | "-")
                && matches!(
                    self.peek(),
                    "%DAYS"
                        | "%MONTHS"
                        | "%YEARS"
                        | "%HOURS"
                        | "%MINUTES"
                        | "%SECONDS"
                        | "%MSECONDS"
                )
            {
                let unit = self.get()?;
                self.need("(")?;
                let amount = self.expr(0)?;
                self.need(")")?;
                x = Apply(unit, vec![x, amount, Lit(Value::Flag(op == "-"))]);
            } else {
                x = Binary(op, Box::new(x), Box::new(self.expr(p + 1)?))
            }
        }
        Ok(x)
    }
    fn op(&mut self) -> Res<Op> {
        let op = if self.peek() == "R3"
            && self
                .0
                .get(1)
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_alphabetic()))
        {
            self.get()?;
            let k = self.name()?;
            match k.as_str() {
                "OUTPUTCARD" => {
                    let literal = self.get()?;
                    Op::PrintCard(
                        literal
                            .strip_prefix(char::from(39))
                            .ok_or("expected printer card")?
                            .to_string(),
                    )
                }
                "RESULT" => {
                    let name = self.name()?;
                    let ty = self.kind()?;
                    if !matches!(ty, Kind::Char(_) | Kind::Decimal(..) | Kind::Packed(..)) {
                        return Err("invalid RPG III result type".into());
                    }
                    Op::ResultField(name, ty)
                }
                "AREA" => {
                    self.need("(")?;
                    let field = self.name()?;
                    self.need(":")?;
                    let key = self.literal_name()?;
                    self.need(")")?;
                    Op::Area(field, key)
                }
                "RETRN" => Op::ExitProgram,
                "TAG" => Op::Label(self.name()?),
                "GOTO" => Op::Branch(self.name()?, 0),
                _ => {
                    self.need("(")?;
                    let args = self.args()?;
                    legacy::validate(&k, &args)?;
                    Op::Legacy(k, args)
                }
            }
        } else if self.eat("DCL-C") {
            let key = self.name()?;
            let wrapped = self.eat("CONST");
            if wrapped {
                self.need("(")?
            }
            let minus = self.eat("-");
            let mut literal = self.get()?;
            if literal == "*" {
                literal.push_str(&self.get()?)
            }
            let (ty, value) = match literal.as_str() {
                "*ON" | "*OFF" if !minus => (Kind::Ind, Value::Flag(literal == "*ON")),
                s if !minus && s.starts_with(char::from(39)) && (2..=65536).contains(&s.len()) => {
                    (Kind::Char(s.len() - 1), Value::Text(s[1..].into()))
                }
                s => {
                    let value = decimal(&format!("{}{s}", if minus { "-" } else { "" }))?;
                    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
                    let digits = if whole == "0" && !frac.is_empty() {
                        frac.len()
                    } else {
                        whole.len() + frac.len()
                    };
                    (Kind::Packed(digits as u32, frac.len() as u32), value)
                }
            };
            if wrapped {
                self.need(")")?
            }
            Op::Constant(key, ty, value)
        } else if self.eat("DCL-S") {
            let k = self.name()?;
            if self.eat("LIKE") {
                self.need("(")?;
                let src = self.field_name()?;
                self.need(")")?;
                let init = if self.eat("INZ") && self.eat("(") {
                    let e = self.expr(0)?;
                    self.need(")")?;
                    Some(e)
                } else {
                    None
                };
                if !self.0.is_empty() {
                    return Err("unsupported LIKE keywords".into());
                }
                return Ok(Op::Like(k, src, init));
            }
            let mut t = self.kind()?;
            let null = if self.eat("NULLIND") {
                Some(if self.eat("(") {
                    let id = self.name()?;
                    self.need(")")?;
                    Some(id)
                } else {
                    None
                })
            } else {
                None
            };
            let persistent = self.eat("STATIC");
            if null.is_some()
                && (persistent
                    || matches!(self.peek(), "DIM" | "VARYING")
                    || matches!(t, Kind::Record(_)))
            {
                return Err("unsupported NULLIND declaration".into());
            }
            if persistent
                && (!matches!(
                    t,
                    Kind::Char(_) | Kind::Int | Kind::Packed(..) | Kind::Decimal(..) | Kind::Ind
                ) || self.peek() == "DIM")
            {
                return Err("unsupported STATIC type".into());
            }
            if self.eat("VARYING") {
                let Kind::Char(width) = t else {
                    return Err("VARYING requires CHAR".into());
                };
                t = Kind::VarChar(width);
            }
            if self.eat("DIM") {
                self.need("(")?;
                let n = self.size()?;
                self.need(")")?;
                let ordered = if self.eat("ASCEND") {
                    Some(false)
                } else if self.eat("DESCEND") {
                    Some(true)
                } else {
                    None
                };
                if !(1..=65535).contains(&n) || !self.0.is_empty() {
                    return Err("invalid DIM".into());
                }
                if let Some(desc) = ordered {
                    return Ok(Op::OrderedArray(k, t, n, desc));
                }
                return Ok(Op::Array(k, t, n));
            }
            let v = if self.eat("INZ") && self.eat("(") {
                let v = self.expr(0)?;
                self.need(")")?;
                Some(v)
            } else {
                None
            };
            if let Some(id) = null {
                Op::Nullable(k, t, v, id)
            } else if persistent {
                Op::Static(k, t, v)
            } else {
                Op::Declare(k, t, v)
            }
        } else if self.eat("EXEC") {
            self.sql()?
        } else if matches!(self.peek(), "OPEN" | "CLOSE") && self.0.get(1).is_some_and(|s| s != "=")
        {
            let open = self.get()? == "OPEN";
            Op::FileState(self.name()?, open)
        } else if self.eat("DCL-F") {
            self.file_spec()?
        } else if self.eat("CALL") || self.eat("CALLB") {
            let k = self.literal_name()?;
            let args = if self.eat("(") { self.args()? } else { vec![] };
            Op::ExternalCall(k, args)
        } else if self.eat("MOVEL") {
            let src = self.expr(0)?;
            Op::MoveLeft(self.name()?, src)
        } else if self.eat("MOVE") {
            let e = self.expr(0)?;
            Op::Move(self.name()?, e)
        } else if matches!(
            self.peek(),
            "ASSERT-T" | "ASSERT-F" | "ASSERT-T(A)" | "ASSERT-F(A)"
        ) {
            let opcode = self.get()?;
            let expected = opcode.starts_with("ASSERT-T");
            let forced = opcode.ends_with("(A)");
            let condition = self.expr(0)?;
            let message = if self.eat("%MSG") {
                self.need("(")?;
                let text = self.expr(0)?;
                self.need(")")?;
                Some(text)
            } else {
                None
            };
            Op::Assert {
                condition,
                expected,
                message,
                warn: !forced,
            }
        } else if self.eat("MONITOR") {
            Op::Monitor(0)
        } else if self.eat("ON-EXIT") {
            Op::OnExit(if self.0.is_empty() {
                None
            } else {
                Some(self.name()?)
            })
        } else if self.eat("ON-EXCP") {
            let mut ids = vec![];
            loop {
                let raw = self.get()?;
                let id = raw
                    .strip_prefix(char::from(39))
                    .ok_or("expected message literal")?
                    .to_ascii_uppercase();
                if !matches!(id.as_str(), "RNX0100" | "RNX0112" | "CPF9898") || ids.contains(&id) {
                    return Err("unsupported or duplicate exception ID".into());
                }
                ids.push(id);
                if !self.eat(":") {
                    break;
                }
            }
            Op::OnException(ids, 0)
        } else if self.eat("ON-ERROR") {
            Op::OnError(0)
        } else if self.eat("ENDMON") {
            Op::EndMon
        } else if self.eat("ITER") {
            Op::Iter(0)
        } else if self.peek() == "%NULLIND"
            || self.peek() == "EVAL" && self.0.get(1).is_some_and(|s| s == "%NULLIND")
        {
            self.eat("EVAL");
            self.need("%NULLIND")?;
            self.need("(")?;
            let key = self.name()?;
            self.need(")")?;
            self.need("=")?;
            Op::SetNull(key, self.expr(0)?)
        } else if self.peek() == "%OCCUR"
            || self.peek() == "EVAL" && self.0.get(1).is_some_and(|s| s == "%OCCUR")
        {
            self.eat("EVAL");
            self.need("%OCCUR")?;
            self.need("(")?;
            let key = self.name()?;
            self.need(")")?;
            self.need("=")?;
            Op::ChooseOccurrence(key, self.expr(0)?)
        } else if self.eat("%SUBST") {
            self.need("(")?;
            let key = self.field_name()?;
            self.need(":")?;
            let start = self.expr(0)?;
            self.need(":")?;
            let len = self.expr(0)?;
            self.need(")")?;
            self.need("=")?;
            Op::Substring(key, Box::new([start, len, self.expr(0)?]))
        } else if matches!(self.peek(), "COMMIT" | "ROLBK") && self.0.len() == 1 {
            Op::Transaction(self.get()? == "COMMIT")
        } else if matches!(self.peek(), "IN" | "OUT") && self.0.get(1).is_some_and(|v| v != "=") {
            let op = self.get()?;
            let lock = self.eat("*LOCK");
            Op::DataIo(op, self.field_name()?, lock)
        } else if self.peek() == "TEST" && self.0.get(1).is_some_and(|s| s == "(") {
            self.get()?;
            self.need("(")?;
            self.need("DE")?;
            self.need(")")?;
            self.need("*")?;
            self.need("ISO")?;
            Op::TestDate(self.field_name()?)
        } else if self.eat("DEALLOC") {
            let null = self.eat("(");
            if null {
                self.need("N")?;
                self.need(")")?
            }
            Op::Release(self.field_name()?, null)
        } else if self.eat("RESET") {
            Op::Restore(self.field_name()?)
        } else if self.eat("CLEAR") {
            Op::Clear(self.field_name()?)
        } else if self.eat("LEAVE") {
            Op::Leave(0)
        } else if self.eat("IF") {
            Op::If(self.expr(0)?, 0)
        } else if self.eat("ELSE") {
            Op::Else(0)
        } else if self.eat("ENDIF") {
            Op::EndIf
        } else if self.eat("FOR-EACH") {
            let item = self.field_name()?;
            self.need("IN")?;
            Op::ForEach(item, self.collection()?, 0)
        } else if self.eat("FOR") {
            let k = self.field_name()?;
            self.need("=")?;
            let init = self.expr(0)?;
            let mut step = if self.eat("BY") {
                Some(self.expr(0)?)
            } else {
                None
            };
            let down = self.eat("DOWNTO");
            if !down {
                self.need("TO")?
            }
            let limit = self.expr(0)?;
            if step.is_none() && self.eat("BY") {
                step = Some(self.expr(0)?)
            }
            Op::For(
                k,
                init,
                limit,
                step.unwrap_or(Expr::Lit(decimal("1")?)),
                down,
                0,
            )
        } else if self.eat("ENDFOR") {
            Op::EndFor(0)
        } else if self.eat("DOW") {
            Op::While(self.expr(0)?, 0)
        } else if self.eat("DOU") {
            Op::Until(self.expr(0)?)
        } else if self.eat("ENDDO") {
            Op::EndDo(0)
        } else if self.eat("BEGSR") {
            Op::Begin(self.name()?, false, 0)
        } else if self.eat("DCL-PROC") {
            {
                let name = self.name()?;
                self.eat("EXPORT");
                Op::Begin(name, true, 0)
            }
        } else if self.eat("ENDSR") {
            Op::End(false)
        } else if self.eat("END-PROC") {
            Op::End(true)
        } else if self.eat("RETURN") {
            if self.0.is_empty() {
                Op::Return
            } else {
                Op::Result(self.expr(0)?)
            }
        } else if self.eat("EXSR") {
            Op::Invoke(self.name()?, false, vec![])
        } else if self.eat("CALLP") {
            let k = self.name()?;
            self.need("(")?;
            let mut args = vec![];
            if !self.eat(")") {
                loop {
                    args.push(self.expr(0)?);
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?
            }
            Op::Invoke(k, true, args)
        } else if matches!(
            self.peek(),
            "CHAIN" | "SETLL" | "SETGT" | "READ" | "READE" | "READP" | "READPE"
        ) {
            self.access()?
        } else if self.eat("UPDATE") {
            let handle = if self.eat("(") {
                self.need("E")?;
                self.need(")")?;
                true
            } else {
                false
            };
            let file = self.field_name()?;
            let mut cols = vec![];
            if self.eat("%FIELDS") {
                self.need("(")?;
                loop {
                    cols.push(self.name()?);
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?
            }
            if handle {
                Op::UpdateHandled(file, cols)
            } else {
                Op::Update(file, cols)
            }
        } else if self.eat("LEAVESR") {
            Op::LeaveSr
        } else if self.eat("DELETE") {
            Op::Delete(self.field_name()?)
        } else if self.eat("POST") {
            Op::Post(self.name()?)
        } else if matches!(self.peek(), "ACQ" | "REL") {
            let acquire = self.get()? == "ACQ";
            let device = self.expr(0)?;
            Op::Device(self.name()?, device, acquire)
        } else if self.eat("FEOD") {
            Op::Access(Access {
                op: "FEOD".into(),
                ..Access::read(&self.name()?)
            })
        } else if self.eat("UNLOCK") {
            Op::Unlock(self.name()?)
        } else if self.eat("EXFMT") {
            Op::Exfmt(self.name()?)
        } else if self.eat("READC") {
            Op::ReadChanged(self.name()?)
        } else if self.eat("WRITE") {
            let k = self.name()?;
            if self.0.is_empty() {
                Op::Write(k)
            } else {
                Op::PrintBuffer(k, self.name()?)
            }
        } else if self.eat("EVALR") {
            let dest = self.field_name()?;
            self.need("=")?;
            Op::RightAdjust(dest, self.expr(0)?)
        } else if self.eat("EVAL-CORR") {
            let dest = self.field_name()?;
            self.need("=")?;
            Op::Correspond(dest, self.field_name()?)
        } else if self.eat("SORTA") {
            Op::Sort(self.field_name()?)
        } else if self.eat("XML-SAX") {
            self.need("%HANDLER")?;
            self.need("(")?;
            let proc = self.name()?;
            self.need(":")?;
            let comm = self.field_name()?;
            self.need(")")?;
            self.need("%XML")?;
            self.need("(")?;
            let input = self.expr(0)?;
            self.need(")")?;
            Op::Sax(proc, comm, input)
        } else if matches!(self.peek(), "DATA-INTO" | "DATA-GEN" | "XML-INTO") {
            let op = self.get()?;
            let record = self.name()?;
            let xml = op == "XML-INTO";
            self.need(if xml { "%XML" } else { "%DATA" })?;
            self.need("(")?;
            let doc = if op == "DATA-GEN" {
                Expr::Var(self.field_name()?)
            } else {
                self.expr(0)?
            };
            self.need(")")?;
            if !xml {
                self.need(if op == "DATA-GEN" { "%GEN" } else { "%PARSER" })?;
                self.need("(")?;
                if !self.get()?.eq_ignore_ascii_case("'ROWJSON") {
                    return Err("expected literal ROWJSON adapter".into());
                }
                self.need(")")?;
            }
            Op::Document(op, record, doc)
        } else if self.eat("SND-MSG") {
            let kind = if matches!(
                self.peek(),
                "*ESCAPE" | "*INFO" | "*STATUS" | "*DIAG" | "*COMP"
            ) {
                self.get()?
            } else {
                "*INFO".into()
            };
            let message = self.expr(0)?;
            if self.eat("%TARGET") {
                self.need("(")?;
                let dest = if matches!(
                    self.peek(),
                    "*SELF" | "*CALLER" | "*EXT" | "*PGMBDY" | "*CTLBDY"
                ) {
                    Expr::Fill(self.get()?)
                } else {
                    self.expr(0)?
                };
                let offset = if self.eat(":") {
                    Some(self.expr(0)?)
                } else {
                    None
                };
                self.need(")")?;
                if matches!(&dest,Expr::Fill(k) if k=="*EXT")
                    && (offset.is_some() || kind == "*ESCAPE")
                {
                    return Err("invalid *EXT target".into());
                }
                Op::RoutedMessage(kind, Box::new((message, dest, offset)))
            } else if matches!(kind.as_str(), "*INFO" | "*ESCAPE") {
                Op::Message(kind == "*ESCAPE", message)
            } else {
                Op::RoutedMessage(
                    kind,
                    Box::new((message, Expr::Fill("*CALLER".into()), None)),
                )
            }
        } else if self.eat("EXCEPT") {
            Op::Except(if self.0.is_empty() {
                String::new()
            } else {
                self.name()?
            })
        } else if self.eat("DUMP") {
            let forced = self.eat("(");
            if forced {
                self.need("A")?;
                self.need(")")?
            }
            Op::Dump(forced)
        } else if self.eat("DSPLY") {
            Op::Display(self.expr(0)?)
        } else {
            self.eat("EVAL");
            if self.eat("%STR") {
                self.need("(")?;
                let args = self.args()?;
                if args.len() != 2 {
                    return Err("expected %STR(pointer:length)".into());
                }
                self.need("=")?;
                let value = self.expr(0)?;
                if !self.0.is_empty() {
                    return Err("unexpected %STR operands".into());
                }
                return Ok(Op::StoreString(args, value));
            }
            let k = self.field_name()?;
            if self.eat("(") {
                let mut args = self.args()?;
                if self.eat("=") {
                    if args.len() != 1 {
                        return Err("expected one index".into());
                    }
                    Op::SetIndex(k, args.pop().unwrap(), self.expr(0)?)
                } else {
                    Op::Procedure(k, args)
                }
            } else {
                let add = self.eat("+");
                self.need("=")?;
                let rhs = self.expr(0)?;
                if add {
                    Op::Set(
                        k.clone(),
                        Expr::Binary("+".into(), Box::new(Expr::Var(k)), Box::new(rhs)),
                    )
                } else {
                    Op::Set(k, rhs)
                }
            }
        };
        if !self.0.is_empty() {
            return Err(format!("unexpected {}", self.peek()));
        }
        Ok(op)
    }
}
fn name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, 'Ñ' | 'ñ' | '#' | '@' | '$')
}
fn name_char(c: char) -> bool {
    name_start(c) || c.is_ascii_digit() || c == '_'
}
fn lex(line: &str) -> Res<Vec<String>> {
    let mut out = vec![];
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == '/' && it.peek() == Some(&'/') {
            break;
        }
        let mut s = c.to_string();
        if c == '\'' {
            loop {
                let ch = it.next().ok_or("unfinished literal")?;
                if ch == '\'' && it.next_if_eq(&'\'').is_none() {
                    break;
                }
                s.push(ch)
            }
        } else {
            if name_start(c)
                || c == '%'
                || (c == '*'
                    && it.peek().is_some_and(char::is_ascii_alphabetic)
                    && out.last().is_none_or(|x: &String| {
                        matches!(
                            x.as_str(),
                            "(" | "="
                                | "SETLL"
                                | "SETGT"
                                | "EVAL"
                                | "DCL-PI"
                                | "RETURN"
                                | "DSPLY"
                                | "SND-MSG"
                                | "IF"
                                | "ELSEIF"
                                | "WHEN"
                                | "ASSERT-T(A)"
                                | "ASSERT-F(A)"
                                | "ASSERT-T"
                                | "ASSERT-F"
                                | "IN"
                                | "OUT"
                                | "WHEN-IS"
                                | "DOW"
                                | "DOU"
                                | ";"
                                | ":"
                                | "+"
                                | "-"
                                | "*"
                                | "/"
                                | "AND"
                                | "OR"
                                | "<>"
                                | "<"
                                | ">"
                                | "<="
                                | ">="
                                | "NOT"
                        )
                    }))
            {
                while let Some(ch) = it.next_if(|x| name_char(*x)) {
                    s.push(ch)
                }
                if (s.eq_ignore_ascii_case("eval")
                    || s.eq_ignore_ascii_case("dcl")
                    || s.eq_ignore_ascii_case("end")
                    || s.eq_ignore_ascii_case("on")
                    || s.eq_ignore_ascii_case("snd")
                    || s.eq_ignore_ascii_case("assert")
                    || s.eq_ignore_ascii_case("for")
                    || s.eq_ignore_ascii_case("when")
                    || s.eq_ignore_ascii_case("ctl"))
                    && it.next_if_eq(&'-').is_some()
                {
                    s.push('-');
                    while let Some(ch) = it.next_if(char::is_ascii_alphabetic) {
                        s.push(ch)
                    }
                }
            } else if c.is_ascii_digit() {
                while let Some(ch) = it.next_if(|x| x.is_ascii_digit() || *x == '.') {
                    s.push(ch)
                }
            }
            if matches!(c, '<' | '>')
                && let Some(ch) = it.next_if(|x| *x == '=' || c == '<' && *x == '>')
            {
                s.push(ch)
            }
            s.make_ascii_uppercase();
            if matches!(s.as_str(), "ASSERT-T" | "ASSERT-F") && it.peek() == Some(&'(') {
                let mut suffix = it.clone();
                if suffix.next() == Some('(')
                    && matches!(suffix.next(), Some('a' | 'A'))
                    && suffix.next() == Some(')')
                {
                    it = suffix;
                    s.push_str("(A)");
                }
            }
            if s.contains('ñ') {
                s = s.replace('ñ', "Ñ");
            }
        }
        if s.len() > 65536 {
            return Err("token too long".into());
        }
        out.push(s)
    }
    Ok(out)
}
mod ctdata;
pub(super) mod shared;
mod shared_layout;
pub fn parse(src: &str) -> Res<Program> {
    if src.len() > 1_000_000 {
        return Err("expected source <= 1 MB".into());
    }
    if src.lines().any(|line| {
        line.trim_start()
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("CTL-OPT"))
            && line.to_ascii_uppercase().contains("COPYNEST")
            || line.trim_start().starts_with('/') && !line.trim_start().starts_with("//")
    }) {
        return parse_unit(&source::expand_members(src, &Row::new())?, None, 0);
    }
    parse_unit(src, None, 0)
}
pub(super) fn parse_unit(src: &str, members: Option<&Row>, unit: usize) -> Res<Program> {
    let mut state = shared::State::default();
    if src.len() > 1_000_000 {
        return Err("expected source <= 1 MB".into());
    }
    let mut module = ModuleInfo::default();
    let mut file_templates = Map::<String, VecDeque<String>>::new();
    let src = module.collation_cards(src)?;
    let src = module.arrays.split(src)?;
    let (src, mut data) = ctdata::Data::split(src)?;
    let mut body: Block = vec![];
    let mut buf = VecDeque::new();

    let full = src
        .lines()
        .next()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("**free"));
    let mut primary = None::<String>;
    let mut secondary = None::<String>;
    let mut cycling = false;
    let mut free = full;
    let mut exports = std::collections::BTreeSet::new();

    let mut edit = scalar::EditOptions::default();
    let mut count_override = None;
    let mut warn_assert = None;
    let mut debug = None;
    let mut entry = None;
    let mut user_nulls = false;
    let mut selections = Vec::new();
    let mut chains: Vec<usize> = vec![];
    let mut decl = Declarations::default();
    let mut lists = Map::<String, Vec<Expr>>::new();
    let mut entry_fields = std::collections::BTreeSet::new();
    let mut detail = false;
    let mut cycle_pi = false;
    let mut cycle_seen = false;
    let mut file_list = None::<String>;
    let mut reading_entry = false;
    let mut active = None::<String>;
    let mut in_ds = false;
    let mut in_case = false;
    let mut fixed_proc = None::<String>;
    let mut sql = None::<String>;
    let mut lines = src.lines().enumerate().peekable();
    while let Some((i, raw)) = lines.next() {
        let line = i + 1;
        if full && i == 0 || raw.trim().is_empty() {
            continue;
        }
        let word = raw.split_whitespace().next().unwrap_or("");
        if word.eq_ignore_ascii_case("/overload") {
            if !buf.is_empty() || decl.block.is_some() || sql.is_some() {
                return Err("misplaced /OVERLOAD".into());
            }
            detail = match raw.trim_start()[word.len()..]
                .trim()
                .to_ascii_uppercase()
                .as_str()
            {
                "DETAIL" => true,
                "NODETAIL" => false,
                _ => return Err("invalid /OVERLOAD".into()),
            };
            continue;
        }
        if word.eq_ignore_ascii_case("/charcount") {
            if !buf.is_empty() || decl.block.is_some() || sql.is_some() {
                return Err("misplaced /CHARCOUNT".into());
            }
            count_override = Some(
                match raw.trim_start()[word.len()..]
                    .trim()
                    .to_ascii_uppercase()
                    .as_str()
                {
                    "NATURAL" if module.first("CHARCOUNTTYPES") == Some("*UTF16") => true,
                    "STDCHARSIZE" => false,
                    _ => return Err("invalid /CHARCOUNT or missing CHARCOUNTTYPES(*UTF16)".into()),
                },
            );
            continue;
        }
        if word.eq_ignore_ascii_case("/set") || word.eq_ignore_ascii_case("/restore") {
            if !buf.is_empty() || decl.block.is_some() || sql.is_some() {
                return Err(format!("line {line}: misplaced format directive"));
            }
            let args = lex(&raw.trim_start()[word.len()..])?;
            state
                .layout
                .formats(Tokens(args.into()), word.eq_ignore_ascii_case("/set"))
                .map_err(|e| format!("line {line}: {e}"))?;
            continue;
        }
        if !full {
            if raw.trim().eq_ignore_ascii_case("/free") && !free {
                free = true;
                continue;
            }
            if raw.trim().eq_ignore_ascii_case("/end-free") && free && buf.is_empty() {
                free = false;
                continue;
            }
            if raw.chars().nth(6) == Some('*') && !free {
                continue;
            }
        }
        if !free && !raw.is_ascii() {
            return Err(format!("line {line}: non-ASCII fixed card"));
        }
        let fixed_op = if !free && raw.get(5..6).is_some_and(|c| c.eq_ignore_ascii_case("C")) {
            raw.get(25..)
                .unwrap_or("")
                .chars()
                .take(10)
                .collect::<String>()
                .trim()
                .to_ascii_uppercase()
        } else {
            String::new()
        };
        let case_arm = !free && matches!(crate::fixed::comparison(raw), Some(("CAS", _)));
        if (in_case && !case_arm && !matches!(fixed_op.as_str(), "CAS" | "ENDCS"))
            || (!in_case && matches!(fixed_op.as_str(), "CAS" | "ENDCS"))
        {
            return Err(format!("line {line}: invalid CAS block"));
        }
        let mut fixed;
        let continued;
        let l = if free {
            raw
        } else {
            let card = raw.get(5..).unwrap_or("").trim_end();
            if card.starts_with(['P', 'p']) && raw.len() >= 24 {
                let name = raw[6..21].trim().to_ascii_uppercase();
                match raw.as_bytes()[23].to_ascii_uppercase() {
                    b'B' => fixed_proc = Some(name),
                    b'E' => {
                        let start = fixed_proc.take().ok_or("unmatched procedure card")?;
                        if !name.is_empty() && start != name {
                            return Err("mismatched procedure name".into());
                        }
                    }
                    _ => (),
                }
            }
            if let Some(stmt) = sql.as_mut() {
                if let Some(part) = card.strip_prefix("C+").or_else(|| card.strip_prefix("c+")) {
                    stmt.push(' ');
                    stmt.push_str(part);
                    continue;
                }
                if !card.eq_ignore_ascii_case("C/END-EXEC") {
                    return Err(format!("line {line}: invalid SQL block"));
                }
                fixed = format!("exec sql {};", sql.take().unwrap());
            } else if card.starts_with(['O', 'o']) && !card[1..].starts_with('*') {
                if !buf.is_empty() || decl.block.is_some() || in_ds {
                    return Err("misplaced O card".into());
                }
                body.push(Statement {
                    line,
                    op: Op::PrintCard(raw.to_string()),
                });
                continue;
            } else if card.eq_ignore_ascii_case("C/EXEC SQL") {
                sql = Some(String::new());
                continue;
            } else if card.starts_with(['D', 'd'])
                && let Some(ds) = crate::fixed::from_to(raw, &mut lines)?
            {
                in_ds = false;
                fixed = ds;
            } else if card.starts_with(['D', 'd'])
                && raw
                    .get(23..25)
                    .is_some_and(|s| s.eq_ignore_ascii_case("PI") || s.eq_ignore_ascii_case("PR"))
            {
                in_ds = false;
                let kind = raw[23..25].to_ascii_uppercase();
                let mut joined = crate::fixed::interface(raw, false)?;
                while let Some((_, next)) = lines.peek() {
                    if !next.is_ascii()
                        || !next.get(5..6).is_some_and(|c| c.eq_ignore_ascii_case("D"))
                        || !next.get(23..25).is_some_and(|d| d.trim().is_empty())
                    {
                        break;
                    }
                    joined += &crate::fixed::interface(next, true)?;
                    lines.next();
                }
                fixed = format!("{joined} end-{kind};");
            } else {
                fixed = crate::fixed::normalize(raw, &mut in_ds)
                    .map_err(|e| format!("line {line}: {e}"))?;
                if raw.get(5..6) == Some("F") && matches!(raw.get(16..18), Some("IP" | "IS")) {
                    let slot = if raw.get(16..18) == Some("IP") {
                        &mut primary
                    } else {
                        &mut secondary
                    };
                    if cycling
                        || slot
                            .replace(raw[6..16].trim().to_ascii_uppercase())
                            .is_some()
                    {
                        return Err("duplicate cycle input file".into());
                    }
                }
                if !fixed_op.is_empty()
                    && !cycling
                    && let Some(name) = &primary
                {
                    let next = secondary
                        .as_ref()
                        .map_or(String::new(), |s| format!(":{s}"));
                    fixed.insert_str(
                        0,
                        &format!("dow not *inlr; r3 cycle({name}{next}); if *inlr; leave; endif; "),
                    );
                    cycling = true;
                }
                if cycling && fixed_op == "BEGSR" {
                    return Err("cycle subroutine unsupported".into());
                }
            }
            if case_arm && !in_case {
                fixed.insert_str(0, "select; ");
                in_case = true;
            }
            if fixed_op == "ENDCS" {
                in_case = false
            }
            if matches!(
                crate::fixed::comparison(raw),
                Some(("IF" | "DOW" | "DOU" | "WHEN", _))
            ) {
                while let Some(&(n, next)) = lines.peek() {
                    if !matches!(crate::fixed::comparison(next), Some(("AND" | "OR", _))) {
                        break;
                    }
                    if fixed.len() > 8192 {
                        return Err("comparison chain limit".into());
                    }
                    let part = crate::fixed::normalize(next, &mut in_ds)
                        .map_err(|e| format!("line {}: {e}", n + 1))?;
                    fixed.pop();
                    fixed.push(' ');
                    fixed.push_str(&part);
                    lines.next();
                }
            }
            if raw
                .as_bytes()
                .get(5)
                .is_some_and(|ch| ch.eq_ignore_ascii_case(&b'C'))
                && raw.get(6..25).is_some_and(|x| x.trim().is_empty())
                && raw.get(25..35).is_some_and(|op| {
                    matches!(
                        op.trim().to_ascii_uppercase().as_str(),
                        "WHEN" | "IF" | "EVAL" | "EVAL-CORR" | "DOW" | "DOU"
                    )
                })
            {
                let mut joined = fixed;
                while let Some((_, part)) = lines.peek() {
                    if !part.is_ascii()
                        || part.len() <= 35
                        || !part.as_bytes()[5].eq_ignore_ascii_case(&b'C')
                        || !part[6..35].trim().is_empty()
                    {
                        break;
                    }
                    if part.len() > 80 || part.contains('\t') {
                        return Err("invalid continuation".into());
                    }
                    joined.pop();
                    joined.push(' ');
                    joined.push_str(part[35..].trim());
                    joined.push(';');
                    lines.next();
                }
                continued = joined;
                &continued
            } else {
                &fixed
            }
        };
        for tok in lex(l).map_err(|e| format!("line {line}: {e}"))? {
            // Only the fixed-format TESTN translator may emit this internal token.
            if tok == "%TESTN"
                && (free
                    || !raw
                        .get(25..35)
                        .is_some_and(|op| op.trim().eq_ignore_ascii_case("TESTN")))
            {
                return Err(format!("line {line}: TESTN requires a fixed card"));
            }
            if !(tok.is_ascii() || tok.starts_with(name_start) && tok.chars().all(name_char)) {
                return Err(format!("line {line}: non-ASCII token"));
            }
            if tok == ";" {
                let mut tokens = Tokens(std::mem::take(&mut buf));
                if count_override.unwrap_or_else(|| module.first("CHARCOUNT") == Some("*NATURAL")) {
                    for v in tokens.0.iter_mut().skip(1) {
                        if v == "%SUBST" {
                            *v = "%SUBST NATURAL".into()
                        }
                    }
                }
                if decl.block.is_none()
                    && tokens.0.get(1).is_some_and(|sep| sep == "-")
                    && matches!(
                        (tokens.peek(), tokens.0.get(2).map(String::as_str)),
                        ("DATA", Some("GEN" | "INTO")) | ("XML", Some("INTO" | "SAX"))
                    )
                {
                    let op = format!("{}-{}", tokens.peek(), tokens.0[2]);
                    tokens.0.drain(..3);
                    tokens.0.push_front(op);
                }
                let marker = match decl.block.as_ref() {
                    Some(Declaration::Interface(..) | Declaration::Prototype(..)) => {
                        Some("DCL-PARM")
                    }
                    Some(
                        Declaration::Structure
                        | Declaration::Positioned(..)
                        | Declaration::Template(..),
                    ) => Some("DCL-SUBF"),
                    _ => None,
                };
                if marker.is_some_and(|prefix| tokens.eat(prefix))
                    && (tokens.0.is_empty() || tokens.peek().starts_with("END-"))
                {
                    return Err("expected field after declaration keyword".into());
                }
                if module.first("DCLOPT") == Some("*NOCHGDSLEN")
                    && matches!(tokens.peek(), "DCL-S" | "DCL-F")
                    && tokens.0.get(4).is_some_and(|v| v == "%SIZE")
                    && tokens.0.get(5).is_some_and(|v| v == "(")
                    && tokens.0.get(7).is_some_and(|v| v == ")")
                {
                    let name = &tokens.0[6];
                    let width = body
                        .iter()
                        .rev()
                        .find_map(|s| match &s.op {
                            Op::Positioned(k, w, _) if k == name => Some(*w),
                            _ => None,
                        })
                        .ok_or("expected prior positional DS")?;
                    tokens.0.drain(4..8);
                    tokens.0.insert(4, width.to_string());
                }
                if tokens.peek() == "DCL-DS" && tokens.0.get(2).is_some_and(|s| s == "EXT") {
                    tokens.0.remove(2);
                    if !tokens.0.iter().any(|s| s == "EXTNAME") {
                        let key = tokens.0[1].clone();
                        for token in [
                            ")".to_string(),
                            format!("'{key}"),
                            "(".into(),
                            "EXTNAME".into(),
                        ] {
                            tokens.0.insert(2, token)
                        }
                    }
                }
                if tokens.peek() == "DCL-DS" && tokens.0.get(2).is_some_and(|s| s == "PSDS") {
                    if unit != 0
                        || tokens.0.len() != 3
                        || module.psds.replace(tokens.0[1].clone()).is_some()
                    {
                        return Err("invalid or duplicate PSDS".into());
                    }
                    tokens.0.pop_back();
                    tokens
                        .0
                        .extend(["LEN".into(), "(".into(), "429".into(), ")".into()]);
                }
                if tokens.peek() == "DCL-S"
                    && tokens.0.len() > 3
                    && tokens.0.back().is_some_and(|t| t == "NOOPT")
                {
                    module.noopt.insert(tokens.0[1].clone());
                    tokens.0.pop_back();
                }
                if !matches!(tokens.peek(), "CTL-OPT" | "EXEC")
                    && tokens.0.iter().any(|s| {
                        matches!(
                            s.as_str(),
                            "UDATE" | "UYEAR" | "*DMY" | "*MDY" | "*YMD" | "*JUL"
                        )
                    })
                {
                    match module.first("DATEYY") {
                        Some("*NOALLOW") => {
                            return Err(format!("line {line}: two-digit year disabled"));
                        }
                        Some("*WARN") => module
                            .warnings
                            .push(format!("line {line}: severity 10: two-digit year")),
                        _ => (),
                    }
                }
                if tokens.peek() == "DCL-PI" && tokens.0.get(2).is_some_and(|s| s == "REQPROTO") {
                    if unit != 0
                        || entry.is_some()
                        || cycle_seen
                        || decl.block.is_some()
                        || body.iter().any(|s| matches!(s.op, Op::Begin(..)))
                    {
                        return Err("misplaced cycle interface".into());
                    }
                    for text in ["DCL-PI", "*N", "REQPROTO", "(", "*NO", ")"] {
                        tokens.need(text)?
                    }
                    if !tokens.0.is_empty() {
                        return Err("unexpected interface option".into());
                    }
                    cycle_pi = true;
                    cycle_seen = true;
                    continue;
                }
                if cycle_pi {
                    if tokens.eat("END-PI") {
                        if !tokens.0.is_empty() {
                            return Err("unexpected interface suffix".into());
                        }
                        cycle_pi = false;
                        continue;
                    }
                    let key = tokens.name()?;
                    let kind = tokens.kind()?;
                    if !tokens.0.is_empty()
                        || entry_fields.len() >= 32
                        || !entry_fields.insert(key.clone())
                        || !matches!(
                            kind,
                            Kind::Char(_) | Kind::Packed(..) | Kind::Decimal(..) | Kind::Int
                        )
                    {
                        return Err("unsupported cycle parameter".into());
                    }
                    body.push(Statement {
                        line,
                        op: Op::Declare(key.clone(), kind, None),
                    });
                    body.push(Statement {
                        line,
                        op: Op::Legacy(
                            "INPUT".into(),
                            vec![
                                Expr::Var(key.clone()),
                                Expr::Lit(Value::Text(format!("ENTRY:{key}"))),
                            ],
                        ),
                    });
                    continue;
                }
                if members.is_some() {
                    state.prepare(&mut tokens, decl.block.as_ref(), unit)?;
                }
                let standalone = members.is_none()
                    && decl.block.is_none()
                    && (tokens.peek() == "DCL-S"
                        && tokens
                            .0
                            .get(2)
                            .is_some_and(|s| matches!(s.as_str(), "DATE" | "TIME"))
                        || tokens.peek() == "CTL-OPT"
                            && tokens
                                .0
                                .iter()
                                .any(|s| matches!(s.as_str(), "DATFMT" | "TIMFMT"))
                        || state.shared.shapes.contains_key(tokens.peek())
                            && tokens.0.get(1).is_some_and(|s| s == "="));
                let empty = Row::new();
                if let Some(members) = members.or(standalone.then_some(&empty))
                    && decl.block.is_none()
                    && state
                        .adapt(&mut tokens, &mut body, line, members)
                        .map_err(|e| format!("line {line}: {e}"))?
                {
                    continue;
                }
                if reading_entry && tokens.peek() != "PARM" {
                    if entry_fields.is_empty() {
                        return Err("empty entry PLIST".into());
                    }
                    reading_entry = false;
                }
                if fixed_op != "PARM" {
                    file_list = None
                }
                if fixed_op == "PLIST" && tokens.eat("DEVICEPLIST") {
                    let name = tokens.name()?;
                    if !tokens.0.is_empty() || module.lists.insert(name.clone(), vec![]).is_some() {
                        return Err("invalid device PLIST".into());
                    }
                    file_list = Some(name);
                    continue;
                }
                if let Some(name) = &file_list
                    && tokens.eat("PARM")
                {
                    let list = module.lists.get_mut(name).unwrap();
                    let field = tokens.name()?;
                    if !tokens.0.is_empty() || list.len() >= 32 {
                        return Err("invalid SPECIAL PARM".into());
                    }
                    list.push(field);
                    continue;
                }
                if fixed_op == "PLIST" && tokens.eat("PLIST") {
                    tokens.need("ENTRY")?;
                    if !entry_fields.is_empty()
                        || entry.is_some()
                        || !tokens.0.is_empty()
                        || body.iter().any(|s| {
                            !matches!(
                                s.op,
                                Op::Declare(..)
                                    | Op::Constant(..)
                                    | Op::Like(..)
                                    | Op::File(..)
                                    | Op::Prototype(..)
                                    | Op::Array(..)
                                    | Op::Positioned(..)
                            )
                        })
                    {
                        return Err("expected one entry PLIST after declarations".into());
                    }
                    reading_entry = true;
                    active = None;
                    continue;
                }
                if decl.block.is_none() && tokens.eat("KLIST") {
                    let name = tokens.name()?;
                    if !tokens.0.is_empty() || lists.insert(name.clone(), vec![]).is_some() {
                        return Err("invalid KLIST".into());
                    }
                    active = Some(name);
                    continue;
                }
                if decl.block.is_none() && tokens.eat("KFLD") {
                    let name = active.as_ref().ok_or("orphan KFLD")?;
                    let keys = lists.get_mut(name).unwrap();
                    if keys.len() >= 32 {
                        return Err("KLIST limit".into());
                    }
                    keys.push(Expr::Var(tokens.field_name()?));
                    if !tokens.0.is_empty() {
                        return Err("invalid KFLD".into());
                    }
                    continue;
                }
                active = None;
                if decl.block.is_none() && tokens.eat("PARM") {
                    if reading_entry {
                        let k = tokens.name()?;
                        if fixed_op != "PARM"
                            || !tokens.0.is_empty()
                            || entry_fields.len() >= 32
                            || !entry_fields.insert(k.clone())
                        {
                            return Err("invalid entry PARM".into());
                        }
                        let key = format!("ENTRY:{k}");
                        body.push(Statement {
                            line,
                            op: Op::Legacy(
                                "INPUT".into(),
                                vec![Expr::Var(k), Expr::Lit(Value::Text(key))],
                            ),
                        });
                        continue;
                    }
                    let Some(Statement {
                        op: Op::ExternalCall(_, args),
                        ..
                    }) = body.last_mut()
                    else {
                        return Err("orphan PARM".into());
                    };
                    if args.len() >= 32 {
                        return Err("PARM limit".into());
                    }
                    args.push(Expr::Var(tokens.field_name()?));
                    if !tokens.0.is_empty() {
                        return Err("invalid PARM".into());
                    }
                    continue;
                }
                if decl.block.is_none()
                    && lower_select(&mut tokens, &mut selections, &mut body, line)?
                {
                    continue;
                }
                if decl.block.is_none() {
                    match tokens.peek() {
                        "IF" => chains.push(0),
                        "ELSEIF" => {
                            *chains.last_mut().ok_or("ELSEIF outside IF")? += 1;
                            body.push(Statement {
                                line,
                                op: Op::Else(0),
                            });
                            tokens.0[0] = "IF".into();
                        }
                        "ENDIF" => {
                            for _ in 0..chains.pop().ok_or("ENDIF outside IF")? {
                                body.push(Statement {
                                    line,
                                    op: Op::EndIf,
                                });
                            }
                        }
                        _ => (),
                    }
                }
                if tokens.eat("CTL-OPT") {
                    if !body.is_empty() || decl.block.is_some() {
                        return Err("late CTL-OPT".into());
                    }
                    tokens
                        .control(
                            &mut entry,
                            &mut warn_assert,
                            &mut debug,
                            &mut edit,
                            &mut user_nulls,
                            &mut module,
                        )
                        .map_err(|e| format!("line {line}: {e}"))?;
                    continue;
                }
                if tokens.peek() == "DCL-PR" && tokens.0.iter().skip(2).any(|t| t == "OVERLOAD") {
                    tokens.need("DCL-PR")?;
                    let name = tokens.name()?;
                    let ret = if tokens.peek() == "OVERLOAD" {
                        Kind::Void
                    } else {
                        tokens.kind()?
                    };
                    tokens.need("OVERLOAD")?;
                    tokens.need("(")?;
                    let mut candidates = vec![];
                    loop {
                        let k = tokens.name()?;
                        if k == name || candidates.contains(&k) || candidates.len() >= 64 {
                            return Err("invalid OVERLOAD candidate".into());
                        }
                        candidates.push(k);
                        if !tokens.eat(":") {
                            break;
                        }
                    }
                    tokens.need(")")?;
                    if !tokens.0.is_empty()
                        || module
                            .calls
                            .groups
                            .insert(name, (ret, candidates))
                            .is_some()
                    {
                        return Err("invalid overloaded prototype".into());
                    }
                    continue;
                }
                if detail {
                    for pair in tokens.0.iter().zip(tokens.0.iter().skip(1)) {
                        if pair.1 == "("
                            && let Some((_, names)) = module.calls.groups.get(pair.0)
                        {
                            module.calls.listing.push(format!(
                                "line {line} {} candidates {}",
                                pair.0,
                                names.join(", ")
                            ));
                        }
                    }
                }
                if matches!(tokens.peek(), "DCL-PR" | "DCL-PI") && tokens.0.len() > 2 {
                    let pi = tokens.peek() == "DCL-PI";
                    let name = if pi {
                        if let Some(Statement {
                            op: Op::Begin(name, true, _),
                            ..
                        }) = body.last()
                        {
                            name.clone()
                        } else {
                            tokens.0[1].clone()
                        }
                    } else {
                        tokens.0[1].clone()
                    };
                    while matches!(
                        tokens.0.back().map(String::as_str),
                        Some("OPDESC" | "RTNPARM")
                    ) {
                        let option = tokens.0.pop_back().unwrap();
                        let set = match (option.as_str(), pi) {
                            ("OPDESC", false) => &mut module.calls.descriptors,
                            ("RTNPARM", false) => &mut module.calls.returns,
                            ("RTNPARM", true) => &mut module.calls.hidden,
                            _ => return Err("OPDESC requires a prototype".into()),
                        };
                        if !set.insert(name.clone()) {
                            return Err("duplicate calling option".into());
                        }
                    }
                }
                if tokens.peek() == "DCL-PI"
                    && let Some(id) = tokens.0.get(1)
                    && id != "*N"
                    && !matches!(body.last(),Some(Statement{op:Op::Begin(k,true,_),..}) if k==id)
                {
                    return Err(format!("line {line}: mismatched interface name"));
                }
                if tokens.peek() == "DCL-PROC" && tokens.0.len() >= 2 {
                    let name = tokens.0[1].clone();
                    let mut opts = Tokens(tokens.0.split_off(2));
                    while !opts.0.is_empty() {
                        match opts.get()?.as_str() {
                            "EXPORT" if exports.insert(name.clone()) => {
                                tokens.0.push_back("EXPORT".into())
                            }
                            "REQPROTO" if module.exempt.insert(name.clone()) => {
                                opts.need("(")?;
                                opts.need("*NO")?;
                                opts.need(")")?
                            }
                            "PGMINFO" if !module.selected.contains_key(&name) => {
                                opts.need("(")?;
                                let yes = opts.eat("*YES");
                                if !yes {
                                    opts.need("*NO")?
                                }
                                opts.need(")")?;
                                module.selected.insert(name.clone(), yes);
                            }
                            "SERIALIZE"
                                if module
                                    .serialized
                                    .insert(name.clone(), Default::default())
                                    .is_none() => {}
                            kw => return Err(format!("invalid procedure option {kw}")),
                        }
                    }
                }
                if !user_nulls && tokens.0.iter().any(|s| s == "*NULLIND" || s == "%NULLIND") {
                    return Err("null indicators require ALWNULL(*USRCTL)".into());
                }
                if tokens.peek() == "DCL-S"
                    && tokens
                        .0
                        .get(2)
                        .is_some_and(|t| matches!(t.as_str(), "CHAR" | "VARCHAR"))
                    && let Some(i) =
                        tokens.0.iter().enumerate().skip(3).find_map(|(i, t)| {
                            (t == "ALTSEQ" && tokens.0[i - 1] != "(").then_some(i)
                        })
                {
                    let mut option = Tokens(tokens.0.split_off(i));
                    option.need("ALTSEQ")?;
                    option.need("(")?;
                    option.need("*NONE")?;
                    option.need(")")?;
                    if !module.normal.insert(tokens.0[1].clone()) {
                        return Err("duplicate ALTSEQ".into());
                    }
                    tokens.0.extend(option.0);
                }
                if tokens.peek() == "DCL-S"
                    && tokens.0.iter().any(|s| s == "DIM")
                    && tokens
                        .0
                        .iter()
                        .skip(3)
                        .any(|s| matches!(s.as_str(), "FROMFILE" | "TOFILE"))
                {
                    tokens.array_transfer(&mut module.arrays)?;
                }
                if tokens.peek() == "DCL-F"
                    && tokens.0.get(2).is_some_and(|s| s == "WORKSTN")
                    && tokens.0.len() > 3
                {
                    let mut options = Tokens(tokens.0.split_off(3));
                    let mut panel = screen::Panel::default();
                    if options.eat("(") {
                        let n = options.size()? as usize;
                        if !(1..=32766).contains(&n) {
                            return Err("invalid panel width".into());
                        }
                        panel.width = Some(n);
                        options.need(")")?
                    }
                    while !options.0.is_empty() {
                        let key = options.get()?;
                        options.need("(")?;
                        match key.as_str() {
                            "PASS" if !panel.manual && panel.width.is_some() => {
                                options.need("*NOIND")?;
                                panel.manual = true
                            }
                            "SFILE" => {
                                let fmt = options.name()?;
                                options.need(":")?;
                                let rrn = options.name()?;
                                tokens.0.extend([
                                    "SFILE".into(),
                                    "(".into(),
                                    fmt,
                                    ":".into(),
                                    rrn,
                                    ")".into(),
                                ]);
                            }
                            "MAXDEV" if panel.multiple.is_none() => {
                                panel.multiple = Some(if options.eat("*FILE") {
                                    true
                                } else {
                                    options.need("*ONLY")?;
                                    false
                                })
                            }
                            "DEVID" if panel.device.is_none() => {
                                panel.device = Some(options.name()?)
                            }
                            "SAVEIND" if panel.count == 0 => {
                                panel.count = options.size()? as usize;
                                if !(1..=99).contains(&panel.count) {
                                    return Err("invalid SAVEIND".into());
                                }
                            }
                            "SAVEDS" if panel.saved.is_none() => {
                                panel.saved = Some(options.name()?)
                            }
                            "INDDS" if panel.indicators.is_none() => {
                                panel.indicators = Some(options.name()?)
                            }
                            "SLN" if panel.line.is_none() => panel.line = Some(options.name()?),
                            "INFDS" => {
                                let ds = options.name()?;
                                tokens
                                    .0
                                    .extend(["INFDS".into(), "(".into(), ds, ")".into()])
                            }
                            _ => return Err(format!("unsupported WORKSTN keyword {key}")),
                        }
                        options.need(")")?
                    }
                    if panel.line.is_some() && tokens.0.iter().any(|t| t == "SFILE") {
                        return Err("SLN conflicts with SFILE".into());
                    }
                    if panel.device.is_some() || panel.saved.is_some() || panel.count != 0 {
                        if panel.multiple == Some(false) {
                            return Err("device state requires MAXDEV(*FILE)".into());
                        }
                        panel.multiple = Some(true)
                    }
                    if panel.width.is_some()
                        && (!panel.manual
                            || panel.indicators.is_some()
                            || tokens.0.iter().any(|s| s == "SFILE"))
                    {
                        return Err("program described display requires PASS(*NOIND) without INDDS or SFILE".into());
                    }
                    if module.panels.insert(tokens.0[1].clone(), panel).is_some() {
                        return Err("duplicate workstation".into());
                    }
                }
                if tokens.peek() == "DCL-F"
                    && (tokens.0.get(2).is_some_and(|s| s == "SPECIAL")
                        || tokens.0.get(2).is_some_and(|s| s == "DISK")
                            && tokens.0.get(3).is_some_and(|s| s == "(")
                            && tokens.0.iter().any(|s| {
                                matches!(
                                    s.as_str(),
                                    "KEYLOC"
                                        | "DATFMT"
                                        | "TIMFMT"
                                        | "DATA"
                                        | "CHARCOUNT"
                                        | "HANDLER"
                                )
                            }))
                {
                    tokens.need("DCL-F")?;
                    let name = tokens.name()?;
                    let special = tokens.get()? == "SPECIAL";
                    tokens.need("(")?;
                    let width = tokens.size()? as usize;
                    tokens.need(")")?;
                    if !(1..=32766).contains(&width) {
                        return Err("invalid device width".into());
                    }
                    let mut dev = rawfile::Device {
                        width,
                        ..Default::default()
                    };
                    let mut seen = std::collections::BTreeSet::new();
                    while !tokens.0.is_empty() {
                        let key = tokens.get()?;
                        if !seen.insert(key.clone()) {
                            return Err("duplicate device option".into());
                        }
                        tokens.need("(")?;
                        match key.as_str() {
                            "PGMNAME" if special => dev.program = Some(tokens.literal_name()?),
                            "PLIST" if special => dev.list = Some(tokens.name()?),
                            "HANDLER" if !special => dev.program = Some(tokens.literal_name()?),
                            "USAGE" => tokens.need("*INPUT")?,
                            "KEYLOC" if !special => dev.start = Some(tokens.size()? as usize),
                            "KEYED" if !special => {
                                tokens.need("*CHAR")?;
                                tokens.need(":")?;
                                dev.key = tokens.size()? as usize
                            }
                            "DATFMT" => dev.date = Some(tokens.get()?),
                            "TIMFMT" => dev.time = Some(tokens.get()?),
                            "DATA" if !special => {
                                dev.cvt = Some(if tokens.eat("*CVT") {
                                    true
                                } else {
                                    tokens.need("*NOCVT")?;
                                    false
                                })
                            }
                            "CHARCOUNT" => {
                                dev.natural = if tokens.eat("*NATURAL") {
                                    true
                                } else {
                                    tokens.need("*STDCHARSIZE")?;
                                    false
                                }
                            }
                            _ => return Err(format!("unsupported device option {key}")),
                        }
                        tokens.need(")")?
                    }
                    if special && dev.program.is_none()
                        || seen.contains("KEYED") && !(1..=width).contains(&dev.key)
                        || dev.natural && module.first("CHARCOUNTTYPES") != Some("*UTF16")
                        || dev
                            .start
                            .is_some_and(|a| a == 0 || dev.key == 0 || a - 1 + dev.key > width)
                        || dev
                            .date
                            .as_deref()
                            .is_some_and(|d| !matches!(d, "*ISO" | "*USA" | "*EUR"))
                        || dev
                            .time
                            .as_deref()
                            .is_some_and(|t| !matches!(t, "*ISO" | "*HMS" | "*JIS"))
                        || module.rawfiles.insert(name.clone(), dev).is_some()
                    {
                        return Err("invalid device options".into());
                    }
                    body.push(Statement {
                        line,
                        op: Op::Legacy("RAWFILE".into(), vec![Expr::Var(name)]),
                    });
                    continue;
                }
                data.options(&mut tokens)?;
                let mut area = None;
                if tokens.peek() == "DCL-S"
                    && let Some(idx) =
                        tokens.0.iter().enumerate().skip(3).find_map(|(i, t)| {
                            (t == "DTAARA" && tokens.0[i - 1] != "(").then_some(i)
                        })
                {
                    let mut option = Tokens(tokens.0.split_off(idx));
                    option.need("DTAARA")?;
                    area = Some(if option.eat("(") {
                        let id = option.literal_name()?;
                        option.need(")")?;
                        id
                    } else {
                        tokens.0[1].clone()
                    });
                    tokens.0.extend(option.0);
                }
                let mut enroll = None;
                if tokens.peek() == "DCL-F"
                    && let Some(idx) =
                        tokens.0.iter().enumerate().skip(2).find_map(|(i, t)| {
                            (t == "COMMIT" && tokens.0[i - 1] != "(").then_some(i)
                        })
                {
                    tokens.0.remove(idx);
                    enroll = Some(tokens.0[1].clone());
                }
                let mut inherited = None;
                if tokens.peek() == "DCL-F" && tokens.0.len() >= 3 {
                    if let Some(i) =
                        tokens.0.iter().enumerate().skip(2).find_map(|(i, s)| {
                            (s == "TEMPLATE" && tokens.0[i - 1] != "(").then_some(i)
                        })
                    {
                        if enroll.is_some()
                            || decl.in_proc
                            || decl.block.is_some()
                            || tokens.0.iter().any(|s| s == "USROPN")
                        {
                            return Err("invalid file template".into());
                        }
                        tokens.0.remove(i);
                        tokens.need("DCL-F")?;
                        let options = tokens.0.iter().skip(1).cloned().collect();
                        let Op::QualifiedFile(spec) = tokens.file_spec()? else {
                            return Err("file template requires QUALIFIED".into());
                        };
                        if spec.static_file
                            || spec.update
                            || spec.add
                            || spec.table.is_some()
                            || file_templates.insert(spec.name, options).is_some()
                        {
                            return Err("invalid or duplicate input template".into());
                        }
                        continue;
                    }
                    if tokens.0[2] == "LIKEFILE" {
                        let mut opts = Tokens(tokens.0.split_off(2));
                        opts.need("LIKEFILE")?;
                        opts.need("(")?;
                        let parent = opts.name()?;
                        opts.need(")")?;
                        let base = file_templates.get(&parent).ok_or("unknown file template")?;
                        if !opts.0.is_empty() && opts.peek() != "EXTFILE" && opts.peek() != "USROPN"
                        {
                            return Err("unsupported LIKEFILE override".into());
                        }
                        if base.len() + opts.0.len() > 126 {
                            return Err("file template expansion limit".into());
                        }
                        tokens.0.extend(base.iter().cloned());
                        tokens.0.extend(opts.0);
                        inherited = Some(parent)
                    }
                }
                let mut manual = false;
                if tokens.peek() == "DCL-F"
                    && let Some(idx) =
                        tokens.0.iter().enumerate().skip(2).find_map(|(i, t)| {
                            (t == "USROPN" && tokens.0[i - 1] != "(").then_some(i)
                        })
                {
                    tokens.0.remove(idx);
                    manual = true;
                }
                decl.line = line;
                if let Some(mut op) = decl
                    .statement(tokens)
                    .map_err(|e| format!("line {line}: {e}"))?
                {
                    if let Some(parent) = inherited {
                        let Op::QualifiedFile(spec) = &mut op else {
                            return Err("expected qualified file".into());
                        };
                        if spec.update || spec.add {
                            return Err("LIKEFILE requires input".into());
                        }
                        spec.template = Some(parent)
                    }
                    if matches!(op, Op::Nullable(..)) && !user_nulls {
                        return Err("NULLIND requires ALWNULL(*USRCTL)".into());
                    }
                    if let Op::Dump(enabled) = &mut op {
                        *enabled |= debug.unwrap_or(false)
                    }
                    if let Op::Assert { warn, .. } = &mut op {
                        *warn &= warn_assert.unwrap_or(false)
                    }
                    if matches!(fixed_op.as_str(), "ADD" | "SUB" | "MULT" | "Z-ADD")
                        && module.first("TRUNCNBR") == Some("*YES")
                        && let Op::Set(k, e) = op
                    {
                        op = Op::Legacy("TRUNC".into(), vec![Expr::Var(k), e])
                    }
                    if fixed_op == "MVR"
                        && !matches!(body.last(),Some(Statement{op:Op::Legacy(name,_),..}) if name=="DIV")
                    {
                        return Err(format!("line {line}: MVR must follow DIV"));
                    }
                    if matches!(op, Op::EndDo(_)) && matches!(fixed_op.as_str(), "END" | "ENDDO") {
                        op = Op::FixedEnd(fixed_op == "END")
                    }
                    if entry.is_some()
                        && !matches!(
                            op,
                            Op::Declare(..)
                                | Op::Nullable(..)
                                | Op::EnumField(..)
                                | Op::Constant(..)
                                | Op::Like(..)
                                | Op::Array(..)
                                | Op::OrderedArray(..)
                                | Op::Prototype(..)
                                | Op::QualifiedFile(..)
                                | Op::Positioned(..)
                                | Op::Workstation(..)
                                | Op::File(..)
                                | Op::LikeRecord(..)
                                | Op::ExternalDs(..)
                        )
                    {
                        if !matches!(op, Op::Begin(_, true, _)) {
                            return Err(format!("line {line}: expected procedure"));
                        }
                        body.push(Statement {
                            line,
                            op: Op::Entry(entry.take().unwrap()),
                        })
                    }
                    let binding = if let Op::Positioned(k, ..) = &op {
                        decl.occurrences
                            .take()
                            .map(|n| Op::Occurrences(k.clone(), n))
                    } else if let Some(key) = area {
                        let Op::Declare(
                            name,
                            Kind::Char(_) | Kind::Packed(..) | Kind::Decimal(..),
                            None,
                        ) = &op
                        else {
                            return Err("expected CHAR or decimal DTAARA without INZ".into());
                        };
                        Some(Op::Area(name.clone(), key))
                    } else if let Some(k) = enroll {
                        if !matches!(op, Op::File(_) | Op::QualifiedFile(_)) {
                            return Err("expected disk file for COMMIT".into());
                        }
                        Some(Op::Enroll(k))
                    } else {
                        None
                    };
                    let closed = if manual {
                        let (Op::File(spec) | Op::QualifiedFile(spec)) = &op else {
                            return Err("USROPN requires disk file".into());
                        };
                        Some(spec.name.clone())
                    } else {
                        None
                    };
                    body.push(Statement { line, op });
                    if let Some(op) = binding {
                        body.push(Statement { line, op })
                    }
                    if let Some(k) = closed {
                        body.push(Statement {
                            line,
                            op: Op::InitiallyClosed(k),
                        })
                    }
                }
            } else {
                buf.push_back(tok);
                let max = if buf.front().is_some_and(|t| t == "EXEC")
                    && buf.get(1).is_some_and(|t| t == "SQL")
                {
                    2048
                } else {
                    128
                };
                if buf.len() > max {
                    return Err(format!("line {line}: statement too long"));
                }
            }
        }
    }
    if cycling {
        body.push(Statement {
            line: src.lines().count(),
            op: Op::EndDo(0),
        })
    } else if primary.is_some() || secondary.is_some() {
        return Err("cycle requires primary and detail calculations".into());
    }
    if sql.is_some() {
        return Err("unfinished SQL block".into());
    }
    if !buf.is_empty() {
        return Err(format!("line {}: missing ;", src.lines().count()));
    }
    if free && !full {
        return Err("missing /end-free".into());
    }
    if decl.block.is_some() {
        return Err("unclosed declaration".into());
    }
    if !selections.is_empty() {
        return Err("missing ENDSL".into());
    }
    if entry.is_some() {
        return Err("missing module procedures".into());
    }
    if reading_entry && entry_fields.is_empty() {
        return Err("empty entry PLIST".into());
    }
    if lists.values().any(Vec::is_empty) {
        return Err("empty KLIST".into());
    }
    let mut expanded = 100_000usize;
    for stmt in &mut body {
        if let Op::Chain(Expr::Var(k), file, handle) = &stmt.op
            && lists.contains_key(k)
        {
            stmt.op = Op::Access(Access {
                op: "CHAIN".into(),
                file: file.clone(),
                handle: *handle,
                keys: vec![Expr::Var(k.clone())],
                special: None,
                no_lock: false,
            });
        }
        if let Op::Access(a) | Op::Receive(a, _) = &mut stmt.op
            && let [Expr::Var(k)] = a.keys.as_slice()
            && let Some(keys) = lists.get(k)
        {
            expanded = expanded
                .checked_sub(keys.len())
                .ok_or("KLIST expansion limit")?;
            a.keys = keys.clone();
        }
    }
    data.load(&mut body)?;
    let mut result = link(body, decl.templates, exports)?;
    state.collect(&mut result.body, unit)?;
    if module
        .attributes
        .get("CHARCOUNTTYPES")
        .is_some_and(|s| s != &["*UTF16"])
        || module.first("CHARCOUNT") == Some("*NATURAL") && module.first("CHARCOUNTTYPES").is_none()
    {
        return Err("expected CHARCOUNTTYPES(*UTF16)".into());
    }
    if cycle_pi {
        return Err("unterminated cycle interface".into());
    }
    let translation = module.first("FTRANS").map(str::to_owned);
    if unit != 0 && !module.arrays.specs.is_empty() {
        return Err("file arrays require entry module".into());
    }
    module.arrays.bind(&result.body, translation.as_deref())?;
    module.field_names = decl.field_names;
    module.finish(&result)?;
    result.modules.push(module);
    result.edit = edit;
    result.shared = state.finish()?;
    result.user_nulls = user_nulls;
    Ok(result)
}
// Resolve forward jumps once, including branches that will never execute.
pub(super) fn link(
    mut body: Block,
    templates: Layouts,
    exports: std::collections::BTreeSet<String>,
) -> Res<Program> {
    use Op::*;
    let mut stack: Vec<usize> = vec![];
    let mut routines = Map::new();
    let mut exits = Map::new();
    let mut labels = Map::new();
    let mut jumps = vec![];
    let mut scope = None;
    for i in 0..body.len() {
        let line = body[i].line;
        let bad = || format!("line {line}: mismatched block");
        if let FixedEnd(generic) = body[i].op {
            let start = *stack.last().ok_or_else(bad)?;
            body[i].op = match body[start].op {
                For(..) => EndFor(0),
                While(..) | Until(..) => EndDo(0),
                If(..) | Else(..) if generic => EndIf,
                _ => return Err(bad()),
            }
        }
        match &body[i].op {
            OnExit(_) => {
                let [start] = stack.as_slice() else {
                    return Err(bad());
                };
                if !matches!(body[*start].op, Begin(_, true, _))
                    || exits.insert(*start + 1, i).is_some()
                {
                    return Err(bad());
                }
            }
            Return | Result(_) if scope.is_some_and(|s| exits.contains_key(&(s + 1))) => {
                return Err("unsupported return inside ON-EXIT".into());
            }
            ResultField(..) if !stack.is_empty() => return Err(bad()),
            Legacy(k, _)
                if matches!(k.as_str(), "LAYOUT" | "FORMAT" | "RENAME") && !stack.is_empty() =>
            {
                return Err(bad());
            }
            ExitProgram
                if scope.is_some_and(|j: usize| matches!(body[j].op, Begin(_, true, _))) =>
            {
                return Err(bad());
            }
            Label(k) => {
                if labels.insert((scope, k.clone()), i).is_some() {
                    return Err(format!("line {line}: duplicate TAG"));
                }
            }
            Branch(k, _) => jumps.push((i, (scope, k.clone()))),
            Begin(k, p, _) => {
                scope = Some(i);
                if !stack.is_empty() || routines.insert(k.clone(), (i + 1, *p)).is_some() {
                    return Err(format!("line {line}: nested or duplicate routine"));
                }
                stack.push(i)
            }
            Leave(_) | Iter(_) => {
                let start = *stack
                    .iter()
                    .rev()
                    .find(|&&j| matches!(body[j].op, While(..) | Until(..) | For(..) | ForEach(..)))
                    .ok_or_else(bad)?;
                body[i].op = if matches!(body[i].op, Iter(_)) {
                    Iter(start)
                } else {
                    Leave(start)
                };
            }
            Monitor(..) | If(..) | While(..) | Until(..) | For(..) | ForEach(..) => stack.push(i),
            OnException(..) | OnError(_) | EndMon | Else(_) | EndIf | EndDo(_) | EndFor(_)
            | End(_) => {
                let start = stack.pop().ok_or_else(bad)?;
                let (before, after) = body.split_at_mut(i);
                match (&mut before[start].op, &mut after[0].op) {
                    (Monitor(t), OnError(_) | OnException(..))
                    | (OnException(_, t), OnError(_)) => {
                        *t = i + 1;
                        stack.push(i)
                    }
                    (OnError(t) | OnException(_, t), EndMon) => *t = i + 1,
                    (If(_, target), Else(_)) => {
                        *target = i + 1;
                        stack.push(i)
                    }
                    (If(_, target) | Else(target), EndIf) => *target = i + 1,
                    (While(_, target), EndDo(back)) => {
                        *target = i + 1;
                        *back = start
                    }
                    (For(_, _, _, _, _, target) | ForEach(_, _, target), EndFor(back)) => {
                        *target = i + 1;
                        *back = start
                    }
                    (Until(_), EndDo(back)) => *back = start,
                    (Begin(_, p, target), End(q)) if p == q => {
                        *target = i + 1;
                        scope = None
                    }
                    _ => return Err(bad()),
                }
            }
            Signature(..) if i == 0 || !matches!(body[i - 1].op, Begin(_, true, _)) => {
                return Err(bad());
            }
            Result(_)
                if !stack
                    .first()
                    .is_some_and(|&j| matches!(body[j].op, Begin(_, true, _))) =>
            {
                return Err(bad());
            }
            QualifiedFile(spec) if spec.static_file => {
                if stack.len() != 1 || !matches!(body[stack[0]].op, Begin(_, true, _)) {
                    return Err("STATIC file requires procedure".into());
                }
            }
            Printer(..) | PrintCard(..) | Positioned(..) | Workstation(..) | File(..)
            | QualifiedFile(..)
                if !stack.is_empty() =>
            {
                return Err(format!("line {line}: expected global declaration"));
            }
            Array(name, ..) | OrderedArray(name, ..)
                if name.starts_with("TAB") && !stack.is_empty() =>
            {
                return Err("tables require global scope".into());
            }
            Static(..) if stack.len() != 1 || !matches!(body[stack[0]].op, Begin(_, true, _)) => {
                return Err("STATIC requires procedure scope".into());
            }
            Declare(..) | Constant(..) | Like(..) | Array(..) | OrderedArray(..)
            | DataArray(..) | LikeRecord(..) | ExternalDs(..)
                if !(stack.is_empty()
                    || stack.len() == 1 && matches!(body[stack[0]].op, Begin(_, true, _))) =>
            {
                return Err(format!("line {line}: unsupported declaration scope"));
            }
            _ => (),
        }
    }
    if let Some(i) = stack.pop() {
        return Err(format!("line {}: unclosed block", body[i].line));
    }
    for (i, key) in jumps {
        let target = *labels
            .get(&key)
            .ok_or_else(|| format!("line {}: missing TAG in routine", body[i].line))?;
        body[i].op = Branch(key.1, target);
    }
    let mut ends = Map::new();
    for (i, s) in body.iter().enumerate() {
        if let EndDo(start) | EndFor(start) = s.op {
            ends.insert(start, i + 1);
        }
    }
    for s in &mut body {
        if let Iter(start) = &mut s.op {
            *start = ends[start] - 1
        }
        if let Leave(start) = &mut s.op {
            *start = ends[start]
        }
    }
    Ok(Program {
        modules: vec![],
        forms: printer::Forms::compile(&body)?,
        edit: Default::default(),
        user_nulls: false,
        cycle: !body.iter().any(|s| matches!(s.op, Op::Entry(_))),
        shared: Default::default(),
        primary_format: None,
        owners: Map::new(),
        exports,
        body,
        routines,
        exits,
        templates,
    })
}

enum Declaration {
    Enumeration(String, Option<Kind>),
    Typed(String, Kind, Option<Value>, bool),
    ExternalEnd((String, usize)),
    Structure,
    Positioned(String, usize, Vec<(String, Kind, usize)>),
    Template(String, Vec<(String, Kind, u32)>, bool),
    Interface(Kind, Vec<Parameter>),
    Prototype(String, Kind, String, Vec<Parameter>),
}
#[derive(Default)]
struct Declarations {
    line: usize,
    field_names: Map<(String, usize), dds::Names>,
    enums: Map<String, (Kind, Value)>,
    in_proc: bool,
    next_overlay: Map<String, usize>,
    occurrences: Option<usize>,
    block: Option<Declaration>,
    templates: Layouts,
    external: std::collections::BTreeSet<String>,
}
impl Declarations {
    fn statement(&mut self, mut t: Tokens) -> Res<Option<Op>> {
        use Declaration::*;
        let op = match self.block.take() {
            None if t.eat("DCL-ENUM") => {
                let name = t.name()?;
                if !t.0.is_empty() && t.peek() != "QUALIFIED" {
                    if self.in_proc {
                        return Err("local typed enums are unsupported".into());
                    }
                    let kind = t.kind()?;
                    if !matches!(
                        kind,
                        Kind::VarChar(_)
                            | Kind::Char(_)
                            | Kind::Int
                            | Kind::Packed(..)
                            | Kind::Decimal(..)
                            | Kind::Ind
                    ) {
                        return Err("unsupported enumeration type".into());
                    }
                    t.need("QUALIFIED")?;
                    if !t.0.is_empty() {
                        return Err("unexpected enumeration option".into());
                    }
                    self.block = Some(Typed(name, kind, None, false));
                    return Ok(None);
                }
                let prefix = if t.eat("QUALIFIED") {
                    format!("{name}.")
                } else {
                    String::new()
                };
                self.block = Some(Enumeration(prefix, None));
                None
            }
            Some(Typed(id, kind, mut default, explicit)) => {
                if t.eat("END-ENUM") {
                    if self
                        .enums
                        .insert(id, (kind, default.ok_or("empty enumeration")?))
                        .is_some()
                    {
                        return Err("duplicate typed enumeration".into());
                    }
                    None
                } else {
                    t.eat("DCL-C");
                    let dft = t.0.back().is_some_and(|x| x == "DFT");
                    if dft {
                        if explicit {
                            return Err("duplicate DFT".into());
                        }
                        t.0.pop_back();
                    }
                    t.0.push_front("DCL-C".into());
                    let Op::Constant(name, _, value) = t.op()? else {
                        return Err("expected enumeration constant".into());
                    };
                    if matches!(kind,Kind::Char(n)|Kind::VarChar(n) if value.render().len()>n) {
                        return Err("enumeration value too long".into());
                    }
                    let value = kind.cast(value)?;
                    if default.is_none() || dft {
                        default = Some(value.clone())
                    }
                    self.block = Some(Typed(id.clone(), kind.clone(), default, explicit || dft));
                    return Ok(Some(Op::Constant(format!("{id}.{name}"), kind, value)));
                }
            }
            Some(Enumeration(prefix, ty)) => {
                if t.eat("END-ENUM") {
                    if ty.is_none() {
                        return Err("empty enumeration".into());
                    }
                    None
                } else {
                    t.eat("DCL-C");
                    t.0.push_front("DCL-C".into());
                    let Op::Constant(name, kind, value) = t.op()? else {
                        return Err("expected enumeration constant".into());
                    };
                    if ty.is_some_and(|prior| prior != kind) {
                        return Err("expected equal enumeration types and widths".into());
                    }
                    self.block = Some(Enumeration(prefix.clone(), Some(kind.clone())));
                    return Ok(Some(Op::Constant(format!("{prefix}{name}"), kind, value)));
                }
            }
            Some(ExternalEnd(key)) => {
                if !t.eat("END-DS") {
                    let _ = t.eat("DCL-SUBF");
                    let local = t.name()?;
                    t.need("EXTFLD")?;
                    t.need("(")?;
                    let src = t.literal_name()?;
                    t.need(")")?;
                    if self
                        .field_names
                        .get_mut(&key)
                        .ok_or("missing DS")?
                        .replacements
                        .insert(src, local)
                        .is_some()
                    {
                        return Err("duplicate EXTFLD".into());
                    }
                    self.block = Some(ExternalEnd(key));
                }
                None
            }
            Some(Positioned(name, len, mut fields)) => {
                if t.eat("END-DS") {
                    Some(Op::Positioned(name, len, fields))
                } else {
                    let k = t.name()?;
                    let ty = t.kind()?;
                    let start = if t.eat("POS") {
                        t.need("(")?;
                        t.size()? as usize
                    } else {
                        let same = t.eat("SAMEPOS");
                        if !same {
                            t.need("OVERLAY")?;
                        }
                        t.need("(")?;
                        let base = t.name()?;
                        let (_, base_ty, pos) = fields
                            .iter()
                            .find(|(key, _, _)| key == &base)
                            .ok_or("unknown position reference")?;
                        let width = ty.storage_width().ok_or("invalid overlay type")?;
                        let offset = if !same && t.eat(":") {
                            if t.eat("*NEXT") {
                                self.next_overlay.get(&base).copied().unwrap_or(0)
                            } else {
                                (t.size()? as usize)
                                    .checked_sub(1)
                                    .ok_or("invalid overlay position")?
                            }
                        } else {
                            0
                        };
                        if !same {
                            if offset + width
                                > base_ty.storage_width().ok_or("invalid overlay base")?
                            {
                                return Err("overlay exceeds base field".into());
                            }
                            self.next_overlay
                                .entry(base)
                                .and_modify(|n| *n = (*n).max(offset + width))
                                .or_insert(offset + width);
                        }
                        pos + offset
                    };
                    t.need(")")?;
                    fields.push((k, ty, start));
                    self.block = Some(Positioned(name, len, fields));
                    None
                }
            }
            Some(Structure) => {
                if t.eat("END-DS") {
                    None
                } else {
                    let name = t.name()?;
                    self.block = Some(Structure);
                    Some(Op::Declare(name, t.kind()?, None))
                }
            }
            Some(Template(name, mut fields, instance)) => {
                if t.eat("END-DS") {
                    let layout = if instance {
                        format!("@inline:{}", self.templates.len())
                    } else {
                        name.clone()
                    };
                    if fields.is_empty() || self.templates.insert(layout.clone(), fields).is_some()
                    {
                        return Err("empty or duplicate template".into());
                    }
                    instance.then_some(Op::Declare(name, Kind::Record(layout), None))
                } else {
                    let field = t.name()?;
                    let kind = t.kind()?;
                    if let Kind::Record(parent) = &kind
                        && !self.templates.contains_key(parent)
                        && !self.external.contains(parent)
                    {
                        return Err("unknown template".into());
                    }
                    let n = if t.eat("DIM") {
                        t.need("(")?;
                        let n = t.size()?;
                        t.need(")")?;
                        if !(1..=65535).contains(&n) {
                            return Err("bad DIM".into());
                        }
                        n
                    } else {
                        0
                    };
                    fields.push((field, kind, n));
                    self.block = Some(Template(name, fields, instance));
                    None
                }
            }
            Some(Interface(result, mut params)) => {
                if t.eat("END-PI") {
                    Some(Op::Signature(result, params))
                } else {
                    params.push(t.parameter(&params)?);
                    self.block = Some(Interface(result, params));
                    None
                }
            }
            Some(Prototype(k, kind, ptr, mut params)) => {
                if t.eat("END-PR") {
                    Some(Op::Prototype(k, kind, ptr, params))
                } else {
                    if t.peek() == "*N" {
                        t.0[0] = format!("ARG{}", params.len() + 1);
                    }
                    let param = t.parameter(&params)?;
                    if ptr.starts_with("PGM:")
                        && matches!(
                            param.mode,
                            Mode::Value
                                | Mode::CString { .. }
                                | Mode::Adjusted {
                                    constant: false,
                                    ..
                                }
                        )
                    {
                        return Err("EXTPGM VALUE unsupported".into());
                    }
                    params.push(param);
                    self.block = Some(Prototype(k, kind, ptr, params));
                    None
                }
            }
            None if t.eat("DCL-DS") => {
                let name = t.name()?;
                if t.eat("LEN") {
                    t.need("(")?;
                    let len = t.size()? as usize;
                    t.need(")")?;
                    if t.eat("OCCURS") {
                        t.need("(")?;
                        let count = t.size()? as usize;
                        t.need(")")?;
                        if !(1..=65535).contains(&count) {
                            return Err("invalid OCCURS".into());
                        }
                        self.occurrences = Some(count);
                    }
                    self.next_overlay.clear();
                    self.block = Some(Positioned(name, len, vec![]));
                    None
                } else if t.eat("LIKEREC") {
                    t.need("(")?;
                    let format = t.field_name()?;
                    if t.eat(":") {
                        t.need("*INPUT")?
                    }
                    t.need(")")?;
                    let template = t.eat("TEMPLATE");
                    if !template {
                        t.eat("INZ");
                    }
                    Some(Op::LikeRecord(name, format, template))
                } else if t.peek() == "LIKEDS" {
                    let ty = t.kind()?;
                    t.eat("INZ");
                    Some(Op::Declare(name, ty, None))
                } else {
                    if t.0.iter().any(|x| x == "EXTNAME") {
                        let mut qualified = false;
                        let mut template = false;
                        let mut external = None;
                        let mut names = dds::Names::default();
                        while !t.0.is_empty() {
                            if !qualified && t.eat("QUALIFIED") {
                                qualified = true
                            } else if !template && t.eat("TEMPLATE") {
                                template = true
                            } else if !names.alias && t.eat("ALIAS") {
                                names.alias = true
                            } else if names.prefix.is_none() && t.eat("PREFIX") {
                                t.need("(")?;
                                let prefix = t.literal_name()?;
                                if prefix.len() > 100 || !prefix.chars().all(name_char) {
                                    return Err("invalid DS prefix".into());
                                }
                                let skip = if t.eat(":") { t.size()? as usize } else { 0 };
                                t.need(")")?;
                                names.prefix = Some((prefix, skip))
                            } else if external.is_none() && t.eat("EXTNAME") {
                                t.need("(")?;
                                external = Some(t.literal_name()?);
                                t.need(")")?
                            } else {
                                return Err(format!("unsupported EXTNAME keyword {}", t.peek()));
                            }
                        }
                        self.external.insert(name.clone());
                        let key = (name.clone(), self.line);
                        if self.field_names.insert(key.clone(), names).is_some() {
                            return Err("duplicate external DS on line".into());
                        }
                        self.block = Some(ExternalEnd(key));
                        return Ok(Some(Op::ExternalDs(
                            name,
                            external.ok_or("missing EXTNAME")?,
                            qualified,
                            template,
                        )));
                    }
                    let qualified = t.eat("QUALIFIED");
                    self.block = Some(if qualified {
                        Template(name, vec![], !t.eat("TEMPLATE"))
                    } else {
                        Structure
                    });
                    None
                }
            }
            None if t.eat("DCL-PI") => {
                if !t.eat("*N") {
                    t.name()?;
                }
                self.block = Some(Interface(
                    if t.0.is_empty() {
                        Kind::Void
                    } else {
                        t.kind()?
                    },
                    vec![],
                ));
                None
            }
            None if t.eat("DCL-PR") => {
                let name = t.name()?;
                if t.eat("EXTPGM") {
                    let target = if t.eat("(") {
                        let target = t.literal_name()?;
                        t.need(")")?;
                        target
                    } else {
                        name.clone()
                    };
                    if !t.0.is_empty() {
                        return Err("unsupported EXTPGM keyword".into());
                    }
                    self.block = Some(Prototype(name, Kind::Void, format!("PGM:{target}"), vec![]));
                    return Ok(None);
                }
                let kind = if t.0.is_empty() || t.peek() == "EXTPROC" {
                    Kind::Void
                } else {
                    t.kind()?
                };
                if t.0.is_empty() {
                    let ptr = format!("SYM:{name}");
                    self.block = Some(Prototype(name, kind, ptr, vec![]));
                    return Ok(None);
                }
                t.need("EXTPROC")?;
                t.need("(")?;
                let ptr = if t.eat("*JAVA") {
                    t.need(":")?;
                    let class = t.java_literal()?;
                    t.need(":")?;
                    let method = t.java_literal()?;
                    format!("JAVA:{class}:{method}")
                } else if t.peek().starts_with(char::from(39)) {
                    format!("SYM:{}", t.literal_name()?)
                } else {
                    t.name()?
                };
                t.need(")")?;
                self.block = Some(Prototype(name, kind, ptr, vec![]));
                None
            }
            None => {
                if t.peek() == "DCL-PROC" {
                    self.in_proc = true
                } else if t.peek() == "END-PROC" {
                    self.in_proc = false
                }
                let op = t.op()?;
                if let Op::Like(name, src, init) = &op
                    && let Some((kind, value)) = self.enums.get(src)
                {
                    return Ok(Some(Op::EnumField(
                        name.clone(),
                        kind.clone(),
                        init.clone(),
                        value.clone(),
                    )));
                }
                return Ok(Some(op));
            }
        };
        if !t.0.is_empty() {
            return Err(format!("unexpected {}", t.peek()));
        }
        Ok(op)
    }
}

impl Tokens {
    fn control(
        &mut self,
        entry: &mut Option<Option<String>>,
        warn_assert: &mut Option<bool>,
        debug: &mut Option<bool>,
        edit: &mut scalar::EditOptions,
        user_nulls: &mut bool,
        module: &mut ModuleInfo,
    ) -> Res<()> {
        if self.0.is_empty() {
            return Err("empty CTL-OPT".into());
        }
        while !self.0.is_empty() {
            match self.get()?.as_str() {
                key @ ("ACTGRP" | "DFTACTGRP" | "USRPRF" | "EXPROPTS") => {
                    self.need("(")?;
                    let raw = self.get()?;
                    self.need(")")?;
                    let ok = match key {
                        "DFTACTGRP" => matches!(raw.as_str(), "*YES" | "*NO"),
                        "ACTGRP" => {
                            matches!(raw.as_str(), "*CALLER" | "*NEW")
                                || raw.strip_prefix(char::from(39)).is_some_and(|n| {
                                    !n.is_empty() && n.len() <= 10 && n.chars().all(name_char)
                                })
                        }
                        "USRPRF" => matches!(raw.as_str(), "*USER" | "*OWNER"),
                        _ => raw == "*STRICTKEYS",
                    };
                    if !ok
                        || module
                            .attributes
                            .insert(
                                key.into(),
                                vec![raw.trim_start_matches(char::from(39)).to_ascii_uppercase()],
                            )
                            .is_some()
                    {
                        return Err(format!("invalid or repeated {key}"));
                    }
                }
                "CCSID" => {
                    self.need("(")?;
                    let family = self.get()?;
                    if family != "*UCS2" {
                        return Err("only local UCS-2 CCSID is supported".into());
                    }
                    self.need(":")?;
                    self.need("13488")?;
                    self.need(")")?;
                    if module
                        .attributes
                        .insert("CCSID".into(), vec![family, "13488".into()])
                        .is_some()
                    {
                        return Err("duplicate CCSID".into());
                    }
                }
                "ALWNULL" if !*user_nulls => {
                    self.need("(")?;
                    self.need("*USRCTL")?;
                    self.need(")")?;
                    *user_nulls = true;
                }
                "DECEDIT" if edit.decimal.is_none() => {
                    self.need("(")?;
                    let raw = self.get()?;
                    edit.decimal = Some(match raw.as_str() {
                        "'." => ('.', false),
                        "'," => (',', false),
                        "'0." => ('.', true),
                        "'0," => (',', true),
                        _ => return Err("unsupported DECEDIT".into()),
                    });
                    self.need(")")?
                }
                "CURSYM" if edit.currency.is_none() => {
                    self.need("(")?;
                    let raw = self.get()?;
                    if raw.len() != 2 || !raw.starts_with(char::from(39)) || !raw.is_ascii() {
                        return Err("expected one currency symbol".into());
                    }
                    edit.currency = Some(raw.as_bytes()[1] as char);
                    self.need(")")?
                }
                "ASSERT" if warn_assert.is_none() => {
                    self.need("(")?;
                    *warn_assert = Some(match self.get()?.as_str() {
                        "*WARN" => true,
                        "*EXCP" => false,
                        _ => return Err("unsupported assertion mode".into()),
                    });
                    self.need(")")?
                }
                "MAIN" if entry.is_none() => {
                    self.need("(")?;
                    *entry = Some(Some(self.name()?));
                    self.need(")")?
                }
                "NOMAIN" if entry.is_none() => *entry = Some(None),
                "DEBUG" if debug.is_none() => {
                    self.need("(")?;
                    *debug = Some(match self.get()?.as_str() {
                        "*YES" => true,
                        "*NO" => false,
                        _ => return Err("expected DEBUG(*YES) or DEBUG(*NO)".into()),
                    });
                    self.need(")")?
                }
                "OPTION" => {
                    self.need("(")?;
                    loop {
                        if !matches!(
                            self.get()?.as_str(),
                            "*SRCSTMT" | "*NODEBUGIO" | "*YES" | "*NO"
                        ) {
                            return Err("unsupported compiler option".into());
                        }
                        if !self.eat(":") {
                            break;
                        }
                    }
                    self.need(")")?
                }
                key @ ("FLTDIV" | "ALTSEQ") if self.peek() != "(" => {
                    let v = if key == "FLTDIV" { "*YES" } else { "*SRC" };
                    if module
                        .attributes
                        .insert(key.into(), vec![v.into()])
                        .is_some()
                    {
                        return Err(format!("duplicate {key}"));
                    }
                }
                key @ ("FORMSALIGN" | "OPENOPT" | "CCSIDCVT" | "CVTOPT" | "VALIDATE" | "DCLOPT"
                | "INTPREC" | "DECPREC" | "DATEDIT" | "DATEYY" | "ALTSEQ" | "SRTSEQ"
                | "LANGID" | "ALWUPD" | "FLTDIV" | "FIXNBR" | "TRUNCNBR" | "CHARCOUNT"
                | "CHARCOUNTTYPES" | "FTRANS" | "GENLVL" | "PGMINFO" | "REQPREXP"
                | "THREAD" | "DFTNAME" | "OPTIMIZE" | "PRFDTA" | "STGMDL" | "ALLOC"
                | "COPYRIGHT" | "TEXT" | "AUT" | "BNDDIR" | "INDENT" | "ENBPFRCOL") => {
                    self.need("(")?;
                    let mut raw = vec![];
                    while !self.eat(")") {
                        raw.push(self.get()?)
                    }
                    if key == "DATEDIT" && raw.len() != 1 {
                        return Err("custom separator unsupported".into());
                    }
                    if !check::module_option(key, &raw)
                        || key == "DFTNAME"
                            && (!raw[0].starts_with(name_start)
                                || !raw[0].chars().all(name_char)
                                || raw[0].len() > 10)
                    {
                        return Err(format!("invalid control operand for {key}"));
                    }
                    let values = raw
                        .into_iter()
                        .step_by(2)
                        .map(|s| s.strip_prefix(char::from(39)).unwrap_or(&s).to_owned())
                        .collect::<Vec<_>>();
                    if key == "BNDDIR" || key == "COPYRIGHT" {
                        module
                            .attributes
                            .entry(key.into())
                            .or_default()
                            .extend(values)
                    } else if module.attributes.insert(key.into(), values).is_some() {
                        return Err(format!("duplicate {key}"));
                    }
                }
                _ => return Err("unsupported CTL-OPT".into()),
            }
        }
        Ok(())
    }
}

// Lower successive WHEN arms to nested IF / ELSE blocks so only the first match runs.
#[derive(Default)]
struct Selection {
    key: Option<usize>,
    arms: usize,
    fallback: bool,
}
fn lower_select(
    t: &mut Tokens,
    stack: &mut Vec<Selection>,
    body: &mut Block,
    line: usize,
) -> Res<bool> {
    let bad = || format!("line {line}: invalid SELECT block");
    let first = t.peek();
    if stack.last().is_some_and(|s| s.arms == 0) && !matches!(first, "WHEN" | "WHEN-IS" | "WHEN-IN")
    {
        return Err(bad());
    }
    if first == "OTHER" && t.0.get(1).is_some_and(|v| v == "=") {
        return Ok(false);
    }
    let key = body.len();
    let mut push = |op| body.push(Statement { line, op });
    match first {
        "SELECT" => {
            t.get()?;
            let mut s = Selection::default();
            if !t.0.is_empty() {
                s.key = Some(key);
                push(Op::Selector(key, t.expr(0)?))
            }
            stack.push(s)
        }
        "WHEN" | "WHEN-IN" | "WHEN-IS" | "OTHER" => {
            let arm = stack.last_mut().ok_or_else(bad)?;
            if arm.fallback {
                return Err(bad());
            }
            if arm.arms > 0 {
                push(Op::Else(0))
            }
            if t.eat("OTHER") {
                arm.fallback = true
            } else {
                let condition = if let Some(id) = arm.key {
                    let subject = Expr::Selected(id);
                    if t.eat("WHEN-IN") {
                        t.membership(subject)?
                    } else {
                        t.need("WHEN-IS")?;
                        Expr::Binary("=".into(), Box::new(subject), Box::new(t.expr(0)?))
                    }
                } else {
                    t.need("WHEN")?;
                    t.expr(0)?
                };
                push(Op::If(condition, 0));
                arm.arms += 1
            }
        }
        "ENDSL" => {
            t.get()?;
            let selection = stack.pop().ok_or_else(bad)?;
            for _ in 0..selection.arms {
                push(Op::EndIf)
            }
        }
        _ => return Ok(false),
    }
    if !t.0.is_empty() {
        return Err(bad());
    }
    Ok(true)
}

impl Tokens {
    fn literal_name(&mut self) -> Res<String> {
        if self.peek().starts_with('\'') {
            let k = self.get()?[1..].to_ascii_uppercase();
            if k.is_empty() {
                return Err("empty external name".into());
            }
            Ok(k)
        } else {
            self.name()
        }
    }
    fn array_transfer(&mut self, arrays: &mut array_io::Arrays) -> Res<()> {
        let mut spec = array_io::Transfer {
            per: 1,
            ..Default::default()
        };
        let mut seen = std::collections::BTreeSet::new();
        let mut i = 3;
        while i < self.0.len() {
            if self.0[i - 1] == "("
                || !matches!(
                    self.0[i].as_str(),
                    "PERRCD" | "FROMFILE" | "TOFILE" | "EXTFMT"
                )
            {
                i += 1;
                continue;
            }
            let mut opt = Tokens(self.0.split_off(i));
            let kw = opt.get()?;
            if !seen.insert(kw.clone()) {
                return Err("duplicate file array option".into());
            }
            opt.need("(")?;
            match kw.as_str() {
                "FROMFILE" => spec.from = Some(opt.name()?),
                "TOFILE" => spec.to = Some(opt.name()?),
                "EXTFMT" => spec.format = Some(opt.name()?),
                _ => spec.per = opt.size()? as usize,
            }
            opt.need(")")?;
            self.0.extend(opt.0);
        }
        if spec.from.is_none()
            || spec.per == 0
            || self
                .0
                .iter()
                .any(|v| matches!(v.as_str(), "CTDATA" | "ALT"))
            || arrays.specs.insert(self.0[1].clone(), spec).is_some()
        {
            return Err("expected single prerun file array".into());
        }
        Ok(())
    }
    fn file_spec(&mut self) -> Res<Op> {
        let name = self.name()?;
        if matches!(self.peek(), "SEQ" | "DISK")
            && self.0.get(1).is_some_and(|v| v == "(")
            && self.0.get(2).is_some_and(|v| v.parse::<usize>().is_ok())
        {
            self.get()?;
            self.need("(")?;
            let width = self.size()? as usize;
            self.need(")")?;
            if !(1..=32766).contains(&width) {
                return Err("invalid array record width".into());
            }
            let (mut input, mut output) = (false, false);
            if self.eat("USAGE") {
                self.need("(")?;
                loop {
                    match self.get()?.as_str() {
                        "*INPUT" if !input => input = true,
                        "*OUTPUT" if !output => output = true,
                        _ => return Err("unsupported array usage".into()),
                    }
                    if !self.eat(":") {
                        break;
                    }
                }
                self.need(")")?;
            } else {
                input = true
            }
            return Ok(Op::ArrayDevice(array_io::Device {
                name,
                width,
                input,
                output,
            }));
        }
        if self.eat("PRINTER") {
            self.need("(")?;
            let width = self
                .get()?
                .parse()
                .ok()
                .filter(|n| (1..=32766).contains(n))
                .ok_or("invalid printer width")?;
            self.need(")")?;
            let (mut length, mut overflow, mut flag, mut control, mut usage) =
                (None, None, None, None, false);
            while !self.0.is_empty() {
                let kw = self.get()?;
                self.need("(")?;
                match kw.as_str() {
                    "FORMLEN" if length.is_none() => {
                        length = Some(
                            self.get()?
                                .parse::<usize>()
                                .map_err(|_| "invalid FORMLEN")?,
                        )
                    }
                    "FORMOFL" if overflow.is_none() => {
                        overflow = Some(
                            self.get()?
                                .parse::<usize>()
                                .map_err(|_| "invalid FORMOFL")?,
                        )
                    }
                    "OFLIND" if flag.is_none() => {
                        let k = self.name()?;
                        if k.starts_with('*') && !k[3..].bytes().all(|b| b.is_ascii_digit()) {
                            return Err("unsupported overflow indicator".into());
                        }
                        flag = Some(k)
                    }
                    "PRTCTL" if control.is_none() => control = Some(self.name()?),
                    "USAGE" if !usage => {
                        self.need("*OUTPUT")?;
                        usage = true
                    }
                    _ => return Err(format!("invalid printer option {kw}")),
                }
                self.need(")")?;
            }
            if length.is_some() != overflow.is_some() {
                return Err("FORMLEN and FORMOFL must be specified together".into());
            }
            let (length, overflow) = (length.unwrap_or(66), overflow.unwrap_or(60));
            if !(1..=255).contains(&length) || !(1..=length).contains(&overflow) {
                return Err("invalid printer form".into());
            }
            return Ok(Op::Printer(printer::Printer {
                name,
                width,
                length,
                overflow,
                flag,
                control,
            }));
        }
        let mut feedback = None;
        if let Some(index) = self.0.iter().position(|s| s == "INFDS") {
            let mut option = Tokens(self.0.split_off(index));
            option.need("INFDS")?;
            option.need("(")?;
            feedback = Some(option.name()?);
            option.need(")")?;
            self.0.extend(option.0);
        }
        if self.eat("WORKSTN") {
            let mut lists = vec![];
            while self.eat("SFILE") {
                self.need("(")?;
                let fmt = self.name()?;
                self.need(":")?;
                let rrn = self.name()?;
                self.need(")")?;
                lists.push((fmt, rrn));
            }
            if !self.0.is_empty() {
                return Err("unsupported WORKSTN keyword".into());
            }
            return Ok(Op::Workstation(name, lists, feedback));
        }
        self.eat("DISK");
        let mut qualified = false;
        let mut member = None;
        let mut recno = None;
        let mut formats = None;
        let mut alias = false;
        let mut block = None;
        let (mut table, mut description, mut rename) = (None, None, None);
        let mut static_file = false;
        let mut external = None;
        let mut on_error = None;
        let mut handler = None;
        let mut keyed = false;
        let mut usage = false;
        let mut update = false;
        let mut add = false;
        while !self.0.is_empty() {
            if table.is_none() && self.eat("EXTFILE") {
                self.need("(")?;
                if !self.peek().starts_with(char::from(39)) {
                    return Err("expected literal external file".into());
                }
                table = Some(self.literal_name()?);
                self.need(")")?
            } else if description.is_none() && self.eat("EXTDESC") {
                self.need("(")?;
                description = Some(self.literal_name()?);
                self.need(")")?
            } else if rename.is_none() && self.eat("RENAME") {
                self.need("(")?;
                let src = self.name()?;
                self.need(":")?;
                rename = Some((src, self.name()?));
                self.need(")")?
            } else if !static_file && self.eat("STATIC") {
                static_file = true
            } else if external.is_none() && self.eat("EXTIND") {
                self.need("(")?;
                let key = self.get()?;
                if !matches!(key.as_bytes(), [b'*', b'I', b'N', b'U', b'1'..=b'8']) {
                    return Err("invalid external indicator".into());
                }
                external = Some(key);
                self.need(")")?
            } else if on_error.is_none() && self.eat("INFSR") {
                self.need("(")?;
                on_error = Some(self.name()?);
                self.need(")")?
            } else if handler.is_none() && self.eat("HANDLER") {
                self.need("(")?;
                handler = Some(self.literal_name()?);
                self.need(")")?
            } else if !alias && self.eat("ALIAS") {
                alias = true
            } else if block.is_none() && self.eat("BLOCK") {
                self.need("(")?;
                block = Some(if self.eat("*YES") {
                    true
                } else {
                    self.need("*NO")?;
                    false
                });
                self.need(")")?
            } else if formats.is_none() && matches!(self.peek(), "INCLUDE" | "IGNORE") {
                let include = self.get()? == "INCLUDE";
                self.need("(")?;
                let mut list = vec![self.name()?];
                while self.eat(":") {
                    let item = self.name()?;
                    if list.contains(&item) || list.len() >= 128 {
                        return Err("duplicate or excessive formats".into());
                    }
                    list.push(item)
                }
                self.need(")")?;
                formats = Some((include, list))
            } else if member.is_none() && self.eat("EXTMBR") {
                self.need("(")?;
                if !self.peek().starts_with('\'') {
                    return Err("expected literal member".into());
                }
                let m = self.literal_name()?;
                if m.len() > 10 || !m.chars().all(name_char) {
                    return Err("invalid member".into());
                }
                member = Some(m);
                self.need(")")?
            } else if recno.is_none() && self.eat("RECNO") {
                self.need("(")?;
                recno = Some(self.name()?);
                self.need(")")?
            } else if !qualified && self.eat("QUALIFIED") {
                qualified = true
            } else if !keyed && self.eat("KEYED") {
                keyed = true
            } else if !usage && self.eat("USAGE") {
                usage = true;
                self.need("(")?;
                if self.eat("*INPUT") {
                    if self.eat(":") {
                        if self.eat("*OUTPUT") {
                            add = true
                        } else {
                            self.need("*UPDATE")?;
                            update = true;
                        }
                    }
                } else {
                    self.need("*UPDATE")?;
                    update = true
                }
                if update && self.eat(":") {
                    self.need("*OUTPUT")?;
                    add = true
                }
                self.need(")")?
            } else {
                return Err(format!("unsupported file keyword {}", self.peek()));
            }
        }
        if (recno.is_some() && add)
            || (block == Some(true) && (recno.is_some() || update || add || keyed))
        {
            return Err("unsupported record blocking or RECNO combination".into());
        }
        if (static_file && (!qualified || alias || on_error.is_some() || feedback.is_some()))
            || (handler.is_some() || external.is_some()) && (update || add)
        {
            return Err("unsupported local file or adapter options".into());
        }
        if table.is_some() && (update || add) {
            return Err("EXTFILE supports input only".into());
        }
        let spec = FileSpec {
            table,
            description,
            rename,
            template: None,
            static_file,
            external,
            on_error,
            handler,
            recno,
            member,
            alias,
            formats,
            block,
            name,
            keyed,
            update,
            add,
            feedback,
        };
        Ok(if qualified {
            Op::QualifiedFile(spec)
        } else {
            Op::File(spec)
        })
    }
    fn access(&mut self) -> Res<Op> {
        let op = self.get()?;
        let mut no_lock = false;
        let mut handle = false;
        if self.peek() == "("
            && self.0.get(2).is_some_and(|v| v == ")")
            && self
                .0
                .get(1)
                .is_some_and(|s| matches!(s.as_str(), "N" | "E" | "NE" | "EN"))
        {
            self.get()?;
            let flags = self.get()?;
            self.need(")")?;
            no_lock = flags.contains('N');
            handle = flags.contains('E');
            if no_lock && op.starts_with("SET") {
                return Err("unsupported extender".into());
            }
        }
        let special = if op == "SETLL" && self.eat("*START")
            || op.starts_with("SET") && self.eat("*LOVAL")
        {
            Some(Search::Low)
        } else if op == "SETLL" && self.eat("*END") || op.starts_with("SET") && self.eat("*HIVAL") {
            Some(Search::High)
        } else if !matches!(op.as_str(), "READ" | "READP") && self.eat("%KDS") {
            self.need("(")?;
            let k = self.field_name()?;
            let n = if self.eat(":") {
                Some(self.size()? as usize)
            } else {
                None
            };
            self.need(")")?;
            Some(Search::Structure(k, n))
        } else {
            None
        };
        let keys = if special.is_some() || matches!(op.as_str(), "READ" | "READP") {
            vec![]
        } else if self.eat("(") {
            let keys = self.args()?;
            if keys.is_empty() {
                return Err("empty key".into());
            }
            keys
        } else {
            vec![self.expr(0)?]
        };
        let file = self.field_name()?;
        if !self.0.is_empty() && !op.starts_with("SET") {
            let receiver = self.field_name()?;
            return Ok(Op::Receive(
                Access {
                    op,
                    file,
                    keys,
                    special,
                    handle,
                    no_lock,
                },
                receiver,
            ));
        }
        if op == "CHAIN" && !file.contains('.') && !no_lock && keys.len() == 1 {
            return Ok(Op::Chain(keys.into_iter().next().unwrap(), file, handle));
        }
        if op == "READ" && !file.contains('.') && !no_lock && !handle {
            return Ok(Op::Read(file));
        }
        Ok(Op::Access(Access {
            op,
            file,
            keys,
            special,
            handle,
            no_lock,
        }))
    }
    fn sql(&mut self) -> Res<Op> {
        self.need("SQL")?;
        if self.eat("VALUES") {
            let start = usize::from(self.peek() == "(");
            if self
                .0
                .get(start)
                .is_some_and(|t| matches!(t.as_str(), "DATE" | "TIME" | "TIMESTAMP"))
                && self.0.get(start + 1).is_some_and(|s| s == "(")
            {
                return self.temporal_values();
            }
            let expr = self.expr(0)?;
            self.need("INTO")?;
            self.need(":")?;
            return Ok(Op::Sql(Sql::Values(self.field_name()?, expr)));
        }
        let stmt = if self.eat("DECLARE") {
            let name = self.name()?;
            self.need("CURSOR")?;
            self.need("FOR")?;
            if self.0.make_contiguous().ends_with(&[
                "FOR".to_owned(),
                "READ".to_owned(),
                "ONLY".to_owned(),
            ]) {
                self.0.truncate(self.0.len() - 3);
            }
            let mut simple = Tokens(self.0.clone());
            if let Ok(s) = simple.simple_query(name.clone())
                && simple.0.is_empty()
            {
                self.0.clear();
                s
            } else {
                Sql::Query(name, self.query_text(false)?.0)
            }
        } else if matches!(self.peek(), "SELECT" | "WITH") {
            let (q, fields) = self.query_text(true)?;
            Sql::Into(q, fields)
        } else if self.eat("OPEN") {
            Sql::Open(self.name()?)
        } else if self.eat("FETCH") {
            if self.eat("NEXT") {
                self.need("FROM")?;
            } else {
                self.eat("FROM");
            }
            let name = self.name()?;
            self.need("INTO")?;
            Sql::Fetch(name, self.sql_targets()?)
        } else if self.eat("CLOSE") {
            Sql::Close(self.name()?)
        } else {
            return Err("unsupported SQL".into());
        };
        Ok(Op::Sql(stmt))
    }
}

impl Tokens {
    fn simple_query(&mut self, name: String) -> Res<Sql> {
        self.need("SELECT")?;
        let mut cols = vec![self.name()?];
        while self.eat(",") {
            cols.push(self.name()?)
        }
        self.need("FROM")?;
        let table = self.name()?;
        let op = if self.eat("WHERE") {
            let column = self.name()?;
            self.need("=")?;
            self.need(":")?;
            let param = self.field_name()?;
            Sql::Filtered(name, table, cols, column, param)
        } else {
            Sql::Declare(name, table, cols)
        };
        Ok(op)
    }
    fn temporal_values(&mut self) -> Res<Op> {
        let row = self.eat("(");
        let mut values = vec![];
        loop {
            let kind = match self.get()?.as_str() {
                "DATE" => Temporal::IsoDate,
                "TIME" => Temporal::HmsTime,
                "TIMESTAMP" => Temporal::Timestamp,
                _ => return Err("expected temporal constructor".into()),
            };
            self.need("(")?;
            let input = if self.eat(":") {
                Expr::Var(self.field_name()?)
            } else if self.peek().starts_with(char::from(39)) {
                self.expr(7)?
            } else {
                return Err("expected temporal literal or host field".into());
            };
            self.need(")")?;
            let mut micros = 0;
            if kind == Temporal::Timestamp && matches!(self.peek(), "+" | "-") {
                let sign = if self.get()? == "+" { 1 } else { -1 };
                let n = self
                    .get()?
                    .parse::<u64>()
                    .map_err(|_| "expected unsigned microseconds")?;
                if n > 86_400_000_000
                    || !matches!(self.get()?.as_str(), "MICROSECOND" | "MICROSECONDS")
                {
                    return Err("unsupported timestamp interval".into());
                }
                micros = sign * n as i64;
            }
            values.push((kind, input, micros));
            if !row || !self.eat(",") {
                break;
            }
        }
        if row {
            self.need(")")?;
        }
        self.need("INTO")?;
        let targets = self.sql_targets()?;
        if values.len() != targets.len() {
            return Err("SQL target arity".into());
        }
        Ok(Op::Sql(Sql::TemporalValues(values, targets)))
    }
    fn sql_targets(&mut self) -> Res<Vec<sql::Target>> {
        let mut targets = vec![];
        loop {
            self.need(":")?;
            let name = self.field_name()?;
            let indicator = if self.eat("INDICATOR") || self.peek() == ":" {
                self.need(":")?;
                Some(self.field_name()?)
            } else {
                None
            };
            targets.push(sql::Target { name, indicator });
            if !self.eat(",") {
                return Ok(targets);
            }
        }
    }
    fn query_text(&mut self, single: bool) -> Res<(Query, Vec<sql::Target>)> {
        if !matches!(self.peek(), "SELECT" | "WITH") {
            return Err("expected SELECT or WITH".into());
        }
        let mut params = vec![];
        let mut targets = vec![];
        let mut sql = vec![];
        while !self.0.is_empty() {
            let tok = self.get()?;
            match tok.as_str() {
                "INTO" if single && targets.is_empty() => {
                    targets = self.sql_targets()?;
                }
                "FROM" | "JOIN" if self.0.get(1).is_some_and(|s| s == "/") => {
                    let lib = self.name()?;
                    self.need("/")?;
                    let table = self.name()?;
                    sql.push(tok);
                    sql.push(query::table_ident(&format!("{lib}/{table}"))?);
                }
                ":" => {
                    let name = self.field_name()?;
                    let indicator = if self.eat("INDICATOR") || self.peek() == ":" {
                        self.need(":")?;
                        Some(self.field_name()?)
                    } else {
                        None
                    };
                    params.push((name, indicator));
                    sql.push(format!("(?{} COLLATE RTRIM)", params.len()))
                }
                "?" | "$" | "@" | "#" | "INTO" | "UPDATE" | "DELETE" | "INSERT" | "DROP"
                | "CREATE" | "PRAGMA" | "ATTACH" | "DETACH" | "ALTER" | "VACUUM" | "REINDEX"
                | "ANALYZE" | "CURRENT_TIME" | "CURRENT_DATE" | "CURRENT_TIMESTAMP" => {
                    return Err(format!("unsupported SQL token {tok}"));
                }
                "|" if self.eat("|") => sql.push("||".into()),
                _ if tok.starts_with(char::from(39)) => {
                    sql.push(format!("'{}'", tok[1..].replace("'", "''")))
                }
                _ => sql.push(tok),
            }
        }
        if single && targets.is_empty() {
            return Err("SELECT requires INTO".into());
        }
        Ok((
            Query {
                sources: crate::discover::sql_sources(&sql)
                    .into_iter()
                    .map(|name| name.trim_matches('"').to_string())
                    .collect(),
                exact_decimal: if !single || matches!(targets.len(), 1 | 2) {
                    query::ExactDecimal::parse(&sql, !single)
                } else {
                    None
                },
                warning_sql: query::warning_sql(&sql),
                projections: crate::synthetic::projections(&sql),
                text: sql.join(" "),
                params,
            },
            targets,
        ))
    }
}
