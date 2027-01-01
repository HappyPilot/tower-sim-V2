//! Experimental logical-wave clock. Explicit inputs; SplitMix seed stream is not the game RNG.
//! Rules reference: https://mytower.app/help/enemies-and-waves.md
use crate::Rng;
use std::{
    collections::BTreeMap,
    io::{self, Write},
};
pub(crate) const RNG_SALT: u64 = 0x8e7b329ad5c610ef;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SkipPolicy {
    #[default]
    Independent,
    V30MaxedRenewal,
    /// Explicit fresh-farm, maxed mastered card diagnostic. Round seed is not the synthetic combat seed.
    V30SourceSeeded {
        tier: i32,
        round_seed: i32,
    },
}
impl SkipPolicy {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "independent" => Ok(Self::Independent),
            "v30_maxed_renewal" => Ok(Self::V30MaxedRenewal),
            _ => {
                let rest = value
                    .strip_prefix("v30_source_seeded:")
                    .ok_or("invalid wave_skip_model")?;
                let (tier, seed) = rest
                    .split_once(':')
                    .ok_or("source skip requires tier and round seed")?;
                Ok(Self::V30SourceSeeded {
                    tier: tier.parse().map_err(|_| "invalid source tier")?,
                    round_seed: seed.parse().map_err(|_| "invalid source round seed")?,
                })
            }
        }
    }
    pub fn source_context(self) -> Option<(i32, i32)> {
        match self {
            Self::V30SourceSeeded { tier, round_seed } => Some((tier, round_seed)),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Independent => "independent",
            Self::V30MaxedRenewal => "v30_maxed_renewal",
            Self::V30SourceSeeded { .. } => "v30_source_seeded",
        }
    }
}
// External aggregate target .52 skips per played wave at card 7/mastery 9.
// Conditional continuation is an engineered approximation, NOT the game seed law.
const RENEWAL_CONTINUATION: f64 = 0.43366491064750257;
const MAX_CHAIN: usize = 21;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub sprint_until: usize,
    pub skip: f64,
    pub double: f64,
    pub spawn_ticks: u64,
    pub policy: SkipPolicy,
    pub sprint_stop_on_save: bool,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("progression_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid progression_enabled".into()),
        };
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        Ok(Some(Self {
            sprint_until: get!("sprint_until_wave", usize),
            skip: get!("wave_skip_fraction", f64),
            double: get!("double_wave_skip_fraction", f64),
            spawn_ticks: get!("spawn_window_ticks", u64),
            policy: SkipPolicy::parse(m.remove("wave_skip_model").unwrap_or("independent"))?,
            sprint_stop_on_save: match m.remove("sprint_stop_on_save") {
                None | Some("false") => false,
                Some("true") => true,
                _ => return Err("invalid sprint_stop_on_save".into()),
            },
        }))
    }
    pub fn validate(self, wave_ticks: u64) -> Result<(), String> {
        if self.sprint_until > 10000
            || self.sprint_until == 1
            || [self.skip, self.double]
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            || self.skip == 0. && self.double != 0.
            || self.policy == SkipPolicy::V30MaxedRenewal
                && (self.skip != 0.19 || self.double != 0.55)
            || self
                .policy
                .source_context()
                .is_some_and(|(tier, _)| tier <= 0 || self.skip != 0.19 || self.double != 0.55)
            || self.sprint_stop_on_save && self.sprint_until <= 1
            || self.spawn_ticks == 0
            || self.spawn_ticks > wave_ticks
        {
            return Err("invalid wave progression inputs".into());
        }
        Ok(())
    }
    pub fn observe_save(self, wave: usize, saver: crate::v30::Saver, at: &mut Option<usize>) {
        if self.sprint_stop_on_save
            && wave > 0
            && wave <= self.sprint_until
            && at.is_none()
            && matches!(
                saver,
                crate::v30::Saver::DeathDefy | crate::v30::Saver::SecondWind
            )
        {
            *at = Some(wave);
        }
    }
    pub fn after_cancel(mut self, cancelled: bool) -> Self {
        if cancelled {
            self.sprint_until = 0;
            self.sprint_stop_on_save = false;
        }
        self
    }
    /// Wave 1 and every wave landed by a sprint jump count as sprint, including the capped landing.
    /// Once that landing is completed, ordinary skip rolls resume. Horizon never forces a landing.
    pub fn advance(self, current: usize, limit: usize, rng: &mut Rng) -> Advance {
        if current >= limit {
            return Advance {
                through: current,
                landed: false,
                sprint: false,
                sprint_skips: 0,
                card_skips: 0,
            };
        }
        if current == 0 {
            return Advance {
                through: 1,
                landed: true,
                sprint: self.sprint_until > 1,
                sprint_skips: 0,
                card_skips: 0,
            };
        }
        if current < self.sprint_until {
            let target = ((current / 10 + 1) * 10).min(self.sprint_until);
            let through = target.min(limit);
            let landed = target <= limit;
            return Advance {
                through,
                landed,
                sprint: landed,
                sprint_skips: through - current - usize::from(landed),
                card_skips: 0,
            };
        }
        let mut candidate = current + 1;
        if self.policy == SkipPolicy::Independent {
            // Preserve the original RNG stream and outcomes byte-for-byte.
            while candidate <= limit && self.skip > 0. && rng.chance(self.skip) {
                candidate += 1;
                if self.double > 0. && rng.chance(self.double) {
                    candidate += 1;
                }
            }
        } else if let Some((tier, round_seed)) = self.policy.source_context() {
            candidate = crate::native_rng::skip_landing(
                tier,
                round_seed,
                candidate,
                limit,
                self.skip as f32,
                self.double as f32,
            );
        } else {
            let mut n = 0;
            let mut chance = self.skip;
            while candidate <= limit && n < MAX_CHAIN && rng.chance(chance) {
                let step = (1 + usize::from(rng.chance(self.double))).min(MAX_CHAIN - n);
                candidate += step;
                n += step;
                chance = RENEWAL_CONTINUATION;
            }
        }
        let landed = candidate <= limit;
        let through = candidate.min(limit);
        Advance {
            through,
            landed,
            sprint: false,
            sprint_skips: 0,
            card_skips: through - current - usize::from(landed),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Advance {
    pub through: usize,
    pub landed: bool,
    pub sprint: bool,
    pub sprint_skips: usize,
    pub card_skips: usize,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Metrics {
    pub played: usize,
    pub sprint_played: usize,
    pub sprint_skips: usize,
    pub card_skips: usize,
    pub skipped_roster_rows: usize,
}
impl Metrics {
    pub fn record(&mut self, a: Advance) {
        self.played += usize::from(a.landed);
        self.sprint_played += usize::from(a.sprint);
        self.sprint_skips += a.sprint_skips;
        self.card_skips += a.card_skips;
    }
    pub fn valid(self, wave: usize) -> bool {
        self.played + self.sprint_skips + self.card_skips == wave
            && self.sprint_played <= self.played
    }
    pub fn json(self) -> String {
        format!("{{\"played_waves\":{},\"sprint_played\":{},\"sprint_skipped\":{},\"card_skipped\":{},\"skipped_roster_rows\":{}}}",self.played,self.sprint_played,self.sprint_skips,self.card_skips,self.skipped_roster_rows)
    }
}
/// Count-only diagnostic, conditioned on a supplied final logical wave. No combat or economy.
pub(crate) fn plan_to(
    config: Config,
    limit: usize,
    seed: u64,
    capture: bool,
) -> (Metrics, Vec<usize>) {
    let mut landed = if capture {
        Vec::with_capacity(limit)
    } else {
        Vec::new()
    };
    let mut rng = Rng(seed ^ RNG_SALT);
    let mut current = 0;
    let mut metrics = Metrics::default();
    while current < limit {
        let a = config.advance(current, limit, &mut rng);
        assert!(a.through > current);
        current = a.through;
        if capture && a.landed {
            landed.push(current);
        }
        metrics.record(a);
    }
    assert!(metrics.valid(limit));
    (metrics, landed)
}
fn count_to(config: Config, limit: usize, seed: u64) -> Metrics {
    plan_to(config, limit, seed, false).0
}
pub(crate) fn run_cli(a: &[String]) -> Result<(), String> {
    if ![8, 9, 10].contains(&a.len()) || (a.len() == 10 && a[9] != "--landed") {
        return Err(
            "usage: wave-plan HORIZON SPRINT_UNTIL SKIP_FRACTION DOUBLE_FRACTION FIRST_SEED COUNT [independent|v30_maxed_renewal [--landed]]"
                .into(),
        );
    }
    let limit = a[2].parse::<usize>().map_err(|e| e.to_string())?;
    let c = Config {
        sprint_until: a[3].parse().map_err(|_| "invalid sprint")?,
        skip: a[4].parse().map_err(|_| "invalid skip")?,
        double: a[5].parse().map_err(|_| "invalid double skip")?,
        spawn_ticks: 1,
        policy: SkipPolicy::parse(a.get(8).map_or("independent", String::as_str))?,
        sprint_stop_on_save: false,
    };
    c.validate(1)?;
    let seed = a[6].parse::<u64>().map_err(|e| e.to_string())?;
    let count = a[7].parse::<u64>().map_err(|e| e.to_string())?;
    if !(1..=10000).contains(&limit) || count == 0 || seed.checked_add(count - 1).is_none() {
        return Err("invalid wave-plan horizon or seed interval".into());
    }
    if c.policy.source_context().is_some() && count != 1 {
        return Err(
            "explicit source round seed requires one count-only plan per invocation".into(),
        );
    }
    let capture = a.len() == 10;
    if capture && count > 64 {
        return Err("landed wave output is limited to 64 seeds".into());
    }
    let ctx = c
        .policy
        .source_context()
        .map_or(String::new(), |(tier, seed)| {
            format!(",\"source_tier\":{tier},\"source_round_seed\":{seed}")
        });
    let mut out = io::BufWriter::new(io::stdout().lock());
    for i in 0..count {
        if capture {
            let (metrics, landed) = plan_to(c, limit, seed + i, true);
            writeln!(
                out,
                "{{\"seed\":\"{}\",\"horizon\":{},\"scope\":\"fixed-progression-hypothetical\",\"sprint_until_wave\":{},\"wave_skip_fraction\":{},\"double_wave_skip_fraction\":{},\"sprint_stop_on_save\":false,\"wave_skip_model\":\"{}\"{},\"progression\":{},\"landed_waves\":{:?}}}",
                seed + i, limit, c.sprint_until, c.skip, c.double, c.policy.label(), ctx, metrics.json(), landed
            ).map_err(|e| e.to_string())?;
            continue;
        }
        let m = count_to(c, limit, seed + i);
        if c.policy == SkipPolicy::Independent {
            writeln!(out,"{{\"seed\":\"{}\",\"horizon\":{},\"scope\":\"count-only-hypothetical\",\"progression\":{}}}",seed+i,limit,m.json()).map_err(|e|e.to_string())?;
        } else {
            writeln!(out,"{{\"seed\":\"{}\",\"horizon\":{},\"scope\":\"count-only-hypothetical\",\"wave_skip_model\":\"{}\"{},\"progression\":{}}}",seed+i,limit,c.policy.label(),ctx,m.json()).map_err(|e|e.to_string())?;
        }
    }
    out.flush().map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_plan_matches_pinned_c23_vectors() {
        let vectors = [
            (813100, 3243, 1619, 1587),
            (813101, 3242, 1619, 1588),
            (813102, 3242, 1619, 1588),
            (813103, 3242, 1619, 1588),
            (813104, 3243, 1619, 1587),
            (813105, 3243, 1619, 1587),
            (813106, 3243, 1619, 1587),
            (813107, 3242, 1619, 1588),
            (813108, 3242, 1619, 1588),
            (813109, 3242, 1619, 1588),
            (813110, 3242, 1619, 1588),
            (813111, 3244, 1619, 1586),
            (813112, 3244, 1619, 1586),
            (813113, 3244, 1619, 1586),
            (813114, 3244, 1619, 1586),
            (813115, 3243, 1619, 1587),
        ];
        for (seed, played, sprint, skips) in vectors {
            let mut cfg = c(1800, 0.19, 0.55);
            cfg.policy = SkipPolicy::V30SourceSeeded {
                tier: 16,
                round_seed: seed,
            };
            cfg.validate(1).unwrap();
            let (m, landed) = plan_to(cfg, 6449, 123, true);
            assert_eq!(
                (m.played, m.sprint_skips, m.card_skips),
                (played, sprint, skips),
                "seed {seed}"
            );
            assert_eq!(m, plan_to(cfg, 6449, 456, false).0);
            assert_eq!(landed.len(), played);
        }
    }
    #[test]
    fn source_mode_requires_explicit_context_and_supported_mastery() {
        assert!(SkipPolicy::parse("v30_source_seeded").is_err());
        let mut cfg = c(1800, 0.19, 0.55);
        cfg.policy = SkipPolicy::parse("v30_source_seeded:16:-123").unwrap();
        assert!(cfg.validate(1).is_ok());
        cfg.double = 0.;
        assert!(cfg.validate(1).is_err());
    }
    fn c(s: usize, p: f64, d: f64) -> Config {
        Config {
            sprint_until: s,
            skip: p,
            double: d,
            spawn_ticks: 1,
            policy: SkipPolicy::Independent,
            sprint_stop_on_save: false,
        }
    }
    #[test]
    fn sprint_cap_and_boundary() {
        let cfg = c(23, 0., 0.);
        let mut rng = Rng(1);
        let mut w = 0;
        let mut land = vec![];
        let mut m = Metrics::default();
        while w < 26 {
            let a = cfg.advance(w, 26, &mut rng);
            w = a.through;
            assert!(a.landed);
            land.push((w, a.sprint));
            m.record(a);
        }
        assert_eq!(
            land,
            [
                (1, true),
                (10, true),
                (20, true),
                (23, true),
                (24, false),
                (25, false),
                (26, false)
            ]
        );
        assert_eq!((m.played, m.sprint_skips, m.card_skips), (7, 19, 0));
        assert!(m.valid(26));
    }
    #[test]
    fn no_forced_horizon_landing() {
        let m = count_to(c(100, 0., 0.), 5, 1);
        assert_eq!((m.played, m.sprint_skips), (1, 4));
        let m = count_to(c(0, 1., 1.), 6, 1);
        assert_eq!((m.played, m.card_skips), (1, 5));
    }
    #[test]
    fn no_skip_and_seed_replay() {
        assert_eq!(count_to(c(0, 0., 0.), 100, 2).played, 100);
        for seed in 0..64 {
            let a = count_to(c(1800, 0.19, 0.55), 6000, seed);
            assert_eq!(a, count_to(c(1800, 0.19, 0.55), 6000, seed));
            assert_eq!(a.sprint_played, 181);
            assert_eq!(a.sprint_skips, 1619);
            assert!(a.valid(6000));
        }
    }
    #[test]
    fn exposed_landed_plan_preserves_count_and_never_forces_terminal_wave() {
        assert_eq!(plan_to(c(100, 0., 0.), 5, 1, true).1, [1]);
        assert_eq!(plan_to(c(0, 1., 1.), 6, 1, true).1, [1]);
        assert_eq!(plan_to(c(0, 0., 0.), 5, 1, true).1, [1, 2, 3, 4, 5]);
        for policy in [SkipPolicy::Independent, SkipPolicy::V30MaxedRenewal] {
            let mut config = c(1800, 0.19, 0.55);
            config.policy = policy;
            for seed in 813100..813108 {
                let (metrics, landed) = plan_to(config, 8000, seed, true);
                assert_eq!(metrics, count_to(config, 8000, seed));
                assert_eq!(landed.len(), metrics.played);
                assert_eq!(landed.first(), Some(&1));
                assert!(landed.windows(2).all(|pair| pair[0] < pair[1]));
                assert!(landed.iter().all(|wave| *wave <= 8000));
            }
        }
    }
    #[test]
    fn invalid_config() {
        assert!(c(1, 0., 0.).validate(1).is_err());
        assert!(c(0, 0., 0.5).validate(1).is_err());
        assert!(c(0, f64::NAN, 0.).validate(1).is_err());
        assert!(c(0, 0.19, 0.55).validate(0).is_err());
    }
    #[test]
    fn v30_renewal_has_published_mean_and_bounded_chains() {
        let mut cfg = c(0, 0.19, 0.55);
        cfg.policy = SkipPolicy::V30MaxedRenewal;
        cfg.validate(1).unwrap();
        let mut e = [0.; 22];
        for n in 1..=21 {
            e[n] = 0.45 * (1. + RENEWAL_CONTINUATION * e[n - 1])
                + 0.55 * ((n.min(2) as f64) + RENEWAL_CONTINUATION * e[n.saturating_sub(2)]);
        }
        assert!((0.19 * e[21] - 0.52).abs() < 1e-12);
        let mut n = 0;
        let mut played = 0;
        for seed in 0..32 {
            let m = count_to(cfg, 10000, seed);
            assert_eq!(m, count_to(cfg, 10000, seed));
            n += m.card_skips;
            played += m.played;
        }
        assert!((n as f64 / played as f64 - 0.52).abs() < 0.015);
        let mut rng = Rng(9);
        for _ in 0..10000 {
            let a = cfg.advance(2, 100, &mut rng);
            assert!(a.card_skips <= 21 && a.landed);
        }
        cfg.skip = 0.17;
        assert!(cfg.validate(1).is_err());
    }
    #[test]
    fn sprint_cancel_is_sticky_and_ignores_shield() {
        let mut cfg = c(4500, 0., 0.);
        cfg.sprint_stop_on_save = true;
        let mut at = None;
        cfg.observe_save(100, crate::v30::Saver::Shield, &mut at);
        assert_eq!(at, None);
        cfg.observe_save(1380, crate::v30::Saver::DeathDefy, &mut at);
        cfg.observe_save(1390, crate::v30::Saver::SecondWind, &mut at);
        assert_eq!(at, Some(1380));
        assert_eq!(
            cfg.after_cancel(true)
                .advance(1380, 4500, &mut Rng(1))
                .through,
            1381
        );
        let mut at = None;
        cfg.observe_save(4501, crate::v30::Saver::SecondWind, &mut at);
        assert_eq!(at, None);
    }
}
