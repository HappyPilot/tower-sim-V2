//! Optional statistical sweep for a level-based Death Ray card.
//! Explicit timing and arc inputs are hypotheses. Contacts are sampled at
//! source firing frames. Each beam can hit a given activation once per cast.
use crate::{
    attribution::{Ledger, Source},
    spatial::Point,
    Rng,
};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub first_wave: usize,
    pub period: u64,
    pub duration: u64,
    pub degrees: f64,
    pub double: f64,
    pub fraction: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_death_ray_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid Death Ray toggle".into()),
        }
        macro_rules! get {
            ($name:literal) => {
                m.remove($name)
                    .ok_or(concat!("missing ", $name))?
                    .parse()
                    .map_err(|_| concat!("invalid ", $name))?
            };
        }
        let c = Self {
            first_wave: get!("source_death_ray_first_wave"),
            period: get!("source_death_ray_period_ticks"),
            duration: get!("source_death_ray_duration_ticks"),
            degrees: get!("source_death_ray_sweep_degrees"),
            double: get!("source_death_ray_double_chance"),
            fraction: get!("source_death_ray_max_hp_fraction"),
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if !(1..=1_000_000).contains(&self.first_wave)
            || !(1..=100_000_000).contains(&self.period)
            || self.duration == 0
            || self.duration >= self.period
            || !(0.0..=1.).contains(&self.double)
            || !(0.0..=1.).contains(&self.fraction)
            || self.fraction == 0.
            || !(0.0..=360.).contains(&self.degrees)
            || self.degrees == 0.
        {
            return Err("invalid Death Ray sweep".into());
        }
        Ok(())
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub casts: u64,
    pub doubles: u64,
    pub contacts: u64,
    pub unique: u64,
    pub kills: u64,
    pub hp: f64,
}
impl Metrics {
    pub fn valid(self, ledger: &Ledger, spawned: u64) -> bool {
        let row = ledger.row(Source::DeathRay);
        self.doubles <= self.casts
            && self.kills <= self.unique
            && self.unique <= spawned
            && self.unique <= self.contacts
            && self.hp.is_finite()
            && self.hp >= 0.
            && self.hp == row.hp_removed
            && self.kills == row.kills
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"sampled-sweep","casts":{},"double_casts":{},"contacts":{},"unique_enemies":{},"kills":{},"hp_removed":{},"nativeForecastReady":false}}"#,
            self.casts, self.doubles, self.contacts, self.unique, self.kills, self.hp
        )
    }
}
#[derive(Clone)]
pub(crate) struct State {
    pub metrics: Metrics,
    rng: Rng,
    start: Option<u64>,
    angle: f64,
    split: bool,
    swept: u64,
    seen: BTreeMap<u64, u8>,
}
#[derive(Clone, Copy)]
pub(crate) struct Arc {
    from: f64,
    width: f64,
    split: bool,
}
impl Arc {
    fn mask(self, p: Point) -> u8 {
        let angle = p.y.atan2(p.x) - self.from;
        u8::from(angle.rem_euclid(TAU) < self.width)
            | (u8::from(self.split && (angle - PI).rem_euclid(TAU) < self.width) << 1)
    }
}
impl State {
    pub fn new(seed: u64) -> Self {
        Self {
            metrics: Metrics::default(),
            rng: Rng(seed ^ 0x75f3_a984_b21d_8c41),
            start: None,
            angle: 0.,
            split: false,
            swept: 0,
            seen: BTreeMap::new(),
        }
    }
    pub fn advance(&mut self, c: Config, wave: usize, t: u64) -> Result<Option<Arc>, String> {
        if wave < c.first_wave {
            return Ok(None);
        }
        if self.start.is_none_or(|v| t >= v + c.period) {
            if self.start.is_some() && self.swept < c.duration {
                return Err("Death Ray duration crossed an unsampled frame".into());
            }
            let start = self.start.map_or(t, |v| v + c.period);
            if t >= start + c.period {
                return Err("Death Ray skipped a whole cycle".into());
            }
            self.start = Some(start);
            self.angle = self.rng.unit() * TAU;
            self.split = self.rng.chance(c.double);
            self.metrics.casts += 1;
            self.metrics.doubles += u64::from(self.split);
            self.seen.clear();
            self.swept = 0;
        }
        let elapsed = (t - self.start.unwrap()).min(c.duration);
        if elapsed <= self.swept {
            return Ok(None);
        }
        let speed = c.degrees.to_radians() / c.duration as f64;
        let arc = Arc {
            from: self.angle + self.swept as f64 * speed,
            width: (elapsed - self.swept) as f64 * speed,
            split: self.split,
        };
        self.swept = elapsed;
        Ok(Some(arc))
    }
    pub fn contacts(&mut self, arc: Arc, id: u64, p: Point) -> u32 {
        let mask = arc.mask(p);
        if mask == 0 {
            return 0;
        }
        let old = self.seen.entry(id).or_default();
        let fresh = mask & !*old;
        *old |= mask;
        fresh.count_ones()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config {
            first_wave: 2,
            period: 120,
            duration: 80,
            degrees: 195.,
            double: 1.,
            fraction: 0.44,
        }
    }
    #[test]
    fn split_wrap_half_open_intervals_and_activation_identity() {
        let p = Point { x: 1., y: 0. };
        let wrap = Arc {
            from: TAU - 0.1,
            width: 0.2,
            split: true,
        };
        assert_eq!(wrap.mask(p), 1);
        assert_eq!(wrap.mask(Point { x: -1., y: 0. }), 2);
        let half = Arc {
            from: 0.,
            width: PI,
            split: false,
        };
        assert_eq!(half.mask(p), 1);
        assert_eq!(half.mask(Point { x: -1., y: 0. }), 0);
        let mut s = State::new(2);
        let c = config();
        assert!(s.advance(c, 1, 10).unwrap().is_none());
        assert_eq!(s.metrics.casts, 0);
        assert!(s.advance(c, 2, 30).unwrap().is_none());
        assert!(s.advance(c, 2, 110).unwrap().unwrap().split);
        let full = Arc {
            from: 0.,
            width: TAU,
            split: true,
        };
        assert_eq!(s.contacts(wrap, 4, p), 1);
        assert_eq!(s.contacts(full, 4, p), 1);
        assert_eq!(s.contacts(full, 4, p), 0);
        assert_eq!(s.contacts(full, 7, p), 2);
        assert!(s.advance(c, 2, 140).unwrap().is_none());
        assert!(s.advance(c, 2, 150).unwrap().is_none());
        assert_eq!(s.contacts(full, 4, p), 2);
        assert_eq!(s.metrics.doubles, 2);
        assert!(s.advance(c, 3, 270).is_err());
    }
    #[test]
    fn malformed_sweep_inputs_fail_closed() {
        let c = config();
        for bad in [
            Config {
                duration: c.period,
                ..c
            },
            Config { fraction: 0., ..c },
            Config {
                degrees: f64::NAN,
                ..c
            },
            Config { double: 1.1, ..c },
            Config { first_wave: 0, ..c },
        ] {
            assert!(bad.validate().is_err());
        }
        for v in ["true", "other"] {
            let mut m = BTreeMap::from([("source_death_ray_enabled", v)]);
            assert!(Config::take(&mut m).is_err());
        }
        assert!(Config::take(&mut BTreeMap::new()).unwrap().is_none());
    }
}
