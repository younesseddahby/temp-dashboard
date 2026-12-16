//! Bounded snapshot history for graphs and sustained-heat rules.

use crate::Snapshot;
use std::collections::VecDeque;

pub struct History {
    buf: VecDeque<Snapshot>,
    capacity: usize,
}

impl History {
    /// capacity = samples kept (e.g. 1800 = 30 min at 1 sample/sec)
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
        }
    }

    pub fn push(&mut self, snap: Snapshot) {
        if self.buf.len() == self.capacity {
            self.buf.pop_front();
        }
        self.buf.push_back(snap);
    }

    pub fn latest(&self) -> Option<&Snapshot> {
        self.buf.back()
    }

    pub fn as_slice(&self) -> Vec<Snapshot> {
        self.buf.iter().cloned().collect()
    }

    pub fn cpu_temp_series(&self) -> Vec<Option<f64>> {
        self.buf.iter().map(|s| s.cpu.temp_c).collect()
    }

    pub fn max_cpu_temp(&self) -> Option<f64> {
        self.buf
            .iter()
            .filter_map(|s| s.cpu.temp_c)
            .fold(None, |acc: Option<f64>, t| {
                Some(acc.map_or(t, |a| a.max(t)))
            })
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_bounded() {
        let mut h = History::new(3);
        for i in 0..5 {
            let mut s = Snapshot::default();
            s.cpu.temp_c = Some(50.0 + i as f64);
            h.push(s);
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.max_cpu_temp(), Some(54.0));
        assert_eq!(h.latest().unwrap().cpu.temp_c, Some(54.0));
    }
}
