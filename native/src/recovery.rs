//! Explicit recovery arrivals and boss guarantee alternatives. No game timing claim.
use crate::Rng;
use std::collections::{BTreeMap, VecDeque};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guarantee {
    None,
    ReplaceMiss,
    Extra,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub care_chance: Option<f64>,
    pub delay: u64,
    pub first_wave: bool,
    pub guarantee: Guarantee,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("recovery_clock_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid recovery_clock_enabled".into()),
        }
        let delay = m
            .remove("package_delay_ticks")
            .ok_or("missing package_delay_ticks")?
            .parse()
            .map_err(|_| "invalid package_delay_ticks")?;
        let first_wave = m
            .remove("package_roll_first_wave")
            .ok_or("missing package_roll_first_wave")?
            .parse()
            .map_err(|_| "invalid package_roll_first_wave")?;
        let guarantee = match m.remove("package_after_boss_policy") {
            Some("none") => Guarantee::None,
            Some("replace_miss") => Guarantee::ReplaceMiss,
            Some("extra") => Guarantee::Extra,
            _ => return Err("invalid package_after_boss_policy".into()),
        };
        let c = Self {
            care_chance: m
                .remove("care_package_module_chance")
                .map(|x| x.parse::<f64>().map_err(|_| "invalid Care Package chance"))
                .transpose()?,
            delay,
            first_wave,
            guarantee,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.care_chance.is_some_and(|x| !(0. ..=0.04).contains(&x)) {
            return Err("Care Package chance outside supported range".into());
        }
        if self.delay > 1_000_000 {
            return Err("package delay exceeds bound".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub rolls: u64,
    pub normal: u64,
    pub guaranteed: u64,
    pub arrived: u64,
    pub expected_common_modules: Option<f64>,
    pub pending: u64,
    pub healed: f64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.normal <= self.rolls
            && self.normal + self.guaranteed == self.arrived + self.pending
            && self
                .expected_common_modules
                .is_none_or(|x| x.is_finite() && x >= 0. && x <= self.arrived as f64)
            && self.healed.is_finite()
            && self.healed >= 0.
    }
    pub fn json(self) -> String {
        let mut json = format!("{{\"rolls\":{},\"normal_scheduled\":{},\"guaranteed_scheduled\":{},\"arrived\":{},\"pending\":{},\"hp_restored\":{}}}",self.rolls,self.normal,self.guaranteed,self.arrived,self.pending,self.healed);
        if let Some(x) = self.expected_common_modules {
            json.pop();
            json.push_str(&format!(
                ",\"expected_common_modules_from_care_package\":{x}}}"
            ));
        }
        json
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    queue: VecDeque<u64>,
    pub boss_spawned: bool,
    pub metrics: Metrics,
}
impl State {
    // Conditional expectation on deliveries, independent of combat RNG.
    pub fn summary(&self, c: Config) -> Metrics {
        Metrics {
            expected_common_modules: c.care_chance.map(|p| p * self.metrics.arrived as f64),
            ..self.metrics
        }
    }
    pub fn next(&self) -> u64 {
        self.queue.front().copied().unwrap_or(u64::MAX)
    }
    pub fn schedule(&mut self, c: Config, t: u64, first: bool, chance: f64, rng: &mut Rng) {
        let prev = std::mem::take(&mut self.boss_spawned);
        if first && !c.first_wave {
            return;
        }
        self.metrics.rolls += 1;
        let normal = rng.chance(chance);
        let guarantee = prev
            && match c.guarantee {
                Guarantee::None => false,
                Guarantee::ReplaceMiss => !normal,
                Guarantee::Extra => true,
            };
        self.metrics.normal += u64::from(normal);
        self.metrics.guaranteed += u64::from(guarantee);
        let n = usize::from(normal) + usize::from(guarantee);
        for _ in 0..n {
            self.queue.push_back(t + c.delay);
            self.metrics.pending += 1;
        }
    }
    pub fn pop(&mut self, t: u64) -> Result<bool, String> {
        if self.next() < t {
            return Err("missed recovery arrival".into());
        }
        if self.next() != t {
            return Ok(false);
        }
        self.queue.pop_front();
        self.metrics.pending -= 1;
        self.metrics.arrived += 1;
        Ok(true)
    }
}
// Exact declaration/latch boundary for v1330, deliberately not selected by
// Config::take or wired to the legacy fixed-delay queue. The caller must bind
// actual NewWave events, including the landed result of a skip batch.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Source1330Latch {
    last_declared: bool,
    pending_activation: bool,
}

#[allow(dead_code)]
impl Source1330Latch {
    pub fn new_wave(
        &mut self,
        declared_boss: bool,
        utility_unlocked: bool,
        lab26: i32,
        chance: f32,
        roll: impl FnOnce() -> f32,
    ) {
        // Read +0x177 before NewWave copies the current +0x176 into it.
        self.pending_activation =
            utility_unlocked && (roll() < chance || (lab26 > 0 && self.last_declared));
        self.last_declared = declared_boss;
    }

    // Only call on WaveUpdate's eligible spawn step; return is activation,
    // not collision, HP credit, or a future tick deadline.
    pub fn take_activation(&mut self) -> bool {
        std::mem::take(&mut self.pending_activation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn care_package_uses_arrivals_without_consuming_combat_rng() {
        let mut s = State::default();
        let mut rng = Rng(1);
        let mut c = Config {
            delay: 3,
            first_wave: true,
            guarantee: Guarantee::Extra,
            care_chance: Some(0.04),
        };
        s.boss_spawned = true;
        s.schedule(c, 7, true, 1., &mut rng);
        let before = rng.0;
        assert_eq!(s.summary(c).expected_common_modules, Some(0.));
        assert!(s.pop(10).unwrap());
        assert_eq!(s.summary(c).expected_common_modules, Some(0.04));
        assert!(s.pop(10).unwrap());
        assert!(s
            .summary(c)
            .json()
            .contains("expected_common_modules_from_care_package"));
        assert_eq!(s.summary(c).expected_common_modules, Some(0.08));
        assert_eq!(before, rng.0);
        c.care_chance = Some(4.);
        assert!(c.validate().is_err());
    }
    #[test]
    fn source_v1330_contract_distinguishes_rule_from_phase() {
        // Native NewWave uses the declared previous boss-wave flag; regular
        // roll success goes straight to one latch, otherwise Lab26 may replace
        // the miss. Collision, not activation time, causes healing.
        let native_latch = |normal: bool, declared: bool| normal || declared;
        for (normal, declared) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut rng = Rng(1);
            let mut state = State {
                boss_spawned: declared,
                ..State::default()
            };
            let cfg = Config {
                care_chance: None,
                delay: 7,
                first_wave: true,
                guarantee: Guarantee::ReplaceMiss,
            };
            state.schedule(cfg, 10, true, if normal { 1. } else { 0. }, &mut rng);
            assert_eq!(state.metrics.rolls, 1);
            assert_eq!(
                state.metrics.pending,
                u64::from(native_latch(normal, declared))
            );
            assert_eq!(state.pop(16).unwrap(), false);
            assert_eq!(state.pop(17).unwrap(), native_latch(normal, declared));
        }
        // An explicitly hypothetical declared-only boss (e.g. no Rust
        // allocation) proves the signals cannot be substituted. It is not a
        // claim that W260 had this event.
        let mut state = State::default();
        let cfg = Config {
            care_chance: None,
            delay: 7,
            first_wave: true,
            guarantee: Guarantee::ReplaceMiss,
        };
        state.schedule(cfg, 20, false, 0., &mut Rng(1));
        assert!(native_latch(false, true));
        assert_eq!(state.metrics.pending, 0);
    }
    #[test]
    fn source_declared_boss_can_pay_after_empty_pool_skip_batch() {
        let mut source = Source1330Latch::default();
        // Intro Sprint declaration can occur without a birth: the native
        // allocator case 3 jumps to return when bossEnemyPool.Count is zero.
        source.new_wave(true, true, 1, 0.5, || 0.5);
        assert!(!source.take_activation()); // First-wave equality is a miss.
                                            // Logical skip bookkeeping is not a NewWave callback; W2..W10 do not
                                            // overwrite the prior declaration when the next landed wave is W11.
        let mut legacy = State::default();
        let cfg = Config {
            care_chance: None,
            delay: 0,
            first_wave: true,
            guarantee: Guarantee::ReplaceMiss,
        };
        legacy.schedule(cfg, 1, true, 0., &mut Rng(1));
        legacy.schedule(cfg, 11, false, 0., &mut Rng(1));
        assert_eq!(legacy.metrics.pending, 0);
        source.new_wave(false, true, 1, 0.5, || 0.75);
        assert!(source.take_activation());
        assert!(!source.take_activation());
        source.new_wave(false, true, 1, 0.5, || 0.75);
        assert!(!source.take_activation()); // No stale carry to following wave.
    }

    #[test]
    fn source_declared_boss_never_duplicates_normal_success_or_rolls_locked() {
        let mut source = Source1330Latch::default();
        source.new_wave(true, true, 1, 0.5, || 0.25);
        assert!(source.take_activation()); // First real NewWave does roll.
        source.new_wave(true, true, 1, 0.5, || 0.25);
        assert!(source.take_activation());
        assert!(!source.take_activation()); // Normal + prior boss = one.
        source.new_wave(true, false, 1, 0.5, || panic!("locked wave must not roll"));
        assert!(!source.take_activation());
        source.new_wave(false, true, 0, 0.5, || 0.75);
        assert!(!source.take_activation());
    }

    #[test]
    fn delayed_arrivals_and_boss_policy() {
        let mut s = State::default();
        let mut r = Rng(1);
        let c = Config {
            care_chance: None,
            delay: 12,
            first_wave: false,
            guarantee: Guarantee::ReplaceMiss,
        };
        s.schedule(c, 0, true, 1., &mut r);
        assert_eq!(s.metrics.rolls, 0);
        s.boss_spawned = true;
        s.schedule(c, 10, false, 1., &mut r);
        assert_eq!(s.metrics.normal, 1);
        assert_eq!(s.metrics.guaranteed, 0);
        s.boss_spawned = true;
        s.schedule(c, 20, false, 0., &mut r);
        assert_eq!(s.metrics.guaranteed, 1);
        assert_eq!(s.next(), 22);
        assert!(!s.pop(21).unwrap());
        assert!(s.pop(22).unwrap());
        assert!(!s.pop(22).unwrap());
        assert!(s.pop(33).is_err());
        assert!(s.pop(32).unwrap());
        assert!(s.metrics.valid());
        let mut a = State::default();
        a.boss_spawned = true;
        a.schedule(
            Config {
                guarantee: Guarantee::Extra,
                ..c
            },
            10,
            false,
            1.,
            &mut r,
        );
        assert_eq!(a.metrics.pending, 2);
        assert!(a.pop(22).unwrap());
        assert!(a.pop(22).unwrap());
        assert!(a.metrics.valid());
    }
}
