//! Source-qualified active-card clocks. Wave triggers fire once on the first
//! landed wave at or beyond their due wave; recharge starts at that landing.
//! No RNG or terminal-wave calibration is used here.
use std::collections::BTreeMap;
const MAX_WAVE: usize = 1_000_000;
const MAX_TICK: u64 = 100_000_000;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Demon {
    pub first_wave: usize,
    pub recharge_waves: usize,
    pub duration: u64,
    pub projectile: f64,
    pub revenge: f64,
    pub revenge_waves: usize,
    pub protects_wall: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Nuke {
    pub first_wave: usize,
    pub recharge_waves: usize,
    pub radiation_interval: f64,
    pub radiation_waves: usize,
    pub protection: u64,
    pub protects_wall: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub demon: Option<Demon>,
    pub nuke: Option<Nuke>,
    pub slow_aura_interval: f64,
    pub slow_aura_speed_reduction: f64,
    pub second_wind_recharge: usize,
    pub second_wind_regen: f64,
    pub second_wind_regen_waves: usize,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        if !m.remove("active_cards_enabled").map_or(Ok(false), |x| {
            x.parse::<bool>().map_err(|_| "invalid active cards enable")
        })? {
            return Ok(None);
        }
        macro_rules! take {
            ($name:literal,$ty:ty) => {
                m.remove($name)
                    .ok_or(concat!("missing ", $name))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $name))?
            };
        }
        let demon = if take!("demon_mode_enabled", bool) {
            Some(Demon {
                first_wave: take!("demon_first_wave", usize),
                recharge_waves: take!("demon_recharge_waves", usize),
                duration: take!("demon_duration_ticks", u64),
                projectile: take!("demon_projectile_multiplier", f64),
                revenge: take!("demon_revenge_multiplier", f64),
                revenge_waves: take!("demon_revenge_waves", usize),
                protects_wall: take!("demon_protects_wall", bool),
            })
        } else {
            None
        };
        let nuke = if take!("nuke_enabled", bool) {
            if m.remove("nuke_kill_policy") != Some("all_on_screen") {
                return Err("Nuke currently supports only explicit all_on_screen policy".into());
            }
            Some(Nuke {
                first_wave: take!("nuke_first_wave", usize),
                recharge_waves: take!("nuke_recharge_waves", usize),
                radiation_interval: take!("nuke_radiation_interval_multiplier", f64),
                radiation_waves: take!("nuke_radiation_waves", usize),
                protection: take!("nuke_protection_ticks", u64),
                protects_wall: take!("nuke_protects_wall", bool),
            })
        } else {
            None
        };
        let c = Self {
            demon,
            nuke,
            slow_aura_interval: take!("slow_aura_attack_interval_multiplier", f64),
            slow_aura_speed_reduction: take!("slow_aura_speed_reduction", f64),
            second_wind_recharge: take!("second_wind_recharge_waves", usize),
            second_wind_regen: take!("second_wind_regen_multiplier", f64),
            second_wind_regen_waves: take!("second_wind_regen_waves", usize),
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        let interval = |v: f64| v.is_finite() && (1. ..=100.).contains(&v);
        let wave = |v: usize| (1..=MAX_WAVE).contains(&v);
        if !interval(self.slow_aura_interval)
            || !self.slow_aura_speed_reduction.is_finite()
            || !(0. ..1.).contains(&self.slow_aura_speed_reduction)
            || self.second_wind_recharge > MAX_WAVE
            || !wave(self.second_wind_regen_waves)
            || !self.second_wind_regen.is_finite()
            || !(1. ..=1e6).contains(&self.second_wind_regen)
        {
            return Err("invalid active-card global inputs".into());
        }
        if let Some(d) = self.demon {
            if !wave(d.first_wave)
                || !wave(d.recharge_waves)
                || !wave(d.revenge_waves)
                || !(1..=MAX_TICK).contains(&d.duration)
                || [d.projectile, d.revenge]
                    .iter()
                    .any(|v| !v.is_finite() || !(1. ..=1e6).contains(v))
            {
                return Err("invalid Demon Mode inputs".into());
            }
        }
        if let Some(n) = self.nuke {
            if !wave(n.first_wave)
                || !wave(n.recharge_waves)
                || !wave(n.radiation_waves)
                || !interval(n.radiation_interval)
                || n.protection > MAX_TICK
            {
                return Err("invalid Nuke inputs".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub demon_activations: u64,
    pub demon_active_ticks: u64,
    pub nuke_activations: u64,
    pub nuke_hits: u64,
    pub nuke_kills: u64,
    pub nuke_hp_removed: f64,
    pub slowed_attack_schedules: u64,
    pub second_wind_recharges: u64,
}
impl Metrics {
    pub fn json(self) -> String {
        format!("{{\"demon_activations\":{},\"demon_active_ticks\":{},\"nuke_activations\":{},\"nuke_hits\":{},\"nuke_kills\":{},\"nuke_hp_removed\":{},\"slowed_attack_schedules\":{},\"second_wind_recharges\":{}}}",self.demon_activations,self.demon_active_ticks,self.nuke_activations,self.nuke_hits,self.nuke_kills,self.nuke_hp_removed,self.slowed_attack_schedules,self.second_wind_recharges)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Activation {
    pub demon: bool,
    pub nuke: bool,
    pub second_wind_ready: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    pub metrics: Metrics,
    next_demon: usize,
    next_nuke: usize,
    next_second_wind: usize,
    demon_until: u64,
    revenge_until_wave: usize,
    radiation_until_wave: usize,
    nuke_until: u64,
    regen_until_wave: usize,
}
impl State {
    pub fn new(c: Config) -> Self {
        Self {
            metrics: Metrics::default(),
            next_demon: c.demon.map_or(usize::MAX, |d| d.first_wave),
            next_nuke: c.nuke.map_or(usize::MAX, |n| n.first_wave),
            next_second_wind: usize::MAX,
            demon_until: 0,
            revenge_until_wave: 0,
            radiation_until_wave: 0,
            nuke_until: 0,
            regen_until_wave: 0,
        }
    }
    pub fn account(&mut self, from: u64, to: u64) {
        self.metrics.demon_active_ticks += to.min(self.demon_until).saturating_sub(from);
    }
    pub fn activate(&mut self, c: Config, wave: usize, tick: u64) -> Activation {
        let mut a = Activation::default();
        if wave >= self.next_demon {
            let d = c.demon.unwrap();
            self.next_demon = wave.saturating_add(d.recharge_waves);
            self.demon_until = tick.saturating_add(d.duration);
            self.revenge_until_wave = wave.saturating_add(d.revenge_waves);
            self.metrics.demon_activations += 1;
            a.demon = true;
        }
        if wave >= self.next_nuke {
            let n = c.nuke.unwrap();
            self.next_nuke = wave.saturating_add(n.recharge_waves);
            self.radiation_until_wave = wave.saturating_add(n.radiation_waves);
            self.nuke_until = tick.saturating_add(n.protection);
            self.metrics.nuke_activations += 1;
            a.nuke = true;
        }
        if wave >= self.next_second_wind {
            self.next_second_wind = usize::MAX;
            self.metrics.second_wind_recharges += 1;
            a.second_wind_ready = true;
        }
        a
    }
    pub fn observe_second_wind(&mut self, c: Config, wave: usize) {
        self.regen_until_wave = wave.saturating_add(c.second_wind_regen_waves);
        if c.second_wind_recharge > 0 {
            self.next_second_wind = wave.saturating_add(c.second_wind_recharge);
        }
    }
    pub fn immune_until(self) -> u64 {
        self.demon_until.max(self.nuke_until)
    }
    pub fn regen_factor(self, c: Config, wave: usize) -> f64 {
        if wave < self.regen_until_wave {
            c.second_wind_regen
        } else {
            1.
        }
    }
    pub fn wall_immune(self, c: Config, tick: u64) -> bool {
        (c.demon.is_some_and(|d| d.protects_wall) && tick < self.demon_until)
            || (c.nuke.is_some_and(|n| n.protects_wall) && tick < self.nuke_until)
    }
    pub fn projectile_factor(self, c: Config, tick: u64) -> f64 {
        c.demon
            .filter(|_| tick < self.demon_until)
            .map_or(1., |d| d.projectile)
    }
    pub fn tower_factor(self, c: Config, wave: usize) -> f64 {
        c.demon
            .filter(|_| wave < self.revenge_until_wave)
            .map_or(1., |d| d.revenge)
    }
    pub fn attack_interval_factor(self, c: Config, wave: usize) -> f64 {
        c.slow_aura_interval
            * c.nuke
                .filter(|_| wave < self.radiation_until_wave)
                .map_or(1., |n| n.radiation_interval)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config {
            demon: Some(Demon {
                first_wave: 10,
                recharge_waves: 300,
                duration: 90,
                projectile: 3.,
                revenge: 6.,
                revenge_waves: 300,
                protects_wall: true,
            }),
            nuke: Some(Nuke {
                first_wave: 20,
                recharge_waves: 300,
                radiation_interval: 2.,
                radiation_waves: 300,
                protection: 0,
                protects_wall: true,
            }),
            slow_aura_interval: 1.5,
            slow_aura_speed_reduction: 0.31,
            second_wind_recharge: 400,
            second_wind_regen: 10.,
            second_wind_regen_waves: 400,
        }
    }
    #[test]
    fn landed_wave_recharge_and_half_open_damage_windows() {
        let c = config();
        let mut s = State::new(c);
        assert_eq!(s.activate(c, 1, 0), Activation::default());
        assert_eq!(s.projectile_factor(c, 0), 1.);
        assert_eq!(s.tower_factor(c, 1), 1.);
        assert!(s.activate(c, 12, 100).demon);
        assert_eq!(s.projectile_factor(c, 189), 3.);
        assert_eq!(s.projectile_factor(c, 190), 1.);
        assert_eq!(s.tower_factor(c, 311), 6.);
        assert_eq!(s.tower_factor(c, 312), 1.);
        assert!(!s.activate(c, 310, 1000).demon);
        assert!(s.activate(c, 313, 1100).demon);
        assert!(!s.activate(c, 313, 1100).demon);
        assert_eq!(s.metrics.demon_activations, 2);
    }
    #[test]
    fn radiation_is_attack_clock_only_and_composes_with_slow_aura() {
        let c = config();
        let mut s = State::new(c);
        assert_eq!(s.attack_interval_factor(c, 1), 1.5);
        assert!(s.activate(c, 21, 500).nuke);
        assert_eq!(s.attack_interval_factor(c, 320), 3.);
        assert_eq!(s.attack_interval_factor(c, 321), 1.5);
    }
    #[test]
    fn second_wind_rearms_once_on_landed_boundary() {
        let c = config();
        let mut s = State::new(c);
        s.observe_second_wind(c, 30);
        assert!(!s.activate(c, 429, 100).second_wind_ready);
        assert!(s.activate(c, 432, 110).second_wind_ready);
        assert!(!s.activate(c, 432, 110).second_wind_ready);
        assert_eq!(s.metrics.second_wind_recharges, 1);
        assert_eq!(s.regen_factor(c, 429), 10.);
        assert_eq!(s.regen_factor(c, 430), 1.);
    }
    #[test]
    fn accounting_clips_at_demon_expiry() {
        let c = config();
        let mut s = State::new(c);
        s.activate(c, 10, 100);
        s.account(100, 150);
        s.account(150, 250);
        assert_eq!(s.metrics.demon_active_ticks, 90);
        assert!(s.wall_immune(c, 189));
        assert!(!s.wall_immune(c, 190));
        let mut no = c;
        no.demon.as_mut().unwrap().protects_wall = false;
        assert!(!s.wall_immune(no, 150));
    }
    #[test]
    fn finite_bounds_and_explicit_parameters() {
        let c = config();
        c.validate().unwrap();
        let mut x = c;
        x.nuke.as_mut().unwrap().radiation_interval = f64::NAN;
        assert!(x.validate().is_err());
        let mut x = c;
        x.demon.as_mut().unwrap().recharge_waves = 0;
        assert!(x.validate().is_err());
        let mut x = c;
        x.slow_aura_interval = 0.5;
        assert!(x.validate().is_err());
        let mut m = BTreeMap::new();
        assert!(Config::take(&mut m).unwrap().is_none());
        m.insert("active_cards_enabled", "true");
        assert!(Config::take(&mut m).is_err());
    }

    #[test]
    fn nuke_protection_is_independent_of_demon_mode_and_ends_exactly() {
        let mut c = config();
        c.demon = None;
        c.nuke.as_mut().unwrap().protection = 15;
        let mut s = State::new(c);
        assert!(s.activate(c, 20, 500).nuke);
        assert_eq!(s.immune_until(), 515);
        assert!(s.wall_immune(c, 514));
        assert!(!s.wall_immune(c, 515));
        assert_eq!(s.tower_factor(c, 20), 1.);
    }
}
