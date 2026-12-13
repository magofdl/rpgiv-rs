#![doc = include_str!("../README.md")]
use num_bigint::BigInt;
use num_rational::BigRational as Number;
use num_traits::Zero;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap as Map;
mod fixed;
mod host;
pub use host::*;
mod parser;
pub use parser::parse;
type Res<T> = Result<T, String>;
#[derive(Debug, Clone)]
pub enum Value {
    Num(Number),
    Text(String),
    Flag(bool),
}
#[derive(Debug, Clone)]
pub enum Kind {
    Decimal(u32, u32),
    Char(usize),
    Ind,
}
#[derive(Debug, Clone)]
pub enum Expr {
    Lit(Value),
    Var(String),
    Eof(String),
    Date,
    Context(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
}
#[derive(Debug)]
pub enum Op {
    Declare(String, Kind, Option<Expr>),
    Set(String, Expr),
    Display(Expr),
    If(Expr, usize),
    Else(usize),
    EndIf,
    While(Expr, usize),
    Until(Expr),
    EndDo(usize),
    Begin(String, bool, usize),
    End(bool),
    Invoke(String, bool, Vec<Expr>),
    Read(String),
    Write(String),
    Return,
}
#[derive(Debug)]
pub struct Statement {
    pub line: usize,
    pub op: Op,
}
pub type Block = Vec<Statement>;
#[derive(Debug)]
pub struct Program {
    body: Block,
    routines: Map<String, (usize, bool)>,
}
fn pow(n: u32) -> BigInt {
    BigInt::from(10).pow(n)
}
fn decimal(s: &str) -> Res<Number> {
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    let integral = a.strip_prefix('-').unwrap_or(a);
    if integral.len() + b.len() > 63
        || integral.is_empty()
        || !integral.bytes().all(|x| x.is_ascii_digit())
        || (s.contains('.') && b.is_empty())
        || !b.bytes().all(|x| x.is_ascii_digit())
    {
        return Err("invalid decimal".into());
    }
    Ok(Number::new(
        format!("{a}{b}").parse().map_err(|_| "invalid decimal")?,
        pow(b.len() as u32),
    ))
}
fn format_num(n: &Number, scale: u32) -> String {
    let raw = (n * pow(scale)).to_integer();
    let mut s = format!("{:0>width$}", raw.magnitude(), width = scale as usize + 1);
    if scale > 0 {
        s.insert(s.len() - scale as usize, '.')
    }
    if raw.sign() == num_bigint::Sign::Minus {
        s.insert(0, '-')
    }
    s
}
impl Value {
    fn render(&self) -> String {
        match self {
            Self::Text(s) => s.clone(),
            Self::Flag(b) => u8::from(*b).to_string(),
            Self::Num(n) => {
                let s = format_num(n, 63);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
    }
}
impl Kind {
    fn init(&self) -> Value {
        match self {
            Self::Decimal(..) => Value::Num(Number::zero()),
            Self::Char(w) => Value::Text(" ".repeat(*w)),
            Self::Ind => Value::Flag(false),
        }
    }
    fn cast(&self, v: Value) -> Res<Value> {
        match (self, v) {
            (Self::Decimal(p, s), Value::Num(n)) => {
                let raw = (n * pow(*s)).to_integer();
                if raw.magnitude() >= pow(*p).magnitude() {
                    return Err("decimal overflow".into());
                }
                Ok(Value::Num(Number::new(raw, pow(*s))))
            }
            (Self::Char(w), Value::Text(mut t)) => {
                if !t.is_ascii() {
                    return Err("non-ASCII field".into());
                }
                t.truncate(*w);
                Ok(Value::Text(format!("{t:w$}")))
            }
            (Self::Ind, Value::Flag(b)) => Ok(Value::Flag(b)),
            _ => Err("type mismatch".into()),
        }
    }
}
fn binary(op: &str, l: Value, r: Value) -> Res<Value> {
    use Value::*;
    if matches!(op, "=" | "<>" | "<" | ">" | "<=" | ">=") {
        let ord = match (&l, &r) {
            (Num(a), Num(b)) => a.cmp(b),
            (Text(a), Text(b)) => a.trim_end_matches(' ').cmp(b.trim_end_matches(' ')),
            (Flag(a), Flag(b)) => a.cmp(b),
            _ => return Err("incompatible comparison".into()),
        };
        return Ok(Flag(match op {
            "=" => ord.is_eq(),
            "<>" => ord.is_ne(),
            "<" => ord.is_lt(),
            ">" => ord.is_gt(),
            "<=" => ord.is_le(),
            _ => ord.is_ge(),
        }));
    }
    match (l, r) {
        (Num(a), Num(b)) => Ok(Num(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" if b.is_zero() => return Err("division by zero".into()),
            "/" => a / b,
            _ => return Err("invalid operator".into()),
        })),
        (Text(mut a), Text(b)) if op == "+" && a.len() + b.len() <= 65535 => {
            a.push_str(&b);
            Ok(Text(a))
        }
        _ => Err("invalid operands".into()),
    }
}
type Fields = Map<String, (Kind, Value)>;
struct Frame {
    resume: usize,
    locals: Option<Fields>,
}
struct Machine<'a> {
    fixture: &'a Fixture,
    cursors: Map<String, usize>,
    eof: Map<String, bool>,
    vars: Fields,
    frames: Vec<Frame>,
    report: Report,
    bytes: usize,
}
impl Machine<'_> {
    fn field(&self, k: &str) -> Res<&(Kind, Value)> {
        self.frames
            .last()
            .and_then(|f| f.locals.as_ref()?.get(k))
            .or_else(|| self.vars.get(k))
            .ok_or_else(|| format!("unknown field {k}"))
    }
    fn assign(&mut self, k: &str, v: Value) -> Res<()> {
        let (t, dest) = self
            .frames
            .last_mut()
            .and_then(|f| f.locals.as_mut()?.get_mut(k))
            .or_else(|| self.vars.get_mut(k))
            .ok_or_else(|| format!("unknown field {k}"))?;
        *dest = t.cast(v)?;
        Ok(())
    }
    fn test(&self, e: &Expr) -> Res<bool> {
        match self.eval(e)? {
            Value::Flag(x) => Ok(x),
            _ => Err("expected indicator".into()),
        }
    }
    fn eval(&self, e: &Expr) -> Res<Value> {
        match e {
            Expr::Eof(k) => {
                Ok(Value::Flag(*self.eof.get(k).ok_or_else(|| {
                    format!("READ required before %EOF({k})")
                })?))
            }
            Expr::Date => Ok(Value::Text(
                self.fixture.date.clone().ok_or("missing date")?,
            )),
            Expr::Context(key) => {
                let key = self.eval(key)?.render();
                Ok(Value::Text(
                    self.fixture
                        .context
                        .get(&key)
                        .ok_or_else(|| format!("missing context {key}"))?
                        .clone(),
                ))
            }
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Var(k) => Ok(self.field(k)?.1.clone()),
            Expr::Binary(op, l, r) if op == "AND" => {
                Ok(Value::Flag(self.test(l)? && self.test(r)?))
            }
            Expr::Binary(op, l, r) if op == "OR" => Ok(Value::Flag(self.test(l)? || self.test(r)?)),
            Expr::Binary(op, l, r) => binary(op, self.eval(l)?, self.eval(r)?),
        }
    }
    fn charge(&mut self, n: usize) -> Res<()> {
        self.bytes += n;
        if self.bytes > 8_388_608 {
            return Err("storage limit".into());
        }
        Ok(())
    }
    fn step(&mut self, p: &Program, pc: usize) -> Res<usize> {
        use Op::*;
        let next = pc + 1;
        match &p.body[pc].op {
            Declare(k, t, e) => {
                self.charge(match t {
                    Kind::Char(w) => *w,
                    _ => 64,
                })?;
                let v = if let Some(e) = e {
                    t.cast(self.eval(e)?)?
                } else {
                    t.init()
                };
                let scope = self
                    .frames
                    .last_mut()
                    .and_then(|f| f.locals.as_mut())
                    .unwrap_or(&mut self.vars);
                if scope.insert(k.clone(), (t.clone(), v)).is_some() {
                    return Err(format!("duplicate {k}"));
                }
            }
            Set(k, e) => self.assign(k, self.eval(e)?)?,
            Display(e) => {
                let s = self.eval(e)?.render();
                self.charge(s.len())?;
                self.report.effects.push(Effect::Display(s))
            }
            If(e, to) | While(e, to) if !self.test(e)? => return Ok(*to),
            Else(to) | Begin(_, _, to) => return Ok(*to),
            EndDo(to) => match &p.body[*to].op {
                Until(e) if self.test(e)? => (),
                _ => return Ok(*to),
            },
            Read(k) => self.read(k)?,
            Write(k) => self.write(k)?,
            Invoke(k, proc, args) if *proc && !p.routines.contains_key(k) => {
                self.external(k, args)?
            }
            Invoke(k, proc, args) => {
                if !args.is_empty() {
                    return Err("local arguments unsupported".into());
                }
                let Some(&(start, kind)) = p.routines.get(k) else {
                    return Err(format!("unknown routine {k}"));
                };
                if kind != *proc || !*proc && self.frames.iter().any(|f| f.locals.is_some()) {
                    return Err("invalid routine scope".into());
                }
                if self.frames.len() >= 32 {
                    return Err("call depth limit".into());
                }
                self.frames.push(Frame {
                    resume: next,
                    locals: proc.then(Map::new),
                });
                return Ok(start);
            }
            End(_) | Return => {
                if matches!(p.body[pc].op, Return)
                    && self.frames.last().is_some_and(|f| f.locals.is_none())
                {
                    return Err("RETURN in subroutine unsupported".into());
                }
                return Ok(self.frames.pop().map_or(p.body.len(), |f| f.resume));
            }
            If(..) | While(..) | Until(..) | EndIf => (),
        }
        Ok(next)
    }
}
impl Program {
    pub fn statements(&self) -> &[Statement] {
        &self.body
    }
    pub fn run(&self, fixture: &Fixture) -> Report {
        self.run_with_limit(fixture, 100_000)
    }
    pub fn run_with_limit(&self, fixture: &Fixture, limit: usize) -> Report {
        let mut m = Machine {
            fixture,
            cursors: Map::new(),
            eof: Map::new(),
            vars: Map::new(),
            frames: vec![],
            report: Report::default(),
            bytes: 0,
        };
        for k in (1..=99)
            .map(|i| format!("*IN{i:02}"))
            .chain(["*INLR".into()])
        {
            m.vars.insert(k, (Kind::Ind, Value::Flag(false)));
        }
        let mut pc = 0;
        for step in 0..=limit {
            if pc >= self.body.len() {
                break;
            }
            let result = if step == limit {
                Err("step limit".into())
            } else {
                m.step(self, pc)
            };
            match result {
                Ok(n) => pc = n,
                Err(e) => {
                    m.report.line = Some(self.body[pc].line);
                    m.report.error = Some(e);
                    break;
                }
            }
        }
        m.report
    }
}
