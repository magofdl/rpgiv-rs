//! Program-described input. All bytes, callbacks and records are fixture-local.
use super::*;

#[derive(Default, Debug)]
pub(crate) struct Device {
    pub width: usize,
    pub key: usize,
    pub start: Option<usize>,
    pub date: Option<String>,
    pub time: Option<String>,
    pub natural: bool,
    pub cvt: Option<bool>,
    pub program: Option<String>,
    pub list: Option<String>,
}
fn ebcdic(b: u8) -> Option<u8> {
    Some(match b {
        0x40 => b' ',
        0xf0..=0xf9 => b - 0xf0 + b'0',
        0xc1..=0xc9 => b - 0xc1 + b'A',
        0xd1..=0xd9 => b - 0xd1 + b'J',
        0xe2..=0xe9 => b - 0xe2 + b'S',
        0x81..=0x89 => b - 0x81 + b'a',
        0x91..=0x99 => b - 0x91 + b'j',
        0xa2..=0xa9 => b - 0xa2 + b's',
        _ => return None,
    })
}
impl Device {
    fn bytes(&self, m: &ModuleInfo, row: &Row) -> Res<Vec<u8>> {
        let bytes = if let Some(text) = row.get("RECORD").filter(|s| s.is_ascii() && row.len() == 1)
        {
            text.as_bytes().to_vec()
        } else if let Some(text) = row
            .get("CCSID37")
            .filter(|s| s.len() == 2 * self.width && s.is_ascii() && row.len() == 1)
        {
            let cvt = self.cvt.unwrap_or(
                !m.attributes
                    .get("OPENOPT")
                    .is_some_and(|v| v.iter().any(|k| k == "*NOCVTDATA")),
            );
            let mut data = vec![];
            for i in (0..text.len()).step_by(2) {
                let b =
                    u8::from_str_radix(&text[i..i + 2], 16).map_err(|_| "invalid CCSID37 hex")?;
                data.push(if cvt {
                    ebcdic(b).ok_or("unsupported CCSID37 byte")?
                } else {
                    b
                })
            }
            data
        } else if let Some(text) = row
            .get("UTF16")
            .filter(|_| row.len() == 1 && self.width.is_multiple_of(2))
        {
            let mut bytes = vec![];
            for c in text.chars() {
                if bytes.len() + c.len_utf16() * 2 > self.width {
                    if bytes.len() < self.width && !self.natural {
                        return Err("split UTF16 unit pair".into());
                    }
                    break;
                }
                for unit in c.encode_utf16(&mut [0; 2]) {
                    bytes.extend(unit.to_be_bytes())
                }
            }
            while bytes.len() < self.width {
                bytes.extend([0, 32])
            }
            bytes
        } else if row.len() == usize::from(self.date.is_some()) + usize::from(self.time.is_some())
            && !row.is_empty()
        {
            let mut result = String::new();
            if let Some(fmt) = &self.date {
                let day = row.get("DATE").ok_or("missing DATE")?;
                if fmt == "*ISO"
                    && m.first("VALIDATE") == Some("*NODATETIME")
                    && day.len() == 10
                    && day.is_ascii()
                {
                    result.push_str(day)
                } else {
                    result.push_str(&calendar::format_date(day, fmt)?)
                }
            }
            if let Some(fmt) = &self.time {
                let t = row.get("TIME").ok_or("missing TIME")?;
                if t.len() != 8
                    || !t.is_ascii()
                    || t.as_bytes()[2] != b':'
                    || t.as_bytes()[5] != b':'
                {
                    return Err("expected HH:MM:SS".into());
                }
                let parts: Vec<_> = t.split(':').collect();
                if !t
                    .bytes()
                    .enumerate()
                    .all(|(i, b)| i == 2 || i == 5 || b.is_ascii_digit())
                    || parts[0] > "23"
                    || parts[1] > "59"
                    || parts[2] > "59"
                {
                    return Err("invalid clock".into());
                }
                result += &if fmt == "*ISO" {
                    t.replace(':', ".")
                } else {
                    t.clone()
                }
            }
            result.into_bytes()
        } else {
            return Err("invalid device record".into());
        };
        if bytes.len() != self.width {
            return Err("record width mismatch".into());
        }
        Ok(bytes)
    }
}
impl Machine<'_> {
    pub(super) fn bind_raw(&mut self, k: &str) -> Res<()> {
        let m = &self.program.modules[0];
        let dev = m.rawfiles.get(k).ok_or("missing device")?;
        if !self.frames.is_empty()
            || !self.fixture.tables.contains_key(k)
            || self.cursors.insert(k.into(), 0).is_some()
        {
            return Err("invalid or missing input device".into());
        }
        if let Some(list) = &dev.list
            && m.lists.get(list).is_none_or(Vec::is_empty)
        {
            return Err("missing SPECIAL PLIST".into());
        }
        self.permit("OPEN", k)
    }
    pub(super) fn read_raw(&mut self, a: &Access, dest: &str) -> Res<()> {
        let k = &a.file;
        let m = &self.program.modules[0];
        let dev = &m.rawfiles[k];
        let mut i = *self.cursors.get(k).ok_or("device not opened")?;
        if a.handle
            || a.no_lock
            || a.special.is_some()
            || !matches!(a.op.as_str(), "CHAIN" | "READ")
        {
            return Err("unsupported device access".into());
        }
        self.permit(&a.op, k)?;
        let key = if a.op == "CHAIN" {
            if a.keys.len() != 1 || dev.key == 0 {
                return Err("expected one declared character key".into());
            }
            let mut key = self.eval(&a.keys[0])?.bytes()?;
            if key.len() > dev.key {
                return Err("key too long".into());
            }
            key.resize(dev.key, b' ');
            i = 0;
            Some(key)
        } else {
            None
        };
        if let Some(p) = &dev.program {
            self.permit("CALL", p)?;
            let response = self
                .fixture
                .calls
                .get(p)
                .ok_or("missing special device program")?;
            let mut args = vec![a.op.clone(), k.clone()];
            if let Some(list) = &dev.list {
                for field in &m.lists[list] {
                    let v = self.formatted(field)?;
                    self.charge(v.len() + 48)?;
                    args.push(v)
                }
            }
            self.charge(128 + p.len() + k.len())?;
            self.report.effects.push(Effect::Call {
                name: p.clone(),
                args,
            });
            if response
                .keys()
                .any(|s| !matches!(s.as_str(), "READ" | "CHAIN"))
                || response.get(&a.op).is_some_and(|s| s != "0")
            {
                return Err("device handler failure".into());
            }
        }
        let mut found = false;
        while let Some(row) = self.fixture.tables[k].get(i) {
            self.tick()?;
            let data = dev.bytes(m, row)?;
            i += 1;
            if let Some(key) = &key {
                let offset = dev.start.unwrap_or(1) - 1;
                if data.get(offset..offset + key.len()) != Some(key.as_slice()) {
                    continue;
                }
            }
            if self.field(dest)?.0.storage_width() != Some(dev.width) {
                return Err("device receiver width mismatch".into());
            }
            self.assign(dest, Value::image(data))?;
            found = true;
            break;
        }
        if found || key.is_none() {
            self.cursors.insert(k.clone(), i);
        }
        for name in ["", k.as_str()] {
            self.found.insert(name.into(), found);
            self.eof.insert(name.into(), !found && key.is_none());
        }
        Ok(())
    }
}
