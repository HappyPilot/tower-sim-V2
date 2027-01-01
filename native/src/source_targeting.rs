//! Source arithmetic for two distinct range thresholds, and the scene's
//! FIFO enemy pools. Geometry conversion and immediate release are explicit
//! model approximations, not Unity lifetime/collider parity.
use crate::{profile, roster::Kind, spatial::Point};
use std::collections::{BTreeMap, VecDeque};
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Range {
    pub units: f64,
    pub level: u32,
    pub selected: u32,
    pub lab_base: f32,
    pub lab_inc: f32,
    pub card_mult: f32,
    pub module_add: f32,
    pub disabled: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Thresholds {
    pub max_distance: f32,
    pub marker_radius: f32,
    pub marker_squared: f32,
    pub beyond_squared: f32,
}
impl Range {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_target_range_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid source range toggle".into()),
        }
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        let r = Self {
            units: get(m, "source_target_world_units")?,
            level: get(m, "source_target_range_level")?,
            selected: get(m, "source_target_range_lab_selected")?,
            lab_base: get(m, "source_target_range_lab_base")?,
            lab_inc: get(m, "source_target_range_lab_inc")?,
            card_mult: get(m, "source_target_range_card_mult")?,
            module_add: get(m, "source_target_range_module_add")?,
            disabled: get(m, "source_target_range_attack_disabled")?,
        };
        r.thresholds()?;
        Ok(Some(r))
    }
    pub fn thresholds(self) -> Result<Thresholds, String> {
        if !self.units.is_finite()
            || !(0.0001..=1e6).contains(&self.units)
            || self.level > 79
            || self.selected > 80
            || ![self.lab_base, self.lab_inc, self.card_mult, self.module_add]
                .into_iter()
                .all(|x| x.is_finite() && (0. ..=1000.).contains(&x))
        {
            return Err("invalid source target range terms".into());
        }
        // CalculateMaxRangeAndSetRadius: exact binary32 arithmetic and constants.
        let lab = self.lab_base + self.lab_inc * self.selected as f32;
        let raw = (lab * (self.level as f32 * 0.05_f32 + 3.)) * self.card_mult + self.module_add;
        let correction = if raw < 8. {
            1.
        } else {
            1. + ((raw.min(22.) - 8.) / -14.) * f32::from_bits(0x3e23d70c)
        };
        let d = if self.disabled { 3. } else { raw * correction };
        let scale = (d - 3.) / (d * 0.05_f32 + 2.) + 3.3_f32;
        // Serialized TowerRange and BeyondRange children of Radius (level1).
        let marker = 0.49790000915527344_f32 * scale;
        let beyond = 1.059999942779541_f32 * scale;
        if !d.is_finite() || !marker.is_finite() || d <= 0. || marker <= 0. || beyond <= 0. {
            return Err("invalid source range result".into());
        }
        Ok(Thresholds {
            max_distance: d,
            marker_radius: marker,
            marker_squared: marker * marker,
            beyond_squared: beyond * beyond,
        })
    }
    pub fn distance2(self, p: Point) -> f32 {
        p.world_norm2(self.units)
    }
    pub fn main(self, p: Point) -> bool {
        let d = self.distance2(p);
        d < self.thresholds().unwrap().marker_squared && d < 10000.
    }
    pub fn multi(self, p: Point) -> bool {
        self.distance2(p) < self.thresholds().unwrap().max_distance
    }
    pub fn json(self) -> String {
        let t = self.thresholds().unwrap();
        format!(
            r#"{{"scope":"source-f32-scene-marker-conditional-units","units":{},"max_distance":{},"marker_radius_world":{},"marker_squared":{},"main_radius_model":{},"multi_radius_model":{},"beyond_squared":{},"nativeForecastReady":false}}"#,
            self.units,
            t.max_distance,
            t.marker_radius,
            t.marker_squared,
            f64::from(t.marker_radius) * self.units,
            f64::from(t.max_distance.sqrt()) * self.units,
            t.beyond_squared
        )
    }
}
// Main.Awake assigns serialized indices exactly. The 194..224 support pool is
// reserved in this ordinary-farm experiment. Reuse on modeled kill is immediate;
// native RequestSafeDeactivate lifetime has not yet been bound.
const RANGES: [(u16, u16); 10] = [
    (0, 120),
    (120, 140),
    (140, 148),
    (148, 156),
    (156, 164),
    (164, 174),
    (174, 184),
    (184, 194),
    (194, 224),
    (224, 234),
];
fn bucket(k: Kind) -> usize {
    match k {
        Kind::Basic | Kind::Fast | Kind::Tank | Kind::Ranged | Kind::Protector => 0,
        Kind::ScatterChild => 1,
        Kind::Ray => 2,
        Kind::Vampire => 3,
        Kind::Scatter => 4,
        Kind::Saboteur => 5,
        Kind::Commander => 6,
        Kind::Overcharge => 7,
        Kind::Boss => 9,
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PoolMetrics {
    pub allocations: u64,
    pub releases: u64,
    pub reused: u64,
    pub max_live: u64,
    pub live: u64,
    pub deferred: bool,
    pub pending: u64,
    pub peak_pending: u64,
    pub pending_blocked: u64,
    pub release_delay_ticks: u64,
    pub max_release_delay: u64,
}
impl PoolMetrics {
    pub fn json(self) -> String {
        let mut s = format!(
            r#"{{"scope":"scene-fifo-immediate-release-proxy","slots":234,"allocations":{},"releases":{},"reused":{},"max_live":{},"live":{},"nativeForecastReady":false}}"#,
            self.allocations, self.releases, self.reused, self.max_live, self.live
        );
        if self.deferred {
            s = s.replace(
                "scene-fifo-immediate-release-proxy",
                "scene-fifo-fixed-then-end-frame-proxy",
            );
            s.pop();
            s.push_str(&format!(",\"pending\":{},\"peak_pending\":{},\"pending_blocked\":{},\"release_delay_ticks\":{},\"max_release_delay_ticks\":{}}}",self.pending,self.peak_pending,self.pending_blocked,self.release_delay_ticks,self.max_release_delay));
        }
        s
    }
}
#[derive(Clone)]
pub(crate) struct Pool {
    free: [VecDeque<u16>; 10],
    live: BTreeMap<u64, (usize, u16)>,
    ever: [bool; 234],
    pending: VecDeque<(u64, u64, usize, u16)>,
    physics_ticks: u64,
    pub metrics: PoolMetrics,
}
impl Pool {
    pub fn new() -> Self {
        Self {
            free: std::array::from_fn(|i| {
                let (a, b) = RANGES[i];
                (a..b).collect()
            }),
            live: BTreeMap::new(),
            ever: [false; 234],
            pending: VecDeque::new(),
            physics_ticks: 0,
            metrics: PoolMetrics::default(),
        }
    }
    pub fn with_deferred(mut self, ticks: u64) -> Self {
        self.physics_ticks = ticks;
        self.metrics.deferred = ticks > 0;
        self
    }
    /// Only count extra capacity failures caused by objects awaiting release;
    /// ordinary live-count guards remain owned by the caller.
    pub fn pending_blocks(&mut self, k: Kind) -> bool {
        let block = self.physics_ticks > 0 && self.free[bucket(k)].is_empty();
        self.metrics.pending_blocked += u64::from(block);
        block
    }
    pub fn retire(&mut self, id: u64, t: u64) -> Result<(), String> {
        if self.physics_ticks == 0 {
            return self.release(id);
        }
        let (b, s) = self
            .live
            .remove(&id)
            .ok_or("source pool retire missing identity")?;
        let due = (t / self.physics_ticks + 1)
            .checked_mul(self.physics_ticks)
            .ok_or("source pool release clock overflow")?;
        self.pending.push_back((t, due, b, s));
        self.metrics.live -= 1;
        self.metrics.pending += 1;
        self.metrics.peak_pending = self.metrics.peak_pending.max(self.metrics.pending);
        Ok(())
    }
    /// WaitForFixedUpdate then WaitForEndOfFrame, using modeled phase grid.
    /// Disabled collider/HP callbacks do not receive a live activation again.
    pub fn commit_frame(&mut self, t: u64) {
        while self.pending.front().is_some_and(|p| p.1 <= t) {
            let (start, _, b, s) = self.pending.pop_front().unwrap();
            self.free[b].push_back(s);
            self.metrics.releases += 1;
            self.metrics.pending -= 1;
            let delay = t - start;
            self.metrics.release_delay_ticks += delay;
            self.metrics.max_release_delay = self.metrics.max_release_delay.max(delay);
        }
    }
    pub fn take(&mut self, id: u64, k: Kind) -> Result<(), String> {
        if self.live.contains_key(&id) {
            return Err("duplicate source pool identity".into());
        }
        let b = bucket(k);
        let slot = self.free[b]
            .pop_front()
            .ok_or("source pool capacity disagreement")?;
        self.metrics.reused += u64::from(self.ever[slot as usize]);
        self.ever[slot as usize] = true;
        self.live.insert(id, (b, slot));
        self.metrics.allocations += 1;
        self.metrics.live += 1;
        self.metrics.max_live = self.metrics.max_live.max(self.metrics.live);
        Ok(())
    }
    pub fn release(&mut self, id: u64) -> Result<(), String> {
        let (b, s) = self
            .live
            .remove(&id)
            .ok_or("source pool release missing identity")?;
        self.free[b].push_back(s);
        self.metrics.releases += 1;
        self.metrics.live -= 1;
        Ok(())
    }
    pub fn rank(&self, id: u64) -> u64 {
        u64::from(self.live.get(&id).map_or(u16::MAX, |x| x.1))
    }
    pub fn valid(&self) -> bool {
        let mut seen = [false; 234];
        for (i, q) in self.free.iter().enumerate() {
            for &s in q {
                let (a, b) = RANGES[i];
                if s < a || s >= b || std::mem::replace(&mut seen[s as usize], true) {
                    return false;
                }
            }
        }
        for &(i, s) in self.live.values() {
            let (a, b) = RANGES[i];
            if s < a || s >= b || std::mem::replace(&mut seen[s as usize], true) {
                return false;
            }
        }
        for &(_, _, i, s) in &self.pending {
            let (a, b) = RANGES[i];
            if s < a || s >= b || std::mem::replace(&mut seen[s as usize], true) {
                return false;
            }
        }
        seen.into_iter().all(|x| x)
            && self.metrics.allocations
                == self.metrics.releases + self.metrics.live + self.metrics.pending
            && self.live.len() as u64 == self.metrics.live
            && self.pending.len() as u64 == self.metrics.pending
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AttackStats {
    pub speed: f64,
    pub multi: u32,
    pub bounce: u32,
    pub rend: Option<profile::RendRow>,
    pub mine_level: Option<u32>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cache {
    pub current: Option<AttackStats>,
    pending: Option<(u64, AttackStats)>,
    pub staged: u64,
    pub committed: u64,
    pub coalesced: u64,
    pub delay_ticks: u64,
    pub max_delay: u64,
}
impl Cache {
    pub fn stage(&mut self, t: u64, s: AttackStats) {
        if self.current.is_none() {
            self.current = Some(s);
            return;
        }
        if self.pending.is_some_and(|(_, v)| v == s)
            || self.pending.is_none() && self.current == Some(s)
        {
            return;
        }
        let start = self.pending.map_or(t, |(old, _)| {
            self.coalesced += 1;
            old
        });
        self.staged += 1;
        self.pending = Some((start, s));
    }
    pub fn commit(&mut self, t: u64) {
        if let Some((start, s)) = self.pending.take() {
            self.current = Some(s);
            self.committed += 1;
            let d = t - start;
            self.delay_ticks += d;
            self.max_delay = self.max_delay.max(d);
        }
    }
    pub fn valid(self) -> bool {
        self.staged == self.committed + self.coalesced + u64::from(self.pending.is_some())
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"attack-speed-multishot-bounce-rend-mine-level-only","staged":{},"committed":{},"coalesced":{},"pending":{},"delay_ticks":{},"max_delay_ticks":{},"nativeForecastReady":false}}"#,
            self.staged,
            self.committed,
            self.coalesced,
            self.pending.is_some(),
            self.delay_ticks,
            self.max_delay
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn range() -> Range {
        Range {
            units: 35.32325821451197,
            level: 79,
            selected: 39,
            lab_base: 1.,
            lab_inc: 0.02,
            card_mult: 1.,
            module_add: 0.,
            disabled: false,
        }
    }
    #[test]
    fn source_range_distinct_thresholds() {
        let r = range();
        let t = r.thresholds().unwrap();
        assert!((t.max_distance - 11.753).abs() < 0.01);
        assert!(t.max_distance > t.marker_squared);
        let between = ((t.marker_squared + t.max_distance) * 0.5).sqrt();
        let p = Point {
            x: f64::from(between) * r.units,
            y: 0.,
        };
        assert!(!r.main(p) && r.multi(p));
        let mut q = r;
        q.disabled = true;
        assert_eq!(q.thresholds().unwrap().max_distance, 3.);
    }
    #[test]
    fn source_pool_waits_for_fixed_then_end_of_frame() {
        let mut p = Pool::new().with_deferred(6);
        for i in 1..=120 {
            p.take(i, Kind::Basic).unwrap();
        }
        p.retire(1, 7).unwrap();
        assert_eq!(p.metrics.live, 119);
        assert_eq!(p.metrics.pending, 1);
        assert!(p.pending_blocks(Kind::Fast));
        p.commit_frame(8);
        assert_eq!(p.metrics.releases, 0);
        p.commit_frame(16);
        assert_eq!(p.metrics.releases, 1);
        assert_eq!(p.metrics.max_release_delay, 9);
        p.take(121, Kind::Tank).unwrap();
        assert_eq!(p.rank(121), 0);
        assert!(p.valid());
    }
    #[test]
    fn source_pool_fifo_reuses_slot_not_activation_id() {
        let mut p = Pool::new();
        for i in 1..=120 {
            p.take(i, Kind::Basic).unwrap();
            assert_eq!(p.rank(i), i - 1);
        }
        assert!(p.take(121, Kind::Tank).is_err());
        p.take(122, Kind::Boss).unwrap();
        assert_eq!(p.rank(122), 224);
        p.release(1).unwrap();
        p.release(4).unwrap();
        p.take(123, Kind::Fast).unwrap();
        p.take(124, Kind::Protector).unwrap();
        assert_eq!(p.rank(123), 0);
        assert_eq!(p.rank(124), 3);
        assert!(p.valid());
        assert_eq!(p.metrics.reused, 2);
    }
    #[test]
    fn cache_refresh_after_frame_and_coalesces() {
        let mut c = Cache::default();
        let a = AttackStats {
            speed: 2.,
            multi: 1,
            bounce: 0,
            rend: None,
            mine_level: None,
        };
        c.stage(0, a);
        c.stage(10, AttackStats { speed: 3., ..a });
        c.stage(12, AttackStats { speed: 4., ..a });
        assert_eq!(c.current, Some(a));
        c.commit(20);
        assert_eq!(c.current.unwrap().speed, 4.);
        assert_eq!(
            (c.staged, c.committed, c.coalesced, c.max_delay),
            (2, 1, 1, 10)
        );
        assert!(c.valid());
    }
}
