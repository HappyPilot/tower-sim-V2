//! Source-bound ordinary Black Hole hit clock. Exact Unity overlap flags,
//! persistent timer initialization and protector collider size remain unbound.
use crate::{roster::Kind, v30::Target};
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clock {
    Activation,
    PoolSlot,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub clock: Clock,
    pub protector_ticks: u64,
    pub protector_first: u64,
    pub protector_radius: f64,
    protector_native_duration: Option<f32>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        let clock = match m.remove("source_bh_hit_clock") {
            None | Some("off") => return Ok(None),
            Some("activation") => Clock::Activation,
            Some("pool_slot") => Clock::PoolSlot,
            _ => return Err("invalid source BH hit clock".into()),
        };
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        let protector_native_duration = m
            .remove("source_1330_bh_protector_duration")
            .map(parse_protector_1330)
            .transpose()?;
        let c = Self {
            clock,
            protector_ticks: get(m, "source_bh_protector_ticks")?,
            protector_first: get(m, "source_bh_protector_first_tick")?,
            protector_radius: get(m, "source_bh_protector_radius")?,
            protector_native_duration,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.protector_native_duration.is_some() {
            if self.protector_ticks != 0
                || self.protector_first != 90000
                || !self.protector_radius.is_finite()
                || !(0.0..=1e6).contains(&self.protector_radius)
                || self.protector_radius == 0.0
            {
                return Err("exact 1330 timer requires clean first 300s, no legacy duration, and explicit proxy radius".into());
            }
            return Ok(());
        }
        if self.protector_ticks > 90000
            || self.protector_first > 90000
            || !self.protector_radius.is_finite()
            || !(0. ..=1e6).contains(&self.protector_radius)
            || (self.protector_ticks == 0) != (self.protector_radius == 0.)
            || (self.protector_ticks == 0 && self.protector_first != 0)
        {
            return Err("invalid source BH protector schedule".into());
        }
        Ok(())
    }
}
/// Exact GetProtectorUltimateDuration + GetTotalBCModifier v1330, with
/// explicitly supplied native effective lab values; no guessed level ladders.
fn parse_protector_1330(raw: &str) -> Result<f32, String> {
    const ELF: &str = "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a";
    const META: &str = "f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0";
    let parts: Vec<_> = raw.split(',').collect();
    let [elf, meta, level, global, specific] = parts.as_slice() else {
        return Err("invalid source 1330 protector terms".into());
    };
    if *elf != ELF || *meta != META || *level != "20" {
        return Err("requires verified build 1330 ordinary T16 fixed protector level 20".into());
    }
    let g = global
        .parse::<f32>()
        .map_err(|_| "invalid Lab.researchBenefit[199]")?;
    let s = specific
        .parse::<f32>()
        .map_err(|_| "invalid Lab.researchBenefit[215]")?;
    if ![g, s]
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        return Err("invalid source 1330 protector effective lab factors".into());
    }
    let mod_factor = (1.0_f32 - g) - s;
    if mod_factor <= 0.0 {
        return Err("inactive source 1330 protector duration".into());
    }
    Ok((20.0_f32 * 3.0_f32) * mod_factor)
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub update_frames: u64,
    pub unique_collider_hits: u64,
    pub unique_damage_hits: u64,
    pub due: u64,
    pub armor_hits: u64,
    pub hp_hits: u64,
    pub protector_skips: u64,
    pub immune_skips: u64,
    pub slot_waits: u64,
    pub protector_starts: u64,
    pub protector_frames: u64,
    pub hp_removed: f64,
    pub reported_damage: f64,
}
impl Metrics {
    pub fn valid(self, spawned: u64) -> bool {
        self.unique_collider_hits <= spawned
            && self.unique_damage_hits <= self.due
            && self.unique_damage_hits <= self.unique_collider_hits
            && self.due == self.armor_hits + self.hp_hits + self.protector_skips + self.immune_skips
            && self.hp_removed.is_finite()
            && self.hp_removed >= 0.
            && self.reported_damage.is_finite()
            && self.reported_damage >= 0.
            && self.protector_frames <= self.update_frames
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"source-per-enemy-update-clock-sampled-geometry","update_frames":{},"unique_bh_hits":{},"unique_damage_callbacks":{},"due_checks":{},"armor_hits":{},"hp_hits":{},"protector_skips":{},"immune_skips":{},"pool_slot_waits":{},"protector_starts":{},"protector_frames":{},"hp_removed":{},"reported_damage":{},"nativeForecastReady":false}}"#,
            self.update_frames,
            self.unique_collider_hits,
            self.unique_damage_hits,
            self.due,
            self.armor_hits,
            self.hp_hits,
            self.protector_skips,
            self.immune_skips,
            self.slot_waits,
            self.protector_starts,
            self.protector_frames,
            self.hp_removed,
            self.reported_damage
        )
    }
}
#[derive(Clone)]
pub(crate) struct State {
    cfg: Config,
    deadlines: [u64; 234],
    pub metrics: Metrics,
    last_frame: Option<u64>,
    protector_cooldown: f32,
    protector_remaining: f32,
    pub protector_active: bool,
}
impl State {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            deadlines: [0; 234],
            metrics: Metrics::default(),
            last_frame: None,
            protector_cooldown: cfg.protector_first as f32 / 300.,
            protector_remaining: 0.,
            protector_active: false,
        }
    }
    /// EnemyUpdate reads the prior flag; Main.UpdateTimers subsequently subtracts
    /// the same frame delta, resets cooldown to300, turns on then decrements duration.
    pub fn end_update(&mut self, t: u64) {
        let dt = (t - self.last_frame.unwrap_or(t)) as f32 / 300.;
        self.last_frame = Some(t);
        let duration = self
            .cfg
            .protector_native_duration
            .unwrap_or(self.cfg.protector_ticks as f32 / 300.);
        if duration <= 0.0 {
            return;
        }
        self.protector_cooldown -= dt;
        if self.protector_cooldown <= 0. {
            self.protector_cooldown = 300.;
            self.protector_remaining = duration;
            self.protector_active = true;
            self.metrics.protector_starts += 1;
        }
        if self.protector_active {
            self.protector_remaining -= dt;
            if self.protector_remaining <= 0. {
                self.protector_active = false;
            }
        }
    }
    pub fn due(
        &mut self,
        t: u64,
        activation_deadline: &mut u64,
        slot: u64,
    ) -> Result<bool, String> {
        let p = match self.cfg.clock {
            Clock::Activation => activation_deadline,
            Clock::PoolSlot => self
                .deadlines
                .get_mut(slot as usize)
                .ok_or("source BH missing FIFO slot")?,
        };
        if t <= *p {
            if self.cfg.clock == Clock::PoolSlot {
                self.metrics.slot_waits += 1;
            }
            return Ok(false);
        }
        *p = t.checked_add(300).ok_or("source BH deadline overflow")?;
        self.metrics.due += 1;
        Ok(true)
    }
}
pub(crate) fn eligible(k: Kind) -> bool {
    matches!(
        k,
        Kind::Basic | Kind::Fast | Kind::Tank | Kind::Ranged | Kind::Protector
    )
}
/// Native BlackHoleDamage subtracts one armor if present, then subtracts
/// maxHP*f32 lab fraction, with a separate displayed-damage accumulator.
/// Death Penalty records the requested damage even if remaining HP differs.
pub(crate) fn hit(target: &mut Target, fraction: f64) -> Result<(f64, f64, bool), String> {
    let amount = target.max_hp * f64::from(fraction as f32);
    if !amount.is_finite() || amount < 0. || target.hp <= 0. {
        return Err("invalid source BH damage".into());
    }
    if target.armor > 0 {
        target.armor -= 1;
        return Ok((0., 0., true));
    }
    if let Some(hp) = target.trigger_penalty() {
        return Ok((hp, amount, false));
    }
    let d = amount.min(target.hp);
    target.hp -= d;
    Ok((d, d, false))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::v30::Rules;
    fn cfg(clock: Clock) -> Config {
        Config {
            clock,
            protector_ticks: 0,
            protector_first: 0,
            protector_radius: 0.,
            protector_native_duration: None,
        }
    }
    #[test]
    fn strict_deadline_no_catchup_and_pool_retention() {
        let mut s = State::new(cfg(Clock::PoolSlot));
        let mut a = 0;
        assert!(!s.due(0, &mut a, 0).unwrap());
        assert!(s.due(20, &mut a, 0).unwrap());
        assert!(!s.due(320, &mut a, 0).unwrap());
        assert!(s.due(325, &mut a, 0).unwrap());
        assert!(!s.due(400, &mut a, 0).unwrap());
        assert!(s.due(400, &mut a, 1).unwrap());
        assert!(s.due(1000, &mut a, 0).unwrap());
        assert_eq!(s.metrics.due, 4);
        let mut s = State::new(cfg(Clock::Activation));
        assert!(s.due(20, &mut a, 0).unwrap());
        let mut new = 0;
        assert!(s.due(21, &mut new, 0).unwrap());
        assert!(!s.due(321, &mut new, 0).unwrap());
    }
    #[test]
    fn native_armor_clip_and_death_penalty_report() {
        let mut t = Target::new(
            100.,
            100.,
            false,
            Rules {
                armor: 1,
                ..Default::default()
            },
        );
        assert_eq!(hit(&mut t, 0.02).unwrap(), (0., 0., true));
        let d = 100. * f64::from(0.02_f32);
        assert_eq!(hit(&mut t, 0.02).unwrap(), (d, d, false));
        t.hp = 1.;
        assert_eq!(hit(&mut t, 0.02).unwrap(), (1., 1., false));
        let mut t = Target::new(100., 100., false, Rules::default());
        t.penalty_marked = true;
        assert_eq!(hit(&mut t, 0.02).unwrap(), (100., d, false));
    }
    #[test]
    fn protector_flags_begin_after_update_and_expire() {
        let mut s = State::new(Config {
            clock: Clock::Activation,
            protector_ticks: 600,
            protector_first: 300,
            protector_radius: 1.,
            protector_native_duration: None,
        });
        assert!(!s.protector_active);
        s.end_update(0);
        s.end_update(300);
        assert!(s.protector_active);
        s.end_update(600);
        assert!(!s.protector_active);
        assert_eq!(s.metrics.protector_starts, 1);
        assert!(eligible(Kind::Protector) && !eligible(Kind::Boss) && !eligible(Kind::Scatter));
    }
    #[test]
    fn ordinary_1330_timer_uses_source_lab_seconds_and_clean_first_cooldown() {
        let proof = "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a,f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0,20,0.25,0.125";
        let mut map = BTreeMap::from([
            ("source_bh_hit_clock", "activation"),
            ("source_bh_protector_ticks", "0"),
            ("source_bh_protector_first_tick", "90000"),
            ("source_bh_protector_radius", "1"),
            ("source_1330_bh_protector_duration", proof),
        ]);
        let config = Config::take(&mut map).unwrap().unwrap();
        assert_eq!(config.protector_native_duration, Some(37.5));
        let mut state = State::new(config);
        for t in (0..=90000).step_by(300) {
            state.end_update(t);
        }
        assert!(state.protector_active);
        assert_eq!(state.protector_remaining, 36.5);
        state.end_update(90000 + 10800);
        assert!(state.protector_active);
        state.end_update(90000 + 10950);
        assert!(!state.protector_active);
        assert!(parse_protector_1330(&proof.replace(",20,", ",15,")).is_err());
        assert!(Config {
            protector_first: 300,
            ..config
        }
        .validate()
        .is_err());
    }
}
