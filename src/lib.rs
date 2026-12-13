//! A bounded interpreter for a subset of RPG IV.
use num_bigint::BigInt;
use num_rational::BigRational as Number;
use num_traits::Zero;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap as Map;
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
    Binary(String, Box<Expr>, Box<Expr>),
}
#[derive(Debug)]
pub enum Op {
    Declare(String, Kind, Option<Expr>),
    Set(String, Expr),
    Display(Expr),
}
#[derive(Debug)]
pub struct Statement {
    pub line: usize,
    pub op: Op,
}
pub type Block = Vec<Statement>;
#[derive(Debug)]
pub struct Program {
    pub body: Block,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fixture {}
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Report {
    pub output: Vec<String>,
    pub error: Option<String>,
}
fn pow(n: u32) -> BigInt {
    BigInt::from(10).pow(n)
}
fn decimal(s: &str) -> Res<Number> {
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    if s.len() > 65 || b.contains('.') || a.is_empty() || !b.bytes().all(|x| x.is_ascii_digit()) {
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
#[derive(Default)]
struct Machine {
    vars: Map<String, (Kind, Value)>,
    report: Report,
}
impl Machine {
    fn eval(&self, e: &Expr) -> Res<Value> {
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Var(k) => self
                .vars
                .get(k)
                .map(|v| v.1.clone())
                .ok_or_else(|| format!("unknown field {k}")),
            Expr::Binary(op, l, r) => binary(op, self.eval(l)?, self.eval(r)?),
        }
    }
    fn step(&mut self, op: &Op) -> Res<()> {
        match op {
            Op::Declare(k, t, e) => {
                if self.vars.contains_key(k) {
                    return Err(format!("duplicate {k}"));
                }
                let v = if let Some(e) = e {
                    t.cast(self.eval(e)?)?
                } else {
                    t.init()
                };
                self.vars.insert(k.clone(), (t.clone(), v));
            }
            Op::Set(k, e) => {
                let v = self.eval(e)?;
                let (t, dest) = self
                    .vars
                    .get_mut(k)
                    .ok_or_else(|| format!("unknown field {k}"))?;
                *dest = t.cast(v)?
            }
            Op::Display(e) => self.report.output.push(self.eval(e)?.render()),
        }
        Ok(())
    }
}
impl Program {
    pub fn run(&self, _fixture: &Fixture) -> Report {
        let mut m = Machine::default();
        for s in &self.body {
            if let Err(e) = m.step(&s.op) {
                m.report.error = Some(format!("line {}: {e}", s.line));
                break;
            }
        }
        m.report
    }
}
