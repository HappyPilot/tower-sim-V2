//! Experimental remaining selected module/Guardian effects; explicit effective inputs.
use crate::{
    control::Pulse,
    roster::{Kind, Spawn},
    Rng,
};
use std::collections::BTreeMap;
const NEVER: u64 = u64::MAX;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Window {
    pub cd: u64,
    pub duration: u64,
    pub first: u64,
    pub factor: f64,
}
impl Window {
    fn valid(self, max: f64) -> bool {
        (1..=100_000_000).contains(&self.cd)
            && self.duration > 0
            && self.duration <= self.cd
            && self.first <= 100_000_000
            && bounded(self.factor, 1., max)
    }
    pub fn active(self, t: u64) -> bool {
        t >= self.first && (t - self.first) % self.cd < self.duration
    }
    pub fn uptime(self, t: u64) -> u64 {
        let n = t.saturating_sub(self.first);
        n / self.cd * self.duration + (n % self.cd).min(self.duration)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Attack {
    pub pulse: Pulse,
    pub fraction: f64,
    pub targets: u32,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fetch {
    pub cd: u64,
    pub first: u64,
    pub find: f64,
    pub double: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Summon {
    pub window: Window,
    pub gap: u64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tactical {
    pub cd: u64,
    pub first: u64,
    pub radius_extra: f64,
    pub amp_extra: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Config {
    pub gs: f64,
    pub gs_orb: bool,
    pub tactical: Option<Tactical>,
    pub attack: Option<Attack>,
    pub fetch: Option<Fetch>,
    pub summon: Option<Summon>,
    pub scout: Option<Window>,
}
fn bounded(x: f64, a: f64, b: f64) -> bool {
    x.is_finite() && (a..=b).contains(&x)
}
fn tick(t: u64) -> bool {
    (1..=100_000_000).contains(&t)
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
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        fn window(m: &mut BTreeMap<&str, &str>, p: &str) -> Result<Window, String> {
            Ok(Window {
                cd: get(m, &format!("{p}_cooldown_ticks"))?,
                duration: get(m, &format!("{p}_duration_ticks"))?,
                first: get(m, &format!("{p}_first_tick"))?,
                factor: get(m, &format!("{p}_factor"))?,
            })
        }
        if !enabled(m, "remaining_effects_enabled")? {
            return Ok(None);
        }
        let gs = get(m, "gilded_sniper_chance")?;
        let gs_orb = get(m, "gilded_orb_mastery_active")?;
        let tactical = if enabled(m, "tactical_barrage_enabled")? {
            Some(Tactical {
                cd: get(m, "tactical_cooldown_ticks")?,
                first: get(m, "tactical_first_tick")?,
                radius_extra: get(m, "tactical_radius_lab_extra")?,
                amp_extra: get(m, "tactical_amplifier_lab_extra")?,
            })
        } else {
            None
        };
        let attack = if enabled(m, "guardian_attack_enabled")? {
            Some(Attack {
                pulse: Pulse {
                    cd: get(m, "guardian_attack_cooldown_ticks")?,
                    first: get(m, "guardian_attack_first_tick")?,
                    orbit: get(m, "guardian_attack_orbit_radius")?,
                    radius: get(m, "guardian_attack_radius")?,
                    turn: get(m, "guardian_attack_radians_per_tick")?,
                    phase: get(m, "guardian_attack_phase")?,
                },
                fraction: get(m, "guardian_attack_fraction")?,
                targets: get(m, "guardian_attack_targets")?,
            })
        } else {
            None
        };
        let fetch = if enabled(m, "guardian_fetch_enabled")? {
            Some(Fetch {
                cd: get(m, "guardian_fetch_cooldown_ticks")?,
                first: get(m, "guardian_fetch_first_tick")?,
                find: get(m, "guardian_fetch_find_fraction")?,
                double: get(m, "guardian_fetch_double_fraction")?,
            })
        } else {
            None
        };
        let summon = if enabled(m, "guardian_summon_enabled")? {
            Some(Summon {
                window: window(m, "guardian_summon")?,
                gap: get(m, "guardian_summon_gap_ticks")?,
            })
        } else {
            None
        };
        let scout = if enabled(m, "guardian_scout_enabled")? {
            Some(window(m, "guardian_scout")?)
        } else {
            None
        };
        let c = Self {
            gs,
            gs_orb,
            tactical,
            attack,
            fetch,
            summon,
            scout,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if !bounded(self.gs, 0., 0.4)
            || self.gs == 0. && self.gs_orb
            || self.gs == 0.
                && self.tactical.is_none()
                && self.attack.is_none()
                && self.fetch.is_none()
                && self.summon.is_none()
                && self.scout.is_none()
        {
            return Err("invalid remaining effects".into());
        }
        if let Some(t) = self.tactical {
            if !tick(t.cd)
                || t.first > 100_000_000
                || !bounded(t.radius_extra, 0., 1e6)
                || !bounded(t.amp_extra, 0., 1e6)
            {
                return Err("invalid Tactical Barrage".into());
            }
        }
        if let Some(a) = self.attack {
            if !a.pulse.valid() || !bounded(a.fraction, 0.01, 0.2) || !(1..=10).contains(&a.targets)
            {
                return Err("invalid Guardian Attack".into());
            }
        }
        if let Some(f) = self.fetch {
            if !tick(f.cd)
                || f.first > 100_000_000
                || !bounded(f.find, 0., 0.5)
                || !bounded(f.double, 0., 0.5)
            {
                return Err("invalid Guardian Fetch".into());
            }
        }
        if let Some(s) = self.summon {
            if !s.window.valid(10.) || !tick(s.gap) || s.gap > s.window.duration {
                return Err("invalid Guardian Summon".into());
            }
        }
        if let Some(s) = self.scout {
            if !s.valid(6.) {
                return Err("invalid Guardian Scout".into());
            }
        }
        Ok(())
    }
    pub fn cash_factor(self, t: u64) -> f64 {
        self.summon
            .filter(|s| s.window.active(t))
            .map_or(1., |s| s.window.factor)
    }
    pub fn distance_factor(self, t: u64) -> f64 {
        self.scout.filter(|s| s.active(t)).map_or(1., |s| s.factor)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub gs_rolls: u64,
    pub gs_procs: u64,
    pub gs_extended: u64,
    pub gs_marginal: f64,
    pub tactical_attempts: u64,
    pub tactical_launched: u64,
    pub tactical_impacts: u64,
    pub tactical_retargets: u64,
    pub attack_activations: u64,
    pub attack_hits: u64,
    pub attack_hp: f64,
    pub attack_kills: u64,
    pub fetch_activations: u64,
    pub fetch_finds: u64,
    pub fetch_double: u64,
    pub fetch_requests: [u64; 10],
    pub summon_attempts: u64,
    pub summon_accepted: u64,
    pub summon_dropped: u64,
    pub summon_ticks: u64,
    pub scout_ticks: u64,
}
impl Metrics {
    pub fn valid(self, t: u64) -> bool {
        self.gs_extended <= self.gs_procs
            && self.gs_procs <= self.gs_rolls
            && self.tactical_impacts <= self.tactical_launched
            && self.tactical_launched <= self.tactical_attempts
            && self.attack_kills <= self.attack_hits
            && self.fetch_double <= self.fetch_finds
            && self.fetch_finds <= self.fetch_activations
            && self.fetch_requests.iter().sum::<u64>() == self.fetch_finds + self.fetch_double
            && self.summon_attempts == self.summon_accepted + self.summon_dropped
            && self.summon_ticks <= t
            && self.scout_ticks <= t
            && self.gs_marginal.is_finite()
            && self.gs_marginal >= 0.
            && self.attack_hp.is_finite()
            && self.attack_hp >= 0.
    }
    pub fn json(self) -> String {
        format!("{{\"gilded_rolls\":{},\"gilded_procs\":{},\"gilded_extended_kills\":{},\"gilded_marginal_kill_coins\":{},\"tactical_attempts\":{},\"tactical_launched\":{},\"tactical_impacts\":{},\"tactical_retargets\":{},\"attack_activations\":{},\"attack_hits\":{},\"attack_hp_removed\":{},\"attack_kills\":{},\"fetch_activations\":{},\"fetch_finds\":{},\"fetch_double\":{},\"fetch_requested_units\":{:?},\"summon_attempts\":{},\"summon_accepted\":{},\"summon_dropped\":{},\"summon_active_ticks\":{},\"scout_active_ticks\":{}}}",self.gs_rolls,self.gs_procs,self.gs_extended,self.gs_marginal,self.tactical_attempts,self.tactical_launched,self.tactical_impacts,self.tactical_retargets,self.attack_activations,self.attack_hits,self.attack_hp,self.attack_kills,self.fetch_activations,self.fetch_finds,self.fetch_double,self.fetch_requests,self.summon_attempts,self.summon_accepted,self.summon_dropped,self.summon_ticks,self.scout_ticks)
    }
}
#[derive(Clone)]
pub(crate) struct State {
    next_tb: u64,
    next_attack: u64,
    next_fetch: u64,
    next_summon: u64,
    pub templates: Option<[Spawn; 4]>,
    pub metrics: Metrics,
    gs_rng: Rng,
    fetch_rng: Rng,
    summon_rng: Rng,
}
impl State {
    pub fn new(c: Config, seed: u64) -> Self {
        Self {
            next_tb: c.tactical.map_or(NEVER, |x| x.first),
            next_attack: c.attack.map_or(NEVER, |x| x.pulse.first),
            next_fetch: c.fetch.map_or(NEVER, |x| x.first),
            next_summon: c.summon.map_or(NEVER, |x| x.window.first),
            templates: None,
            metrics: Metrics::default(),
            gs_rng: Rng(seed ^ 0xf1a8b19d2bcd53f1),
            fetch_rng: Rng(seed ^ 0x29abcf102ac78891),
            summon_rng: Rng(seed ^ 0xaed7cfe06cf58e2d),
        }
    }
    pub fn next(&self) -> u64 {
        self.next_tb
            .min(self.next_attack)
            .min(self.next_fetch)
            .min(self.next_summon)
    }
    pub fn gilded(&mut self, c: Config) -> bool {
        if c.gs == 0. {
            return false;
        }
        self.metrics.gs_rolls += 1;
        let yes = self.gs_rng.chance(c.gs);
        self.metrics.gs_procs += u64::from(yes);
        yes
    }
    pub fn due(&mut self, c: Config, t: u64) -> (bool, bool, Option<Spawn>) {
        let tb = t == self.next_tb;
        let attack = t == self.next_attack;
        if tb {
            self.next_tb += c.tactical.unwrap().cd;
            self.metrics.tactical_attempts += 1;
        }
        if attack {
            self.next_attack += c.attack.unwrap().pulse.cd;
            self.metrics.attack_activations += 1;
        }
        if t == self.next_fetch {
            let f = c.fetch.unwrap();
            self.next_fetch += f.cd;
            self.metrics.fetch_activations += 1;
            if self.fetch_rng.chance(f.find) {
                self.metrics.fetch_finds += 1;
                let roll = (self.fetch_rng.unit() * 1000.) as u32;
                let i = [865, 905, 935, 955, 965, 975, 985, 995, 999, 1000]
                    .iter()
                    .position(|x| roll < *x)
                    .unwrap();
                let double = self.fetch_rng.chance(f.double);
                self.metrics.fetch_double += u64::from(double);
                self.metrics.fetch_requests[i] += 1 + u64::from(double);
            }
        }
        let spawn = if t == self.next_summon {
            let s = c.summon.unwrap();
            let phase = (t - s.window.first) % s.window.cd;
            let next = phase + s.gap;
            self.next_summon = if next < s.window.duration {
                t + s.gap
            } else {
                t + s.window.cd - phase
            };
            self.metrics.summon_attempts += 1;
            let mut r = self.templates.expect("Summon requires bound templates")
                [(self.summon_rng.unit() * 4.) as usize];
            r.tick = t;
            Some(r)
        } else {
            None
        };
        (tb, attack, spawn)
    }
    pub fn snapshot(&self, c: Config, t: u64) -> Metrics {
        Metrics {
            summon_ticks: c.summon.map_or(0, |s| s.window.uptime(t)),
            scout_ticks: c.scout.map_or(0, |s| s.uptime(t)),
            ..self.metrics
        }
    }
}
pub(crate) const SUMMON_KINDS: [Kind; 4] = [Kind::Basic, Kind::Fast, Kind::Tank, Kind::Ranged];
/// Differential scalar harness; uses the production formula functions.
/// No game files or hidden game state, no target execution.
pub(crate) fn guardian_formula_cli(args: &[String]) -> Result<(), String> {
    if args.len() != 3 {
        return Err("usage: guardian-formulas INPUT_TSV".into());
    }
    let src = std::fs::read_to_string(&args[2]).map_err(|e| e.to_string())?;
    let mut lines = src.lines();
    if lines.next()!=Some("dpm\tdistance_squared\tscout_factor\tspawn_tick\tdeath_tick\tfirst_tick\tcycle_ticks\tduration_ticks\tcash_factor"){
        return Err("invalid guardian formula header".into())
    }
    for (i, line) in lines.enumerate() {
        if i >= 4096 {
            return Err("too many scalar cases".into());
        }
        let x: Vec<_> = line.split('\t').collect();
        if x.len() != 9 {
            return Err("invalid guardian formula row".into());
        }
        let float = |j: usize| x[j].parse::<f64>().map_err(|_| "invalid scalar");
        let tick = |j: usize| x[j].parse::<u64>().map_err(|_| "invalid tick");
        let (dpm, ds, scout) = (float(0)?, float(1)?, float(2)?);
        let (spawn, death) = (tick(3)?, tick(4)?);
        let win = Window {
            first: tick(5)?,
            cd: tick(6)?,
            duration: tick(7)?,
            factor: float(8)?,
        };
        if !bounded(dpm, 0., 1e6)
            || !bounded(ds, 0., 1e12)
            || !bounded(scout, 1., 6.)
            || !win.valid(10.)
            || spawn > death
            || death > 100_000_000
        {
            return Err("invalid guardian formula domain".into());
        }
        let cfg = Config {
            summon: Some(Summon {
                window: win,
                gap: 1,
            }),
            ..Config::default()
        };
        let dmg = crate::spatial::scout_damage_multiplier(dpm, ds, scout);
        let cash = cfg.cash_factor(spawn);
        println!(
            "{{\"row\":{},\"scout_multiplier\":{},\"birth_cash_factor\":{}}}",
            i + 1,
            dmg,
            cash
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fetch_reconciles_find_requests() {
        let c = Config {
            fetch: Some(Fetch {
                cd: 1,
                first: 0,
                find: 0.5,
                double: 0.5,
            }),
            ..Config::default()
        };
        let mut s = State::new(c, 7);
        for t in 0..10000 {
            s.due(c, t);
        }
        let m = s.snapshot(c, 10000);
        assert!(m.valid(10000));
        assert_eq!(m.fetch_activations, 10000);
        assert!((4700..5300).contains(&m.fetch_finds));
        assert!(m.fetch_requests[0] > m.fetch_requests[1]);
    }
    #[test]
    fn window_does_not_change_target_geometry() {
        let w = Window {
            cd: 10,
            duration: 4,
            first: 2,
            factor: 6.,
        };
        assert!(!w.active(1));
        assert!(w.active(2));
        assert!(!w.active(6));
        assert_eq!(w.uptime(25), 11);
    }
}
