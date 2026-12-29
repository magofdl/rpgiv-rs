//! Per-program counters. Only the instrumentation survives between runs.
use super::*;

#[derive(Serialize)]
pub struct Branch {
    pub statement: usize,
    pub line: usize,
    pub kind: &'static str,
    pub true_hits: u64,
    pub false_hits: u64,
}
#[derive(Serialize)]
pub struct BranchReport {
    pub covered: usize,
    pub total: usize,
    pub percent: Option<f64>,
    pub branches: Vec<Branch>,
}
pub struct Coverage<'p> {
    program: &'p Program,
    hits: Map<usize, [u64; 2]>,
}
impl Program {
    pub fn coverage(&self) -> Coverage<'_> {
        Coverage {
            program: self,
            hits: Map::new(),
        }
    }
}
impl Coverage<'_> {
    pub fn run(&mut self, f: &Fixture) -> Report {
        self.run_with_limit(f, 100_000)
    }
    pub fn run_with_limit(&mut self, f: &Fixture, limit: usize) -> Report {
        self.program.evaluate(f, limit, Some(&mut self.hits))
    }
    pub fn report(&self) -> BranchReport {
        let mut branches = Vec::new();
        let mut covered = 0;
        for (pc, s) in self.program.body.iter().enumerate() {
            let (kind, key) = match s.op {
                Op::Assert { .. } => ("assert", pc),
                Op::If(..) => ("if", pc),
                Op::While(..) => ("dow", pc),
                Op::Until(..) => ("dou", pc),
                Op::ForEach(..) => ("for-each", pc),
                Op::For(..) => ("for", pc),
                Op::Monitor(handler) => ("monitor_error", handler - 1),
                _ => continue,
            };
            let [false_hits, true_hits] = self.hits.get(&key).copied().unwrap_or_default();
            covered += usize::from(false_hits > 0) + usize::from(true_hits > 0);
            branches.push(Branch {
                statement: pc + 1,
                line: s.line,
                kind,
                true_hits,
                false_hits,
            });
        }
        BranchReport {
            covered,
            total: branches.len() * 2,
            percent: if branches.is_empty() {
                None
            } else {
                Some(50.0 * covered as f64 / branches.len() as f64)
            },
            branches,
        }
    }
}
impl Machine<'_> {
    pub(super) fn hit(&mut self, key: usize, outcome: bool) -> bool {
        if let Some(hits) = &mut self.hits {
            let count = &mut hits.entry(key).or_default()[usize::from(outcome)];
            *count = count.saturating_add(1);
        }
        outcome
    }
    pub(super) fn catch(&mut self, pc: usize, error: &str) -> Option<usize> {
        self.program_status = match error {
            functions::INVALID_DATE => Some(112),
            functions::SUBSTRING_BOUNDS => Some(100),
            "occurrence out of bounds" => Some(122),
            "division by zero" => Some(102),
            "invalid decimal" => Some(105),
            e if e.starts_with("00461 assertion failed") => Some(461),
            _ => None,
        };
        let (handler, branch) = self.program.handler(pc, error)?;
        self.report.diagnostic(match error {
            functions::INVALID_DATE => "RNX0112",
            functions::SUBSTRING_BOUNDS => "RNX0100",
            // Preserve the actual runtime description when there is no
            // verified native message mapping.
            other => other,
        });
        self.hit(branch, true);
        Some(handler)
    }
}
