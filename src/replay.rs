//! Reuse complete cycles of deterministic fixture scans. No state or event
//! data survives a run. The interpreter executes the first cycle normally.
use super::*;

pub(super) struct Checkpoint {
    pc: usize,
    position: usize,
    vars: Fields,
    remaining: usize,
    bytes: usize,
    effects: usize,
}

// Only operations whose entire mutable state is in vars and the report may
// occur between reads. In particular, exclude procedure calls and other I/O.
fn scalar(e: &Expr) -> bool {
    match e {
        Expr::Lit(_) | Expr::Var(_) => true,
        Expr::Binary(_, a, b) => scalar(a) && scalar(b),
        _ => false,
    }
}

impl Machine<'_> {
    fn replayable(&self, pc: usize, file: &str) -> bool {
        let body = &self.program.body;
        let Some(Op::EndDo(head)) = body.get(pc + 1).map(|s| &s.op) else {
            return false;
        };
        let Op::While(Expr::Binary(op, left, right), _) = &body[*head].op else {
            return false;
        };
        op == "="
            && matches!(&**left, Expr::Eof(k) if k == file)
            && matches!(&**right, Expr::Lit(Value::Flag(false)))
            && self.frames.is_empty()
            && self.views.owner.is_empty()
            && self.db.files.is_empty()
            && self.fixture.workstations.is_empty()
            && self.fixture.feedback.is_empty()
            && body[head + 1..pc].iter().all(|s| match &s.op {
                Op::Set(_, e) | Op::Display(e) => scalar(e),
                Op::Write(_) => true,
                Op::Invoke(k, true, args) => {
                    k != "SEND"
                        && !self.program.routines.contains_key(k)
                        && !self.program.owners.contains_key(k)
                        && !self.prototypes.contains_key(k)
                        && args.iter().all(scalar)
                }
                _ => false,
            })
    }

    // At the trailing READ, the interpreter has finished processing the last
    // row. A repeated state and identical next block imply identical effects.
    pub(super) fn replay(&mut self, pc: usize, file: &str, rows: &[Row], pos: usize) -> usize {
        let Some(prev) = self.checkpoint.as_ref().filter(|p| p.pc == pc) else {
            // Take at most one snapshot per scan, after its first row.
            if pos == 1 && rows.len() >= 3 && self.replayable(pc, file) {
                self.checkpoint = Some(Checkpoint {
                    pc,
                    position: pos,
                    vars: self.vars.clone(),
                    remaining: self.remaining,
                    bytes: self.bytes,
                    effects: self.report.effects.len(),
                });
            }
            return 0;
        };
        let period = pos - prev.position;
        if period == 0 || period > rows.len() - pos {
            self.checkpoint = None;
            return 0;
        }
        if rows[pos] != rows[prev.position] {
            return 0;
        }
        // Bound the cost of comparing large variable sets on accumulators.
        let prev = self.checkpoint.take().unwrap();
        if self.vars != prev.vars {
            return 0;
        }
        let steps = prev.remaining - self.remaining;
        let bytes = self.bytes - prev.bytes;
        // Leave any partial cycle to ordinary dispatch, including the exact
        // failing instruction, its line number and the effects preceding it.
        let mut limit = self.remaining / steps;
        if let Some(by_storage) = (STORAGE_LIMIT - self.bytes).checked_div(bytes) {
            limit = limit.min(by_storage);
        }
        let block = &rows[prev.position..pos];
        let copies = rows[pos..]
            .chunks_exact(period)
            .take(limit)
            .take_while(|chunk| *chunk == block)
            .count();
        self.report.effects.repeat_from(prev.effects, copies);
        self.remaining -= steps * copies;
        self.bytes += bytes * copies;
        period * copies
    }
}
