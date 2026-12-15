//! An ordered event log. Ordinary runs store a flat vector. When a block
//! repeats, logical positions share immutable events within this report.
use crate::Effect;
use serde::{Serialize, Serializer};
use std::{fmt, ops::Index};

/// Ordered report events. Indexing and borrowed iteration preserve duplicates
/// without copying their payloads. Use [`Effects::into_vec`] for mutable events.
#[derive(Clone, Default)]
pub struct Effects {
    events: Vec<Effect>,
    order: Vec<usize>,
}

impl Effects {
    pub fn len(&self) -> usize {
        if self.order.is_empty() {
            self.events.len()
        } else {
            self.order.len()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn push(&mut self, event: Effect) {
        if !self.order.is_empty() {
            self.order.push(self.events.len());
        }
        self.events.push(event);
    }

    pub(crate) fn repeat_from(&mut self, start: usize, copies: usize) {
        let end = self.len();
        if copies == 0 || start == end {
            return;
        }
        let extra = (end - start) * copies;
        if self.order.is_empty() {
            self.order.reserve(end + extra);
            self.order.extend(0..end);
        } else {
            self.order.reserve(extra);
        }
        // Double the available block each time, including for nested runs.
        while self.order.len() < end + extra {
            let count = (self.order.len() - start).min(end + extra - self.order.len());
            self.order.extend_from_within(start..start + count);
        }
    }

    pub fn get(&self, index: usize) -> Option<&Effect> {
        if self.order.is_empty() {
            self.events.get(index)
        } else {
            self.events.get(*self.order.get(index)?)
        }
    }

    pub fn iter(&self) -> EffectIter<'_> {
        EffectIter {
            log: self,
            positions: 0..self.len(),
        }
    }

    pub fn contains(&self, effect: &Effect) -> bool {
        self.events.contains(effect)
    }

    /// Expand shared entries only when the caller needs independent ownership.
    pub fn into_vec(self) -> Vec<Effect> {
        if self.order.is_empty() {
            self.events
        } else {
            self.iter().cloned().collect()
        }
    }
}

impl Index<usize> for Effects {
    type Output = Effect;
    fn index(&self, index: usize) -> &Effect {
        self.get(index).expect("effect index out of bounds")
    }
}

impl From<Vec<Effect>> for Effects {
    fn from(events: Vec<Effect>) -> Self {
        Self {
            events,
            order: Vec::new(),
        }
    }
}

/// Borrowed traversal in logical execution order.
#[derive(Clone)]
pub struct EffectIter<'a> {
    log: &'a Effects,
    positions: std::ops::Range<usize>,
}

impl<'a> Iterator for EffectIter<'a> {
    type Item = &'a Effect;
    fn next(&mut self) -> Option<Self::Item> {
        self.positions.next().map(|i| &self.log[i])
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.positions.size_hint()
    }
}

impl DoubleEndedIterator for EffectIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.positions.next_back().map(|i| &self.log[i])
    }
}

impl ExactSizeIterator for EffectIter<'_> {}

impl<'a> IntoIterator for &'a Effects {
    type Item = &'a Effect;
    type IntoIter = EffectIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl IntoIterator for Effects {
    type Item = Effect;
    type IntoIter = std::vec::IntoIter<Effect>;
    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl PartialEq for Effects {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl PartialEq<Vec<Effect>> for Effects {
    fn eq(&self, other: &Vec<Effect>) -> bool {
        self.iter().eq(other)
    }
}

impl fmt::Debug for Effects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl Serialize for Effects {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}
