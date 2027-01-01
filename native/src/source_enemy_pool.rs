//! Source-bound build1330 finite ordinary/support queues, not a complete simulator.
//! Inputs are actual phase callbacks in source order, never guessed time delays.
#![allow(dead_code)]
use crate::roster::Kind;
use std::collections::VecDeque;
const NORMAL_CAPACITY: usize = 120;
const SUPPORT_CAPACITY: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BirthId {
    slot: usize,
    generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Free,
    Alive,
    WaitFixed,
    WaitEnd,
}

#[derive(Clone, Copy)]
struct Slot {
    support: bool,
    generation: u64,
    phase: Phase,
}

pub(crate) struct Pool {
    slots: Vec<Slot>,
    normal_free: VecDeque<usize>,
    support_free: VecDeque<usize>,
    pub born_this_wave: u32,
}
impl Pool {
    /// Fresh verified scene+native initialization. Does not imply these
    /// queues were full at any later observed wave.
    pub(crate) fn fresh_scene_1330() -> Self {
        Self {
            slots: (0..NORMAL_CAPACITY + SUPPORT_CAPACITY)
                .map(|slot| Slot {
                    support: slot >= NORMAL_CAPACITY,
                    generation: 0,
                    phase: Phase::Free,
                })
                .collect(),
            normal_free: (0..NORMAL_CAPACITY).collect(),
            support_free: (NORMAL_CAPACITY..NORMAL_CAPACITY + SUPPORT_CAPACITY).collect(),
            born_this_wave: 0,
        }
    }
    pub(crate) fn offer(&mut self, kind: Kind, support: bool) -> Option<BirthId> {
        if !kind.normal() {
            return None;
        }
        let free = if support {
            &mut self.support_free
        } else {
            &mut self.normal_free
        };
        let slot = *free.front()?;
        let row = &mut self.slots[slot];
        debug_assert!(row.support == support && row.phase == Phase::Free);
        let generation = row.generation.checked_add(1)?;
        let next_births = self.born_this_wave.checked_add(1)?;
        free.pop_front();
        *row = Slot {
            support,
            generation,
            phase: Phase::Alive,
        };
        self.born_this_wave = next_births;
        Some(BirthId { slot, generation })
    }
    pub(crate) fn next_wave(&mut self) {
        self.born_this_wave = 0;
    }
    fn transition(&mut self, id: BirthId, from: Phase, to: Phase) -> bool {
        let Some(slot) = self.slots.get_mut(id.slot) else {
            return false;
        };
        if slot.generation != id.generation || slot.phase != from {
            return false;
        }
        slot.phase = to;
        true
    }
    pub(crate) fn request_death(&mut self, id: BirthId) -> bool {
        self.transition(id, Phase::Alive, Phase::WaitFixed)
    }
    pub(crate) fn after_fixed_wait(&mut self, id: BirthId) -> bool {
        self.transition(id, Phase::WaitFixed, Phase::WaitEnd)
    }
    pub(crate) fn after_end_of_frame(&mut self, id: BirthId) -> bool {
        if !self.transition(id, Phase::WaitEnd, Phase::Free) {
            return false;
        }
        if self.slots[id.slot].support {
            self.support_free.push_back(id.slot);
        } else {
            self.normal_free.push_back(id.slot);
        }
        true
    }
}

#[test]
fn native_pool_counts_only_births_and_delays_return_two_phases() {
    use Kind::*;
    let mut p = Pool::fresh_scene_1330();
    let group = [Basic, Fast, Tank, Ranged, Protector];
    let ids: Vec<_> = (0..120)
        .map(|i| p.offer(group[i % 5], false).unwrap())
        .collect();
    let supports: Vec<_> = (0..30).map(|_| p.offer(Tank, true).unwrap()).collect();
    assert_eq!(p.born_this_wave, 150);
    assert_eq!(p.offer(Basic, false), None);
    assert_eq!(p.offer(Ranged, true), None);
    assert!(p.request_death(ids[0]));
    assert!(!p.request_death(ids[0]));
    assert_eq!(p.offer(Basic, false), None);
    assert!(!p.after_end_of_frame(ids[0]));
    assert!(p.after_fixed_wait(ids[0]));
    assert_eq!(p.offer(Basic, false), None);
    assert!(p.after_end_of_frame(ids[0]));
    assert!(!p.after_end_of_frame(ids[0]));
    p.next_wave();
    let born = p.offer(Ranged, false).unwrap();
    assert_eq!(born.slot, ids[0].slot);
    assert_ne!(born.generation, ids[0].generation);
    assert!(!p.request_death(ids[0]));
    assert_eq!(p.born_this_wave, 1);
    assert_eq!(p.offer(Ranged, true), None);
    assert!(p.request_death(supports[0]));
    assert!(p.after_fixed_wait(supports[0]));
    assert!(p.after_end_of_frame(supports[0]));
    assert_eq!(p.offer(Fast, true).unwrap().slot, supports[0].slot);
    assert_eq!(p.offer(Ranged, false), None);
    assert_eq!(p.born_this_wave, 2);
}

#[test]
fn w260_no_reuse_reference_caps_expected_actual_births() {
    use crate::spawn::{source_1330_t16_m9_base, source_1330_t16_m9_repeat};
    let logical_wave = 2996;
    let (frames, _) = crate::source_lifecycle::attempts(0, 0, 3, 7800).unwrap();
    let base = f64::from(source_1330_t16_m9_base(logical_wave, 2.0, 0).unwrap().1) / 100.0;
    let repeat = (0..100)
        .filter(|r| {
            source_1330_t16_m9_repeat(logical_wave, 2.0, Some(Kind::Basic), *r)
                .unwrap()
                .2
                .is_some()
        })
        .count() as f64
        / 100.0;
    let balance = 0.8;
    let p = [
        1.0 - base,
        base * (1.0 - balance) * (1.0 - repeat),
        base * (balance * (1.0 - repeat) + (1.0 - balance) * repeat),
        base * balance * repeat,
    ];
    let mut dist = [0.0_f64; NORMAL_CAPACITY + 1];
    dist[0] = 1.0;
    let mut q = [None; 3];
    for &time in &frames {
        let mut next = [0.0_f64; NORMAL_CAPACITY + 1];
        for (n, &v) in dist.iter().enumerate() {
            for (extra, &mass) in p.iter().enumerate() {
                next[(n + extra).min(NORMAL_CAPACITY)] += v * mass;
            }
        }
        dist = next;
        for (slot, percent) in q.iter_mut().zip([0.1, 0.5, 0.9]) {
            if slot.is_none() && dist[NORMAL_CAPACITY] >= percent {
                *slot = Some(time as f64 / 300.0);
            }
        }
    }
    let born = dist
        .iter()
        .enumerate()
        .map(|(n, p)| n as f64 * p)
        .sum::<f64>();
    let offered = frames.len() as f64 * base * (1.0 + balance + repeat);
    assert!((dist.iter().sum::<f64>() - 1.0).abs() < 1e-10);
    assert!((born - 120.0).abs() < 1e-9);
    assert!((offered - born - 96.3564).abs() < 1e-9);
    assert!(q.iter().all(Option::is_some));
    println!("W260 conditional no-reuse reference: offers {offered:.4}, births {born:.4}, dropped {:.4}, first full 10/50/90% at {q:?} game s",offered-born);
}
