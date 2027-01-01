//! Explicit fixed-condition ELS clock. The game refresh period is documented,
//! but its phase and tier-dependent starting fractional carry are unresolved.
//! Do not infer either from a final-wave count.
use crate::profile::Counter;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub subtract: f64,
    pub multiply: f64,
    pub offset: usize,
    pub initial: [f64; 2],
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("els_clock_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid els_clock_enabled".into()),
        }
        macro_rules! get {
            ($k:literal,$t:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$t>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        let c = Self {
            subtract: get!("els_subtract_effective_level", f64),
            multiply: get!("els_multiply_effective_level", f64),
            offset: get!("els_refresh_offset", usize),
            initial: [
                get!("els_health_initial_remainder", f64),
                get!("els_attack_initial_remainder", f64),
            ],
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.offset >= 20
            || [self.subtract, self.multiply]
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=100.).contains(v))
            || self
                .initial
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1.).contains(v))
        {
            return Err("invalid fixed-condition ELS clock".into());
        }
        Ok(())
    }
    pub fn effective(self, p: f64) -> f64 {
        (p.clamp(0., 1.) - self.subtract / 200.).max(0.) * (1. - self.multiply / 100.)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub refreshes: u64,
    pub last_refresh: usize,
    pub chance: [f64; 2],
    pub banked: [usize; 2],
    pub carry: [f64; 2],
}
impl Metrics {
    pub fn valid(self, w: usize) -> bool {
        self.refreshes <= w as u64
            && self.last_refresh <= w
            && self.banked.iter().all(|b| *b <= w)
            && self
                .chance
                .iter()
                .chain(self.carry.iter())
                .all(|v| v.is_finite() && (0.0..=1.).contains(v))
    }
    pub fn json(self) -> String {
        format!("{{\"refreshes\":{},\"last_refresh_wave\":{},\"health_chance\":{},\"attack_chance\":{},\"health_banked\":{},\"attack_banked\":{},\"health_carry\":{},\"attack_carry\":{}}}",self.refreshes,self.last_refresh,self.chance[0],self.chance[1],self.banked[0],self.banked[1],self.carry[0],self.carry[1])
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    counter: [Counter; 2],
    pub metrics: Metrics,
}
impl Clock {
    pub fn new(c: Config) -> Self {
        Self {
            counter: [
                Counter::anchored(0, c.initial[0]),
                Counter::anchored(0, c.initial[1]),
            ],
            metrics: Metrics {
                carry: c.initial,
                ..Metrics::default()
            },
        }
    }
    pub fn advance(&mut self, c: Config, w: usize, raw: [f64; 2]) -> (usize, usize) {
        // Logical waves, including skipped waves. Initial refresh at wave 1.
        // Caller provides pre-BC raw chances including any current workshop delta.
        if self.metrics.last_refresh == 0 || w % 20 == c.offset {
            self.metrics.chance = raw.map(|p| c.effective(p));
            self.metrics.last_refresh = w;
            self.metrics.refreshes += 1;
        }
        let a = self.counter[0].advance(w, self.metrics.chance[0]);
        let b = self.counter[1].advance(w, self.metrics.chance[1]);
        self.metrics.banked = self.counter.map(|c| c.banked());
        self.metrics.carry = self.counter.map(|c| c.remainder());
        (a, b)
    }
}
/// Constant-rate continuation of the same accumulator. No assumed live carry:
/// run both bounding initial states and report the possible delta interval.
pub(crate) fn run_cli(args: &[String]) -> Result<(), String> {
    if args.len() != 8 {
        return Err("usage: els-interval FROM_WAVE TO_WAVE HEALTH_BANK ATTACK_BANK HEALTH_FRACTION ATTACK_FRACTION".into());
    }
    let from = args[2].parse::<usize>().map_err(|_| "invalid from wave")?;
    let to = args[3].parse::<usize>().map_err(|_| "invalid to wave")?;
    let bank = [
        args[4]
            .parse::<usize>()
            .map_err(|_| "invalid health bank")?,
        args[5]
            .parse::<usize>()
            .map_err(|_| "invalid attack bank")?,
    ];
    let p = [
        args[6].parse::<f64>().map_err(|_| "invalid health rate")?,
        args[7].parse::<f64>().map_err(|_| "invalid attack rate")?,
    ];
    if from == 0
        || to <= from
        || to > 10000
        || bank.iter().any(|b| *b > from)
        || p.iter().any(|v| !v.is_finite() || !(0.0..=1.).contains(v))
    {
        return Err("invalid ELS interval inputs".into());
    }
    let bounds = |i: usize| {
        [0., 1.].map(|r| {
            let mut c = Counter::anchored(bank[i], r);
            for w in from + 1..=to {
                c.advance(w, p[i]);
            }
            c.banked() - bank[i]
        })
    };
    let h = bounds(0);
    let a = bounds(1);
    println!("{{\"scope\":\"constant-rate-counter-only\",\"from\":{from},\"to\":{to},\"health\":{:?},\"attack\":{:?},\"nativeForecastReady\":false}}",h,a);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_holds_chance_between_logical_boundaries_and_applies_bc_after_delta() {
        let c = Config {
            subtract: 12.,
            multiply: 20.,
            offset: 0,
            initial: [0.25, 0.75],
        };
        c.validate().unwrap();
        let mut s = Clock::new(c);
        for w in 1..=40 {
            let raw = if w == 1 { [0.4, 0.5] } else { [0.6, 0.7] };
            s.advance(c, w, raw);
            let expected = if w < 20 {
                c.effective(0.4)
            } else {
                c.effective(0.6)
            };
            assert_eq!(s.metrics.chance[0], expected);
        }
        assert_eq!((s.metrics.refreshes, s.metrics.last_refresh), (3, 40));
        assert!(s.metrics.valid(40));
    }
    #[test]
    fn initial_carry_and_fixed_transform_are_explicit() {
        let c = Config {
            subtract: 12.,
            multiply: 0.,
            offset: 0,
            initial: [0.9, 0.],
        };
        let mut s = Clock::new(c);
        assert_eq!(s.advance(c, 1, [0.56, 0.56]), (1, 1));
        assert_eq!(s.metrics.banked, [1, 0]);
        assert_eq!(s.advance(c, 2, [0.9, 0.9]), (1, 2));
        assert_eq!(s.metrics.banked, [1, 0]);
        assert_eq!(c.effective(1.1), 0.94);
    }
}

/// Native v30 build1320 CalculateEnemyLevelSkipChances arithmetic; all
/// effective inputs must be supplied. This is not a raw-save stat compiler.
/// Source 2c6bd68..2c6bf7c (attack), 2c6bfc4..2c6c190 (health),
/// utility disable 2c6c1a0..2c6c1ac. No SDK-derived arithmetic is used.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SourceRate {
    level: u32,
    module: f32,
    research_percent: f32,
    vault: f32,
    relic: f32,
    enhancement: f32,
    bc_subtract: f32,
    bc_multiplier: f32,
    decay: f32,
    utility_disabled: bool,
}
impl SourceRate {
    /// One axis, with level supplied by the workshop at each batch boundary.
    pub(crate) fn terms(raw: &str) -> Result<Self, String> {
        let fields: Vec<_> = raw.split(',').collect();
        if fields.len() != 9 {
            return Err("expected 8 ELS terms and utility disabled flag".into());
        }
        let term = |i: usize| {
            fields[i]
                .parse::<f32>()
                .map_err(|_| format!("invalid workshop ELS term {i}"))
        };
        let rate = Self {
            level: 0,
            module: term(0)?,
            research_percent: term(1)?,
            vault: term(2)?,
            relic: term(3)?,
            enhancement: term(4)?,
            bc_subtract: term(5)?,
            bc_multiplier: term(6)?,
            decay: term(7)?,
            utility_disabled: fields[8]
                .parse()
                .map_err(|_| "invalid workshop utility flag")?,
        };
        rate.at(0)?;
        rate.at(699)?;
        Ok(rate)
    }
    pub(crate) fn at(self, level: u32) -> Result<f64, String> {
        Self { level, ..self }.calculate().map(f64::from)
    }
    fn calculate(self) -> Result<f32, String> {
        if self.level > 699
            || ![
                self.module,
                self.research_percent,
                self.vault,
                self.relic,
                self.enhancement,
                self.bc_subtract,
                self.bc_multiplier,
                self.decay,
            ]
            .into_iter()
            .all(|v| v.is_finite() && v >= 0.)
            || self.enhancement <= 0.
            || self.bc_multiplier > 1.
            || self.decay > 1.
        {
            return Err("invalid effective ELS source terms".into());
        }
        let step = f32::from_bits(0x3a03126f);
        let pct = f32::from_bits(0x3c23d70a);
        let workshop = self.level as f32 * step + step;
        let base = self.module + (workshop + self.research_percent * pct);
        let enhanced = ((base + self.vault) + self.relic) * self.enhancement;
        if !enhanced.is_finite() {
            return Err("source ELS overflow".into());
        }
        let capped = enhanced.clamp(0., 1.);
        let reduced = (capped - self.bc_subtract).max(0.);
        let result = (reduced * self.bc_multiplier - self.decay).max(0.);
        Ok(if self.utility_disabled { 0. } else { result })
    }
}
pub(crate) fn source_rate_cli(a: &[String]) -> Result<(), String> {
    if a.len() != 12 {
        return Err("usage: els-source-rate LEVEL MODULE_FRACTION RESEARCH_PERCENT VAULT_FRACTION RELIC_FRACTION ENHANCEMENT BC_SUBTRACT_FRACTION BC_MULTIPLIER DECAY_FRACTION UTILITY_DISABLED".into());
    }
    let rate = SourceRate::terms(&a[3..].join(","))?
        .at(a[2].parse().map_err(|_| "invalid ELS level")?)? as f32;
    println!("{{\"scope\":\"explicit-effective-terms-only\",\"effective_fraction\":{},\"f32_bits\":{},\"nativeForecastReady\":false}}",rate,rate.to_bits());
    Ok(())
}
#[cfg(test)]
mod source_rate_tests {
    use super::*;
    #[test]
    fn per_level_terms_preserve_single_precision_and_rate_caps() {
        let h = SourceRate::terms("0.088,2,0,0,1.27,0.06,1,0,false").unwrap();
        let a = SourceRate::terms("0.088,2,0,0.02,1.27,0.06,1,0,false").unwrap();
        assert_eq!(h.at(546).unwrap(), f64::from(0.424505_f32));
        assert_eq!(h.at(699).unwrap(), f64::from(0.52166003_f32));
        assert_eq!(a.at(699).unwrap(), f64::from(0.54706007_f32));
        assert!(a.at(700).is_err());
        let capped = SourceRate::terms("0.9,0,0,0,1,0.1,0.5,0.05,false").unwrap();
        assert_eq!(capped.at(699).unwrap(), capped.at(400).unwrap());
        for s in [
            "",
            "0,0,0,0,1,0,1,0",
            "NaN,0,0,0,1,0,1,0,false",
            "0,0,0,0,1,0,2,0,false",
            "0,0,0,0,1,0,1,0,1",
        ] {
            assert!(SourceRate::terms(s).is_err(), "{s}");
        }
    }
    #[test]
    fn base_and_clamps_and_disable() {
        let mut s = SourceRate {
            level: 699,
            module: 0.,
            research_percent: 0.,
            vault: 0.,
            relic: 0.,
            enhancement: 1.,
            bc_subtract: 0.,
            bc_multiplier: 1.,
            decay: 0.,
            utility_disabled: false,
        };
        assert!((s.calculate().unwrap() - 0.35).abs() < 1e-7);
        s.enhancement = 10.;
        s.bc_subtract = 0.2;
        s.bc_multiplier = 0.5;
        s.decay = 0.1;
        assert_eq!(s.calculate().unwrap(), (1.0_f32 - 0.2) * 0.5 - 0.1);
        s.utility_disabled = true;
        assert_eq!(s.calculate().unwrap(), 0.);
        s.bc_multiplier = 1.1;
        assert!(s.calculate().is_err());
    }
}
