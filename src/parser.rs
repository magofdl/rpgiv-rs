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
        if k.len() <= 64
            && k.starts_with(|c: char| c.is_ascii_alphabetic())
            && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || k == "*INLR"
            || (k.len() == 5 && k.starts_with("*IN") && matches!(k[3..].parse::<u8>(), Ok(1..=99)))
        {
            Ok(k)
        } else {
            Err(format!("invalid name {k}"))
        }
    }
    fn size(&mut self) -> Res<u32> {
        self.get()?.parse().map_err(|_| "invalid size".into())
    }
    fn kind(&mut self) -> Res<Kind> {
        let t = self.get()?;
        if t == "IND" {
            return Ok(Kind::Ind);
        }
        self.need("(")?;
        let p = self.size()?;
        let scale = if t != "CHAR" && self.eat(":") {
            self.size()?
        } else {
            0
        };
        self.need(")")?;
        match t.as_str() {
            "PACKED" | "ZONED" if (1..=63).contains(&p) && scale <= p => {
                Ok(Kind::Decimal(p, scale))
            }
            "CHAR" if (1..=65535).contains(&p) && scale == 0 => Ok(Kind::Char(p as usize)),
            _ => Err(format!("unsupported type or size {t}")),
        }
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
                    Box::new(Lit(Value::Num(Number::zero()))),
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
            "*ON" | "*OFF" => Lit(Value::Flag(self.get()? == "*ON")),
            s if s.starts_with('\'') => Lit(Value::Text(self.get()?[1..].into())),
            s if s.starts_with(|c: char| c.is_ascii_digit()) => {
                Lit(Value::Num(decimal(&self.get()?)?))
            }
            "%EOF" => {
                self.get()?;
                self.need("(")?;
                let k = self.name()?;
                self.need(")")?;
                Eof(k)
            }
            "%DATE" => {
                self.get()?;
                self.need("(")?;
                self.need(")")?;
                Date
            }
            "%CTX" => {
                self.get()?;
                self.need("(")?;
                let key = self.expr(0)?;
                self.need(")")?;
                Context(Box::new(key))
            }
            _ => Var(self.name()?),
        };
        loop {
            let p = match self.peek() {
                "OR" => 1,
                "AND" => 2,
                "=" | "<>" | "<" | ">" | "<=" | ">=" => 3,
                "+" | "-" => 5,
                "*" | "/" => 6,
                _ => break,
            };
            if p < min {
                break;
            }
            let op = self.get()?;
            x = Binary(op, Box::new(x), Box::new(self.expr(p + 1)?))
        }
        Ok(x)
    }
    fn op(&mut self) -> Res<Op> {
        let op = if self.eat("DCL-S") {
            let k = self.name()?;
            let t = self.kind()?;
            let v = if self.eat("INZ") {
                self.need("(")?;
                let v = self.expr(0)?;
                self.need(")")?;
                Some(v)
            } else {
                None
            };
            Op::Declare(k, t, v)
        } else if self.eat("IF") {
            Op::If(self.expr(0)?, 0)
        } else if self.eat("ELSE") {
            Op::Else(0)
        } else if self.eat("ENDIF") {
            Op::EndIf
        } else if self.eat("DOW") {
            Op::While(self.expr(0)?, 0)
        } else if self.eat("DOU") {
            Op::Until(self.expr(0)?)
        } else if self.eat("ENDDO") {
            Op::EndDo(0)
        } else if self.eat("BEGSR") {
            Op::Begin(self.name()?, false, 0)
        } else if self.eat("DCL-PROC") {
            Op::Begin(self.name()?, true, 0)
        } else if self.eat("ENDSR") {
            Op::End(false)
        } else if self.eat("END-PROC") {
            Op::End(true)
        } else if self.eat("RETURN") {
            Op::Return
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
        } else if self.eat("READ") {
            Op::Read(self.name()?)
        } else if self.eat("WRITE") {
            Op::Write(self.name()?)
        } else if self.eat("DSPLY") {
            Op::Display(self.expr(0)?)
        } else {
            self.eat("EVAL");
            let k = self.name()?;
            self.need("=")?;
            Op::Set(k, self.expr(0)?)
        };
        if !self.0.is_empty() {
            return Err(format!("unexpected {}", self.peek()));
        }
        Ok(op)
    }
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
            if c.is_ascii_alphabetic()
                || c == '%'
                || (c == '*'
                    && it.peek().is_some_and(char::is_ascii_alphabetic)
                    && out.last().is_none_or(|x: &String| {
                        matches!(
                            x.as_str(),
                            "(" | "="
                                | "DSPLY"
                                | "IF"
                                | "DOW"
                                | "DOU"
                                | ";"
                                | ":"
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
                while let Some(ch) = it.next_if(|x| x.is_ascii_alphanumeric() || *x == '_') {
                    s.push(ch)
                }
                if (s.eq_ignore_ascii_case("dcl") || s.eq_ignore_ascii_case("end"))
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
            s.make_ascii_uppercase()
        }
        if s.len() > 65536 {
            return Err("token too long".into());
        }
        out.push(s)
    }
    Ok(out)
}
pub fn parse(src: &str) -> Res<Program> {
    if !src.is_ascii() || src.len() > 1_000_000 {
        return Err("expected ASCII source <= 1 MB".into());
    }
    let mut body = vec![];
    let mut buf = VecDeque::new();

    let full = src
        .lines()
        .next()
        .is_some_and(|l| l.trim().eq_ignore_ascii_case("**free"));
    let mut free = full;
    for (i, raw) in src.lines().enumerate() {
        let line = i + 1;
        if full && i == 0 || raw.trim().is_empty() {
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
            if raw.as_bytes().get(6) == Some(&b'*') && !free {
                continue;
            }
        }
        let fixed;
        let l = if free {
            raw
        } else {
            fixed = crate::fixed::normalize(raw).map_err(|e| format!("line {line}: {e}"))?;
            &fixed
        };
        for tok in lex(l).map_err(|e| format!("line {line}: {e}"))? {
            if tok == ";" {
                let op = Tokens(std::mem::take(&mut buf))
                    .op()
                    .map_err(|e| format!("line {line}: {e}"))?;
                body.push(Statement { line, op })
            } else {
                buf.push_back(tok);
                if buf.len() > 128 {
                    return Err(format!("line {line}: statement too long"));
                }
            }
        }
    }
    if !buf.is_empty() {
        return Err(format!("line {}: missing ;", src.lines().count()));
    }
    if free && !full {
        return Err("missing /end-free".into());
    }
    link(body)
}
// Resolve forward jumps once, including branches that will never execute.
fn link(mut body: Block) -> Res<Program> {
    use Op::*;
    let mut stack: Vec<usize> = vec![];
    let mut routines = Map::new();
    for i in 0..body.len() {
        let line = body[i].line;
        let bad = || format!("line {line}: mismatched block");
        match &body[i].op {
            Begin(k, p, _) => {
                if !stack.is_empty() || routines.insert(k.clone(), (i + 1, *p)).is_some() {
                    return Err(format!("line {line}: nested or duplicate routine"));
                }
                stack.push(i)
            }
            If(..) | While(..) | Until(..) => stack.push(i),
            Else(_) | EndIf | EndDo(_) | End(_) => {
                let start = stack.pop().ok_or_else(bad)?;
                let (before, after) = body.split_at_mut(i);
                match (&mut before[start].op, &mut after[0].op) {
                    (If(_, target), Else(_)) => {
                        *target = i + 1;
                        stack.push(i)
                    }
                    (If(_, target) | Else(target), EndIf) => *target = i + 1,
                    (While(_, target), EndDo(back)) => {
                        *target = i + 1;
                        *back = start
                    }
                    (Until(_), EndDo(back)) => *back = start,
                    (Begin(_, p, target), End(q)) if p == q => *target = i + 1,
                    _ => return Err(bad()),
                }
            }
            Declare(..)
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
    Ok(Program { body, routines })
}
