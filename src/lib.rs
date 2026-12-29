#![doc = include_str!("../README.md")]
use num_bigint::BigInt;
use num_rational::BigRational as Number;
use num_traits::Zero;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap as Map;
pub mod check;
mod synthetic;
pub use synthetic::{GenerateOptions, Generated};
mod discover;
pub use discover::{Inventory, discover};
mod coverage;
pub use coverage::{Branch, BranchReport, Coverage};
mod compact;
mod temporal;
pub use compact::Compact;
pub use temporal::Temporal;
mod dds;
mod display_dds;
pub use dds::parse_dds;
pub use display_dds::parse_display_dds;
mod array_io;
mod files;
mod fixed;
mod legacy;
mod module;
mod overload;
mod printer;
mod wide;
pub use module::ModuleInfo;
pub use wide::{Encoding, Wide};
mod rpg3;
pub use rpg3::{
    Inspection, Migration, convert_rpg3, convert_rpg3_with_members, inspect_rpg3, parse_rpg3,
    parse_rpg3_with_members,
};
mod host;
mod screen;
pub use screen::{ConcurrentChange, ScreenFormat, ScreenInput, Workstation};
mod query;
mod sql;
pub use files::{Access, FileSpec, Search};
pub use host::*;
pub use query::Query;
pub use sql::Sql;
mod document;
mod heap;
mod layout;
mod parser;
mod position;
mod rawfile;
mod records;
pub use parser::parse;
type Res<T> = Result<T, String>;
#[derive(Debug, Clone)]
pub enum Value {
    Unit,
    Num(Number),
    Small(Compact),
    Text(String),
    Wide(Encoding, String),
    Bytes(Vec<u8>),
    Flag(bool),
    Heap(usize),
    Proc(String),
    Object(String, String),
}
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Record(String),
    Int,
    Int3,
    Int20,
    BinaryDecimal(u32, u32),
    Float(u32),
    Unsigned(u32),
    Int5,
    Void,
    Decimal(u32, u32),
    Packed(u32, u32),
    Char(usize),
    VarChar(usize),
    Wide(Wide),
    Temporal(Temporal),
    Ind,
    Timestamp,
    Object(String),
    HeapPointer,
    Pointer,
}
#[derive(Debug, Clone)]
pub enum Expr {
    Selected(usize),
    Lit(Value),
    Address(String),
    Fill(String),
    Size(String),
    Elem(String),
    Var(String),
    Eof(String),
    Equal(String),
    Found(Option<String>),
    IoError,
    Substring(Vec<Expr>),
    NaturalSubstring(Vec<Expr>),
    Trim(Box<Expr>, bool),
    Date,
    IsoDate(Box<Expr>),
    DiffYears(Box<Expr>, Box<Expr>),
    AsText(Box<Expr>),
    TemporalText(String, String),
    Lookup(Vec<Expr>),
    Check(Vec<Expr>),
    TestNumeric(Box<Expr>),
    Dec(Box<Expr>, u32, u32),
    Xlate(Vec<Expr>),
    Subdt(Box<Expr>, String),
    Apply(String, Vec<Expr>),
    Context(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
}
#[derive(Debug)]
pub enum Op {
    ExitProgram,
    Label(String),
    Branch(String, usize),
    Legacy(String, Vec<Expr>),
    Static(String, Kind, Option<Expr>),
    Declare(String, Kind, Option<Expr>),
    Nullable(String, Kind, Option<Expr>, Option<String>),
    SetNull(String, Expr),
    EnumField(String, Kind, Option<Expr>, Value),
    Constant(String, Kind, Value),
    ResultField(String, Kind),
    Occurrences(String, usize),
    ChooseOccurrence(String, Expr),
    Positioned(String, usize, Vec<(String, Kind, usize)>),
    Set(String, Expr),
    BindData(String, String),
    SetClock(String),
    ClockInit(String, Kind, bool),
    LayoutOnlyIo(String),
    Correspond(String, String),
    RoutedMessage(String, Box<(Expr, Expr, Option<Expr>)>),
    Message(bool, Expr),
    ArrayDevice(array_io::Device),
    Printer(printer::Printer),
    PrintCard(String),
    Except(String),
    Dump(bool),
    Display(Expr),
    Like(String, String, Option<Expr>),
    For(String, Expr, Expr, Expr, bool, usize),
    ForEach(String, Expr, usize),
    EndFor(usize),
    If(Expr, usize),
    Else(usize),
    EndIf,
    While(Expr, usize),
    Until(Expr),
    FixedEnd(bool),
    EndDo(usize),
    Begin(String, bool, usize),
    End(bool),
    Invoke(String, bool, Vec<Expr>),
    Read(String),
    Workstation(String, Vec<(String, String)>, Option<String>),
    Exfmt(String),
    ReadChanged(String),
    Delete(String),
    Unlock(String),
    File(FileSpec),
    Assert {
        condition: Expr,
        expected: bool,
        message: Option<Expr>,
        warn: bool,
    },
    Selector(usize, Expr),
    Enroll(String),
    Transaction(bool),
    Area(String, String),
    DataIo(String, String, bool),
    StoreString(Vec<Expr>, Expr),
    Release(String, bool),
    TestDate(String),
    Restore(String),
    InitiallyClosed(String),
    FileState(String, bool),
    QualifiedFile(FileSpec),
    Receive(Access, String),
    LikeRecord(String, String, bool),
    ExternalDs(String, String, bool, bool),
    Access(Access),
    Sql(Sql),
    ExternalCall(String, Vec<Expr>),
    Chain(Expr, String, bool),
    Update(String, Vec<String>),
    UpdateHandled(String, Vec<String>),
    LeaveSr,
    PrintBuffer(String, String),
    Write(String),
    Entry(Option<String>),
    Return,
    Result(Expr),
    Signature(Kind, Vec<Parameter>),
    Prototype(String, Kind, String, Vec<Parameter>),
    Clear(String),
    Iter(usize),
    Procedure(String, Vec<Expr>),
    DataArray(String, Vec<String>, Option<bool>),
    Array(String, Kind, u32),
    OrderedArray(String, Kind, u32, bool),
    Sort(String),
    SetIndex(String, Expr, Expr),
    Substring(String, Box<[Expr; 3]>),
    Move(String, Expr),
    MoveLeft(String, Expr),
    RightAdjust(String, Expr),
    Leave(usize),
    Monitor(usize),
    OnException(Vec<String>, usize),
    OnError(usize),
    OnExit(Option<String>),
    Device(String, Expr, bool),
    Post(String),
    Sax(String, String, Expr),
    Document(String, String, Expr),
    EndMon,
}
#[derive(Debug)]
pub struct Statement {
    pub line: usize,
    pub op: Op,
}
pub type Block = Vec<Statement>;
#[derive(Debug)]
pub struct Program {
    modules: Vec<ModuleInfo>,
    forms: printer::Forms,
    edit: scalar::EditOptions,
    user_nulls: bool,
    cycle: bool,
    shared: parser::shared::Shared,
    primary_format: Option<(String, String)>,
    exports: std::collections::BTreeSet<String>,
    owners: Map<String, usize>,
    templates: Layouts,
    body: Block,
    routines: Map<String, (usize, bool)>,
    exits: Map<usize, usize>,
}
fn pow(n: u32) -> BigInt {
    BigInt::from(10).pow(n)
}
fn decimal(s: &str) -> Res<Value> {
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    let integral = a.strip_prefix('-').unwrap_or(a);
    // In 0.xxx the leading zero is a placeholder, not a precision digit.
    let whole = if integral == "0" && !b.is_empty() {
        0
    } else {
        integral.len()
    };
    if whole + b.len() > 63
        || integral.is_empty()
        || !integral.bytes().all(|x| x.is_ascii_digit())
        || (s.contains('.') && b.is_empty())
        || !b.bytes().all(|x| x.is_ascii_digit())
    {
        return Err("invalid decimal".into());
    }
    let scale = b.len() as u32;
    let negative = s.starts_with('-');
    if let Some(raw) = integral.bytes().chain(b.bytes()).try_fold(0i64, |v, c| {
        let digit = i64::from(c - b'0');
        v.checked_mul(10)?
            .checked_add(if negative { -digit } else { digit })
    }) && let Some(x) = Compact::from_parts(raw, scale)
    {
        return Ok(Value::Small(x));
    }
    Ok(Value::Num(Number::new(
        format!("{a}{b}").parse().map_err(|_| "invalid decimal")?,
        pow(scale),
    )))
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
fn trim_blanks(mut part: &[u8]) -> &[u8] {
    while part.first() == Some(&b' ') {
        part = &part[1..]
    }
    while part.last() == Some(&b' ') {
        part = &part[..part.len() - 1]
    }
    part
}
impl Value {
    fn render(&self) -> String {
        match self {
            Self::Bytes(b) => format!(
                "hex:{}",
                b.iter().map(|v| format!("{v:02X}")).collect::<String>()
            ),
            Self::Unit => String::new(),
            Self::Heap(id) => format!("heap:{id}"),
            Self::Proc(s) => s.clone(),
            Self::Object(_, id) if id.is_empty() => "*NULL".into(),
            Self::Object(class, id) => format!("object:{class}:{id}"),
            Self::Text(s) | Self::Wide(_, s) => s.clone(),
            Self::Flag(b) => u8::from(*b).to_string(),
            Self::Small(n) => n.render(false),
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
            Self::Record(_) | Self::Void => Value::Unit,
            Self::Float(_) => Value::Num(Number::zero()),
            Self::BinaryDecimal(p, s) | Self::Packed(p, s) => Self::Decimal(*p, *s).init(),
            Self::Int | Self::Int5 | Self::Int3 | Self::Int20 | Self::Unsigned(_) => {
                Value::Small(Compact::ZERO)
            }
            Self::Decimal(_, s) if *s <= 18 => Value::Small(Compact::from_parts(0, *s).unwrap()),
            Self::Decimal(..) => Value::Num(Number::zero()),
            Self::Wide(w) => Value::Wide(
                w.encoding,
                if w.varying {
                    String::new()
                } else {
                    " ".repeat(w.capacity)
                },
            ),
            Self::Temporal(t) => Value::Text(t.initial().into()),
            Self::VarChar(_) => Value::Text(String::new()),
            Self::Char(w) => Value::Text(" ".repeat(*w)),
            Self::Timestamp => Value::Text("0001-01-01-00.00.00.000000".into()),
            Self::Object(class) => Value::Object(class.clone(), String::new()),
            Self::HeapPointer => Value::Heap(0),
            Self::Pointer => Value::Proc(String::new()),
            Self::Ind => Value::Flag(false),
        }
    }
    fn cast(&self, v: Value) -> Res<Value> {
        match (self, v) {
            (Self::Float(bytes), v) => {
                let bits = layout::float_bytes(*bytes, v)?;
                layout::float_value(*bytes, &bits)
            }
            (Self::BinaryDecimal(p, s) | Self::Packed(p, s), v) => Self::Decimal(*p, *s).cast(v),
            (Self::Char(w), Value::Bytes(mut b)) => {
                b.resize(*w, b' ');
                Ok(Value::image(b))
            }
            (Self::Unsigned(p), v) => {
                let i = Self::Decimal(*p, 0).cast(v)?;
                let Value::Num(n) = i.clone().promote() else {
                    return Err("expected number".into());
                };
                if u64::try_from(n.to_integer())
                    .is_ok_and(|x| x <= self.unsigned_max().unwrap_or_default())
                {
                    Ok(i)
                } else {
                    Err("unsigned overflow".into())
                }
            }
            (Self::Int20, v) => match Kind::Decimal(20, 0).cast(v)? {
                v @ Value::Small(_) => Ok(v),
                _ => Err("signed integer overflow".into()),
            },
            (Self::Int | Self::Int5 | Self::Int3, v) => {
                let i = Kind::Decimal(10, 0).cast(v)?;
                if let Value::Small(n) = i
                    && n.integer().is_some_and(|x| {
                        if matches!(self, Self::Int3) {
                            i8::try_from(x).is_ok()
                        } else if matches!(self, Self::Int5) {
                            i16::try_from(x).is_ok()
                        } else {
                            i32::try_from(x).is_ok()
                        }
                    })
                {
                    Ok(i)
                } else {
                    Err("decimal overflow".into())
                }
            }
            (Self::Decimal(p, s), Value::Small(n)) => n
                .cast(*p, *s)
                .unwrap_or_else(|| self.cast(Value::Num(n.rational()))),
            (Self::Decimal(p, s), Value::Num(n)) => {
                let raw = (n * pow(*s)).to_integer();
                if raw.magnitude() >= pow(*p).magnitude() {
                    return Err("decimal overflow".into());
                }
                if let Ok(i) = i64::try_from(&raw)
                    && let Some(x) = Compact::from_parts(i, *s)
                {
                    return Ok(Value::Small(x));
                }
                Ok(Value::Num(Number::new(raw, pow(*s))))
            }
            (Self::Wide(w), v) => w.convert(v),
            (Self::VarChar(w), Value::Text(mut t)) => {
                if !t.is_ascii() {
                    return Err("non-ASCII field".into());
                }
                t.truncate(*w);
                Ok(Value::Text(t))
            }
            (Self::Char(w), Value::Text(mut t)) => {
                if !t.is_ascii() {
                    return Err("non-ASCII field".into());
                }
                t.truncate(*w);
                Ok(Value::Text(format!("{t:w$}")))
            }
            (Self::Timestamp, Value::Text(s)) => calendar::shift(&s, "%DAYS", 0, true),
            (Self::Object(class), Value::Object(c, id)) if *class == c => Ok(Value::Object(c, id)),
            (Self::Object(class), Value::Proc(s)) if s.is_empty() => {
                Ok(Value::Object(class.clone(), s))
            }
            (Self::HeapPointer, Value::Heap(id)) => Ok(Value::Heap(id)),
            (Self::HeapPointer, Value::Proc(p)) if p.is_empty() => Ok(Value::Heap(0)),
            (Self::Temporal(t), Value::Text(s)) => Ok(Value::Text(t.convert(&s, 0)?)),
            (Self::Pointer, Value::Proc(p)) => Ok(Value::Proc(p)),
            (Self::Ind, Value::Flag(b)) => Ok(Value::Flag(b)),
            _ => Err("type mismatch".into()),
        }
    }
}
fn binary(op: &str, l: Value, r: Value) -> Res<Value> {
    use Value::*;
    if let (Small(a), Small(b)) = (&l, &r)
        && let Some(v) = a.binary(op, *b)
    {
        return Ok(v);
    }
    let (l, r) = (l.promote(), r.promote());
    if matches!(op, "=" | "<>" | "<" | ">" | "<=" | ">=") {
        let ord = match (&l, &r) {
            (Num(a), Num(b)) => a.cmp(b),
            (Bytes(_), Bytes(_) | Text(_)) | (Text(_), Bytes(_)) => {
                let mut a = l.bytes()?;
                let mut b = r.bytes()?;
                let w = a.len().max(b.len());
                a.resize(w, b' ');
                b.resize(w, b' ');
                a.cmp(&b)
            }
            (Wide(x, a), Wide(y, b)) if x == y => {
                a.trim_end_matches(' ').cmp(b.trim_end_matches(' '))
            }
            (Text(a), Text(b)) => a.trim_end_matches(' ').cmp(b.trim_end_matches(' ')),
            (Object(c, a), Object(d, b)) if c == d && matches!(op, "=" | "<>") => a.cmp(b),
            (Object(_, a), Proc(b)) | (Proc(b), Object(_, a))
                if b.is_empty() && matches!(op, "=" | "<>") =>
            {
                a.cmp(b)
            }
            (Heap(a), Heap(b)) if matches!(op, "=" | "<>") => a.cmp(b),
            (Heap(a), Proc(b)) if b.is_empty() && matches!(op, "=" | "<>") => a.cmp(&0),
            (Proc(a), Heap(b)) if a.is_empty() && matches!(op, "=" | "<>") => 0.cmp(b),
            (Proc(a), Proc(b)) => a.cmp(b),
            (Flag(a), Text(b)) if matches!(b.as_str(), "0" | "1") => a.cmp(&(b == "1")),
            (Text(a), Flag(b)) if matches!(a.as_str(), "0" | "1") => (a == "1").cmp(b),
            (Flag(_), Text(b)) if b == " " => std::cmp::Ordering::Greater,
            (Text(a), Flag(_)) if a == " " => std::cmp::Ordering::Less,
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
        (Wide(x, mut a), Wide(y, b)) if x == y && op == "+" && a.len() + b.len() <= 65535 => {
            a.push_str(&b);
            Ok(Wide(x, a))
        }
        (Num(a), Num(b)) => Ok(Num(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "%REM" if b.is_zero() => return Err("division by zero".into()),
            "%REM" if a.is_integer() && b.is_integer() => {
                Number::from_integer(a.to_integer() % b.to_integer())
            }
            "%DIV" if b.is_zero() => return Err("division by zero".into()),
            "%DIV" if a.is_integer() && b.is_integer() => {
                Number::from_integer(a.to_integer() / b.to_integer())
            }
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
type Layouts = Map<String, Vec<(String, Kind, u32)>>;
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    VarSize(bool),
    File(String),
    NullRef(bool),
    CString {
        convert: bool,
        trim: bool,
    },
    Adjusted {
        exact: bool,
        constant: bool,
        trim: bool,
        right: bool,
    },
    Value,
    Const,
    Ref,
    Optional {
        constant: bool,
        omit: bool,
        nopass: bool,
    },
}
impl Mode {
    fn nopass(&self) -> bool {
        matches!(self, Self::Optional { nopass: true, .. })
    }
    fn constant(&self) -> bool {
        matches!(
            self,
            Self::Const
                | Self::VarSize(true)
                | Self::NullRef(true)
                | Self::Adjusted { constant: true, .. }
                | Self::Optional { constant: true, .. }
        )
    }
    fn reference(&self) -> bool {
        matches!(
            self,
            Self::Ref
                | Self::VarSize(_)
                | Self::NullRef(_)
                | Self::Optional {
                    constant: false,
                    ..
                }
        )
    }
}
#[derive(Clone, Debug)]
pub struct Parameter {
    pub name: String,
    pub kind: Kind,
    pub mode: Mode,
}
type Prototypes = Map<String, (Kind, String, Vec<Parameter>)>;
#[derive(Default)]
struct Frame {
    files: Row,
    receiver: Option<Value>,
    null_refs: std::collections::BTreeSet<String>,
    nulls: Map<String, records::NullIndicator>,
    defaults: Map<String, Value>,
    initial: Map<String, Value>,
    iterations: Map<usize, std::vec::IntoIter<Value>>,
    selections: Map<usize, Value>,
    invalid_decimal: std::collections::BTreeSet<String>,
    procedure: String,
    passed: usize,
    omitted: std::collections::BTreeSet<usize>,
    unit: usize,
    aliases: Map<String, records::Target>,
    prototypes: Prototypes,
    resume: usize,
    locals: Option<Fields>,
    constants: Vec<String>,
    sequences: Map<String, bool>,
}
struct Machine<'a> {
    nulls: Map<String, records::NullIndicator>,
    defaults: Map<String, Value>,
    sequences: Map<String, bool>,
    global_constants: std::collections::BTreeSet<String>,
    addresses: Row,
    invalid_packed: std::collections::BTreeSet<String>,
    hits: Option<&'a mut Map<usize, [u64; 2]>>,
    fixture: &'a Fixture,
    program: &'a Program,
    remaining: usize,
    expr_depth: usize,
    remainder: Option<Value>,
    profile: module::Profile,
    print_positions: Map<String, printer::Position>,
    pages: Map<String, usize>,
    feedback_cursor: Map<String, usize>,
    views: position::Views,
    terminal: screen::Terminal,
    db: files::Database,
    sql: sql::Cursors,
    layouts: &'a Layouts,
    prototypes: Prototypes,
    cursors: Map<String, usize>,
    eof: Map<String, bool>,
    found: Map<String, bool>,
    program_status: Option<usize>,
    io_error: bool,
    vars: Fields,
    iterations: Map<usize, std::vec::IntoIter<Value>>,
    globals_selected: Map<usize, Value>,
    initial: Map<String, Value>,
    reset_targets: std::collections::BTreeSet<&'a str>,
    tables: Map<String, (usize, usize)>,
    heap: heap::Heap,
    frames: Vec<Frame>,
    report: Report,
    bytes: usize,
}
fn indicator(k: &str) -> bool {
    matches!(
        k.as_bytes(),
        b"*INLR" | [b'*',b'I',b'N',b'K',b'A'..=b'N' | b'P'..=b'Y'] | [b'*', b'I', b'N', b'0'..=b'9', b'0'..=b'9']
    ) && k != "*IN00"
}
static OFF: (Kind, Value) = (Kind::Ind, Value::Flag(false));
impl Machine<'_> {
    #[inline]
    fn field(&self, k: &str) -> Res<&(Kind, Value)> {
        if let Some((index, _)) = self.tables.get(k) {
            return self.field(&format!("{k}({index})"));
        }
        if self.invalid_packed.contains(k)
            || self
                .frames
                .last()
                .is_some_and(|f| f.invalid_decimal.contains(k))
        {
            return Err(format!(
                "MCH1202 Decimal data error in {} reading {k}",
                self.frames.last().map_or("main", |f| f.procedure.as_str())
            ));
        }
        if self.views.incomplete.contains(k)
            && !self.frames.last().is_some_and(|f| {
                f.aliases.contains_key(k) || f.locals.as_ref().is_some_and(|l| l.contains_key(k))
            })
        {
            return Err("invalid ASCII decimal".into());
        }
        if let Some((ptr, _)) = self.program.shared.views.get(k) {
            let name = self
                .addresses
                .get(ptr)
                .ok_or_else(|| format!("unbound pointer {ptr}"))?;
            let target = self.vars.get(name).ok_or("missing pointer target")?;
            if self.vars.get(k).ok_or("missing based view")?.0 != target.0 {
                if let (Kind::Decimal(p, s), Kind::Packed(q, t)) = (&self.vars[k].0, &target.0)
                    && p == q
                    && s == t
                {
                    if self.invalid_packed.contains(name) {
                        return Ok(&self.vars[k]);
                    }
                    return Err(format!("MCH1202 Decimal data error reading {k}"));
                }
                return Err("incompatible based read".into());
            }
            if self.invalid_packed.contains(name) {
                return Err(format!("MCH1202 Decimal data error reading {k}"));
            }
            if self.views.incomplete.contains(name) {
                return Err("invalid ASCII decimal".into());
            }
            return Ok(target);
        }
        self.slot(k)
    }
    fn sql_alias<'k>(&self, k: &'k str) -> &'k str {
        match k {
            "SQLCOD" if self.vars.contains_key("SQLCODE") => "SQLCODE",
            "SQLSTT" if self.vars.contains_key("SQLSTATE") => "SQLSTATE",
            _ => k,
        }
    }
    #[inline]
    fn slot(&self, k: &str) -> Res<&(Kind, Value)> {
        if let Some((index, _)) = self.tables.get(k) {
            return self.slot(&format!("{k}({index})"));
        }
        let k = self.sql_alias(k);
        if let Some(target) = self.resolve(k) {
            return self.bound(&target);
        }
        if self
            .frames
            .last()
            .and_then(|f| f.locals.as_ref()?.get(k))
            .is_some_and(|(t, _)| *t == Kind::Void)
        {
            return Err(format!("unavailable parameter {k}"));
        }
        self.frames
            .last()
            .and_then(|f| f.locals.as_ref()?.get(k))
            .or_else(|| self.vars.get(k))
            .or_else(|| indicator(k).then_some(&OFF))
            .ok_or_else(|| format!("unknown field {k}"))
    }
    fn readonly(&self, k: &str) -> bool {
        if let Some(f) = self.frames.last() {
            if f.constants.iter().any(|name| name == k) {
                return true;
            }
            if f.locals.as_ref().is_some_and(|l| l.contains_key(k)) || f.aliases.contains_key(k) {
                return false;
            }
        }
        self.global_constants.contains(k)
    }
    #[inline]
    fn remember_initial(&mut self, k: &str, v: &Value) -> Res<()> {
        if self.reset_targets.contains(k) {
            self.charge(64 + v.render().len())?;
            self.frames
                .last_mut()
                .filter(|f| f.locals.is_some())
                .map(|f| &mut f.initial)
                .unwrap_or(&mut self.initial)
                .insert(k.to_owned(), v.clone());
        }
        Ok(())
    }
    fn assign(&mut self, k: &str, v: Value) -> Res<()> {
        if let Some((index, _)) = self.tables.get(k) {
            return self.assign(&format!("{k}({index})"), v);
        }
        if self.readonly(k) {
            return Err(format!("assignment to CONST {k}"));
        }
        let k = self.sql_alias(k);
        if let Some(target) = self.resolve(k) {
            return self.store_bound(&target, v);
        }
        if self.views.owner.contains_key(k)
            && !self
                .frames
                .last()
                .and_then(|f| f.locals.as_ref())
                .is_some_and(|v| v.contains_key(k))
        {
            return self.write_view(k, v);
        }
        if let Some((ptr, _)) = self.program.shared.views.get(k) {
            let name = self
                .addresses
                .get(ptr)
                .ok_or_else(|| format!("unbound pointer {ptr}"))?;
            let kind = self
                .vars
                .get(name)
                .ok_or("missing pointer target")?
                .0
                .clone();
            let src = self.vars.get(k).ok_or("missing based field")?.0.clone();
            let v = src.cast(v)?;
            if let Some(shape @ check::pointers::Shape::Binary(..)) =
                self.program.shared.shapes.get(k)
                && let Kind::Packed(p, s) = kind
            {
                let mut image = layout::encode(&kind, &self.vars[name].1)?;
                let raw = shape.encode(&v.render())?;
                if raw.len() > image.len() {
                    return Err("binary write beyond target".into());
                }
                image[..raw.len()].copy_from_slice(&raw);
                if let Ok(n) = layout::unpacked(&image, p, s) {
                    self.vars.get_mut(name).unwrap().1 = kind.cast(decimal(&n)?)?;
                    self.invalid_packed.remove(name);
                } else {
                    self.invalid_packed.insert(name.clone());
                }
            } else if kind == src {
                self.vars.get_mut(name).unwrap().1 = v;
                self.invalid_packed.remove(name);
            } else if let (Kind::Decimal(p, s), Kind::Packed(q, t)) = (&src, &kind)
                && p == q
                && s == t
                && *p >= 2
            {
                self.vars.get_mut(k).unwrap().1 = v;
                // The first EBCDIC zoned byte has a zone nibble F (or occupies the pad).
                // Never write past the target. Defer the invalid packed read to its consumer.
                self.invalid_packed.insert(name.clone());
            } else {
                return Err("unsupported based storage mismatch".into());
            }
            return Ok(());
        }
        if indicator(k) && !self.vars.contains_key(k) {
            self.vars.insert(k.to_owned(), OFF.clone());
        }
        let (t, dest) = self
            .frames
            .last_mut()
            .and_then(|f| f.locals.as_mut()?.get_mut(k))
            .or_else(|| self.vars.get_mut(k))
            .ok_or_else(|| format!("unknown field {k}"))?;
        *dest = t.cast(v)?;
        self.invalid_packed.remove(k);
        Ok(())
    }
    // Only borrow simple operands. Calls, indexed access and short-circuit
    // expressions must still go through eval, in source order, exactly once.
    #[inline]
    fn scalar(&self, e: &Expr) -> Option<Compact> {
        let value = match e {
            Expr::Lit(v) => v,
            Expr::Var(k) if !self.current_module().noopt.contains(k) => &self.field(k).ok()?.1,
            _ => return None,
        };
        match value {
            Value::Small(n) => Some(*n),
            _ => None,
        }
    }
    #[inline]
    fn simple_binary(&self, e: &Expr) -> Option<Value> {
        let Expr::Binary(op, l, r) = e else {
            return None;
        };
        if op == "/" && self.current_module().first("FLTDIV") == Some("*YES") {
            return None;
        }
        self.scalar(l)?.binary(op, self.scalar(r)?)
    }
    fn test(&mut self, e: &Expr) -> Res<bool> {
        if let Some(Value::Flag(v)) = self.simple_binary(e) {
            return Ok(v);
        }
        match self.eval(e)? {
            Value::Flag(x) => Ok(x),
            _ => Err("expected indicator".into()),
        }
    }
    fn eval(&mut self, e: &Expr) -> Res<Value> {
        if self.expr_depth >= 128 {
            return Err("expression depth limit".into());
        }
        self.expr_depth += 1;
        let result = self.evaluate(e);
        self.expr_depth -= 1;
        result
    }
    // Value normalization loses trailing zeros. Inspect the declared type
    // without re-evaluating an array index or a procedure argument.
    fn div_operand(&mut self, expr: &Expr) -> Res<Value> {
        let ty = match expr {
            Expr::Var(k) => Some(&self.slot(k)?.0),
            Expr::Apply(k, _) => self.slot(&format!("{k}(1)")).ok().map(|field| &field.0),
            _ => None,
        };
        if matches!(ty, Some(Kind::Packed(_, s) | Kind::Decimal(_, s)) if *s > 0)
            || matches!(expr, Expr::Dec(_, _, s) if *s > 0)
        {
            return Err("RNF0551: %DIV requires operands with zero decimal positions".into());
        }
        self.eval(expr)
    }
    fn evaluate(&mut self, e: &Expr) -> Res<Value> {
        match e {
            Expr::Size(k)
                if self.program.shared.views.contains_key(k)
                    || self
                        .frames
                        .last()
                        .is_some_and(|f| f.invalid_decimal.contains(k)) =>
            {
                let n = match self.program.shared.shapes.get(k) {
                    Some(check::pointers::Shape::Binary(p, _)) => {
                        if *p > 5 {
                            4
                        } else {
                            2
                        }
                    }
                    _ => self
                        .slot(k)?
                        .0
                        .storage_width()
                        .ok_or("unsupported based width")?,
                };
                decimal(&n.to_string())
            }
            Expr::Size(k) => decimal(&self.size(k)?.to_string()),
            Expr::Elem(k) => {
                if let Some((_, images)) = self.views.occurrences.get(k) {
                    return decimal(&images.len().to_string());
                }
                let mut n = 0;
                while n < 65535 && self.field(&format!("{k}({})", n + 1)).is_ok() {
                    self.tick()?;
                    n += 1
                }
                if n == 0 {
                    return Err(format!("expected array {k}"));
                }
                decimal(&n.to_string())
            }
            Expr::Fill(s) if matches!(s.as_str(), "*ZERO" | "*ZEROS") => {
                Ok(Value::Small(Compact::ZERO))
            }
            Expr::Fill(_) => Err("figurative constant requires a destination".into()),
            Expr::Address(k) => self.address(k),
            Expr::TemporalText(name, fmt) => {
                let (kind, value) = self.slot(name)?;
                let text = value.render();
                match (kind, fmt.as_str()) {
                    (Kind::Temporal(Temporal::IsoDate), "*ISO")
                    | (Kind::Temporal(Temporal::HmsTime), "*HMS") => Ok(Value::Text(text)),
                    (Kind::Temporal(Temporal::HmsTime), "*HMS0") => {
                        Ok(Value::Text(text.replace(':', "")))
                    }
                    (Kind::Temporal(Temporal::IsoDate), "*ISO0") => {
                        Ok(Value::Text(text.replace('-', "")))
                    }
                    _ => Err("unsupported temporal format for field".into()),
                }
            }
            Expr::AsText(e) => {
                let value = self.eval(e)?;
                // Numeric storage normalizes trailing zeros. %CHAR on a field
                // uses the declared scale and suppresses the leading zero.
                if let Expr::Var(k) = e.as_ref()
                    && let Kind::Packed(_, scale) | Kind::Decimal(_, scale) = self.slot(k)?.0
                    && scale > 0
                    && let Value::Num(n) = value.clone().promote()
                {
                    let mut text = format_num(&n, scale);
                    if text.starts_with("0.") {
                        text.remove(0);
                    } else if text.starts_with("-0.") {
                        text.remove(1);
                    }
                    return Ok(Value::Text(text));
                }
                if matches!(&value,Value::Wide(_,s) if !s.is_ascii()) {
                    return Err("character not representable in local ASCII".into());
                }
                Ok(Value::Text(value.render()))
            }
            Expr::Lookup(args) => self.lookup(args),
            Expr::Trim(e, both) => {
                let t = match self.eval(e)? {
                    Value::Wide(enc, s) => {
                        return Ok(Value::Wide(
                            enc,
                            if *both {
                                s.trim_matches(' ')
                            } else {
                                s.trim_end_matches(' ')
                            }
                            .into(),
                        ));
                    }
                    Value::Text(s) => s,
                    _ => return Err("expected text".into()),
                };
                Ok(Value::Text(
                    if *both {
                        t.trim_matches(' ')
                    } else {
                        t.trim_end_matches(' ')
                    }
                    .into(),
                ))
            }
            Expr::Substring(args) | Expr::NaturalSubstring(args) => {
                let source = self.eval(&args[0])?;
                let start = functions::positive(self.eval(&args[1])?)? - 1;
                if let Value::Wide(enc, text) = source {
                    let standard = enc == Encoding::Utf16 && matches!(e, Expr::Substring(_));
                    let n = if standard {
                        text.encode_utf16().count()
                    } else {
                        text.chars().count()
                    };
                    let len = if args.len() == 2 {
                        n.saturating_sub(start)
                    } else {
                        functions::positive(self.eval(&args[2])?)?
                    };
                    if start >= n || len > n - start {
                        return Err(functions::SUBSTRING_BOUNDS.into());
                    }
                    let data = if standard {
                        let units: Vec<_> = text.encode_utf16().skip(start).take(len).collect();
                        String::from_utf16(&units).map_err(|_| "substring splits surrogate pair")?
                    } else {
                        text.chars().skip(start).take(len).collect()
                    };
                    return Ok(Value::Wide(enc, data));
                }
                let t = source.bytes()?;
                let end = if args.len() == 2 {
                    t.len()
                } else {
                    start
                        .checked_add(functions::positive(self.eval(&args[2])?)?)
                        .ok_or(functions::SUBSTRING_BOUNDS)?
                };
                Ok(Value::image(
                    t.get(start..end).ok_or(functions::SUBSTRING_BOUNDS)?.into(),
                ))
            }
            Expr::Found(file) => Ok(Value::Flag(
                self.found
                    .get(self.disk_name(file.as_deref().unwrap_or("")))
                    .copied()
                    .unwrap_or(false),
            )),
            Expr::IoError => Ok(Value::Flag(self.io_error)),
            Expr::Apply(k, args) if k == "%INARRAY" => {
                let value = self.eval(&args[0])?;
                for item in self.collection(&args[1])? {
                    if matches!(binary("=", value.clone(), item)?, Value::Flag(true)) {
                        return Ok(Value::Flag(true));
                    }
                }
                Ok(Value::Flag(false))
            }
            Expr::Selected(key) => self
                .frames
                .last()
                .map(|f| &f.selections)
                .unwrap_or(&self.globals_selected)
                .get(key)
                .cloned()
                .ok_or("missing SELECT value".into()),
            Expr::Apply(k, args) if matches!(k.as_str(), "%LIST" | "%RANGE") => {
                let value = self.eval(&args[0])?;
                if k == "%RANGE" {
                    let low = self.eval(&args[1])?;
                    let high = self.eval(&args[2])?;
                    return Ok(Value::Flag(
                        matches!(binary(">=", value.clone(), low)?, Value::Flag(true))
                            && matches!(binary("<=", value, high)?, Value::Flag(true)),
                    ));
                }
                for item in &args[1..] {
                    if matches!(
                        binary("=", value.clone(), self.eval(item)?)?,
                        Value::Flag(true)
                    ) {
                        return Ok(Value::Flag(true));
                    }
                }
                Ok(Value::Flag(false))
            }
            Expr::Apply(k, args) => self.apply(k, args),
            Expr::Dec(e, p, s) => {
                let v = match self.eval(e)? {
                    Value::Text(text) => {
                        let trimmed = text.trim_matches(' ');
                        if trimmed.starts_with("+-") {
                            return Err("invalid decimal".into());
                        }
                        decimal(trimmed.strip_prefix('+').unwrap_or(trimmed))?
                    }
                    v => v,
                };
                Kind::Decimal(*p, *s).cast(v)
            }
            Expr::Xlate(args) => self.xlate(args),
            Expr::Check(args) => self.check(args),
            Expr::TestNumeric(operand) => {
                let Value::Text(text) = self.eval(operand)? else {
                    return Err("TESTN requires character data".into());
                };
                // In the lab character mapping the final zoned digit can carry
                // an overpunched sign. C0 and D0 represent signed zero.
                let valid = text.as_bytes().split_last().is_some_and(|(&last, rest)| {
                    rest.iter().all(u8::is_ascii_digit)
                        && matches!(last, b'0'..=b'9' | b'A'..=b'R' | b'{' | b'}')
                });
                Ok(Value::Flag(valid))
            }
            Expr::Subdt(e, unit) => functions::subdt(&self.eval(e)?.render(), unit),
            Expr::Equal(k) => Ok(Value::Flag(
                self.db
                    .equal
                    .get(self.disk_name(k))
                    .copied()
                    .unwrap_or(false),
            )),
            Expr::Eof(k) => {
                Ok(Value::Flag(*self.eof.get(self.disk_name(k)).ok_or_else(
                    || format!("READ required before %EOF({k})"),
                )?))
            }
            Expr::IsoDate(x) => functions::numeric_iso(self.eval(x)?),
            Expr::DiffYears(a, b) => functions::diff_years(self.eval(a)?, self.eval(b)?),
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
            Expr::Var(k)
                if self.program.shared.views.contains_key(k)
                    && matches!(
                        self.program.shared.shapes.get(k),
                        Some(check::pointers::Shape::Temporal(..))
                    ) =>
            {
                self.temporal_value(k)
            }
            Expr::Var(k) if matches!(self.field(k)?.0, Kind::Record(_)) => {
                Ok(Value::image(self.pack(k)?))
            }
            Expr::Var(k) => Ok(self.field(k)?.1.clone()),
            Expr::Binary(op, l, r) if op == "AND" => {
                Ok(Value::Flag(self.test(l)? && self.test(r)?))
            }
            Expr::Binary(op, l, r) if op == "OR" => Ok(Value::Flag(self.test(l)? || self.test(r)?)),
            Expr::Binary(op, l, r) if op == "%DIV" => {
                binary(op, self.div_operand(l)?, self.div_operand(r)?)
            }
            Expr::Binary(op, l, r) => {
                let a = self.eval(l)?;
                let b = self.eval(r)?;
                self.module_binary(op, l, r, a, b)
            }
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
        if p.modules[self.frames.last().map_or(0, |f| f.unit)].first("PRFDTA") == Some("*COL") {
            self.profile.steps += 1;
        }
        match &p.body[pc].op {
            ExitProgram => {
                self.frames.clear();
                return Ok(p.body.len());
            }
            Branch(_, target) => return Ok(*target),
            Label(_) => (),
            Legacy(op, args) => self.legacy(op, args)?,
            Occurrences(k, count) => self.create_occurrences(k, *count)?,
            ChooseOccurrence(k, e) => {
                let value = self.eval(e)?;
                let idx = functions::positive(value).map_err(|_| "occurrence out of bounds")?;
                self.select_occurrence(k, idx)?
            }
            Positioned(name, len, fields) => {
                self.positioned(name, *len, fields, None)?;
                if self.current_module().psds.as_ref() == Some(name) {
                    self.init_status(fields)?
                }
            }
            Declare(k, Kind::Record(layout), None) => {
                self.declare_record(k, &Kind::Record(self.layout_name(layout)), 0)?
            }
            Clear(k) => self.reset(k, None)?,
            Iter(to) => return Ok(*to),
            Procedure(k, args) => {
                self.apply(k, args)?;
            }
            Correspond(dest, src) => self.correspond(dest, src)?,
            LayoutOnlyIo(op) => {
                return Err(format!("unsupported execution of {op} on layout-only file"));
            }
            ClockInit(k, t, job) => {
                let v = self.clock_value(k, *job)?;
                self.remember_initial(k, &v)?;
                self.declare(k.clone(), t, v)?;
            }
            SetClock(k) => {
                let v = self.temporal_value(k)?;
                self.assign(k, v)?;
            }
            BindData(k, target) => {
                if !self.vars.contains_key(target) || p.shared.views.contains_key(target) {
                    return Err(format!("invalid global pointer target {target}"));
                }
                self.addresses.insert(k.clone(), target.clone());
            }
            Set(k, Expr::Var(src))
                if matches!(self.slot(k)?.0, Kind::Record(_))
                    && matches!(self.field(src)?.0, Kind::Record(_)) =>
            {
                self.reset(k, Some(src))?
            }
            Like(k, src, init) => {
                let mut t = self.like_kind(src)?;
                if p.shared.views.get(k).is_some_and(|(_, packed)| *packed) {
                    t = match t {
                        Kind::Packed(n, s) | Kind::Decimal(n, s) => Kind::Packed(n, s),
                        _ => return Err("expected numeric packed projection".into()),
                    };
                }
                let v = if let Some(e) = init {
                    t.cast(self.for_target(&t, e)?)?
                } else {
                    t.init()
                };
                self.remember_initial(k, &v)?;
                self.declare(k.clone(), &t, v)?
            }
            ResultField(k, t) => {
                // RPG III result columns can repeat an external field definition.
                if self.db.unqualified_fields.contains_key(k) || self.terminal.declared.contains(k)
                {
                    if !self.field(k)?.0.same_value_type(t) {
                        return Err(format!("incompatible result field {k}"));
                    }
                } else {
                    if self.reset_targets.contains(k.as_str()) {
                        self.initial.insert(k.clone(), t.init());
                    }
                    self.declare(k.clone(), t, t.init())?;
                }
            }
            Constant(k, t, v) => {
                self.declare(k.clone(), t, t.cast(v.clone())?)?;
                if let Some(f) = self.frames.last_mut().filter(|f| f.locals.is_some()) {
                    f.constants.push(k.clone())
                } else {
                    self.global_constants.insert(k.clone());
                }
            }
            Static(k, t, e) => self.bind_static(pc, k, t, e.as_ref())?,
            SetNull(k, e) => {
                let value = self.test(e)?;
                self.null_flag(k, Some(value))?;
            }
            Nullable(k, t, e, _) | EnumField(k, t, e, _) | Declare(k, t, e) => {
                let mut default = None;
                match &p.body[pc].op {
                    Nullable(_, _, _, id) => self.bind_null(k, id.as_deref())?,
                    EnumField(_, _, _, d) => {
                        self.charge(64 + d.render().len())?;
                        self.frames
                            .last_mut()
                            .filter(|f| f.locals.is_some())
                            .map(|f| &mut f.defaults)
                            .unwrap_or(&mut self.defaults)
                            .insert(k.clone(), d.clone());
                        default = Some(d.clone());
                    }
                    _ => (),
                }
                let v = if let Some(e) = e {
                    t.cast(self.for_target(t, e)?)?
                } else {
                    default.unwrap_or_else(|| t.init())
                };
                self.remember_initial(k, &v)?;
                self.declare(k.clone(), t, v)?
            }
            Entry(key) => {
                let name = key
                    .as_ref()
                    .or(self.fixture.entry.as_ref())
                    .ok_or("module requires entry")?
                    .to_ascii_uppercase();
                let Some(&(start, true)) = p.routines.get(&name) else {
                    return Err(format!("unknown entry {name}"));
                };
                if p.exits.contains_key(&start)
                    || matches!(p.body[start].op, Signature(..))
                    || p.modules[0].first("ENBPFRCOL").is_some()
                    || p.modules[0].serialized.contains_key(&name)
                {
                    self.apply(&name, &[])?;
                    return Ok(p.body.len());
                }
                self.frames.push(Frame {
                    procedure: name,
                    resume: p.body.len(),
                    locals: Some(Map::new()),
                    ..Frame::default()
                });
                return Ok(start);
            }
            RightAdjust(k, e) => {
                if !matches!(self.field(k)?.0, Kind::Char(_)) {
                    return Err("EVALR requires fixed CHAR".into());
                }
                let src = self.eval(e)?.bytes()?;
                self.move_bytes(k, &src, false, true)?
            }
            MoveLeft(k, e) => {
                let src = self.eval(e)?.bytes()?;
                self.move_bytes(k, &src, true, false)?
            }
            Move(k, e) => {
                let source = self.eval(e)?;
                if matches!(self.field(k)?.0, Kind::Char(_)) {
                    self.move_bytes(k, &source.bytes()?, false, false)?;
                } else {
                    let v = match (&self.field(k)?.1.clone().promote(), source.promote()) {
                        (Value::Num(a), Value::Num(b)) if a.is_zero() && b.is_integer() => {
                            Value::Num(b)
                        }
                        _ => return Err("unsupported MOVE operands".into()),
                    };
                    self.assign(k, v)?
                }
            }
            Leave(to) => return Ok(*to),
            OnException(_, to) => {
                self.hit(pc, false);
                if let Op::OnError(end) = p.body[*to - 1].op {
                    return Ok(end);
                }
                return Ok(*to);
            }
            OnError(to) => {
                self.hit(pc, false);
                return Ok(*to);
            }
            Monitor(_) | EndMon => (),
            Sort(k) => self.sort_array(k)?,
            DataArray(k, values, order) => {
                if let Some(desc) = order {
                    self.sequences.insert(k.clone(), *desc);
                }
                if k.starts_with("TAB") {
                    self.tables.insert(k.clone(), (1, values.len()));
                }
                for (i, value) in values.iter().enumerate() {
                    self.tick()?;
                    self.declare(
                        format!("{k}({})", i + 1),
                        &Kind::Char(value.len()),
                        Value::Text(value.clone()),
                    )?;
                }
            }
            Array(k, t, n) | OrderedArray(k, t, n, _) => {
                if k.starts_with("TAB") && self.frames.is_empty() {
                    self.tables.insert(k.clone(), (1, *n as usize));
                }
                if let OrderedArray(_, _, _, desc) = &p.body[pc].op {
                    if let Some(f) = self.frames.last_mut().filter(|f| f.locals.is_some()) {
                        f.sequences.insert(k.clone(), *desc);
                    } else {
                        self.sequences.insert(k.clone(), *desc);
                    }
                }
                for index in 1..=*n {
                    self.declare(format!("{k}({index})"), t, t.init())?;
                }
                if self.frames.is_empty() {
                    self.load_array_file(k)?
                }
            }
            Substring(k, parts) => {
                if matches!(
                    self.slot(k)?.0,
                    Kind::Packed(..)
                        | Kind::Decimal(..)
                        | Kind::Int
                        | Kind::Int5
                        | Kind::Int3
                        | Kind::BinaryDecimal(..)
                        | Kind::Float(_)
                        | Kind::Int20
                        | Kind::Unsigned(_)
                ) {
                    return Err("RNF0361: %SUBST cannot write to a numeric field".into());
                }
                let [start, len, rhs] = parts.as_ref();
                let pos = functions::positive(self.eval(start)?)? - 1;
                let count = functions::positive(self.eval(len)?)?;
                let end = pos.checked_add(count).ok_or(functions::SUBSTRING_BOUNDS)?;
                let mut replacement = self.eval(rhs)?.bytes()?;
                let record = matches!(self.field(k)?.0, Kind::Record(_));
                let mut text = if record {
                    self.pack(k)?
                } else {
                    self.field(k)?.1.bytes()?
                };
                if end > text.len() {
                    return Err(functions::SUBSTRING_BOUNDS.into());
                }
                replacement.resize(count, b' ');
                text[pos..end].copy_from_slice(&replacement);
                if record {
                    self.unpack(k, &text)?
                } else {
                    self.assign(k, Value::image(text))?
                }
            }
            SetIndex(k, index, e) => {
                let key = self.element(k, index)?;
                let v = self.eval(e)?;
                self.assign(&key, v)?
            }
            Prototype(name, t, ptr, params) => {
                if let Some(sym) = ptr.strip_prefix("SYM:")
                    && p.routines.contains_key(sym)
                {
                    if !p.exports.contains(sym) {
                        return Err(format!("procedure requires EXPORT: {sym}"));
                    }
                    self.validate_signature(sym, t, params)?
                }
                let map = self
                    .frames
                    .last_mut()
                    .map_or(&mut self.prototypes, |f| &mut f.prototypes);
                if map
                    .insert(name.clone(), (t.clone(), ptr.clone(), params.clone()))
                    .is_some()
                {
                    return Err("duplicate prototype".into());
                }
            }
            Signature(..) | Result(_) => return Err("expected value invocation".into()),
            Set(k, e) if matches!(self.slot(k)?.0, Kind::Record(_)) => {
                let text = self.eval(e)?.bytes()?;
                self.unpack(k, &text)?
            }
            Set(k, e @ Expr::Fill(_)) => {
                let t = self.slot(k)?.0.clone();
                let v = self.for_target(&t, e)?;
                self.assign(k, v)?
            }
            Set(k, e) => {
                let v = if let Some(value) = self.simple_binary(e) {
                    value
                } else {
                    self.eval(e)?
                };
                self.assign(k, v)?
            }
            RoutedMessage(kind, args) => {
                let Value::Text(text) = self.eval(&args.0)? else {
                    return Err("SND-MSG requires text".into());
                };
                let target = self.message_target(&args.1, args.2.as_ref())?;
                self.charge(text.len() + target.len() + 80)?;
                self.report.effects.push(Effect::RoutedMessage {
                    kind: kind.clone(),
                    target,
                    text,
                });
                if kind == "*ESCAPE" {
                    return Err("CPF9898 escape message".into());
                }
            }
            Message(escape, e) => {
                let Value::Text(text) = self.eval(e)? else {
                    return Err("SND-MSG requires text".into());
                };
                self.charge(text.len() + 64)?;
                self.report.effects.push(Effect::Message {
                    escape: *escape,
                    text,
                });
                if *escape {
                    return Err("CPF9898 escape message".into());
                }
            }
            Printer(device) => self.first_page(&device.name)?,
            ArrayDevice(_) | PrintCard(_) => (),
            Except(group) => self.print_group(group)?,
            Dump(enabled) => {
                if *enabled {
                    let mut fields = Row::new();
                    self.charge(64)?;
                    for key in &self.fixture.observe {
                        self.tick()?;
                        let value = self.field(&key.to_uppercase())?.1.render();
                        self.charge(key.len() + value.len() + 64)?;
                        fields.insert(key.clone(), value);
                    }
                    self.report.effects.push(Effect::Dump(fields));
                }
            }
            Display(e) => {
                let s = self.eval(e)?.render();
                self.charge(s.len())?;
                self.report.effects.push(Effect::Display(s))
            }
            For(k, init, limit, _, down, to) => {
                let start = self.eval(init)?;
                self.assign(k, start)?;
                let enter = self.in_range(k, limit, *down)?;
                if !self.hit(pc, enter) {
                    return Ok(*to);
                }
            }
            ForEach(item, expr, to) => {
                let mut values = self.collection(expr)?.into_iter();
                let first = values.next();
                self.frames
                    .last_mut()
                    .map(|f| &mut f.iterations)
                    .unwrap_or(&mut self.iterations)
                    .insert(pc, values);
                self.hit(pc, first.is_some());
                if let Some(v) = first {
                    self.assign(item, v)?
                } else {
                    return Ok(*to);
                }
            }
            EndFor(start) if matches!(p.body[*start].op, ForEach(..)) => {
                let ForEach(item, ..) = &p.body[*start].op else {
                    unreachable!()
                };
                let val = self
                    .frames
                    .last_mut()
                    .map(|f| &mut f.iterations)
                    .unwrap_or(&mut self.iterations)
                    .get_mut(start)
                    .ok_or("inactive FOR-EACH")?
                    .next();
                self.hit(*start, val.is_some());
                if let Some(v) = val {
                    self.assign(item, v)?;
                    return Ok(start + 1);
                }
            }
            EndFor(start) => {
                let For(k, _, limit, step, down, _) = &p.body[*start].op else {
                    unreachable!()
                };
                let delta = self.eval(step)?;
                if !matches!(
                    binary(">", delta.clone(), Value::Small(Compact::ZERO))?,
                    Value::Flag(true)
                ) {
                    return Err("FOR step must be positive".into());
                }
                let v = binary(
                    if *down { "-" } else { "+" },
                    self.field(k)?.1.clone(),
                    delta,
                )?;
                self.assign(k, v)?;
                let enter = self.in_range(k, limit, *down)?;
                if self.hit(*start, enter) {
                    return Ok(start + 1);
                }
            }
            If(e, to) | While(e, to) => {
                let pass = self.test(e)?;
                if !self.hit(pc, pass) {
                    return Ok(*to);
                }
            }
            Else(to) | Begin(_, _, to) => return Ok(*to),
            FixedEnd(_) => return Err("unlinked fixed terminator".into()),
            EndDo(to) => match &p.body[*to].op {
                Until(e) => {
                    let done = self.test(e)?;
                    if !self.hit(*to, done) {
                        return Ok(*to);
                    }
                }
                _ => return Ok(*to),
            },
            OnExit(_) => return Err("ON-EXIT outside procedure".into()),
            Device(file, expr, acquire) => self.device(file, expr, *acquire)?,
            Sax(proc, comm, input) => self.sax(proc, comm, input)?,
            Document(format, record, document) => self.document(record, document, format)?,
            Post(file) => self.post(file)?,
            Workstation(k, lists, _) => self.open_station(k, lists)?,
            Exfmt(k) => self.display_format(k, true)?,
            Delete(k) => self.release_record(k, true)?,
            Unlock(k) if self.db.areas.contains_key(k) => self.data_io("UNLOCK", k, false)?,
            Unlock(k) => self.release_record(k, false)?,
            ReadChanged(k) => self.fetch_subfile(k, None)?,
            PrintBuffer(k, ds) => self.print_buffer(k, ds)?,
            Write(k) if self.terminal.contains(k) => self.display_format(k, false)?,
            Update(k, cols) if self.terminal.list(k) => {
                if !cols.is_empty() {
                    return Err("partial subfile update unsupported".into());
                }
                self.store_subfile(k, true)?
            }
            Chain(key, k, false) if self.terminal.list(k) => {
                let n = self
                    .eval(key)?
                    .render()
                    .parse()
                    .map_err(|_| "invalid subfile key")?;
                self.fetch_subfile(k, Some(n))?
            }
            Assert {
                condition,
                expected,
                message,
                warn,
            } => {
                let pass = self.test(condition)? == *expected;
                if !self.hit(pc, pass) {
                    let mut msg = String::from("00461 assertion failed");
                    if let Some(e) = message {
                        let Value::Text(text) = self.eval(e)? else {
                            return Err("expected assertion message text".into());
                        };
                        msg.push_str(": ");
                        msg.push_str(&text)
                    }
                    if !warn {
                        return Err(msg);
                    }
                    self.charge(msg.len() + 64)?;
                    self.report.diagnostic(&msg)
                }
            }
            Selector(key, expr) => {
                let v = self.eval(expr)?;
                self.frames
                    .last_mut()
                    .map(|f| &mut f.selections)
                    .unwrap_or(&mut self.globals_selected)
                    .insert(*key, v);
            }
            Enroll(k) => self.enroll(k)?,
            Transaction(commit) => self.transaction(*commit)?,
            Area(name, key) => {
                if !self.frames.is_empty() {
                    return Err("expected global data area".into());
                }
                self.db.areas.insert(name.clone(), key.clone());
            }
            DataIo(op, k, lock) => self.data_io(op, k, *lock)?,
            StoreString(args, rhs) => self.store_string(args, rhs)?,
            Release(k, null) => self.release_heap(k, *null)?,
            TestDate(k) => {
                self.io_error = match &self.field(k)?.1 {
                    Value::Text(text) => functions::components(text.trim_end_matches(' ')).is_err(),
                    n @ (Value::Small(_) | Value::Num(_)) => {
                        functions::numeric_iso(n.clone()).is_err()
                    }
                    _ => return Err("expected ISO date field".into()),
                };
                self.program_status = Some(if self.io_error { 112 } else { 0 });
            }
            Restore(k) => {
                let local = self.frames.last().filter(|f| {
                    f.locals.as_ref().is_some_and(|l| l.contains_key(k))
                        || f.aliases.contains_key(k)
                });
                let v = local
                    .map(|f| &f.initial)
                    .unwrap_or(&self.initial)
                    .get(k)
                    .ok_or("RESET requires an initialized standalone field")?
                    .clone();
                self.assign(k, v)?
            }
            InitiallyClosed(k) => {
                self.db.closed.insert(k.clone());
            }
            FileState(k, open) => self.change_file_state(k, *open)?,
            File(spec) => self.open_file(spec, false)?,
            QualifiedFile(spec) => self.open_file(spec, true)?,
            Receive(a, k) if p.modules[0].rawfiles.contains_key(&a.file) => self.read_raw(a, k)?,
            Receive(a, k) => self.access_into(a, Some(k))?,
            LikeRecord(name, _, template) => {
                if !template {
                    self.declare_record(name, &Kind::Record(self.layout_name(name)), 0)?
                }
            }
            ExternalDs(name, id, qualified, template) => {
                let layout = self.layout_name(name);
                if !template {
                    if self.db.backing.contains(name) {
                        let mut len = 0;
                        let mut fields = vec![];
                        for (key, ty, _) in &self.layouts[&layout] {
                            fields.push((key.clone(), ty.clone(), len + 1));
                            len += ty
                                .storage_width()
                                .ok_or("unsupported external RPG III type")?;
                        }
                        self.positioned(name, len, &fields, Some(id))?;
                    } else if *qualified {
                        self.declare_record(name, &Kind::Record(layout), 0)?
                    } else {
                        for (k, t, _) in &self.layouts[&layout] {
                            self.declare(k.clone(), t, t.init())?
                        }
                    }
                }
            }
            Access(a) => self.access(a)?,
            Sql(s) => self.sql_step(pc, s)?,
            ExternalCall(k, args) => {
                self.by_ref(k, args, None, &Kind::Void)?;
            }
            Chain(key, file, handle) if self.db.files.contains_key(self.disk_name(file)) => self
                .access(&files::Access {
                    op: "CHAIN".into(),
                    file: file.clone(),
                    keys: vec![key.clone()],
                    special: None,
                    handle: *handle,
                    no_lock: false,
                })?,
            Chain(key, file, handle) => {
                let value = self.eval(key)?.render();
                self.chain(file, value.trim_end_matches(' '), *handle)?
            }
            UpdateHandled(file, cols) => self.update(file, cols, true)?,
            Update(file, cols) => self.update(file, cols, false)?,
            LeaveSr => {
                if self.frames.last().is_none_or(|f| f.locals.is_some()) {
                    return Err("LEAVESR outside subroutine".into());
                }
                return Ok(self.frames.pop().unwrap().resume);
            }
            Read(k) if self.db.files.contains_key(self.disk_name(k)) => {
                self.access(&files::Access::read(k))?
            }
            Read(k) if self.fixture.workstations.contains_key(k) => self.read_panel(k)?,
            Read(k) if p.modules[0].rawfiles.contains_key(k) => {
                return Err("device requires receiver".into());
            }
            Read(k) => self.read(k)?,
            Write(k) => self.write(k)?,
            Invoke(k, true, args)
                if self.private_symbol(k).is_some()
                    || p.owners.contains_key(k)
                    || p.routines.get(k).is_some_and(|&(start, is_proc)| {
                        is_proc
                            && (p.exits.contains_key(&start)
                                || p.modules[0].serialized.contains_key(k)
                                || p.modules[0].first("ENBPFRCOL").is_some()
                                || matches!(p.body[start].op, Signature(..)))
                    })
                    || self.current_module().calls.groups.contains_key(k)
                    || self.prototypes.contains_key(k)
                    || self
                        .frames
                        .last()
                        .is_some_and(|frame| frame.prototypes.contains_key(k)) =>
            {
                self.apply(k, args)?;
            }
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
                    procedure: k.clone(),
                    resume: next,
                    locals: proc.then(Map::new),
                    ..Frame::default()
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
            Until(..) | EndIf => (),
        }
        self.after_io(&p.body[pc].op)?;
        Ok(next)
    }
}
impl Program {
    fn handler(&self, pc: usize, error: &str) -> Option<(usize, usize)> {
        if !error.starts_with("00461 assertion failed")
            && !error.starts_with("permission denied ")
            && !matches!(
                error,
                "no updatable record"
                    | "division by zero"
                    | "CPF9898 escape message"
                    | "occurrence out of bounds"
                    | "unsigned overflow"
                    | "decimal overflow"
                    | functions::INVALID_DATE
                    | functions::SUBSTRING_BOUNDS
                    | "invalid decimal"
                    | "invalid packed sign"
                    | "invalid packed digit"
                    | "invalid packed padding"
                    | "array index out of bounds"
            )
        {
            return None;
        }
        self.body[..pc].iter().rev().find_map(|s| match s.op {
            Op::Monitor(handler) if pc < handler - 1 => {
                if let Op::OnException(ids, next) = &self.body[handler - 1].op {
                    let id = match error {
                        "CPF9898 escape message" => "CPF9898",
                        functions::SUBSTRING_BOUNDS => "RNX0100",
                        functions::INVALID_DATE => "RNX0112",
                        _ => "",
                    };
                    if !ids.iter().any(|s| s == id) {
                        return matches!(self.body[next - 1].op, Op::OnError(_))
                            .then_some((*next, handler - 1));
                    }
                }
                Some((handler, handler - 1))
            }
            _ => None,
        })
    }
    pub fn statements(&self) -> &[Statement] {
        &self.body
    }
    pub fn run(&self, fixture: &Fixture) -> Report {
        self.run_with_limit(fixture, 100_000)
    }
    pub fn run_with_limit(&self, fixture: &Fixture, limit: usize) -> Report {
        self.evaluate(fixture, limit, None)
    }
    fn evaluate(
        &self,
        fixture: &Fixture,
        limit: usize,
        hits: Option<&mut Map<usize, [u64; 2]>>,
    ) -> Report {
        if self.routines.values().any(|(_, proc)| *proc) {
            return std::thread::scope(|scope| {
                let worker = std::thread::Builder::new()
                    .stack_size(16 * 1024 * 1024)
                    .spawn_scoped(scope, || self.execute(fixture, limit, hits));
                match worker {
                    Ok(handle) => handle
                        .join()
                        .unwrap_or_else(|e| std::panic::resume_unwind(e)),
                    Err(e) => Report {
                        error: Some(format!("procedure stack: {e}")),
                        ..Default::default()
                    },
                }
            });
        }
        self.execute(fixture, limit, hits)
    }
    fn execute(
        &self,
        fixture: &Fixture,
        limit: usize,
        hits: Option<&mut Map<usize, [u64; 2]>>,
    ) -> Report {
        let _gate = self.root_lock();
        let (db, layouts) = match files::prepare(self, fixture) {
            Ok(v) => v,
            Err(e) => {
                return Report {
                    error: Some(e),
                    ..Default::default()
                };
            }
        };
        let mut m = Machine {
            sequences: Map::new(),
            global_constants: Default::default(),
            nulls: Default::default(),
            defaults: Default::default(),
            addresses: Default::default(),
            invalid_packed: Default::default(),
            hits,
            db,
            remainder: None,
            profile: Default::default(),
            print_positions: Map::new(),
            pages: Map::new(),
            feedback_cursor: Map::new(),
            views: Default::default(),
            terminal: Default::default(),
            layouts: &layouts,
            sql: Default::default(),
            fixture,
            program: self,
            remaining: limit,
            expr_depth: 0,
            prototypes: Map::new(),
            cursors: Map::new(),
            eof: Map::new(),
            found: Map::new(),
            program_status: Some(0),
            io_error: false,
            vars: Map::new(),
            iterations: Map::new(),
            globals_selected: Map::new(),
            initial: Map::new(),
            reset_targets: self
                .body
                .iter()
                .filter_map(|s| {
                    if let Op::Restore(k) = &s.op {
                        Some(k.as_str())
                    } else {
                        None
                    }
                })
                .collect(),
            tables: Map::new(),
            heap: Default::default(),
            frames: vec![],
            report: Report::default(),
            bytes: 0,
        };
        if let Err(e) = self.public_access(fixture).and_then(|_| m.global_fields()) {
            m.report.error = Some(e);
            return m.report;
        }
        let mut pc = 0;
        loop {
            if pc >= self.body.len() {
                break;
            }
            let result = m.tick().and_then(|_| m.step(self, pc));
            match result {
                Ok(n) => pc = n,
                Err(e) => {
                    if let Some(to) = m.catch(pc, &e) {
                        m.report.line = None;
                        pc = to;
                        continue;
                    }
                    if let Some(to) = m.file_exception(pc, &e) {
                        pc = to;
                        continue;
                    }
                    m.report.line.get_or_insert(self.body[pc].line);
                    m.report.error = Some(e);
                    break;
                }
            }
        }
        if m.report.error.is_none() {
            m.report.error = m
                .terminal
                .finish(fixture)
                .and_then(|_| m.finish_feedback())
                .and_then(|_| m.flush_array_files())
                .err();
        }
        // Observe global storage, even if an exception left a procedure active.
        // Use the normal read path so BASED fields and invalid decimals cannot
        // silently report a stale value from the declaration.
        m.frames.clear();
        for key in &fixture.observe {
            let upper = key.to_ascii_uppercase();
            if upper == "*MODULE.ACTGRP" {
                let module = &self.modules[0];
                let group = if module.first("DFTACTGRP") == Some("*YES") {
                    "*DFTACTGRP"
                } else {
                    match module.first("ACTGRP").unwrap_or("*CALLER") {
                        "*CALLER" => fixture
                            .context
                            .get("ACTGRP")
                            .map(String::as_str)
                            .unwrap_or("*CALLER"),
                        v => v,
                    }
                };
                m.report.observed.insert(key.clone(), group.into());
                continue;
            }
            if matches!(upper.as_str(), "*MODULE.COPYRIGHT" | "*MODULE.TEXT") {
                let value = self.modules[0]
                    .attributes
                    .get(&upper[8..])
                    .map(|v| v.join("\n"))
                    .unwrap_or_default();
                m.report.observed.insert(key.clone(), value);
                continue;
            }
            let metric = match upper.as_str() {
                "*HEAP.TERASPACE" => Some(m.heap.teraspace),
                "*HEAP.SNGLVL" => Some(m.heap.single),
                "*PROFILE.STEPS" => Some(m.profile.steps),
                "*PROFILE.PROCEDURES" => Some(m.profile.procedures),
                "*PROFILE.EXTERNAL" => Some(m.profile.external),
                "*PROFILE.ENTRY" => Some(usize::from(self.modules[0].first("ENBPFRCOL").is_some())),
                _ => None,
            };
            if let Some(n) = metric {
                m.report.observed.insert(key.clone(), n.to_string());
                continue;
            }
            let k = key.to_ascii_uppercase();
            match m.field(&k) {
                Ok((_, v)) => {
                    let rendered = v.render();
                    m.report.observed.insert(key.clone(), rendered);
                }
                Err(err) if m.report.error.is_none() => {
                    m.report.error = Some(if err == format!("unknown field {k}") {
                        format!("unknown observation {key}")
                    } else {
                        err
                    });
                }
                Err(_) => {}
            }
        }
        m.report
    }
}
mod calendar;
mod functions;
mod scalar;
mod source;
pub use source::{link_modules, parse_with_members};

#[cfg(test)]
mod properties;
