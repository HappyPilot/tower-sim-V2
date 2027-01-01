//! Opt-in rotating ILM ring and moving bot auras. All field geometry is explicit.
//! Public rule sources: MyTower UW/economy docs, official v28 bot patch.
use crate::{spatial::Point, uw::Timer};
use std::{collections::BTreeMap, f64::consts::TAU};
/// Settled original inner-mine trigger child, actual level1 #37238,
/// not module sprite or AoE. Binds only the fixed W260 diagnostic units:
/// the existing sampled center trigger remains a proxy for Unity enter.
fn ilm_trigger_from_source1330(proof: Option<&str>, legacy: f64) -> Result<f64, String> {
    let Some(proof) = proof else {
        return Ok(legacy);
    };
    let expected = concat!(
        "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a,",
        "f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0,",
        "dd27f82eefcfbde893e298c474163b006a3c3a19c06529a220345c3914174ce1,",
        "ordinary-inner-settled,35.3232761925508"
    );
    if proof != expected {
        return Err("unverified ordinary ILM prefab trigger or diagnostic units".into());
    }
    Ok(f64::from(0.16_f32) * 35.3232761925508)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MineConfig {
    pub count: u32,
    pub extra: bool,
    pub cd: u64,
    pub initial_armed: bool,
    pub ring: f64,
    pub extra_ring: f64,
    pub turn: f64,
    pub trigger: f64,
    pub blast: f64,
    pub damage: f64,
    pub charge: f64,
    pub stun: u64,
    pub crit_chance: f64,
    pub crit_factor: f64,
}
impl MineConfig {
    pub fn spots(self) -> usize {
        self.count as usize + if self.extra { 6 } else { 0 }
    }
    pub fn point(self, i: usize, t: u64) -> Point {
        let (r, index, n) = if i < self.count as usize {
            (self.ring, i, self.count as usize)
        } else {
            (self.extra_ring, i - self.count as usize, 6)
        };
        Point::polar(
            r,
            (self.turn * t as f64).rem_euclid(TAU) + TAU * index as f64 / n as f64,
        )
    }
    pub fn damage_at(self, armed: u64, t: u64) -> f64 {
        self.damage * (1. + self.charge * (t - armed) as f64)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Aura {
    pub cd: u64,
    pub duration: u64,
    pub first: u64,
    pub orbit: f64,
    pub radius: f64,
    pub turn: f64,
    pub phase: f64,
    pub bonus: f64,
    pub cells: f64,
}
impl Aura {
    pub fn active(self, t: u64) -> bool {
        t >= self.first && (t - self.first) % self.cd < self.duration
    }
    pub fn center(self, t: u64) -> Point {
        Point::polar(
            self.orbit,
            (self.phase + self.turn * t as f64).rem_euclid(TAU),
        )
    }
    pub fn contains(self, t: u64, p: Point) -> bool {
        self.active(t) && self.center(t).dist2(p) <= self.radius * self.radius
    }
    /// Cumulative active ticks before t; independent of event segmentation.
    pub fn uptime(self, t: u64) -> u64 {
        let n = t.saturating_sub(self.first);
        n / self.cd * self.duration + (n % self.cd).min(self.duration)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub mines: Option<MineConfig>,
    pub golden: Option<Aura>,
    pub amplify: Option<Aura>,
    pub bot: Option<Aura>,
    pub maximum_power: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        fn enabled(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<bool, String> {
            match m.remove(k) {
                None | Some("false") => Ok(false),
                Some("true") => Ok(true),
                _ => Err(format!("invalid {k}")),
            }
        }
        fn aura(m: &mut BTreeMap<&str, &str>, prefix: &str) -> Result<Option<Aura>, String> {
            if !enabled(m, &format!("{prefix}_enabled"))? {
                return Ok(None);
            }
            fn read<T: std::str::FromStr>(
                m: &mut BTreeMap<&str, &str>,
                p: &str,
                k: &str,
            ) -> Result<T, String> {
                let key = format!("{p}_{k}");
                m.remove(key.as_str())
                    .ok_or_else(|| format!("missing {key}"))?
                    .parse()
                    .map_err(|_| format!("invalid {key}"))
            }
            Ok(Some(Aura {
                cd: read(m, prefix, "cooldown_ticks")?,
                duration: read(m, prefix, "duration_ticks")?,
                first: read(m, prefix, "first_tick")?,
                orbit: read(m, prefix, "orbit_radius")?,
                radius: read(m, prefix, "radius")?,
                turn: read(m, prefix, "radians_per_tick")?,
                phase: read(m, prefix, "phase")?,
                bonus: read(m, prefix, "bonus")?,
                cells: read(m, prefix, "cells_bonus")?,
            }))
        }
        macro_rules! get {
            ($k:literal,$ty:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        let mines = if enabled(m, "inner_land_mines_enabled")? {
            Some(MineConfig {
                count: get!("ilm_quantity", u32),
                extra: get!("ilm_extra_ring", bool),
                cd: get!("ilm_cooldown_ticks", u64),
                initial_armed: get!("ilm_initial_armed", bool),
                ring: get!("ilm_ring_radius", f64),
                extra_ring: get!("ilm_extra_ring_radius", f64),
                turn: get!("ilm_radians_per_tick", f64),
                trigger: ilm_trigger_from_source1330(
                    m.remove("source_1330_ilm_prefab_trigger"),
                    get!("ilm_trigger_radius", f64),
                )?,
                blast: get!("ilm_blast_radius", f64),
                damage: get!("ilm_hit_damage", f64),
                charge: get!("ilm_charge_per_tick", f64),
                stun: get!("ilm_stun_ticks", u64),
                crit_chance: get!("ilm_crit_chance", f64),
                crit_factor: get!("ilm_crit_factor", f64),
            })
        } else {
            None
        };
        let golden = aura(m, "golden_bot")?;
        let amplify = aura(m, "amplify_bot")?;
        let bot = aura(m, "bot_bot")?;
        if mines.is_none() && golden.is_none() && amplify.is_none() && bot.is_none() {
            return Ok(None);
        }
        let c = Self {
            mines,
            golden,
            amplify,
            bot,
            maximum_power: if bot.is_some() {
                get!("bot_maximum_power", f64)
            } else {
                1.
            },
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        let f = |x: f64, lo: f64, hi: f64| x.is_finite() && (lo..=hi).contains(&x);
        if self.mines.is_none()
            && self.golden.is_none()
            && self.amplify.is_none()
            && self.bot.is_none()
            || !f(self.maximum_power, 1., 1e6)
            || self.bot.is_none() && self.maximum_power != 1.
        {
            return Err("invalid support configuration".into());
        }
        for (i, a) in [self.golden, self.amplify, self.bot]
            .into_iter()
            .enumerate()
        {
            if let Some(a) = a {
                if !(1..=100_000_000).contains(&a.cd)
                    || a.duration == 0
                    || a.duration > a.cd
                    || a.first > 100_000_000
                    || !f(a.orbit, 0., 1e6)
                    || !f(a.radius, 1e-9, 1e6)
                    || !f(a.turn, -0.5, 0.5)
                    || !f(a.phase, -TAU, TAU)
                    || !f(a.bonus, 1., 1e6)
                    || !f(a.cells, 1., 1e6)
                    || i != 0 && a.cells != 1.
                {
                    return Err("invalid bot aura".into());
                }
            }
        }
        if let Some(m) = self.mines {
            if !(1..=6).contains(&m.count)
                || !(1..=100_000_000).contains(&m.cd)
                || !f(m.ring, 1e-9, 1e6)
                || !f(m.extra_ring, 0., 1e6)
                || m.extra && m.extra_ring <= m.ring
                || !f(m.turn, -0.5, 0.5)
                || !f(m.trigger, 1e-9, 1e6)
                || !f(m.blast, m.trigger, 1e6)
                || !f(m.damage, 1e-9, 1e200)
                || !f(m.charge, 0., 1e6)
                || m.stun > 1_000_000
                || !f(m.crit_chance, 0., 1.)
                || !f(m.crit_factor, 1., 1e6)
            {
                return Err("invalid Inner Land Mines inputs".into());
            }
        }
        Ok(())
    }
    pub fn bot_factor(self, t: u64, p: Point) -> f64 {
        self.bot
            .filter(|a| a.contains(t, p))
            .map_or(1., |a| a.bonus)
    }
    pub fn amplify(self, t: u64, p: Point) -> f64 {
        self.amplify
            .filter(|a| a.contains(t, p))
            .map_or(1., |a| a.bonus * self.bot_factor(t, p))
    }
    pub fn golden(self, t: u64, p: Point) -> (f64, f64, bool, bool) {
        let overlap = self.bot.is_some_and(|a| a.contains(t, p));
        if let Some(a) = self.golden.filter(|a| a.contains(t, p)) {
            (
                a.bonus * self.bot_factor(t, p),
                a.cells
                    * if overlap && a.cells > 1. {
                        self.maximum_power
                    } else {
                        1.
                    },
                true,
                overlap,
            )
        } else {
            (1., 1., false, false)
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub ilm_activations: u64,
    pub ilm_armed: u64,
    pub ilm_explosions: u64,
    pub ilm_wasted: u64,
    pub ilm_hits: u64,
    pub ilm_hp: f64,
    pub ilm_stuns: u64,
    pub ilm_crits: u64,
    pub ilm_remaining: u64,
    pub golden_ticks: u64,
    pub amplify_ticks: u64,
    pub bot_ticks: u64,
    pub golden_kills: u64,
    pub amplify_kills: u64,
    pub bot_golden_kills: u64,
    pub bot_marginal: f64,
    pub bot_cells_marginal: f64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.ilm_armed == self.ilm_explosions + self.ilm_remaining
            && self.ilm_wasted <= self.ilm_activations
            && self.ilm_crits <= self.ilm_hits
            && self.ilm_stuns <= self.ilm_hits
            && self.bot_golden_kills <= self.golden_kills
            && [self.ilm_hp, self.bot_marginal, self.bot_cells_marginal]
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.)
    }
    pub fn json(self) -> String {
        format!("{{\"ilm_activations\":{},\"ilm_armed\":{},\"ilm_explosions\":{},\"ilm_wasted_activations\":{},\"ilm_hits\":{},\"ilm_hp_removed\":{},\"ilm_stuns\":{},\"ilm_ultimate_crits\":{},\"ilm_remaining\":{},\"golden_active_ticks\":{},\"amplify_active_ticks\":{},\"bot_bot_active_ticks\":{},\"golden_kills\":{},\"amplify_kills\":{},\"bot_golden_kills\":{},\"golden_marginal_kill_coins\":{},\"golden_marginal_kill_cells\":{}}}",self.ilm_activations,self.ilm_armed,self.ilm_explosions,self.ilm_wasted,self.ilm_hits,self.ilm_hp,self.ilm_stuns,self.ilm_crits,self.ilm_remaining,self.golden_ticks,self.amplify_ticks,self.bot_ticks,self.golden_kills,self.amplify_kills,self.bot_golden_kills,self.bot_marginal,self.bot_cells_marginal)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct State {
    timer: Timer,
    armed: [Option<u64>; 12],
    pub metrics: Metrics,
}
impl State {
    pub fn new(c: Config) -> Self {
        let mut s = Self {
            timer: Timer::new(c.mines.map_or(0, |m| m.cd), 0),
            armed: [None; 12],
            metrics: Metrics::default(),
        };
        if let Some(m) = c.mines.filter(|m| m.initial_armed) {
            s.arm(m, 0);
        }
        s
    }
    pub fn next(&self) -> u64 {
        self.timer.due()
    }
    pub fn pickup(&mut self, cut: u64) {
        self.timer.cut(cut)
    }
    fn arm(&mut self, m: MineConfig, t: u64) -> u64 {
        let mut n = 0;
        for x in &mut self.armed[..m.spots()] {
            if x.is_none() {
                *x = Some(t);
                n += 1;
            }
        }
        self.metrics.ilm_armed += n;
        n
    }
    pub fn prepare(&mut self, m: MineConfig, t: u64) {
        let n = self.timer.mature(t, m.cd);
        if n > 0 {
            self.metrics.ilm_activations += n;
            let armed = self.arm(m, t);
            self.metrics.ilm_wasted += n - u64::from(armed > 0);
        }
    }
    pub fn armed_at(&self, i: usize) -> Option<u64> {
        self.armed[i]
    }
    pub fn detonate(&mut self, i: usize) -> Option<u64> {
        let at = self.armed[i].take();
        if at.is_some() {
            self.metrics.ilm_explosions += 1;
        }
        at
    }
    pub fn snapshot(&self, c: Config, t: u64) -> Metrics {
        Metrics {
            ilm_remaining: self.armed.iter().filter(|x| x.is_some()).count() as u64,
            golden_ticks: c.golden.map_or(0, |a| a.uptime(t)),
            amplify_ticks: c.amplify.map_or(0, |a| a.uptime(t)),
            bot_ticks: c.bot.map_or(0, |a| a.uptime(t)),
            ..self.metrics
        }
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    let a = Aura {
        cd: 10,
        duration: 6,
        first: 0,
        orbit: 0.,
        radius: 20.,
        turn: 0.,
        phase: 0.,
        bonus: 3.,
        cells: 2.,
    };
    Config {
        mines: Some(MineConfig {
            count: 2,
            extra: false,
            cd: 5,
            initial_armed: true,
            ring: 2.,
            extra_ring: 3.,
            turn: 0.,
            trigger: 1.,
            blast: 2.,
            damage: 10.,
            charge: 0.1,
            stun: 3,
            crit_chance: 0.,
            crit_factor: 2.,
        }),
        golden: Some(a),
        amplify: Some(Aura {
            bonus: 4.,
            cells: 1.,
            ..a
        }),
        bot: Some(Aura {
            bonus: 2.,
            cells: 1.,
            ..a
        }),
        maximum_power: 1.5,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rearm_only_empty_spots_keeps_charge() {
        let c = fixture();
        let m = c.mines.unwrap();
        let mut s = State::new(c);
        s.prepare(m, 5);
        assert_eq!(s.armed_at(0), Some(0));
        assert_eq!(s.metrics.ilm_wasted, 1);
        assert_eq!(s.detonate(0), Some(0));
        assert_eq!(m.damage_at(0, 5), 15.);
        s.prepare(m, 10);
        assert_eq!(s.armed_at(0), Some(10));
        assert_eq!(s.armed_at(1), Some(0));
        assert_eq!(s.metrics.ilm_armed, 3);
        assert!(s.snapshot(c, 10).valid());
        s.pickup(11);
        s.prepare(m, 11);
        assert_eq!(s.metrics.ilm_activations, 4);
        assert_eq!(s.metrics.ilm_wasted, 3);
    }
    #[test]
    fn moving_zones_and_bot_overlap() {
        let c = fixture();
        let p = Point { x: 2., y: 0. };
        assert_eq!(c.golden(5, p), (6., 3., true, true));
        assert_eq!(c.amplify(5, p), 8.);
        assert_eq!(c.golden(6, p), (1., 1., false, false));
        let mut a = c.golden.unwrap();
        a.orbit = 2.;
        a.radius = 0.5;
        a.turn = std::f64::consts::FRAC_PI_2 / 4.;
        assert!(a.contains(0, p));
        assert!(!a.contains(4, p));
        assert_eq!(a.uptime(27), 18);
    }
    #[test]
    fn ring_geometry_extra_and_rotation() {
        let mut m = fixture().mines.unwrap();
        m.extra = true;
        assert_eq!(m.spots(), 8);
        assert!((m.point(2, 0).norm2() - 9.).abs() < 1e-12);
        m.turn = std::f64::consts::FRAC_PI_2 / 4.;
        let p = m.point(0, 4);
        assert!(p.x.abs() < 1e-12);
        assert_eq!(p.y, 2.);
    }
}

#[test]
fn source_1330_ordinary_trigger_binds_prefab_radius_not_module_or_aoe() {
    let proof = concat!(
        "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a,",
        "f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0,",
        "dd27f82eefcfbde893e298c474163b006a3c3a19c06529a220345c3914174ce1,",
        "ordinary-inner-settled,35.3232761925508"
    );
    let projected = ilm_trigger_from_source1330(Some(proof), 3.5174901176799196).unwrap();
    assert_eq!(projected, f64::from(0.16_f32) * 35.3232761925508);
    assert!((3.5174901176799196..projected).contains(&4.5));
    assert_eq!(ilm_trigger_from_source1330(None, 3.5).unwrap(), 3.5);
    assert!(ilm_trigger_from_source1330(
        Some(&proof.replace("ordinary-inner-settled", "module")),
        3.5
    )
    .is_err());
}
