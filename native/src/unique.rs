//! Opt-in selected module effects. Rarity/timebase must be resolved externally.
//! See docs/SELECTED-UNIQUES.md for sampled hit-order assumptions.
use crate::roster::Kind;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FundingPolicy {
    AdditiveLog,
    ScaledLogDigits,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Config {
    pub strike_ticks: u64,
    pub collapse: bool,
    pub reduction: f64,
    pub penalty_chance: f64,
    pub penalty_thorns: bool,
    pub funding_ticks: u64,
    pub funding_rate: f64,
    pub funding_policy: Option<FundingPolicy>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("selected_uniques_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid selected_uniques_enabled".into()),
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
            strike_ticks: get!("amplifying_strike_ticks", u64),
            collapse: get!("primordial_collapse_enabled", bool),
            reduction: get!("primordial_collapse_reduction", f64),
            penalty_chance: get!("death_penalty_chance", f64),
            penalty_thorns: get!("death_penalty_thorns", bool),
            funding_ticks: get!("project_funding_ticks", u64),
            funding_rate: get!("project_funding_fraction", f64),
            funding_policy: match m.remove("project_funding_policy") {
                Some("disabled") => None,
                Some("additive_log") => Some(FundingPolicy::AdditiveLog),
                Some("scaled_log_digits") => Some(FundingPolicy::ScaledLogDigits),
                _ => return Err("invalid project_funding_policy".into()),
            },
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.strike_ticks > 100_000_000
            || !self.reduction.is_finite()
            || !(0.0..=0.9).contains(&self.reduction)
            || !self.collapse && self.reduction != 0.
            || !self.penalty_chance.is_finite()
            || !(0.0..=1.).contains(&self.penalty_chance)
            || self.penalty_chance == 0. && self.penalty_thorns
            || !self.funding_rate.is_finite()
            || !(0.0..=1.).contains(&self.funding_rate)
            || self.funding_ticks > 100_000_000
            || self.funding_policy.is_some() != (self.funding_ticks > 0)
            || self.funding_policy.is_some() != (self.funding_rate > 0.)
            || self.strike_ticks == 0
                && !self.collapse
                && self.penalty_chance == 0.
                && self.funding_policy.is_none()
        {
            return Err("invalid selected unique effects".into());
        }
        Ok(())
    }
    pub fn qualifies(boss: bool, kind: Option<Kind>) -> bool {
        boss || kind
            .is_some_and(|k| matches!(k, Kind::Ray | Kind::Vampire | Kind::Scatter) || k.fleet())
    }
    pub fn pc_factor(self, overlap: bool) -> f64 {
        if self.collapse && overlap {
            1. - self.reduction
        } else {
            1.
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub strike_triggers: u64,
    pub strike_refreshes: u64,
    pub strike_active_ticks: u64,
    pub collapse_holes: u32,
    pub collapse_hits: u64,
    pub collapse_raw_removed: f64,
    pub penalty_marked: u64,
    pub penalty_triggered: u64,
    pub penalty_other_kills: u64,
    pub penalty_live: u64,
    pub funding_samples: u64,
    pub funding_factor: f64,
    pub funding_max: f64,
}
impl Metrics {
    pub fn valid(self, t: u64) -> bool {
        self.strike_refreshes <= self.strike_triggers
            && self.strike_active_ticks <= t
            && self.collapse_holes <= 3
            && self.collapse_raw_removed.is_finite()
            && self.collapse_raw_removed >= 0.
            && self.penalty_marked
                == self.penalty_triggered + self.penalty_other_kills + self.penalty_live
            && self.funding_factor.is_finite()
            && self.funding_factor >= 1.
            && self.funding_max.is_finite()
            && self.funding_max >= self.funding_factor
    }
    pub fn json(self) -> String {
        format!("{{\"strike_triggers\":{},\"strike_refreshes\":{},\"strike_active_ticks\":{},\"collapse_holes\":{},\"collapse_reduced_hits\":{},\"collapse_raw_damage_removed\":{},\"penalty_marked\":{},\"penalty_triggered\":{},\"penalty_other_kills\":{},\"penalty_live\":{},\"funding_samples\":{},\"funding_factor\":{},\"funding_max\":{}}}",self.strike_triggers,self.strike_refreshes,self.strike_active_ticks,self.collapse_holes,self.collapse_hits,self.collapse_raw_removed,self.penalty_marked,self.penalty_triggered,self.penalty_other_kills,self.penalty_live,self.funding_samples,self.funding_factor,self.funding_max)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    until: u64,
    next_funding: u64,
    pub metrics: Metrics,
}
impl Default for State {
    fn default() -> Self {
        Self {
            until: 0,
            next_funding: u64::MAX,
            metrics: Metrics {
                funding_factor: 1.,
                funding_max: 1.,
                ..Metrics::default()
            },
        }
    }
}
impl State {
    pub fn new(holes: u32, funding: bool) -> Self {
        Self {
            metrics: Metrics {
                collapse_holes: holes,
                funding_factor: 1.,
                funding_max: 1.,
                ..Metrics::default()
            },
            next_funding: if funding { 0 } else { u64::MAX },
            ..Self::default()
        }
    }
    pub fn next(&self) -> u64 {
        self.next_funding
    }
    pub fn sample(&mut self, c: Config, t: u64, cash: f64) -> Result<(), String> {
        if t != self.next_funding {
            return Ok(());
        }
        let policy = c.funding_policy.ok_or("funding timer without policy")?;
        if !cash.is_finite() || cash < 0. {
            return Err("invalid funding cash".into());
        }
        let f = match policy {
            FundingPolicy::AdditiveLog => {
                1. + c.funding_rate * cash.ln_1p() / std::f64::consts::LN_10
            }
            FundingPolicy::ScaledLogDigits => {
                (c.funding_rate * (1. + cash.max(1.).log10())).max(1.)
            }
        };
        if !f.is_finite() {
            return Err("funding factor overflow".into());
        }
        self.metrics.funding_factor = f;
        self.metrics.funding_max = self.metrics.funding_max.max(f);
        self.metrics.funding_samples += 1;
        self.next_funding = t
            .checked_add(c.funding_ticks)
            .ok_or("funding deadline overflow")?;
        Ok(())
    }
    pub fn strike_active(self, t: u64) -> bool {
        t < self.until
    }
    pub fn factor(self, t: u64) -> f64 {
        (if self.strike_active(t) { 5. } else { 1. }) * self.metrics.funding_factor
    }
    pub fn kill(
        &mut self,
        c: Config,
        t: u64,
        boss: bool,
        kind: Option<Kind>,
    ) -> Result<(), String> {
        if c.strike_ticks > 0 && Config::qualifies(boss, kind) {
            self.metrics.strike_triggers += 1;
            self.metrics.strike_refreshes += u64::from(t < self.until);
            self.until = t
                .checked_add(c.strike_ticks)
                .ok_or("strike deadline overflow")?;
        }
        Ok(())
    }
    pub fn account(&mut self, from: u64, to: u64) {
        self.metrics.strike_active_ticks += to.min(self.until).saturating_sub(from);
    }
    pub fn reduce(&mut self, c: Config, overlap: bool, raw: f64) -> f64 {
        let factor = c.pc_factor(overlap);
        let after = raw * factor;
        if factor < 1. && raw > 0. {
            self.metrics.collapse_hits += 1;
            self.metrics.collapse_raw_removed += raw - after;
        }
        after
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_does_not_stack_and_expires_exactly() {
        let c = Config {
            strike_ticks: 5,
            collapse: false,
            reduction: 0.,
            ..Config::default()
        };
        let mut s = State::default();
        s.kill(c, 2, false, Some(Kind::ScatterChild)).unwrap();
        assert_eq!(s.factor(2), 1.);
        s.kill(c, 3, true, None).unwrap();
        s.account(3, 5);
        s.kill(c, 5, false, Some(Kind::Vampire)).unwrap();
        assert_eq!(s.factor(5), 5.);
        s.account(5, 10);
        assert_eq!(s.factor(10), 1.);
        assert_eq!(s.metrics.strike_active_ticks, 7);
        assert_eq!(
            (s.metrics.strike_triggers, s.metrics.strike_refreshes),
            (2, 1)
        );
        assert!(s.metrics.valid(10));
    }
    #[test]
    fn collapse_reduces_only_current_overlap() {
        let c = Config {
            strike_ticks: 0,
            collapse: true,
            reduction: 0.9,
            ..Config::default()
        };
        let mut s = State::new(3, false);
        assert_eq!(s.reduce(c, false, 100.), 100.);
        assert!((s.reduce(c, true, 100.) - 10.).abs() < 1e-12);
        assert_eq!(s.metrics.collapse_hits, 1);
        assert_eq!(s.metrics.collapse_raw_removed, 90.);
    }
    #[test]
    fn funding_is_sampled_and_can_fall_after_purchase() {
        let mut c = Config {
            funding_ticks: 5,
            funding_rate: 0.5,
            funding_policy: Some(FundingPolicy::AdditiveLog),
            ..Config::default()
        };
        c.validate().unwrap();
        let mut s = State::new(0, true);
        s.sample(c, 0, 999.).unwrap();
        assert!((s.factor(0) - 2.5).abs() < 1e-12);
        s.sample(c, 4, 0.).unwrap();
        assert!((s.factor(4) - 2.5).abs() < 1e-12);
        s.sample(c, 5, 0.).unwrap();
        assert_eq!(s.factor(5), 1.);
        assert_eq!(s.next(), 10);
        assert_eq!(s.metrics.funding_samples, 2);
        c.funding_policy = Some(FundingPolicy::ScaledLogDigits);
        s.sample(c, 10, 1000.).unwrap();
        assert_eq!(s.factor(10), 2.);
        assert!(s.metrics.valid(10));
    }
}
