//! Experimental wall pool, independent regeneration and rebuild clock.
//! Effective values supplied by caller; sampled collision and rebuild ordering
//! are not verified game frame semantics.
use std::collections::BTreeMap;
const NEVER: u64 = u64::MAX;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub radius: f64,
    pub health: f64,
    pub regen: f64,
    pub fortification: f64,
    pub rebuild: u64,
    pub regrow: u64,
    pub invincibility: u64,
    pub tournament: bool,
    pub thorns: f64,
    pub sharp: f64,
    pub wormhole: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("wall_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid wall_enabled".into()),
        }
        macro_rules! get {
            ($k:literal,$ty:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        let c = Self {
            radius: get!("wall_radius", f64),
            health: get!("wall_health_fraction", f64),
            regen: get!("wall_regen_fraction", f64),
            fortification: get!("wall_fortification_fraction", f64),
            rebuild: get!("wall_rebuild_ticks", u64),
            regrow: get!("wall_regrow_ticks", u64),
            invincibility: get!("wall_invincibility_ticks", u64),
            tournament: get!("wall_tournament_gate", bool),
            thorns: get!("wall_thorns_fraction", f64),
            sharp: get!("wall_sharp_per_hit", f64),
            wormhole: get!("wormhole_regen_fraction", f64),
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        let range = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        if !range(self.radius, 1e-9, 1e6)
            || !range(self.health, 1e-9, 1e6)
            || !range(self.regen, 0., 1e6)
            || !range(self.fortification, 0., 1e6)
            || !(1..=100_000_000).contains(&self.rebuild)
            || self.regrow > 100_000_000
            || self.invincibility > 100_000_000
            || !range(self.thorns, 0., 1.)
            || !range(self.sharp, 0., 0.01)
            || !range(self.wormhole, 0., 1.)
        {
            return Err("invalid effective wall inputs".into());
        }
        Ok(())
    }
    pub fn tower_regen_cap(self, base: f64, max_recovery: f64) -> f64 {
        base * (1. + (max_recovery - 1.) * self.wormhole)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub hp: f64,
    pub max_hp: f64,
    pub cap: f64,
    pub standing: bool,
    pub standing_ticks: u64,
    pub down_ticks: u64,
    pub breaks: u64,
    pub rebuilds: u64,
    pub second_wind_rebuilds: u64,
    pub hits: u64,
    pub immune_hits: u64,
    pub hp_removed: f64,
    pub healed: f64,
    pub thorn_hits: u64,
    pub thorn_hp: f64,
    pub thorn_kills: u64,
    pub dome_blocked: f64,
}
impl Metrics {
    pub fn valid(self, t: u64, kills: u64) -> bool {
        [
            self.hp,
            self.max_hp,
            self.cap,
            self.hp_removed,
            self.healed,
            self.thorn_hp,
            self.dome_blocked,
        ]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.)
            && self.max_hp > 0.
            && self.hp <= self.cap * (1. + 1e-12)
            && self.cap >= self.max_hp
            && self.standing_ticks + self.down_ticks == t
            && self.immune_hits <= self.hits
            && self.thorn_hits <= self.hits
            && self.thorn_kills <= self.thorn_hits
            && self.thorn_kills <= kills
            && self.second_wind_rebuilds <= self.rebuilds
            && self.rebuilds <= self.breaks
            && self.breaks == self.rebuilds + u64::from(!self.standing)
    }
    pub fn json(self) -> String {
        format!("{{\"hp\":{},\"max_hp\":{},\"fortified_cap\":{},\"standing\":{},\"standing_ticks\":{},\"down_ticks\":{},\"breaks\":{},\"rebuilds\":{},\"second_wind_rebuilds\":{},\"hits\":{},\"immune_hits\":{},\"hp_removed\":{},\"regen_healed\":{},\"thorn_hits\":{},\"thorn_hp_removed\":{},\"thorn_kills\":{},\"dome_blocked\":{}}}",self.hp,self.max_hp,self.cap,self.standing,self.standing_ticks,self.down_ticks,self.breaks,self.rebuilds,self.second_wind_rebuilds,self.hits,self.immune_hits,self.hp_removed,self.healed,self.thorn_hits,self.thorn_hp,self.thorn_kills,self.dome_blocked)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub metrics: Metrics,
    broken_at: u64,
    ready: u64,
    min_wave: usize,
    immune_until: u64,
    last: u64,
}
impl State {
    pub fn new(c: Config, tower_hp: f64) -> Result<Self, String> {
        let max = tower_hp * c.health;
        let cap = max * (1. + c.fortification);
        if !max.is_finite() || max <= 0. || !cap.is_finite() {
            return Err("wall HP overflow".into());
        }
        Ok(Self {
            metrics: Metrics {
                hp: max,
                max_hp: max,
                cap,
                standing: true,
                ..Metrics::default()
            },
            broken_at: 0,
            ready: NEVER,
            min_wave: 0,
            immune_until: 0,
            last: 0,
        })
    }
    pub fn standing(&self) -> bool {
        self.metrics.standing
    }
    pub fn next(&self, t: u64) -> u64 {
        if !self.standing() && self.ready > t {
            self.ready
        } else {
            NEVER
        }
    }
    pub fn immune(&self, t: u64) -> bool {
        self.standing() && t < self.immune_until
    }
    pub fn scale(&mut self, c: Config, tower_hp: f64) -> Result<(), String> {
        let max = tower_hp * c.health;
        let cap = max * (1. + c.fortification);
        if !max.is_finite() || max <= 0. || !cap.is_finite() {
            return Err("wall health overflow".into());
        }
        if max != self.metrics.max_hp {
            self.metrics.hp = (self.metrics.hp / self.metrics.max_hp * max).min(cap);
            self.metrics.max_hp = max;
            self.metrics.cap = cap;
        }
        Ok(())
    }
    /// Integrate prior state and previous wave. During reconstruction display
    /// fractional base HP, but do not intercept attacks until eligible rebuild.
    pub fn advance(
        &mut self,
        c: Config,
        t: u64,
        wave: usize,
        tower_regen: f64,
    ) -> Result<(), String> {
        let dt = t.checked_sub(self.last).ok_or("wall time reversal")?;
        if self.standing() {
            self.metrics.standing_ticks += dt;
            let before = self.metrics.hp;
            let heal = tower_regen * c.regen * dt as f64;
            if !heal.is_finite() {
                return Err("wall regen overflow".into());
            }
            self.metrics.hp = (before + heal).min(self.metrics.cap);
            self.metrics.healed += (self.metrics.hp - before).max(0.);
        } else {
            self.metrics.down_ticks += dt;
            let fraction = ((t - self.broken_at) as f64 / c.rebuild as f64)
                .min(if wave < self.min_wave { 0.99 } else { 1. });
            self.metrics.hp = self.metrics.max_hp * fraction;
        }
        self.last = t;
        if !self.metrics.hp.is_finite() || !self.metrics.healed.is_finite() {
            return Err("wall regen overflow".into());
        }
        Ok(())
    }
    fn rebuild(&mut self, c: Config, t: u64, second_wind: bool) {
        self.metrics.hp = self.metrics.max_hp;
        self.metrics.standing = true;
        self.metrics.rebuilds += 1;
        self.metrics.second_wind_rebuilds += u64::from(second_wind);
        self.ready = NEVER;
        self.immune_until = if c.invincibility > 0 {
            t + c.regrow + c.invincibility
        } else {
            t
        };
    }
    pub fn activate(&mut self, c: Config, t: u64, wave: usize) -> bool {
        if !self.standing() && t >= self.ready && wave >= self.min_wave {
            self.rebuild(c, t, false);
            true
        } else {
            false
        }
    }
    pub fn second_wind(&mut self, c: Config, t: u64) -> bool {
        if !self.standing() {
            self.rebuild(c, t, true);
            true
        } else {
            false
        }
    }
    pub fn receive(
        &mut self,
        c: Config,
        t: u64,
        wave: usize,
        damage: f64,
        dome: f64,
    ) -> Result<bool, String> {
        if !self.standing() || !damage.is_finite() || damage < 0. || !dome.is_finite() || dome < 0.
        {
            return Err("invalid wall hit".into());
        }
        self.metrics.hits += 1;
        if self.immune(t) {
            self.metrics.immune_hits += 1;
            return Ok(false);
        }
        let removed = damage.min(self.metrics.hp);
        self.metrics.hp -= removed;
        self.metrics.hp_removed += removed;
        self.metrics.dome_blocked += dome;
        if self.metrics.hp == 0. {
            self.metrics.breaks += 1;
            self.metrics.standing = false;
            self.broken_at = t;
            self.ready = t + c.rebuild;
            self.min_wave = if c.tournament {
                wave.saturating_add(2)
            } else {
                0
            };
            self.immune_until = 0;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        radius: 3.,
        health: 0.5,
        regen: 2.,
        fortification: 2.,
        rebuild: 10,
        regrow: 2,
        invincibility: 3,
        tournament: false,
        thorns: 0.2,
        sharp: 0.01,
        wormhole: 0.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_pool_and_regen_fortification() {
        let c = fixture();
        let mut s = State::new(c, 100.).unwrap();
        s.advance(c, 5, 1, 10.).unwrap();
        assert_eq!(s.metrics.hp, 150.);
        assert_eq!(s.metrics.healed, 100.);
        s.receive(c, 5, 1, 70., 0.).unwrap();
        assert_eq!(s.metrics.hp, 80.);
        s.scale(c, 200.).unwrap();
        assert_eq!(s.metrics.hp, 160.);
        assert_eq!(s.metrics.max_hp, 100.);
        assert!(s.metrics.valid(5, 0));
    }
    #[test]
    fn rebuild_gate_and_invulnerability() {
        let mut c = fixture();
        c.tournament = true;
        let mut s = State::new(c, 100.).unwrap();
        s.receive(c, 0, 5, 999., 0.).unwrap();
        assert_eq!(s.next(0), 10);
        s.advance(c, 10, 6, 100.).unwrap();
        assert_eq!(s.metrics.hp, 49.5);
        assert!(!s.activate(c, 10, 6));
        assert_eq!(s.next(10), NEVER);
        s.advance(c, 13, 6, 0.).unwrap();
        assert!(s.activate(c, 13, 7));
        assert!(s.immune(17));
        assert!(!s.immune(18));
        s.receive(c, 13, 7, 1000., 0.).unwrap();
        assert_eq!(s.metrics.hp, 50.);
        assert!(s.metrics.valid(13, 0));
    }
    #[test]
    fn second_wind_bypasses_gate_but_not_extra_rebuild() {
        let mut c = fixture();
        c.tournament = true;
        let mut s = State::new(c, 100.).unwrap();
        s.receive(c, 0, 5, 999., 0.).unwrap();
        s.advance(c, 1, 5, 0.).unwrap();
        assert!(s.second_wind(c, 1));
        assert!(!s.second_wind(c, 1));
        assert_eq!(s.metrics.second_wind_rebuilds, 1);
        assert_eq!(s.metrics.hp, 50.);
        assert!(s.metrics.valid(1, 0));
    }
}
