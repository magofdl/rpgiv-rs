//! Run-local allocation IDs. A released ID never aliases a later allocation.
use super::*;
#[derive(Default)]
pub(super) struct Heap {
    next: usize,
    pub(super) teraspace: usize,
    pub(super) single: usize,
    blocks: Map<usize, Vec<Option<u8>>>,
}
impl Machine<'_> {
    fn allocation(&mut self, e: &Expr) -> Res<usize> {
        let Value::Heap(id) = self.eval(e)? else {
            return Err("expected data pointer".into());
        };
        if !self.heap.blocks.contains_key(&id) {
            return Err("null or released pointer".into());
        }
        Ok(id)
    }
    pub(super) fn release_heap(&mut self, k: &str, null: bool) -> Res<()> {
        let id = self.allocation(&Expr::Var(k.into()))?;
        if null {
            self.assign(k, Value::Heap(0))?
        }
        self.heap.blocks.remove(&id);
        Ok(())
    }
    fn string_span(&mut self, args: &[Expr]) -> Res<(usize, usize)> {
        let id = self.allocation(&args[0])?;
        let size = args
            .get(1)
            .map(|v| functions::positive(self.eval(v)?))
            .transpose()?;
        let block = self.heap.blocks.get(&id).ok_or("released pointer")?;
        let size = size.unwrap_or(block.len());
        if size > block.len() {
            return Err("string exceeds allocation".into());
        }
        Ok((id, size))
    }
    pub(super) fn store_string(&mut self, args: &[Expr], rhs: &Expr) -> Res<()> {
        let (id, size) = self.string_span(args)?;
        let val = self.eval(rhs)?;
        if !matches!(val, Value::Text(_) | Value::Bytes(_)) {
            return Err("expected character string".into());
        }
        let bytes = val.bytes()?;
        let block = self.heap.blocks.get_mut(&id).ok_or("released pointer")?;
        let n = bytes.len().min(size - 1);
        for (cell, byte) in block.iter_mut().zip(&bytes[..n]) {
            *cell = Some(*byte)
        }
        block[n] = Some(0);
        Ok(())
    }
    pub(super) fn heap_builtin(&mut self, op: &str, args: &[Expr]) -> Res<Value> {
        if op == "%STR" {
            let (id, size) = self.string_span(args)?;
            let mut bytes = Vec::new();
            for cell in &self.heap.blocks[&id][..size] {
                let b = cell.ok_or("uninitialized heap byte")?;
                if b == 0 {
                    break;
                }
                bytes.push(b)
            }
            if args.len() == 1 && bytes.len() == size {
                return Err("unterminated heap string".into());
            }
            self.charge(bytes.len())?;
            return Ok(Value::image(bytes));
        }
        let old = if op == "%REALLOC" {
            Some(self.allocation(&args[0])?)
        } else {
            None
        };
        let size = functions::positive(self.eval(&args[args.len() - 1])?)?;
        if size > 4194304 {
            return Err("allocation limit".into());
        }
        self.charge(size * 2 + 64)?;
        let model = match self.current_module().allocation_model() {
            "*INHERIT" => self
                .fixture
                .context
                .get("STGMDL")
                .map(String::as_str)
                .unwrap_or("*SNGLVL"),
            v => v,
        };
        match model {
            "*TERASPACE" => self.heap.teraspace += 1,
            "*SNGLVL" => self.heap.single += 1,
            _ => return Err("unsupported inherited allocation model".into()),
        }
        let mut block = if let Some(id) = old {
            self.heap.blocks.remove(&id).ok_or("released pointer")?
        } else {
            Vec::new()
        };
        block.resize(size, None);
        self.heap.next += 1;
        self.heap.blocks.insert(self.heap.next, block);
        Ok(Value::Heap(self.heap.next))
    }
}

impl Heap {
    pub(super) fn temporary(&mut self, mut text: Vec<u8>) -> usize {
        self.next += 1;
        text.push(0);
        self.blocks
            .insert(self.next, text.into_iter().map(Some).collect());
        self.next
    }
    pub(super) fn discard(&mut self, id: usize) {
        self.blocks.remove(&id);
    }
}
