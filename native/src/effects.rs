//! Explicit effective per-target Rend, frame Lifesteal, and package-triggered RB.
//! Sources: public MyTower tower-stats/modules docs, SDK and TowerStats RB guide.
//! Decay shape and grouped-hit proc semantics are experimental, not game readback.
use crate::Rng;
use std::collections::BTreeMap;
/// Isolated ordinary no-Havoc/no-Acceleration-Augment contact experiment.
/// The source arithmetic is distinct from the synthetic random stream and
/// the optional modeled Black Hole/target-type eligibility proxy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SourceRend {
    pub lab_additive: f32,
    pub module_additive: f32,
    pub enhancement: f32,
    pub gate_proxy: bool,
    // Explicit static ordinary non-LSS unlock15, no Acceleration Augment.
    pub non_lss_unlock15: Option<bool>,
    // Separately proven ordinary LSS grouped source gate.
    pub lss_unlock15: Option<bool>,
}
impl SourceRend {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_rend_contact_model") {
            None | Some("legacy") => return Ok(None),
            Some("integer_grouped") => {}
            _ => return Err("invalid source Rend contact model".into()),
        }
        fn get(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<f32, String> {
            m.remove(key)
                .ok_or_else(|| format!("missing {key}"))?
                .parse()
                .map_err(|_| format!("invalid {key}"))
        }
        let (gate_proxy, non_lss_unlock15, lss_unlock15) = match m.remove("source_rend_target_gate") {
            Some("all_contacts_diagnostic") => (false, None, None),
            Some("standard_geometry_proxy") => (true, None, None),
            Some(gate @ ("source_non_lss_unlock15" | "source_lss_unlock15")) => {
                let unlocked = match m.remove("source_rend_attack_upgrade15_enabled") {
                    Some("true") => true, Some("false") => false,
                    _ => return Err("explicit native Rend unlock15 required".into()),
                };
                if m.remove("source_rend_acceleration_augment_absent") != Some("true") {
                    return Err("source Rend requires explicit absent Acceleration Augment".into());
                }
                if gate == "source_lss_unlock15" {
                    (false, None, Some(unlocked))
                } else {
                    (false, Some(unlocked), None)
                }
            }
            _ => return Err("explicit source Rend target gate required".into()),
        };
        let c = Self {
            lab_additive: get(m, "source_rend_cap_lab")?,
            module_additive: get(m, "source_rend_cap_module")?,
            enhancement: get(m, "source_rend_cap_enhancement")?,
            gate_proxy,
            non_lss_unlock15,
            lss_unlock15,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.gate_proxy && (self.non_lss_unlock15.is_some() || self.lss_unlock15.is_some())
            || self.non_lss_unlock15.is_some() && self.lss_unlock15.is_some()
            || !self.lab_additive.is_finite()
            || self.lab_additive < 0.
            || !self.module_additive.is_finite()
            || self.module_additive < 0.
            || !self.enhancement.is_finite()
            || self.enhancement < 1.
            || !self.cap().is_finite()
            || self.cap() > 1e6
        {
            return Err("invalid source Rend cap terms".into());
        }
        Ok(())
    }
    /// Native threshold and assigned cap are not the same expression.
    pub fn threshold(self) -> f32 {
        (self.lab_additive + self.module_additive) * self.enhancement
    }
    pub fn cap(self) -> f32 {
        ((self.lab_additive + 1.) + self.module_additive) * self.enhancement
    }
    pub fn eligible(
        self,
        kind: Option<crate::roster::Kind>,
        boss: bool,
        in_bh_proxy: bool,
        grouped: bool,
    ) -> bool {
        use crate::roster::Kind;
        if let Some(unlocked) = self.non_lss_unlock15 {
            // In ordinary non-LSS ApplyProjectileDamage the kind/BH
            // preceding branch is knockback eligibility, not Rend gating.
            // Every surviving target reaches unlock15; AA is excluded.
            return unlocked && !grouped;
        }
        if let Some(unlocked) = self.lss_unlock15 {
            // Native TotalLightshotDamage converges on unlock15 after knockback.
            return grouped && unlocked;
        }
        !self.gate_proxy
            || boss
            || kind == Some(Kind::Boss)
            || kind == Some(Kind::Ray)
            || in_bh_proxy
            || (grouped && kind.is_some_and(Kind::fleet))
    }
    /// First-success loop: original count controls attempts, remaining count
    /// controls increment. Only integer nonnegative modeled budgets supported
    /// here; fractional Echo and special eligibility branches remain excluded.
    pub fn apply(
        self,
        old: f64,
        chance: f64,
        step: f64,
        original: f32,
        remaining: f32,
        mut draw: impl FnMut() -> u32,
    ) -> Result<SourceRendResult, String> {
        if !old.is_finite()
            || old < 0.
            || old > 1e6
            || !chance.is_finite()
            || !(0.0..=1.).contains(&chance)
            || !step.is_finite()
            || step < 0.
            || !original.is_finite()
            || !(1.0..=16_777_216.).contains(&original)
            || original.fract() != 0.
            || !remaining.is_finite()
            || remaining < 0.
            || remaining > original
            || remaining.fract() != 0.
        {
            return Err("unsupported source Rend contact budget".into());
        }
        let chance_pct = (chance * 100.) as f32;
        let mut result = SourceRendResult {
            next: old,
            draws: 0,
            proc: false,
            cap_assignment: false,
        };
        for _ in 0..original as u32 {
            let value = draw();
            if value >= 100 {
                return Err("source Rend integer draw outside range".into());
            }
            result.draws += 1;
            if chance_pct > value as f32 {
                let next = old as f32 + remaining * (step as f32);
                if !next.is_finite() {
                    return Err("source Rend contact overflow".into());
                }
                result.proc = true;
                result.cap_assignment = next - 1. >= self.threshold();
                result.next = f64::from(if result.cap_assignment {
                    self.cap()
                } else {
                    next
                });
                break;
            }
        }
        Ok(result)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SourceRendResult {
    pub next: f64,
    pub draws: u64,
    pub proc: bool,
    pub cap_assignment: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SourceRendMetrics {
    pub eligible: u64,
    pub gated: u64,
    pub draws: u64,
    pub zero_residual_successes: u64,
    pub cap_assignments: u64,
}
impl SourceRendMetrics {
    pub fn json(self, gate: SourceRend) -> String {
        let (model, label) = match gate.non_lss_unlock15 {
            Some(true) => ("integer_single", "source_non_lss_unlock15_enabled"),
            Some(false) => ("integer_single", "source_non_lss_unlock15_disabled"),
            None if gate.lss_unlock15 == Some(true) => ("integer_grouped", "source_lss_unlock15_enabled"),
            None if gate.lss_unlock15 == Some(false) => ("integer_grouped", "source_lss_unlock15_disabled"),
            None if gate.gate_proxy => ("integer_grouped", "standard_geometry_proxy"),
            None => ("integer_grouped", "all_contacts_diagnostic"),
        };
        format!("{{\"model\":\"{}\",\"gate\":\"{}\",\"rng\":\"synthetic_splitmix\",\"eligible\":{},\"gated\":{},\"draws\":{},\"zero_residual_successes\":{},\"cap_assignments\":{},\"nativeForecastReady\":false}}",model,label,self.eligible,self.gated,self.draws,self.zero_residual_successes,self.cap_assignments)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fade {
    Drop,
    Linear,
    Hold,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub rend_chance: f64,
    pub rend_step: f64,
    pub rend_max: f64,
    pub rend_snap: f64,
    pub havoc_chance: f64,
    pub lifesteal: f64,
    pub rb_hold_seconds: u64,
    pub rb_fade: Fade,
    pub source_rend: Option<SourceRend>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("projectile_effects_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid projectile_effects_enabled".into()),
        }
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        let rb_fade = match m.remove("restorative_fade") {
            Some("drop") => Fade::Drop,
            Some("linear") => Fade::Linear,
            Some("hold") => Fade::Hold,
            _ => return Err("invalid restorative_fade".into()),
        };
        Ok(Some(Self {
            rend_chance: get!("rend_chance", f64),
            rend_step: get!("rend_increment", f64),
            rend_max: get!("rend_max_multiplier", f64),
            rend_snap: get!("rend_snap_gap", f64),
            havoc_chance: get!("havoc_bringer_chance", f64),
            lifesteal: get!("lifesteal_fraction", f64),
            rb_hold_seconds: get!("restorative_hold_seconds", u64),
            rb_fade,
            source_rend: SourceRend::take(m)?,
        }))
    }
    pub fn validate(self) -> Result<(), String> {
        if [self.rend_chance, self.havoc_chance]
            .iter()
            .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
            || !self.rend_max.is_finite()
            || !(1.0..=1e6).contains(&self.rend_max)
            || [self.rend_step, self.rend_snap]
                .iter()
                .any(|x| !x.is_finite() || *x < 0. || *x > self.rend_max - 1.)
            || !self.lifesteal.is_finite()
            || !(0.0..=100.).contains(&self.lifesteal)
            || !matches!(self.rb_hold_seconds, 0 | 15 | 20 | 25 | 30)
            || self.rend_chance > 0.
                && (self.rend_max == 1. || self.rend_step == 0. && self.havoc_chance == 0.)
        {
            return Err("invalid effective projectile effects".into());
        }
        if let Some(c) = self.source_rend {
            c.validate()?;
            if self.havoc_chance != 0. {
                return Err("source Rend contact experiment excludes Havoc".into());
            }
        }
        Ok(())
    }
    /// Return (new multiplier, proc, Havoc jump). One roll per modeled contact.
    pub fn rend(self, old: f64, rng: &mut Rng) -> (f64, bool, bool) {
        if old >= self.rend_max || self.rend_chance == 0. || !rng.chance(self.rend_chance) {
            return (old, false, false);
        }
        let havoc = self.havoc_chance > 0. && rng.chance(self.havoc_chance);
        let next = (old + self.rend_step).min(self.rend_max);
        (
            if havoc || self.rend_max - next <= self.rend_snap {
                self.rend_max
            } else {
                next
            },
            true,
            havoc,
        )
    }
}
/// Publicly described large-heal brackets. Apply once to a frame's nominal heal.
pub(crate) fn trim_heal(raw: f64) -> f64 {
    raw * if raw >= 100_000_000. {
        0.85
    } else if raw >= 50_000_000. {
        0.87
    } else if raw >= 10_000_000. {
        0.89
    } else if raw >= 5_000_000. {
        0.91
    } else if raw >= 1_000_000. {
        0.93
    } else if raw >= 100_000. {
        0.96
    } else {
        1.
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Restorative {
    pub hold_until: u64,
    pub end: u64,
    pub fade: Fade,
}
impl Restorative {
    pub fn pickup(t: u64, hold: u64, tps: u64, fade: Fade) -> Self {
        let hold_until = t + hold * tps;
        Self {
            hold_until,
            end: hold_until + 60 * tps,
            fade,
        }
    }
    pub fn factor(self, t: u64) -> f64 {
        if t < self.hold_until {
            1.5
        } else if t >= self.end {
            1.
        } else {
            match self.fade {
                Fade::Drop => 1.,
                Fade::Hold => 1.5,
                Fade::Linear => {
                    1. + 0.5 * (self.end - t) as f64 / (self.end - self.hold_until) as f64
                }
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub rend_procs: u64,
    pub havoc_jumps: u64,
    pub rend_extra_hp: f64,
    pub lifesteal_healed: f64,
    pub lifesteal_blocked_frames: u64,
    pub restorative_pickups: u64,
    pub restorative_hold_ticks: u64,
    pub restorative_decay_ticks: u64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.rend_extra_hp.is_finite()
            && self.rend_extra_hp >= 0.
            && self.lifesteal_healed.is_finite()
            && self.lifesteal_healed >= 0.
            && self.havoc_jumps <= self.rend_procs
    }
    pub fn json(self) -> String {
        format!("{{\"rend_procs\":{},\"havoc_jumps\":{},\"rend_extra_hp\":{},\"lifesteal_healed\":{},\"lifesteal_blocked_frames\":{},\"restorative_pickups\":{},\"restorative_hold_ticks\":{},\"restorative_decay_ticks\":{}}}",self.rend_procs,self.havoc_jumps,self.rend_extra_hp,self.lifesteal_healed,self.lifesteal_blocked_frames,self.restorative_pickups,self.restorative_hold_ticks,self.restorative_decay_ticks)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct State {
    pub metrics: Metrics,
    pub frame_hp: f64,
    pub source_rend: SourceRendMetrics,
    pub restorative: Option<Restorative>,
}
impl State {
    pub fn record_hit(&mut self, actual: f64, without_rend: f64) -> Result<(), String> {
        self.frame_hp += actual;
        self.metrics.rend_extra_hp += (actual - without_rend).max(0.);
        if !self.frame_hp.is_finite() || !self.metrics.valid() {
            return Err("projectile effect accounting overflow".into());
        }
        Ok(())
    }
    pub fn heal_frame(
        &mut self,
        c: Config,
        hp: &mut f64,
        max_hp: f64,
        draining: bool,
    ) -> Result<(), String> {
        let dealt = std::mem::take(&mut self.frame_hp);
        let nominal = dealt * c.lifesteal;
        if !nominal.is_finite() {
            return Err("lifesteal overflow".into());
        }
        if nominal <= 0. {
            return Ok(());
        }
        if draining {
            self.metrics.lifesteal_blocked_frames += 1;
            return Ok(());
        }
        let heal = trim_heal(nominal).min((max_hp - *hp).max(0.));
        let before = *hp;
        if before < max_hp {
            *hp = (before + heal).min(max_hp);
        }
        self.metrics.lifesteal_healed += (*hp - before).max(0.);
        Ok(())
    }
    pub fn pickup(&mut self, t: u64, c: Config, tps: u64) {
        if c.rb_hold_seconds > 0 {
            self.restorative = Some(Restorative::pickup(t, c.rb_hold_seconds, tps, c.rb_fade));
            self.metrics.restorative_pickups += 1;
        }
    }
    pub fn account_window(&mut self, from: u64, to: u64) {
        if let Some(r) = self.restorative {
            self.metrics.restorative_hold_ticks += to.min(r.hold_until).saturating_sub(from);
            self.metrics.restorative_decay_ticks +=
                to.min(r.end).saturating_sub(from.max(r.hold_until));
        }
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        rend_chance: 1.,
        rend_step: 0.5,
        rend_max: 3.,
        rend_snap: 0.,
        havoc_chance: 0.,
        lifesteal: 0.1,
        rb_hold_seconds: 0,
        rb_fade: Fade::Linear,
        source_rend: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_group_roll_and_residual_are_independent() {
        let c = SourceRend {
            lab_additive: 15.5,
            module_additive: 0.,
            enhancement: 1.89,
            gate_proxy: false,
            non_lss_unlock15: None,
            lss_unlock15: None,
        };
        let mut draws = [43, 99, 42, 0].into_iter();
        let r = c
            .apply(1., 0.43, 0.5, 4., 2., || draws.next().unwrap())
            .unwrap();
        assert_eq!((r.draws, r.proc, r.next), (3, true, 2.));
        assert_eq!(draws.next(), Some(0));
        let mut draws = [43, 44, 45].into_iter();
        let r = c
            .apply(1., 0.43, 0.5, 3., 3., || draws.next().unwrap())
            .unwrap();
        assert_eq!((r.draws, r.proc, r.next), (3, false, 1.));
        let r = c.apply(1., 0.4335, 0.5, 1., 1., || 43).unwrap();
        assert!(r.proc);
        let r = c.apply(1., 1., 0.5, 3., 0., || 99).unwrap();
        assert_eq!((r.proc, r.next, r.draws), (true, 1., 1));
        assert!(c.apply(1., 1., 0.5, 1.5, 0., || 0).is_err());
        assert!(c.apply(1., 1., 0.5, 1., 1., || 100).is_err());
    }
    #[test]
    fn source_integer_probability_exhaustive_pairs() {
        let c = SourceRend {
            lab_additive: 15.5,
            module_additive: 0.,
            enhancement: 1.89,
            gate_proxy: false,
            non_lss_unlock15: None,
            lss_unlock15: None,
        };
        let mut success = 0u64;
        let mut total_draws = 0u64;
        for first in 0..100 {
            for second in 0..100 {
                let mut tape = [first, second].into_iter();
                let result = c
                    .apply(1., 0.4335, 0.5, 2., 1., || tape.next().unwrap())
                    .unwrap();
                success += u64::from(result.proc);
                total_draws += result.draws;
                assert_eq!(result.next, if result.proc { 1.5 } else { 1. });
            }
        }
        assert_eq!(success, 6864);
        assert_eq!(total_draws, 15600);
    }
    #[test]
    fn source_cap_threshold_assignment_and_no_preclamp() {
        let c = SourceRend {
            lab_additive: 2.,
            module_additive: 0.5,
            enhancement: 2.,
            gate_proxy: false,
            non_lss_unlock15: None,
            lss_unlock15: None,
        };
        assert_eq!((c.threshold(), c.cap()), (5., 7.));
        let r = c.apply(5., 1., 1., 1., 1., || 0).unwrap();
        assert_eq!((r.next, r.cap_assignment), (7., true));
        let r = c.apply(4., 1., 1., 1., 1., || 0).unwrap();
        assert_eq!((r.next, r.cap_assignment), (5., false));
        let r = c.apply(7., 1., 1., 1., 1., || 0).unwrap();
        assert_eq!((r.next, r.draws, r.proc), (7., 1, true));
        let r = c.apply(7., 0., 1., 3., 3., || 0).unwrap();
        assert_eq!((r.next, r.draws, r.proc), (7., 3, false));
    }
    #[test]
    fn source_non_lss_unlock15_is_independent_of_knockback_geometry() {
        use crate::roster::Kind;
        let mut values = BTreeMap::from([
            ("source_rend_contact_model", "integer_grouped"),
            ("source_rend_target_gate", "source_non_lss_unlock15"),
            ("source_rend_attack_upgrade15_enabled", "true"),
            ("source_rend_acceleration_augment_absent", "true"),
            ("source_rend_cap_lab", "2"),
            ("source_rend_cap_module", "0"),
            ("source_rend_cap_enhancement", "1"),
        ]);
        let c = SourceRend::take(&mut values).unwrap().unwrap();
        assert!(values.is_empty());
        assert!(c.eligible(Some(Kind::Basic), false, false, false));
        assert!(c.eligible(Some(Kind::Fast), false, false, false));
        assert!(!c.eligible(Some(Kind::Basic), false, false, true));
        // Workshop baseline 0.1 percentage points; native integer [0,99]
        // gate accepts only draw zero, not a continuous 0.1% RNG.
        let accepted = (0..100).filter(|draw| c.apply(1., 0.001, 0.002, 1., 1., || *draw).unwrap().proc).count();
        assert_eq!(accepted, 1);
        assert!(SourceRendMetrics::default().json(c).contains("source_non_lss_unlock15_enabled"));
        let locked = SourceRend { non_lss_unlock15: Some(false), ..c };
        assert!(!locked.eligible(Some(Kind::Boss), true, true, false));
        let mut missing = BTreeMap::from([("source_rend_contact_model", "integer_grouped"), ("source_rend_target_gate", "source_non_lss_unlock15")]);
        assert!(SourceRend::take(&mut missing).unwrap_err().contains("unlock15"));
        let mut aa = BTreeMap::from([("source_rend_contact_model", "integer_grouped"), ("source_rend_target_gate", "source_non_lss_unlock15"), ("source_rend_attack_upgrade15_enabled", "true")]);
        assert!(SourceRend::take(&mut aa).unwrap_err().contains("Acceleration Augment"));
    }

    #[test]
    fn source_lss_unlock15_is_independent_of_knockback_geometry() {
        use crate::roster::Kind;
        for enabled in ["true", "false"] {
            let mut values = BTreeMap::from([
                ("source_rend_contact_model", "integer_grouped"),
                ("source_rend_target_gate", "source_lss_unlock15"),
                ("source_rend_attack_upgrade15_enabled", enabled),
                ("source_rend_acceleration_augment_absent", "true"),
                ("source_rend_cap_lab", "2"),
                ("source_rend_cap_module", "0"),
                ("source_rend_cap_enhancement", "1"),
            ]);
            let c = SourceRend::take(&mut values).unwrap().unwrap();
            assert!(values.is_empty());
            assert_eq!(c.eligible(Some(Kind::Basic), false, false, true), enabled == "true");
            assert_eq!(c.eligible(Some(Kind::Boss), true, true, true), enabled == "true");
            assert!(!c.eligible(Some(Kind::Basic), false, false, false));
            assert!(SourceRendMetrics::default().json(c).contains(
                if enabled == "true" {"source_lss_unlock15_enabled"} else {"source_lss_unlock15_disabled"}));
        }
        let mut missing = BTreeMap::from([("source_rend_contact_model", "integer_grouped"), ("source_rend_target_gate", "source_lss_unlock15")]);
        assert!(SourceRend::take(&mut missing).unwrap_err().contains("unlock15"));
    }

    #[test]
    fn source_target_proxy_does_not_conflate_modes() {
        use crate::roster::Kind;
        let c = SourceRend {
            lab_additive: 2.,
            module_additive: 0.,
            enhancement: 1.,
            gate_proxy: true,
            non_lss_unlock15: None,
            lss_unlock15: None,
        };
        assert!(!c.eligible(Some(Kind::Basic), false, false, true));
        assert!(c.eligible(Some(Kind::Basic), false, true, true));
        assert!(c.eligible(Some(Kind::Boss), true, false, true));
        assert!(c.eligible(Some(Kind::Ray), false, false, false));
        assert!(c.eligible(Some(Kind::Commander), false, false, true));
        assert!(!c.eligible(Some(Kind::Commander), false, false, false));
        assert!(!c.eligible(Some(Kind::Vampire), false, false, true));
    }
    #[test]
    fn rend_caps_snap_and_havoc() {
        let mut c = fixture();
        let mut rng = Rng(1);
        let mut x = 1.;
        for expected in [1.5, 2., 2.5, 3.] {
            let (next, proc, havoc) = c.rend(x, &mut rng);
            assert_eq!((next, proc, havoc), (expected, true, false));
            x = next;
        }
        assert_eq!(c.rend(x, &mut rng), (3., false, false));
        c.rend_snap = 0.6;
        assert_eq!(c.rend(2., &mut rng), (3., true, false));
        c.havoc_chance = 1.;
        assert_eq!(c.rend(1., &mut rng), (3., true, true));
    }
    #[test]
    fn lifesteal_brackets_and_overheal_and_drain() {
        for (x, f) in [
            (99_999., 1.),
            (100_000., 0.96),
            (1e6, 0.93),
            (5e6, 0.91),
            (1e7, 0.89),
            (5e7, 0.87),
            (1e8, 0.85),
        ] {
            assert_eq!(trim_heal(x), x * f);
        }
        let c = fixture();
        let mut state = State::default();
        let mut hp = 90.;
        state.record_hit(200., 100.).unwrap();
        state.heal_frame(c, &mut hp, 100., false).unwrap();
        assert_eq!(hp, 100.);
        assert_eq!(state.metrics.lifesteal_healed, 10.);
        hp = 120.;
        state.record_hit(100., 100.).unwrap();
        state.heal_frame(c, &mut hp, 100., false).unwrap();
        assert_eq!(hp, 120.);
        hp = 80.;
        state.record_hit(100., 100.).unwrap();
        state.heal_frame(c, &mut hp, 100., true).unwrap();
        assert_eq!(hp, 80.);
        assert_eq!(state.metrics.lifesteal_blocked_frames, 1);
    }
    #[test]
    fn restorative_refresh_not_stack_and_decay_options() {
        let mut c = fixture();
        c.rb_hold_seconds = 15;
        let mut s = State::default();
        s.pickup(100, c, 10);
        let r = s.restorative.unwrap();
        assert_eq!(r.factor(249), 1.5);
        assert_eq!(r.factor(250), 1.5);
        assert_eq!(r.factor(550), 1.25);
        assert_eq!(r.factor(850), 1.);
        s.account_window(100, 300);
        assert_eq!(
            (
                s.metrics.restorative_hold_ticks,
                s.metrics.restorative_decay_ticks
            ),
            (150, 50)
        );
        s.pickup(300, c, 10);
        let r = s.restorative.unwrap();
        assert_eq!(r.hold_until, 450);
        assert_eq!(r.factor(300), 1.5);
        assert_eq!(
            Restorative {
                fade: Fade::Drop,
                ..r
            }
            .factor(450),
            1.
        );
        assert_eq!(
            Restorative {
                fade: Fade::Hold,
                ..r
            }
            .factor(450),
            1.5
        );
        assert_eq!(s.metrics.restorative_pickups, 2);
    }
}
