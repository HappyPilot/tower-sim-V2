//! Explicit Super Tower phase and per-weapon factors from qualified author rules.
//! No first activation phase is inferred. The caller supplies game-tick timing.
//! This does not change Berserker's reference damage or percentage-HP attacks.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Factors {
    pub projectile: f64,
    pub uw: f64,
    pub spotlight: f64,
    pub cl_extra: f64,
}
impl Default for Factors {
    fn default() -> Self {
        Self {
            projectile: 1.,
            uw: 1.,
            spotlight: 1.,
            cl_extra: 1.,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub first: u64,
    pub active: u64,
    pub idle: u64,
    pub factors: Factors,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("super_tower_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid super_tower_enabled".into()),
        }
        macro_rules! get {
            ($key:literal, $ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        let c = Self {
            first: get!("super_tower_first_tick", u64),
            active: get!("super_tower_active_ticks", u64),
            idle: get!("super_tower_idle_ticks", u64),
            factors: Factors {
                projectile: get!("super_tower_projectile_multiplier", f64),
                uw: get!("super_tower_uw_multiplier", f64),
                spotlight: get!("super_tower_sl_multiplier", f64),
                cl_extra: get!("super_tower_cl_extra_multiplier", f64),
            },
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.first > 100_000_000
            || self.active == 0
            || self
                .active
                .checked_add(self.idle)
                .is_none_or(|n| n > 100_000_000)
            || [
                self.factors.projectile,
                self.factors.uw,
                self.factors.spotlight,
                self.factors.cl_extra,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0. || *v > 1e6)
        {
            return Err("invalid Super Tower phase or multipliers".into());
        }
        Ok(())
    }
    pub fn at(self, t: u64) -> Factors {
        if t >= self.first
            && (self.idle == 0 || (t - self.first) % (self.active + self.idle) < self.active)
        {
            self.factors
        } else {
            Factors::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config {
            first: 10,
            active: 15,
            idle: 30,
            factors: Factors {
                projectile: 9.5,
                uw: 3.325,
                spotlight: 3.325,
                cl_extra: 3.325,
            },
        }
    }
    #[test]
    fn super_tower_phase_is_half_open_and_never_resets_on_wave() {
        let c = config();
        for (t, on) in [
            (0, false),
            (9, false),
            (10, true),
            (24, true),
            (25, false),
            (54, false),
            (55, true),
            (69, true),
            (70, false),
        ] {
            assert_eq!(
                c.at(t),
                if on { c.factors } else { Factors::default() },
                "tick={t}"
            );
        }
    }
    #[test]
    fn super_tower_zero_idle_is_continuous_after_explicit_first_tick() {
        let mut c = config();
        c.idle = 0;
        assert_eq!(c.at(9), Factors::default());
        for t in [10, 25, 1_000_000, u64::MAX] {
            assert_eq!(c.at(t), c.factors);
        }
    }
    #[test]
    fn super_tower_positive_mastery_factors_below_one_are_supported() {
        let mut c = config();
        c.factors.uw = 0.875;
        c.factors.spotlight = 0.875;
        c.factors.cl_extra = 0.875;
        assert!(c.validate().is_ok());
        assert_eq!(c.at(10).uw, 0.875);
        for bad in [0., -1., f64::NAN, f64::INFINITY, 1e6 + 1.] {
            c.factors.uw = bad;
            assert!(c.validate().is_err());
        }
    }
    #[test]
    fn super_tower_rejects_missing_phase_and_bad_duration_without_rng() {
        let mut m = BTreeMap::from([("super_tower_enabled", "true")]);
        assert!(Config::take(&mut m).is_err());
        let mut c = config();
        c.active = 0;
        assert!(c.validate().is_err());
        c.active = u64::MAX;
        assert!(c.validate().is_err());
        assert!(Config::take(&mut BTreeMap::new()).unwrap().is_none());
    }
}
