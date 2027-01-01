//! Explicit cooldown/activation state for BH and CF, plus sampled Spotlight.
//! Timers use game ticks. No claim of full game coverage or Unity-frame fidelity.
use crate::spatial::{Config as Geometry, Point};
use std::{collections::BTreeMap, f64::consts::TAU};
const OFF: i64 = i64::MAX;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub gcomp_cut: u64,
    pub bh_pulse: u64,
    pub bh_fraction: f64,
    pub consume: f64,
    pub cf_reduction: f64,
    pub disable_ranged: bool,
    pub sl_count: u32,
    pub sl_angle: f64,
    pub sl_bonus: f64,
    pub sl_turn: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("uw_clock_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid uw_clock_enabled".into()),
        }
        macro_rules! get {
            ($k:literal,$ty:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        Ok(Some(Self {
            gcomp_cut: get!("gcomp_cut_ticks", u64),
            bh_pulse: get!("bh_damage_pulse_ticks", u64),
            bh_fraction: get!("bh_damage_fraction_per_pulse", f64),
            consume: get!("bh_consume_fraction", f64),
            cf_reduction: get!("cf_damage_reduction", f64),
            disable_ranged: get!("bh_disable_ranged", bool),
            sl_count: get!("spotlight_count", u32),
            sl_angle: get!("spotlight_angle_degrees", f64),
            sl_bonus: get!("spotlight_bonus", f64),
            sl_turn: get!("spotlight_radians_per_tick", f64),
        }))
    }
    pub fn validate(self, g: Geometry) -> Result<(), String> {
        let bounded = |x: f64, max: f64| x.is_finite() && x >= 0. && x <= max;
        if g.step != 1
            || self.gcomp_cut > 100_000_000
            || !bounded(self.bh_fraction, 1.)
            || !bounded(self.consume, 0.75)
            || !bounded(self.cf_reduction, 0.25)
            || self.bh_pulse > 1_000_000
            || (self.bh_pulse == 0) != (self.bh_fraction == 0.)
            || self.bh_pulse > 0 && (g.hole.duration == 0 || g.hole.duration % self.bh_pulse != 0)
            || g.hole.count == 0 && (self.consume > 0. || self.disable_ranged)
            || g.field.cooldown == 0 && self.cf_reduction > 0.
            || self.sl_count > 4
            || !bounded(self.sl_angle, 180.)
            || self.sl_count > 0 && self.sl_angle <= 0.
            || !self.sl_bonus.is_finite()
            || !(1.0..=1e6).contains(&self.sl_bonus)
            || !self.sl_turn.is_finite()
            || self.sl_turn.abs() > 0.5
        {
            return Err("invalid dynamic UW inputs (motion step must be 1)".into());
        }
        Ok(())
    }
    pub fn lit(self, p: Point, boss: bool, t: u64) -> bool {
        if self.sl_count == 0 {
            return false;
        }
        let a = p.y.atan2(p.x);
        let offset = (self.sl_turn * t as f64).rem_euclid(TAU);
        let half = (self.sl_angle * 0.5 + if boss { 12. } else { 2. }).to_radians();
        (0..self.sl_count).any(|i| {
            let beam = offset + TAU * i as f64 / self.sl_count as f64;
            ((a - beam + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI).abs() <= half
        })
    }
    pub fn spotlight(self, p: Point, boss: bool, t: u64, bonus_multiplier: f64) -> f64 {
        if self.lit(p, boss, t) {
            self.sl_bonus * bonus_multiplier
        } else {
            1.
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct View {
    pub bh: Option<u64>,
    pub cf: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Update {
    pub pulse: Option<u64>,
    pub closed: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timer {
    next: i64,
    end: u64,
    starts: u64,
    fires: u64,
    pending: u64,
}
impl Timer {
    pub(crate) fn new(cd: u64, dur: u64) -> Self {
        Self {
            next: if cd == 0 {
                OFF
            } else if cd <= dur {
                0
            } else {
                cd as i64
            },
            end: 0,
            starts: 0,
            fires: 0,
            pending: 0,
        }
    }
    fn active(self, t: u64) -> bool {
        self.end > t
    }
    fn epoch(self, t: u64) -> Option<u64> {
        self.active(t).then(|| self.starts - 1)
    }
    pub(crate) fn cut(&mut self, n: u64) {
        if self.next != OFF {
            self.next -= n as i64;
        }
    }
    pub(crate) fn due(self) -> u64 {
        if self.next == OFF {
            u64::MAX
        } else {
            self.next.max(0) as u64
        }
    }
    fn next(self, t: u64) -> u64 {
        self.due()
            .min(if self.active(t) { self.end } else { u64::MAX })
    }
    pub(crate) fn mature(&mut self, t: u64, cd: u64) -> u64 {
        if cd == 0 || self.next > t as i64 {
            return 0;
        }
        let n = ((t as i64 - self.next) as u64) / cd + 1;
        self.next += (n * cd) as i64;
        self.fires += n;
        n
    }
    fn start(&mut self, t: u64, dur: u64) {
        self.end = t + dur;
        self.starts += 1;
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub bh_fires: u64,
    pub bh_starts: u64,
    pub bh_pending: u64,
    pub cf_fires: u64,
    pub cf_restarts: u64,
    pub bh_active_ticks: u64,
    pub cf_active_ticks: u64,
    pub bh_pulses: u64,
    pub bh_hits: u64,
    pub bh_hp: f64,
    pub consume_hits: u64,
    pub consume_hp: f64,
    pub bh_tagged_kills: u64,
    pub bh_overlap_kills: u64,
    pub cf_reduced_attacks: u64,
    pub cf_raw_damage_removed: f64,
    pub spotlight_kills: u64,
    pub gcomp_pickups: u64,
    pub gcomp_dome_activations: u64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.bh_fires == self.bh_starts + self.bh_pending
            && self.bh_hp.is_finite()
            && self.bh_hp >= 0.
            && self.consume_hp.is_finite()
            && self.consume_hp >= 0.
            && self.cf_raw_damage_removed.is_finite()
            && self.cf_raw_damage_removed >= 0.
    }
    pub fn json(self) -> String {
        format!("{{\"bh_fires\":{},\"bh_starts\":{},\"bh_pending\":{},\"cf_fires\":{},\"cf_restarts\":{},\"bh_active_ticks\":{},\"cf_active_ticks\":{},\"bh_pulses\":{},\"bh_hits\":{},\"bh_hp_removed\":{},\"consume_hits\":{},\"consume_hp_removed\":{},\"bh_tagged_kills\":{},\"bh_overlap_kills\":{},\"cf_reduced_attacks\":{},\"cf_raw_damage_removed\":{},\"spotlight_kills\":{},\"gcomp_pickups\":{},\"gcomp_dome_activations\":{}}}",self.bh_fires,self.bh_starts,self.bh_pending,self.cf_fires,self.cf_restarts,self.bh_active_ticks,self.cf_active_ticks,self.bh_pulses,self.bh_hits,self.bh_hp,self.consume_hits,self.consume_hp,self.bh_tagged_kills,self.bh_overlap_kills,self.cf_reduced_attacks,self.cf_raw_damage_removed,self.spotlight_kills,self.gcomp_pickups,self.gcomp_dome_activations)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct State {
    bh: Timer,
    cf: Timer,
    next_pulse: u64,
    pub metrics: Metrics,
}
impl State {
    pub fn new(g: Geometry) -> Self {
        Self {
            bh: Timer::new(g.hole.cooldown, g.hole.duration),
            cf: Timer::new(g.field.cooldown, g.field.duration),
            next_pulse: u64::MAX,
            metrics: Metrics::default(),
        }
    }
    pub fn view(&self, t: u64) -> View {
        View {
            bh: self.bh.epoch(t),
            cf: self.cf.active(t),
        }
    }
    pub fn next(&self, t: u64) -> u64 {
        self.bh.next(t).min(self.cf.next(t)).min(self.next_pulse)
    }
    pub fn account(&mut self, from: u64, to: u64) {
        self.metrics.bh_active_ticks += to.min(self.bh.end).saturating_sub(from);
        self.metrics.cf_active_ticks += to.min(self.cf.end).saturating_sub(from);
    }
    pub fn pickup(&mut self, c: Config) {
        if c.gcomp_cut > 0 {
            self.bh.cut(c.gcomp_cut);
            self.cf.cut(c.gcomp_cut);
            self.metrics.gcomp_pickups += 1;
        }
    }
    pub fn update(&mut self, t: u64, g: Geometry, c: Config) -> Update {
        let mut out = Update::default();
        if self.next_pulse == t {
            out.pulse = Some(self.bh.starts - 1);
            self.metrics.bh_pulses += 1;
            self.next_pulse = t + c.bh_pulse;
        }
        if self.bh.end != 0 && self.bh.end == t {
            out.closed = Some(self.bh.starts - 1);
            self.bh.end = 0;
            self.next_pulse = u64::MAX;
        }
        let fires = self.bh.mature(t, g.hole.cooldown);
        self.bh.pending += fires;
        if !self.bh.active(t) && self.bh.pending > 0 {
            self.bh.pending -= 1;
            self.bh.start(t, g.hole.duration);
            if c.bh_pulse > 0 {
                self.next_pulse = t + c.bh_pulse;
            }
        }
        let cf = self.cf.mature(t, g.field.cooldown);
        if cf > 0 {
            if self.cf.active(t) {
                self.metrics.cf_restarts += 1;
            }
            self.metrics.cf_restarts += cf - 1;
            self.cf.start(t, g.field.duration);
        }
        self.metrics.bh_fires = self.bh.fires;
        self.metrics.bh_starts = self.bh.starts;
        self.metrics.bh_pending = self.bh.pending;
        self.metrics.cf_fires = self.cf.fires;
        out
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        gcomp_cut: 0,
        bh_pulse: 1,
        bh_fraction: 0.02,
        consume: 0.,
        cf_reduction: 0.,
        disable_ranged: false,
        sl_count: 0,
        sl_angle: 0.,
        sl_bonus: 1.,
        sl_turn: 0.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::{Field, Hole};
    #[test]
    fn queued_bh_and_restarting_cf_preserve_overshoot() {
        let mut g = crate::spatial::fixture();
        g.hole = Hole {
            count: 1,
            cooldown: 10,
            duration: 15,
            center_radius: 6.,
            radius: 2.,
            pull_per_tick: 1.,
        };
        g.field = Field {
            cooldown: 10,
            duration: 15,
            radius: 8.,
            slow: 0.5,
        };
        let mut c = fixture();
        c.bh_pulse = 0;
        c.bh_fraction = 0.;
        c.gcomp_cut = 27;
        let mut s = State::new(g);
        s.update(0, g, c);
        assert_eq!(
            s.view(0),
            View {
                bh: Some(0),
                cf: true
            }
        );
        s.account(0, 2);
        s.pickup(c);
        s.update(2, g, c);
        assert_eq!(s.metrics.bh_fires, 3);
        assert_eq!(s.metrics.bh_pending, 2);
        assert_eq!(s.metrics.cf_fires, 3);
        assert_eq!(s.metrics.cf_restarts, 2);
        assert_eq!(s.bh.due(), 3);
        s.account(2, 3);
        s.update(3, g, c);
        assert_eq!(s.metrics.bh_pending, 3);
        s.account(3, 13);
        s.update(13, g, c);
        s.account(13, 15);
        let u = s.update(15, g, c);
        assert_eq!(u.closed, Some(0));
        assert_eq!(s.view(15).bh, Some(1));
        assert_eq!(s.metrics.bh_active_ticks, 15);
        assert!(s.metrics.valid());
    }
    #[test]
    fn spotlight_rotation_padding_and_overlap_once() {
        let mut c = fixture();
        c.sl_count = 1;
        c.sl_angle = 30.;
        c.sl_bonus = 4.;
        let p = Point::polar(10., 20_f64.to_radians());
        assert_eq!(c.spotlight(p, false, 0, 1.), 1.);
        assert_eq!(c.spotlight(p, true, 0, 1.), 4.);
        c.sl_turn = 2_f64.to_radians();
        assert_eq!(c.spotlight(p, false, 10, 1.), 4.);
        c.sl_count = 4;
        c.sl_angle = 180.;
        assert_eq!(c.spotlight(p, false, 0, 1.), 4.);
    }
    #[test]
    fn pulse_at_closure_uses_old_epoch() {
        let mut g = crate::spatial::fixture();
        g.hole = Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 2.,
            pull_per_tick: 1.,
        };
        let mut c = fixture();
        c.bh_pulse = 2;
        let mut s = State::new(g);
        s.update(0, g, c);
        assert_eq!(s.next(0), 2);
        assert_eq!(s.update(2, g, c).pulse, Some(0));
        let u = s.update(4, g, c);
        assert_eq!(
            (u.pulse, u.closed, s.view(4).bh),
            (Some(0), Some(0), Some(1))
        );
        assert_eq!(s.next(4), 6);
    }
    #[test]
    fn timers_match_independent_tick_countdown_oracle() {
        for seed in 0..32u64 {
            let mut rng = crate::Rng(seed);
            let mut g = crate::spatial::fixture();
            let bh_cd = 4 + seed % 13;
            let bh_dur = 3 + seed % 11;
            let cf_cd = 5 + seed % 7;
            let cf_dur = 2 + seed % 13;
            g.hole = Hole {
                count: 1,
                cooldown: bh_cd,
                duration: bh_dur,
                center_radius: 6.,
                radius: 2.,
                pull_per_tick: 1.,
            };
            g.field = Field {
                cooldown: cf_cd,
                duration: cf_dur,
                radius: 8.,
                slow: 0.5,
            };
            let mut cfg = fixture();
            cfg.gcomp_cut = 17;
            let mut s = State::new(g);
            let mut bh_left = if bh_cd <= bh_dur { 0 } else { bh_cd as i64 };
            let mut cf_left = if cf_cd <= cf_dur { 0 } else { cf_cd as i64 };
            let (
                mut bh_duration,
                mut cf_duration,
                mut pending,
                mut fires,
                mut starts,
                mut cf_fires,
                mut bh_active,
                mut cf_active,
            ) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
            for tick in 0..1000 {
                if tick > 0 {
                    s.account(tick - 1, tick);
                    bh_active += u64::from(bh_duration > 0);
                    cf_active += u64::from(cf_duration > 0);
                    bh_duration = bh_duration.saturating_sub(1);
                    cf_duration = cf_duration.saturating_sub(1);
                    bh_left -= 1;
                    cf_left -= 1;
                }
                if rng.chance(0.08) {
                    s.pickup(cfg);
                    bh_left -= 17;
                    cf_left -= 17;
                }
                while bh_left <= 0 {
                    bh_left += bh_cd as i64;
                    fires += 1;
                    pending += 1;
                }
                if bh_duration == 0 && pending > 0 {
                    pending -= 1;
                    starts += 1;
                    bh_duration = bh_dur;
                }
                while cf_left <= 0 {
                    cf_left += cf_cd as i64;
                    cf_fires += 1;
                    cf_duration = cf_dur;
                }
                s.update(tick, g, cfg);
                assert_eq!(
                    (
                        s.metrics.bh_fires,
                        s.metrics.bh_starts,
                        s.metrics.bh_pending,
                        s.metrics.cf_fires,
                        s.metrics.bh_active_ticks,
                        s.metrics.cf_active_ticks
                    ),
                    (fires, starts, pending, cf_fires, bh_active, cf_active)
                );
                assert_eq!(
                    s.view(tick),
                    View {
                        bh: (bh_duration > 0).then(|| starts - 1),
                        cf: cf_duration > 0
                    }
                );
                assert!(s.next(tick) > tick);
            }
        }
    }

    #[test]
    fn uw_profile_spotlight_scales_only_lit_active_beams() {
        let mut c = fixture();
        c.sl_count = 1;
        c.sl_angle = 30.;
        c.sl_bonus = 4.;
        let lit = Point { x: 5., y: 0. };
        let dark = Point { x: -5., y: 0. };
        assert_eq!(c.spotlight(lit, false, 0, 1.5), 6.);
        assert_eq!(c.spotlight(dark, false, 0, 1.5), 1.);
        c.sl_count = 0;
        assert_eq!(c.spotlight(lit, false, 0, 1e6), 1.);
    }

    #[test]
    fn c14_cf_duration_change_only_affects_new_activation_or_recast() {
        let mut g = crate::spatial::fixture();
        g.field = Field {
            cooldown: 20,
            duration: 15,
            radius: 8.,
            slow: 0.5,
        };
        let mut c = fixture();
        c.bh_pulse = 0;
        c.bh_fraction = 0.;
        let mut s = State::new(g);
        s.update(20, g, c);
        assert_eq!(s.cf.end, 35);
        g.field.duration += 1500;
        s.update(30, g, c); // Perk acquired while old window is active.
        assert_eq!(s.cf.end, 35);
        assert!(!s.view(35).cf);
        s.update(40, g, c);
        assert_eq!(s.cf.end, 1555);
        c.gcomp_cut = 15;
        s.pickup(c);
        s.update(45, g, c); // Recast uses the new duration too.
        assert_eq!(s.cf.end, 1560);
        assert_eq!(s.metrics.cf_restarts, 1);
    }
}
