//! Fleet leaders on explicit traces. No fleet schedule or game RNG inference.
use crate::v30::Target;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub commander_radius: f64,
    pub commander_step: f64,
    pub overcharge_growth: f64,
    pub saboteur_levels: u32,
    pub saboteur_zero_factor: f64,
    pub saboteur_miss: f64,
    pub saboteur_wall_bypass: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("fleet_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid fleet_enabled".into()),
        }
        if m.remove("saboteur_target_policy") != Some("chain_lightning_only") {
            return Err("explicit chain_lightning_only Saboteur scope required".into());
        }
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        let c = Self {
            commander_radius: get!("commander_pulse_radius", f64),
            commander_step: get!("commander_stack_increment", f64),
            overcharge_growth: get!("overcharge_bolt_growth", f64),
            saboteur_levels: get!("saboteur_cl_start_levels", u32),
            saboteur_zero_factor: get!("saboteur_cl_zero_level_factor", f64),
            saboteur_miss: get!("saboteur_miss_fraction", f64),
            saboteur_wall_bypass: get!("saboteur_wall_bypass_fraction", f64),
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        let range = |x: f64, a: f64, b: f64| x.is_finite() && (a..=b).contains(&x);
        if !range(self.commander_radius, 1e-9, 1e6)
            || !range(self.commander_step, 0., 1.)
            || !range(self.overcharge_growth, 1., 2.)
            || self.saboteur_levels > 10000
            || !range(self.saboteur_zero_factor, 1e-9, 1.)
            || !range(self.saboteur_miss, 0., 1.)
            || !range(self.saboteur_wall_bypass, 0., 1.)
        {
            return Err("invalid fleet effective inputs".into());
        }
        Ok(())
    }
    pub fn cl_factor(self, drains: u64) -> f64 {
        if drains > self.saboteur_levels as u64 {
            0.
        } else if self.saboteur_levels == 0 {
            1.
        } else {
            1. - (1. - self.saboteur_zero_factor) * drains as f64 / self.saboteur_levels as f64
        }
    }
    pub fn buff(self, stacks: u64) -> f64 {
        1. + self.commander_step * stacks as f64
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Enemy {
    pub drain: u64,
    pub stacks: u64,
    pub buff_speed: f64,
    pub reached: bool,
    pub bolts: u32,
}
#[derive(Clone, Debug)]
pub(crate) struct Parting {
    pub target: Target,
    pub raw: f64,
    pub pc_overlap: bool,
}
pub(crate) fn bolt(base: f64, growth: f64, n: u32) -> Result<f64, String> {
    let d = base * growth.powf(n as f64);
    if !d.is_finite() || d < 0. {
        Err("Overcharge damage overflow".into())
    } else {
        Ok(d)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub saboteur_hits: u64,
    pub saboteur_wall_hits: u64,
    pub saboteur_misses: u64,
    pub cl_levels_drained: u64,
    pub cl_levels_restored: u64,
    pub cl_disabled_casts: u64,
    pub commander_pulses: u64,
    pub commander_buffs: u64,
    pub overcharge_bolts: u64,
    pub parting_queued: u64,
    pub parting_bolts: u64,
    pub parting_pending: u64,
    pub bolt_raw: f64,
    pub bolt_tower_hp: f64,
    pub bolt_wall_hp: f64,
    pub active_cl_drains: u64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.cl_levels_drained == self.cl_levels_restored + self.active_cl_drains
            && self.parting_queued == self.parting_bolts + self.parting_pending
            && [self.bolt_raw, self.bolt_tower_hp, self.bolt_wall_hp]
                .into_iter()
                .all(|x| x.is_finite() && x >= 0.)
    }
    pub fn json(self) -> String {
        format!("{{\"saboteur_hits\":{},\"saboteur_wall_hits\":{},\"saboteur_misses\":{},\"cl_levels_drained\":{},\"cl_levels_restored\":{},\"active_cl_drains\":{},\"cl_disabled_casts\":{},\"commander_pulses\":{},\"commander_buffs\":{},\"overcharge_bolts\":{},\"parting_queued\":{},\"parting_bolts\":{},\"parting_pending\":{},\"bolt_raw_damage\":{},\"bolt_tower_hp_removed\":{},\"bolt_wall_hp_removed\":{}}}",self.saboteur_hits,self.saboteur_wall_hits,self.saboteur_misses,self.cl_levels_drained,self.cl_levels_restored,self.active_cl_drains,self.cl_disabled_casts,self.commander_pulses,self.commander_buffs,self.overcharge_bolts,self.parting_queued,self.parting_bolts,self.parting_pending,self.bolt_raw,self.bolt_tower_hp,self.bolt_wall_hp)
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    pub metrics: Metrics,
    pub pending: Vec<Parting>,
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        commander_radius: 20.,
        commander_step: 0.15,
        overcharge_growth: 1.4,
        saboteur_levels: 2,
        saboteur_zero_factor: 0.5,
        saboteur_miss: 0.,
        saboteur_wall_bypass: 0.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saboteur_zero_level_and_off_are_distinct() {
        let c = fixture();
        assert_eq!(
            [0, 1, 2, 3, 4].map(|n| c.cl_factor(n)),
            [1., 0.75, 0.5, 0., 0.]
        );
    }
    #[test]
    fn bolts_use_geometric_growth() {
        for n in 0..10 {
            assert!((bolt(100., 1.4, n).unwrap() - 100. * 1.4_f64.powi(n as i32)).abs() < 1e-9);
        }
        assert!(bolt(1e300, 1.4, 1000).is_err());
    }
}
