//! Pure segment planner (no I/O): which byte ranges exist, who works on them, where to split.

use crate::Segment;

const ALIGN: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
    pub start: u64,
    /// Exclusive; `u64::MAX` while the size is unknown.
    pub end: u64,
    /// Bytes on disk from `start`.
    pub done: u64,
    /// Bytes received (reserved) from `start`; `done <= pos`. Splits happen behind this.
    pub pos: u64,
    pub busy: bool,
}

impl Seg {
    fn left(&self) -> u64 {
        self.end - self.start - self.pos
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub segs: Vec<Seg>,
    pub min_split: u64,
}

impl Plan {
    /// `parts` equal segments, fewer if a part would be smaller than `min_split`.
    pub fn new(size: u64, parts: u64, min_split: u64) -> Plan {
        let n = parts.clamp(1, size.div_ceil(min_split).max(1)) as u128;
        let at = |i: u128| (size as u128 * i / n) as u64;
        let segs = (0..n).map(|i| seg(at(i), at(i + 1), 0)).collect();
        Plan { segs, min_split }
    }

    /// One segment; `None` size = read to EOF.
    pub fn single(size: Option<u64>) -> Plan {
        Plan {
            segs: vec![seg(0, size.unwrap_or(u64::MAX), 0)],
            min_split: u64::MAX / 4,
        }
    }

    pub fn resume(segments: &[Segment], min_split: u64) -> Plan {
        let segs = segments
            .iter()
            .map(|s| seg(s.start, s.end, s.done.min(s.end - s.start)))
            .collect();
        Plan { segs, min_split }
    }

    /// Hand out work: an idle unfinished segment, else split the largest busy one
    /// at the 4 KiB-aligned middle of its unreceived bytes. `None` = nothing left to do.
    pub fn take(&mut self) -> Option<usize> {
        if let Some(i) = self.segs.iter().position(|s| !s.busy && s.left() > 0) {
            self.segs[i].busy = true;
            return Some(i);
        }
        let (i, left) = self
            .segs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.busy)
            .map(|(i, s)| (i, s.left()))
            .max_by_key(|x| x.1)?;
        if left < 2 * self.min_split {
            return None;
        }
        let s = &mut self.segs[i];
        let cut = s.start + s.pos;
        let mid = (cut + left / 2) / ALIGN * ALIGN;
        if mid <= cut {
            return None;
        }
        let new = seg(mid, s.end, 0);
        s.end = mid;
        self.segs.push(Seg { busy: true, ..new });
        Some(self.segs.len() - 1)
    }

    /// Reserve up to `n` received bytes for segment `i`; returns how many fit before its end.
    pub fn reserve(&mut self, i: usize, n: u64) -> u64 {
        let s = &mut self.segs[i];
        let k = n.min(s.left());
        s.pos += k;
        k
    }

    /// `n` reserved bytes of segment `i` are now written.
    pub fn commit(&mut self, i: usize, n: u64) {
        let s = &mut self.segs[i];
        s.done += n;
        debug_assert!(s.done <= s.pos);
    }

    /// The worker left segment `i`; unwritten reservations are dropped.
    pub fn release(&mut self, i: usize) {
        let s = &mut self.segs[i];
        s.busy = false;
        s.pos = s.done;
    }

    /// Start segment `i` over (server cannot resume).
    pub fn restart(&mut self, i: usize) {
        self.segs[i].done = 0;
        self.segs[i].pos = 0;
    }

    /// EOF on an unknown-size stream: the segment ends where the data ended.
    pub fn eof(&mut self, i: usize) {
        let s = &mut self.segs[i];
        s.end = s.start + s.pos;
    }

    pub fn done(&self) -> u64 {
        self.segs.iter().map(|s| s.done).sum()
    }

    pub fn complete(&self) -> bool {
        self.segs.iter().all(|s| s.start + s.done == s.end)
    }

    pub fn segments(&self) -> Vec<Segment> {
        let mut v: Vec<Segment> = self
            .segs
            .iter()
            .map(|s| Segment {
                start: s.start,
                end: s.end,
                done: s.done,
            })
            .collect();
        v.sort_by_key(|s| s.start);
        v
    }
}

fn seg(start: u64, end: u64, done: u64) -> Seg {
    Seg {
        start,
        end,
        done,
        pos: done,
        busy: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn equal_shares_and_small_files() {
        let p = Plan::new(10 * MIB, 4, MIB);
        assert_eq!(p.segs.len(), 4);
        assert_eq!(p.segs[1].start, 10 * MIB / 4);
        assert_eq!(Plan::new(MIB + 1, 8, MIB).segs.len(), 2);
        assert_eq!(Plan::new(0, 8, MIB).segs.len(), 1);
    }

    #[test]
    fn splits_behind_received_bytes() {
        let mut p = Plan::new(8 * MIB, 1, MIB);
        assert_eq!(p.take(), Some(0));
        p.reserve(0, MIB);
        let j = p.take().unwrap();
        assert_eq!(p.segs[j].start, MIB + (7 * MIB) / 2 / ALIGN * ALIGN);
        assert_eq!(p.segs[0].end, p.segs[j].start);
    }

    #[derive(Debug, Clone)]
    enum Op {
        Take,
        Recv(usize, u64),
        Write(usize),
        Release(usize),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            Just(Op::Take),
            (0..8usize, 1..4 * MIB).prop_map(|(i, n)| Op::Recv(i, n)),
            (0..8usize).prop_map(Op::Write),
            (0..8usize).prop_map(Op::Release),
        ]
    }

    proptest! {
        #[test]
        fn invariants_hold(size in 0..64 * MIB, parts in 1..9u64, ops in prop::collection::vec(op(), 0..200)) {
            let mut p = Plan::new(size, parts, MIB);
            let mut busy: Vec<usize> = vec![];
            let mut last_done = 0;
            for o in ops {
                let before = p.segs.clone();
                match o {
                    Op::Take => if let Some(i) = p.take() { busy.push(i) },
                    Op::Recv(k, n) => if let Some(&i) = busy.get(k) { p.reserve(i, n); },
                    Op::Write(k) => if let Some(&i) = busy.get(k) { let n = p.segs[i].pos - p.segs[i].done; p.commit(i, n) },
                    Op::Release(k) => if k < busy.len() { p.release(busy.swap_remove(k)) },
                }
                // Never split below what is received (and so below what is written).
                for (b, a) in before.iter().zip(&p.segs) {
                    prop_assert!(a.start + a.pos <= a.end && a.done <= a.pos);
                    prop_assert!(a.end >= b.start + b.pos);
                }
                // No overlaps, full coverage.
                let segs = p.segments();
                let mut at = 0;
                for s in &segs {
                    prop_assert_eq!(s.start, at);
                    at = s.end;
                }
                prop_assert_eq!(at, size);
                prop_assert!(p.done() >= last_done);
                last_done = p.done();
            }
            // Draining with one worker finishes the file.
            for i in busy { p.release(i) }
            while let Some(i) = p.take() {
                let n = p.reserve(i, u64::MAX);
                p.commit(i, n);
                p.release(i);
            }
            prop_assert!(p.complete());
            prop_assert_eq!(p.done(), size);
        }
    }
}
