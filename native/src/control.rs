//! Experimental persistent bot effects and Guardian Bounty. Effective inputs only.
//! Official v28.0.4, v29 and v30 notes; explicit sampled conventions in docs.
use crate::{spatial::Point, support};
use std::{collections::BTreeMap, f64::consts::TAU};
const NEVER: u64 = u64::MAX;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pulse {
    pub cd: u64,
    pub first: u64,
    pub orbit: f64,
    pub radius: f64,
    pub turn: f64,
    pub phase: f64,
}
impl Pulse {
    pub fn center(self, t: u64) -> Point {
        Point::polar(
            self.orbit,
            (self.phase + self.turn * t as f64).rem_euclid(TAU),
        )
    }
    pub fn covers(self, t: u64, p: Point) -> bool {
        self.center(t).dist2(p) <= self.radius * self.radius
    }
    pub(crate) fn valid(self) -> bool {
        (1..=100_000_000).contains(&self.cd)
            && self.first <= 100_000_000
            && range(self.orbit, 0., 1e6)
            && range(self.radius, 1e-9, 1e6)
            && range(self.turn, -0.5, 0.5)
            && range(self.phase, -TAU, TAU)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flame {
    pub pulse: Pulse,
    pub damage: f64,
    pub stacks: u32,
    pub reduction: f64,
    pub wildfire: f64,
    pub wildfire_ticks: u64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Thunder {
    pub pulse: Pulse,
    pub stun: u64,
    pub linger: u64,
    pub slow: f64,
    pub titan: f64,
    pub titan_mass_slope: f64,
    pub titan_cap: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounty {
    pub pulse: Pulse,
    pub targets: u32,
    pub bonus: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub tps: u64,
    pub decay: bool,
    pub flame: Option<Flame>,
    pub thunder: Option<Thunder>,
    pub bounty: Option<Bounty>,
    pub echo: f64,
}
fn range(x: f64, lo: f64, hi: f64) -> bool {
    x.is_finite() && (lo..=hi).contains(&x)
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
        fn read<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        fn pulse(m: &mut BTreeMap<&str, &str>, p: &str) -> Result<Pulse, String> {
            Ok(Pulse {
                cd: read(m, &format!("{p}_cooldown_ticks"))?,
                first: read(m, &format!("{p}_first_tick"))?,
                orbit: read(m, &format!("{p}_orbit_radius"))?,
                radius: read(m, &format!("{p}_radius"))?,
                turn: read(m, &format!("{p}_radians_per_tick"))?,
                phase: read(m, &format!("{p}_phase"))?,
            })
        }
        if !enabled(m, "control_bots_enabled")? {
            return Ok(None);
        }
        let flame = if enabled(m, "flame_bot_enabled")? {
            Some(Flame {
                pulse: pulse(m, "flame_bot")?,
                damage: read(m, "flame_bot_hit_damage")?,
                stacks: read(m, "flame_bot_burn_stacks")?,
                reduction: read(m, "flame_bot_damage_reduction")?,
                wildfire: read(m, "wildfire_multiplier")?,
                wildfire_ticks: read(m, "wildfire_duration_ticks")?,
            })
        } else {
            None
        };
        let thunder = if enabled(m, "thunder_bot_enabled")? {
            Some(Thunder {
                pulse: pulse(m, "thunder_bot")?,
                stun: read(m, "thunder_bot_stun_ticks")?,
                linger: read(m, "thunder_bot_linger_ticks")?,
                slow: read(m, "thunder_bot_linger_slow")?,
                titan: read(m, "titan_shock_coefficient")?,
                titan_mass_slope: read(m, "titan_shock_mass_log_slope")?,
                titan_cap: read(m, "titan_shock_cap")?,
            })
        } else {
            None
        };
        let bounty = if enabled(m, "guardian_bounty_enabled")? {
            Some(Bounty {
                pulse: pulse(m, "guardian_bounty")?,
                targets: read(m, "guardian_bounty_targets")?,
                bonus: read(m, "guardian_bounty_bonus")?,
            })
        } else {
            None
        };
        let c = Self {
            tps: read(m, "control_ticks_per_second")?,
            decay: read(m, "shared_stun_decay")?,
            flame,
            thunder,
            bounty,
            echo: read(m, "echoing_shot_bullets")?,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if !(10..=1_000_000).contains(&self.tps)
            || !range(self.echo, 1., 12.)
            || self.echo > 1. && self.echo < 3.
            || self.echo.fract() != 0.
            || self.flame.is_none()
                && self.thunder.is_none()
                && self.bounty.is_none()
                && self.echo == 1.
                && !self.decay
        {
            return Err("invalid control config".into());
        }
        if let Some(f) = self.flame {
            if !f.pulse.valid()
                || !range(f.damage, 1e-9, 1e200)
                || !(1..=10).contains(&f.stacks)
                || !range(f.reduction, 0., 0.95)
                || !range(f.wildfire, 1., 3.5)
                || f.wildfire_ticks > 100_000_000
                || (f.wildfire > 1.) != (f.wildfire_ticks > 0)
            {
                return Err("invalid Flame Bot config".into());
            }
        }
        if let Some(t) = self.thunder {
            if !t.pulse.valid()
                || !(1..=1_000_000).contains(&t.stun)
                || t.linger > 1_000_000
                || !range(t.slow, 0., 0.95)
                || !range(t.titan, 0., 0.25)
                || !range(t.titan_mass_slope, 0., 10.)
                || !range(t.titan_cap, 0., 0.95)
            {
                return Err("invalid Thunder Bot config".into());
            }
        }
        if let Some(b) = self.bounty {
            if !b.pulse.valid() || !(1..=10).contains(&b.targets) || !range(b.bonus, 0.01, 1.) {
                return Err("invalid Guardian Bounty config".into());
            }
        }
        Ok(())
    }
    pub fn echo_factor(self, s: Option<support::Config>, t: u64, p: Point) -> f64 {
        if self.echo == 1. {
            return 1.;
        }
        if let Some(s) = s {
            if s.amplify.is_some_and(|a| a.contains(t, p)) {
                return self.echo * power(Some(s), t, p);
            }
        }
        1.
    }
    pub fn dw_echo(self, s: Option<support::Config>, t: u64, p: Point) -> u32 {
        (self.echo_factor(s, t, p) / 3.).floor().max(1.) as u32
    }
}
pub(crate) fn power(s: Option<support::Config>, t: u64, p: Point) -> f64 {
    s.filter(|s| s.bot.is_some_and(|a| a.contains(t, p)))
        .map_or(1., |s| s.maximum_power)
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Enemy {
    pub stacks: u32,
    pub burn_next: Option<u64>,
    pub flame_cut: f64,
    pub wild_until: u64,
    pub wild_bonus: f64,
    pub thunder_until: u64,
    pub linger_until: u64,
    pub linger_slow: f64,
    pub titan_cut: f64,
    pub stunned_ticks: u64,
    pub bounty_marks: u64,
}
impl Enemy {
    pub fn wild(self, t: u64) -> f64 {
        if t < self.wild_until {
            self.wild_bonus.max(1.)
        } else {
            1.
        }
    }
    pub fn slow(self, t: u64) -> f64 {
        if t >= self.thunder_until && t < self.linger_until {
            1. - self.linger_slow
        } else {
            1.
        }
    }
    pub fn stun_duration(self, c: Option<Config>, base: u64) -> u64 {
        if let Some(c) = c.filter(|c| c.decay) {
            if base == 0 {
                0
            } else {
                ((base as f64 * 0.995_f64.powf(self.stunned_ticks as f64 / c.tps as f64)).floor()
                    as u64)
                    .max(1)
            }
        } else {
            base
        }
    }
    pub fn record_stun(&mut self, from: u64, to: u64, until: u64) {
        self.stunned_ticks += to.min(until).saturating_sub(from)
    }
    pub fn flame(&mut self, c: Flame, t: u64, tps: u64, bot: f64, power: f64) {
        self.stacks = (self.stacks + c.stacks).min(10);
        if self.burn_next.is_none() {
            self.burn_next = Some(t + tps.div_ceil(self.stacks as u64));
        }
        self.flame_cut = self.flame_cut.max((c.reduction * bot).min(0.95));
        if c.wildfire > 1. {
            let bonus = c.wildfire * power;
            let old = self.wild(t);
            self.wild_bonus = old.max(bonus);
            self.wild_until = self.wild_until.max(t + c.wildfire_ticks);
        }
    }
    pub fn burn(&mut self, t: u64, tps: u64) -> bool {
        if self.burn_next != Some(t) {
            return false;
        }
        self.burn_next = Some(t + tps.div_ceil(self.stacks as u64));
        true
    }
    pub fn thunder(
        &mut self,
        cfg: Config,
        c: Thunder,
        t: u64,
        half: bool,
        mass: f64,
        bot: f64,
        power: f64,
    ) -> u64 {
        let duration = self.stun_duration(Some(cfg), if half { c.stun / 2 } else { c.stun });
        self.thunder_until = self.thunder_until.max(t + duration);
        self.linger_until = self.linger_until.max(self.thunder_until + c.linger);
        self.linger_slow = self
            .linger_slow
            .max((c.slow * bot * if half { 0.5 } else { 1. }).min(0.95));
        let cut =
            (c.titan * (1. + c.titan_mass_slope * mass.max(1.).log10()) * power).min(c.titan_cap);
        self.titan_cut = self.titan_cut.max(cut);
        duration
    }
    pub fn attack_interval(self, base: u64) -> u64 {
        if self.titan_cut == 0. {
            base
        } else {
            {
                let n = base as f64 / (1. - self.titan_cut);
                if (n - n.round()).abs() <= 1e-10 * n.max(1.) {
                    n.round() as u64
                } else {
                    n.ceil() as u64
                }
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub flame_activations: u64,
    pub flame_marks: u64,
    pub burn_hits: u64,
    pub burn_hp: f64,
    pub flame_raw_removed: f64,
    pub thunder_activations: u64,
    pub thunder_marks: u64,
    pub thunder_stuns: u64,
    pub titan_marks: u64,
    pub stun_ticks: u64,
    pub echo_contacts: u64,
    pub echo_extra_weight: f64,
    pub echo_dw_extra_tags: u64,
    pub bounty_activations: u64,
    pub bounty_marks: u64,
    pub bounty_kills: u64,
    pub bounty_coins: f64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        [
            self.burn_hp,
            self.flame_raw_removed,
            self.echo_extra_weight,
            self.bounty_coins,
        ]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.)
            && self.bounty_kills <= self.bounty_marks
            && self.thunder_stuns <= self.thunder_marks
    }
    pub fn json(self) -> String {
        format!("{{\"flame_activations\":{},\"flame_marks\":{},\"burn_hits\":{},\"burn_hp_removed\":{},\"flame_raw_damage_removed\":{},\"thunder_activations\":{},\"thunder_marks\":{},\"thunder_stuns\":{},\"titan_marks\":{},\"stunned_enemy_ticks\":{},\"echo_contacts\":{},\"echo_extra_weight\":{},\"echo_dw_extra_tags\":{},\"bounty_activations\":{},\"bounty_marks\":{},\"bounty_kills\":{},\"bounty_marginal_kill_coins\":{}}}",self.flame_activations,self.flame_marks,self.burn_hits,self.burn_hp,self.flame_raw_removed,self.thunder_activations,self.thunder_marks,self.thunder_stuns,self.titan_marks,self.stun_ticks,self.echo_contacts,self.echo_extra_weight,self.echo_dw_extra_tags,self.bounty_activations,self.bounty_marks,self.bounty_kills,self.bounty_coins)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct State {
    flame: u64,
    thunder: u64,
    bounty: u64,
    pub metrics: Metrics,
}
impl State {
    pub fn new(c: Config) -> Self {
        Self {
            flame: c.flame.map_or(NEVER, |x| x.pulse.first),
            thunder: c.thunder.map_or(NEVER, |x| x.pulse.first),
            bounty: c.bounty.map_or(NEVER, |x| x.pulse.first),
            metrics: Metrics::default(),
        }
    }
    pub fn next(&self) -> u64 {
        self.flame.min(self.thunder).min(self.bounty)
    }
    pub fn due(&mut self, c: Config, t: u64) -> (bool, bool, bool) {
        let f = self.flame == t;
        let h = self.thunder == t;
        let b = self.bounty == t;
        if f {
            self.flame += c.flame.unwrap().pulse.cd;
            self.metrics.flame_activations += 1;
        }
        if h {
            self.thunder += c.thunder.unwrap().pulse.cd;
            self.metrics.thunder_activations += 1;
        }
        if b {
            self.bounty += c.bounty.unwrap().pulse.cd;
            self.metrics.bounty_activations += 1;
        }
        (f, h, b)
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    let p = Pulse {
        cd: 20,
        first: 0,
        orbit: 0.,
        radius: 20.,
        turn: 0.,
        phase: 0.,
    };
    Config {
        tps: 10,
        decay: true,
        flame: Some(Flame {
            pulse: p,
            damage: 10.,
            stacks: 2,
            reduction: 0.25,
            wildfire: 2.,
            wildfire_ticks: 5,
        }),
        thunder: Some(Thunder {
            pulse: p,
            stun: 6,
            linger: 4,
            slow: 0.5,
            titan: 0.1,
            titan_mass_slope: 1.,
            titan_cap: 0.9,
        }),
        bounty: Some(Bounty {
            pulse: p,
            targets: 2,
            bonus: 0.5,
        }),
        echo: 1.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistent_burn_and_maximum_power() {
        let c = fixture();
        let mut e = Enemy::default();
        let f = c.flame.unwrap();
        e.flame(f, 0, 10, 2., 1.5);
        assert_eq!(e.flame_cut, 0.5);
        assert_eq!(e.wild(0), 3.);
        assert_eq!(e.wild(5), 1.);
        assert!(!e.burn(4, 10));
        assert!(e.burn(5, 10));
        e.flame(f, 6, 10, 1., 1.);
        assert_eq!(e.flame_cut, 0.5);
        assert_eq!(e.stacks, 4);
        assert!(e.burn(10, 10));
        assert_eq!(e.burn_next, Some(13));
    }
    #[test]
    fn stun_decay_union_linger_titan() {
        let c = fixture();
        let mut e = Enemy::default();
        e.record_stun(0, 10, 7);
        e.record_stun(10, 20, 17);
        assert_eq!(e.stunned_ticks, 14);
        assert_eq!(e.stun_duration(Some(c), 100), 99);
        let n = e.thunder(c, c.thunder.unwrap(), 20, true, 100., 2., 2.);
        assert_eq!(n, 2);
        assert_eq!(e.slow(22), 0.5);
        assert_eq!(e.slow(26), 1.);
        assert!((e.titan_cut - 0.6).abs() < 1e-12);
        assert_eq!(e.attack_interval(10), 25);
    }
    #[test]
    fn fixed_pulse_deadlines() {
        let c = fixture();
        let mut s = State::new(c);
        assert_eq!(s.next(), 0);
        assert_eq!(s.due(c, 0), (true, true, true));
        assert_eq!(s.next(), 20);
        assert_eq!(s.due(c, 1), (false, false, false));
        assert_eq!(s.due(c, 20), (true, true, true));
    }
}
