//! Isolated, explicitly hypothetical event model. Not a validated The Tower simulator.
mod active_cards;
mod attribution;
pub mod batch;
mod berserker;
mod chrono_loop;
mod combat;
mod combat1330;
mod contact_audit;
mod control;
#[allow(dead_code)] // No scheduler until native contact provenance is wired.
mod converted_mines;
#[cfg(test)]
mod damage_receipt1330;
mod death_ray;
mod drop_mines;
mod early_stats;
mod economy;
mod effects;
mod els;
mod energy_shield_repel;
mod extra;
mod firing;
mod fleet;
mod hit_multiplier;
#[cfg(test)]
mod incoming1330;
mod native_rng;
mod ordnance;
mod profile;
mod progression;
mod projectile_ledger;
mod projectiles;
mod recovery;
mod roster;
mod second_wind_blast;
mod shockwave;
mod source_bh;
mod source_cl;
#[cfg(test)]
mod source_enemy_mass1330;
mod source_enemy_pool;
mod source_lifecycle;
mod source_power;
#[cfg(test)]
mod source_spawn_order1330;
mod source_targeting;
mod spatial;
mod spawn;
mod super_tower;
mod support;
mod survival_trace;
mod targeting;
mod unique;
mod uw;
mod v30;
mod wall;
mod wave;
mod workshop;
mod workshop_probe;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    fs,
    path::Path,
    time::Instant,
};
use v30::{Rules, Saver, Survival, Target};
use wave::{Skip, Stat};
const NEVER: u64 = u64::MAX;
const MODEL: &str = "experimental-event-v2";
#[derive(Clone, Copy, Debug)]
struct Scenario {
    wave_ticks: u64,
    spawn_gap: u64,
    shot_gap: u64,
    contact_delay: u64,
    attack_gap: u64,
    boss_every: u64,
    capacity: usize,
    health: f64,
    regen: f64,
    package: f64,
    package_p: f64,
    shock_p: f64,
    shock_cap: u32,
    scatter_cl_amp: f32,
    hskip: f64,
    askip: f64,
    seed: u64,
    rules: Rules,
    spatial: Option<spatial::Config>,
    progression: Option<progression::Config>,
    els_clock: Option<els::Config>,
    els_source_f32_tier: i32,
    accounting: bool,
    projectile_frames: Option<projectiles::Config>,
    lss_sequential_targets: bool,
    lss_group_armor: bool,
    lss_residual_cl: bool,
    lss_group_smite: bool,
    smite_perks: Option<v30::SmitePerks>,
    protector_preselected: bool,
    lifetime_diagnostics: bool,
    dw_source_amplifier: bool,
    dw_scene_units: f64,
    dw_scene_physics_ticks: u64,
    // Experimental fixed-grid phase; None preserves the historical continuous-contact proxy.
    dw_scene_contact_phase_ticks: Option<u64>,
    dw_target_multiplier: bool,
    source_hit_multiplier: Option<hit_multiplier::Config>,
    source_cl_contact: Option<source_cl::Config>,
    source_shared_damage_basis: bool,
    source_uw_power: Option<source_power::Config>,
    source_target_range: Option<source_targeting::Range>,
    source_enemy_pool_order: bool,
    source_pool_physics_ticks: u64,
    source_spawn_frames: bool,
    source_contact_audit: bool,
    projectile_ledger: bool,
    source_rend_report: bool,
    shockwave: Option<shockwave::Config>,
    source_sentry_phase: bool,
    source_orb_physics_ticks: u64,
    source_bh_perk_wave: usize,
    source_bh_perk_ticks: u64,
    source_bh_hit: Option<source_bh::Config>,
    death_ray: Option<death_ray::Config>,
    source_attack_cache: bool,
    firing_clock: Option<firing::Config>,
    effects: Option<effects::Config>,
    drop_mines: Option<drop_mines::Config>,
    recovery_clock: Option<recovery::Config>,
    uw: Option<uw::Config>,
    chrono_loop: Option<chrono_loop::Config>,
    ordnance: Option<ordnance::Config>,
    economy: Option<economy::Config>,
    support: Option<support::Config>,
    control: Option<control::Config>,
    workshop: Option<workshop::Config>,
    wall: Option<wall::Config>,
    fleet: Option<fleet::Config>,
    dome_skip_bonus: bool,
    dome_schedule: v30::DomeSchedule,
    protector_spacing: usize,
    unique: Option<unique::Config>,
    extra: Option<extra::Config>,
    berserker: Option<berserker::Config>,
    super_tower: Option<super_tower::Config>,
    targeting: Option<targeting::Config>,
    active_cards: Option<active_cards::Config>,
    // Explicit author-qualified drain pipeline; absent config retains the legacy guard.
    vampire_drain_source_policy: bool,
    // Author-qualified 100% clear only; absent/false preserves legacy behavior.
    second_wind_blast: bool,
    // Explicit author-qualified radial ES displacement; zero retains legacy behavior.
    energy_shield_repel: f64,
    // Diagnostics only; absent/false leaves gameplay and JSON unchanged.
    survival_trace: bool,
}
impl Scenario {
    fn load(p: &str) -> Result<Self, String> {
        let text = fs::read_to_string(p).map_err(|e| e.to_string())?;
        let mut m = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| format!("invalid config line {}", i + 1))?;
            if m.insert(k.trim(), v.trim()).is_some() {
                return Err("duplicate configuration key".into());
            }
        }
        macro_rules! take {
            ($key:ident,$ty:ty) => {
                m.remove(stringify!($key))
                    .ok_or_else(|| format!("missing {}", stringify!($key)))?
                    .parse::<$ty>()
                    .map_err(|_| format!("invalid {}", stringify!($key)))?
            };
        }
        macro_rules! optional {
            ($key:ident,$ty:ty,$default:expr) => {
                match m.remove(stringify!($key)) {
                    Some(v) => v
                        .parse::<$ty>()
                        .map_err(|_| format!("invalid {}", stringify!($key)))?,
                    None => $default,
                }
            };
        }
        if m.contains_key("source_1330_ilm_prefab_trigger")
            && (m.get("spatial_enabled") != Some(&"true")
                || m.get("spawn_cloud_enabled") != Some(&"true")
                || m.get("inner_land_mines_enabled") != Some(&"true")
                || m.get("spawn_cloud_units_per_world")
                    .and_then(|n| n.parse::<f64>().ok())
                    != Some(35.3232761925508))
        {
            return Err(
                "ordinary ILM prefab trigger requires the bound W260 diagnostic geometry".into(),
            );
        }
        let rules = Rules {
            armor: optional!(armor, u32, 0),
            chain_thunder: optional!(chain_thunder, u32, 0),
            projectile: take!(projectile, f64),
            dimension_core_p: optional!(dimension_core_p, f64, 0.),
            melee_growth: optional!(melee_growth, bool, true),
            thorns: optional!(thorns, f64, 0.),
            boss_thorns_factor: optional!(boss_thorns_factor, f64, 0.5),
            max_recovery: optional!(max_recovery, f64, 1.),
            dome_block: optional!(dome_block, f64, 0.),
            dome_amp: optional!(dome_amp, f64, 0.),
            dome_cd: optional!(dome_cd, u64, 0),
            dome_health_damage_reset: optional!(dome_health_damage_reset_enabled, bool, false),
            preservation: optional!(preservation, u32, 0),
            dd: optional!(dd, f64, 0.),
            shield_charges: optional!(shield_charges, u32, 0),
            shield_ticks: optional!(shield_ticks, u64, 0),
            shield_lethal_only: optional!(shield_lethal_only, bool, false),
            shield_lock_ticks: optional!(shield_lock_ticks, u64, 0),
            second_wind_ticks: optional!(second_wind_ticks, u64, 0),
        };
        let mut s = Self {
            wave_ticks: take!(wave_ticks, u64),
            spawn_gap: take!(spawn_gap, u64),
            shot_gap: take!(shot_gap, u64),
            contact_delay: take!(contact_delay, u64),
            attack_gap: take!(attack_gap, u64),
            boss_every: take!(boss_every, u64),
            capacity: take!(capacity, usize),
            health: take!(health, f64),
            regen: take!(regen, f64),
            package: take!(package, f64),
            package_p: take!(package_p, f64),
            shock_p: take!(shock_p, f64),
            shock_cap: take!(shock_cap, u32),
            scatter_cl_amp: optional!(scatter_cl_amp, f32, 0.),
            hskip: take!(hskip, f64),
            askip: take!(askip, f64),
            seed: take!(seed, u64),
            rules,
            spatial: spatial::Config::take(&mut m)?,
            progression: progression::Config::take(&mut m)?,
            els_clock: els::Config::take(&mut m)?,
            els_source_f32_tier: optional!(els_source_f32_tier, i32, 0),
            accounting: optional!(accounting_enabled, bool, false),
            projectile_frames: projectiles::Config::take(&mut m)?,
            lss_sequential_targets: optional!(lss_sequential_targets, bool, false),
            lss_group_armor: optional!(lss_group_armor, bool, false),
            lss_residual_cl: optional!(lss_residual_cl, bool, false),
            lss_group_smite: optional!(lss_group_smite, bool, false),
            protector_preselected: optional!(protector_preselected, bool, false),
            lifetime_diagnostics: optional!(lifetime_diagnostics, bool, false),
            dw_source_amplifier: optional!(dw_source_amplifier, bool, false),
            dw_scene_units: optional!(dw_scene_units, f64, 0.),
            dw_scene_physics_ticks: optional!(dw_scene_physics_ticks, u64, 6),
            dw_scene_contact_phase_ticks: m
                .remove("dw_scene_contact_phase_ticks")
                .map(str::parse::<u64>)
                .transpose()
                .map_err(|_| "invalid DW contact physics phase")?,
            dw_target_multiplier: optional!(dw_target_multiplier, bool, false),
            source_hit_multiplier: hit_multiplier::Config::take(&mut m)?,
            source_cl_contact: if optional!(source_cl_contact_enabled, bool, false) {
                Some(source_cl::Config {
                    thunder_cap: take!(source_cl_thunder_cap, f32),
                })
            } else {
                None
            },
            source_shared_damage_basis: optional!(source_shared_damage_basis, bool, false),
            source_uw_power: source_power::Config::take(&mut m)?,
            source_target_range: source_targeting::Range::take(&mut m)?,
            source_enemy_pool_order: optional!(source_enemy_pool_order, bool, false),
            source_pool_physics_ticks: optional!(source_pool_physics_ticks, u64, 0),
            source_spawn_frames: optional!(source_spawn_frames, bool, false),
            shockwave: shockwave::Config::take(&mut m)?,
            projectile_ledger: optional!(projectile_ledger_enabled, bool, false),
            source_rend_report: optional!(source_rend_report, bool, false),
            source_contact_audit: optional!(source_contact_audit, bool, false),
            source_sentry_phase: optional!(source_sentry_phase, bool, false),
            source_orb_physics_ticks: optional!(source_orb_physics_ticks, u64, 0),
            source_bh_perk_wave: optional!(source_bh_perk_wave, usize, 0),
            source_bh_perk_ticks: optional!(source_bh_perk_ticks, u64, 0),
            source_bh_hit: source_bh::Config::take(&mut m)?,
            death_ray: death_ray::Config::take(&mut m)?,
            source_attack_cache: optional!(source_attack_cache, bool, false),
            smite_perks: if optional!(smite_perks_enabled, bool, false) {
                Some(v30::SmitePerks {
                    wave40: take!(smite_perk40_wave, usize),
                    wave42: take!(smite_perk42_wave, usize),
                    wave48: take!(smite_perk48_wave, usize),
                    tradeoff_bonus: take!(smite_tradeoff_bonus, f32),
                })
            } else {
                None
            },
            firing_clock: firing::Config::take(&mut m)?,
            effects: effects::Config::take(&mut m)?,
            drop_mines: drop_mines::Config::take(&mut m)?,
            recovery_clock: recovery::Config::take(&mut m)?,
            uw: uw::Config::take(&mut m)?,
            chrono_loop: chrono_loop::Config::take(&mut m)?,
            ordnance: ordnance::Config::take(&mut m)?,
            economy: economy::Config::take(&mut m)?,
            support: support::Config::take(&mut m)?,
            control: control::Config::take(&mut m)?,
            workshop: workshop::Config::take(&mut m)?,
            wall: wall::Config::take(&mut m)?,
            fleet: fleet::Config::take(&mut m)?,
            dome_skip_bonus: optional!(dome_skip_bonus_enabled, bool, false),
            dome_schedule: v30::DomeSchedule {
                unlock: optional!(source_dome_unlock_wave, usize, 0),
                change: optional!(source_dome_cooldown_wave, usize, 0),
                cooldown: optional!(source_dome_cooldown_ticks, u64, 0),
            },
            protector_spacing: optional!(source_protector_spacing_waves, usize, 0),
            unique: unique::Config::take(&mut m)?,
            extra: extra::Config::take(&mut m)?,
            berserker: berserker::Config::take(&mut m)?,
            super_tower: super_tower::Config::take(&mut m)?,
            targeting: targeting::Config::take(&mut m)?,
            active_cards: active_cards::Config::take(&mut m)?,
            second_wind_blast: optional!(second_wind_blast_enabled, bool, false),
            energy_shield_repel: optional!(energy_shield_repel_fraction, f64, 0.),
            survival_trace: optional!(survival_trace_enabled, bool, false),
            vampire_drain_source_policy: optional!(
                vampire_drain_source_policy_enabled,
                bool,
                false
            ),
        };
        if !m.is_empty() {
            return Err("unknown scenario field".into());
        }
        s.validate()?;
        if s.projectile_frames
            .is_some_and(|p| p.policy == projectiles::ContactPolicy::ReachTrial)
        {
            // Diagnostic for inputs from composeGeometryStats only. Remove
            // its projection factor once at parse time, never per frame or
            // during validation. Keep collision sizes and OA rings intact.
            let g = s.spatial.as_mut().ok_or("missing reach trial geometry")?;
            for ring in &mut g.rings {
                ring.radius /= 1.166;
            }
            g.validate()?;
        }
        Ok(s)
    }
    fn validate(&self) -> Result<(), String> {
        self.rules.validate()?;
        self.dome_schedule.validate(self.rules)?;
        if self.protector_spacing > 10000
            || (self.protector_spacing > 0
                && (!self.protector_preselected || self.progression.is_none()))
        {
            return Err("protector spacing requires preselected progression".into());
        }
        if let Some(c) = self.source_uw_power {
            c.validate()?;
            if !c.dw_active
                || self.source_cl_contact.is_none()
                || self.economy.and_then(|e| e.death).is_none()
                || self
                    .super_tower
                    .is_some_and(|s| s.factors.cl_extra != 1. && s.factors.uw != s.factors.cl_extra)
                || self.projectile_frames.is_none()
                || self.wall.is_some_and(|w| w.tournament)
            {
                return Err(
                    "integrated UW power requires explicit source LSS and DW context".into(),
                );
            }
        }
        if let Some(c) = self.source_cl_contact {
            c.validate()?;
            if self.spatial.is_none()
                || self.projectile_frames.is_none_or(|p| !p.lss)
                || !self.lss_sequential_targets
                || !self.lss_group_armor
                || !self.lss_residual_cl
                || !self.lss_group_smite
                || self.rules.dimension_core_p != 0.
                    && self.rules.dimension_core_p != f64::from(0.6_f32)
                || self.rules.dimension_core_p == 0. && self.shock_cap > 1
                || self.rules.dimension_core_p > 0. && !(1..=1000).contains(&self.shock_cap)
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament)
                || self.control.is_some_and(|c| c.echo != 1.)
            {
                return Err("source CL requires ordinary LSS farm residual contacts, exact DC probability or disabled DC, and integer Echo budgets".into());
            }
        }
        if let Some(c) = self.source_hit_multiplier {
            c.validate()?;
            if self.spatial.is_none()
                || self.uw.is_none()
                || self.projectile_frames.is_none()
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament)
            {
                return Err(
                    "source hit experiment requires ordinary spatial farm projectile context"
                        .into(),
                );
            }
        }
        if !self.dw_scene_units.is_finite()
            || self.dw_scene_units < 0.
            || self.dw_scene_physics_ticks == 0
            || self.dw_scene_physics_ticks > 1000
            || ((self.dw_scene_units > 0. || self.dw_target_multiplier)
                && (self.spatial.is_none()
                    || !self.dw_source_amplifier
                    || self.economy.and_then(|c| c.death).is_none()))
        {
            return Err("invalid DW source experiment".into());
        }
        if self.dw_scene_contact_phase_ticks.is_some_and(|phase| {
            self.dw_scene_units <= 0.
                || phase >= self.dw_scene_physics_ticks
                || self.spatial.is_none_or(|g| g.step != 1)
        }) {
            return Err(
                "DW contact grid requires source scene geometry, valid phase, one-tick motion"
                    .into(),
            );
        }
        if self.dw_scene_units > 0.
            && self
                .economy
                .and_then(|e| e.death)
                .and_then(|d| {
                    economy::dw_scene_radius(
                        d.wall_radius,
                        self.dw_scene_units,
                        self.dw_scene_physics_ticks,
                        0,
                    )
                })
                .is_none()
        {
            return Err("invalid DW scene extent".into());
        }
        if self.dw_source_amplifier && self.economy.and_then(|c| c.death).is_none() {
            return Err("source DW amplifier requires Death Wave".into());
        }
        if let Some(p) = self.smite_perks {
            p.validate()?;
            if !self.lss_group_smite {
                return Err("Smite perk schedule requires group Smite".into());
            }
        }
        if (self.lss_residual_cl && (!self.lss_group_armor || !self.lss_sequential_targets))
            || (self.lss_group_smite && !self.lss_residual_cl)
        {
            return Err("invalid LSS residual dependency".into());
        }
        if let Some(r) = self.source_target_range {
            r.thresholds()?;
        }
        if (self.source_target_range.is_some()
            || self.source_enemy_pool_order
            || self.source_attack_cache)
            && (!self.projectile_frames.is_some_and(|p| p.source_grouped)
                || self.spatial.is_none()
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament))
        {
            return Err("source targeting/cache requires ordinary farm source LSS".into());
        }
        if self.source_spawn_frames
            && (!self
                .firing_clock
                .is_some_and(|f| f.source_clock && f.ticks_per_second == 300)
                || !self.progression.is_some_and(|p| p.spawn_ticks == 7800)
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament))
        {
            return Err(
                "source spawn frames require ordinary typed 26s farm and source 300Hz firing clock"
                    .into(),
            );
        }
        if let Some(p) = self.projectile_frames {
            if p.policy.cyclic() && !self.source_enemy_pool_order {
                return Err("cyclic LSS requires source pool order".into());
            }
            if p.policy == projectiles::ContactPolicy::ReachTrial
                && (!self.source_contact_audit
                    || !self.source_sentry_phase
                    || self.spatial.is_none_or(|g| {
                        g.rings
                            .iter()
                            .any(|ring| ring.count == 0 || ring.radius <= 0.)
                    }))
            {
                return Err(
                    "reach trial requires contact audit, Sentry phase and both orb rings".into(),
                );
            }
        }
        if let Some(d) = self.death_ray {
            d.validate()?;
            if let Some(f) = self.firing_clock {
                let gap = f.frame_ticks_for(1)?.max(f.frame_ticks_for(usize::MAX)?);
                if d.duration < gap || d.period - d.duration < gap {
                    return Err("Death Ray requires a full sample frame in both phases".into());
                }
            }
            if !self.source_contact_audit
                || self.spatial.is_none()
                || self.source_target_range.is_none()
                || self
                    .firing_clock
                    .is_none_or(|f| !f.source_clock || f.ticks_per_second != 300)
            {
                return Err("Death Ray trial requires 300 Hz source clock, range, spatial and contact audit".into());
            }
        }
        if let Some(ps) = self.ordnance.and_then(|c| c.swamp) {
            if ps.rule.is_some_and(ordnance::SwampRule::product)
                && self.ordnance.unwrap().ps_rend_fraction > 0.
                && self.workshop.is_none_or(|w| w.source_rend.is_none())
            {
                return Err("Swamp Rend product requires live source workshop terms".into());
            }
            if ps.rule == Some(ordnance::SwampRule::Frame)
                && (self
                    .firing_clock
                    .is_none_or(|f| !f.source_clock || f.ticks_per_second != 300)
                    || ps.pulse != 300
                    || ps.ramp != 1.5)
            {
                return Err(
                    "Swamp update trial requires source frames, 300 Hz and standard poison".into(),
                );
            }
        }
        if self.source_rend_report
            && (!self.projectile_ledger
                || self.effects.is_none_or(|e| e.source_rend.is_none())
                || self.unique.is_some_and(|u| u.penalty_chance > 0.))
        {
            return Err(
                "Rend report requires grouped source Rend ledger without Death Penalty".into(),
            );
        }
        if self.projectile_ledger
            && (!self.accounting || !self.projectile_frames.is_some_and(|p| p.source_grouped))
        {
            return Err("projectile ledger requires grouped frames and accounting".into());
        }
        if let Some(c) = self.shockwave {
            let g = self.spatial.ok_or("shockwave requires spatial combat")?;
            c.validate(g.spawn_radius)?;
            if g.step != 1
                || self.firing_clock.is_none_or(|f| f.ticks_per_second != 300)
                || (c.duration > 0 && self.source_hit_multiplier.is_none())
            {
                return Err("shockwave requires one-tick motion at 300 Hz and ACP requires the shared hit path".into());
            }
        }
        if self.source_contact_audit
            && (!self.accounting
                || self.source_target_range.is_none()
                || !self.firing_clock.is_some_and(|c| c.source_clock))
        {
            return Err(
                "contact audit requires accounting, source target range and source firing clock"
                    .into(),
            );
        }
        if self.source_sentry_phase
            && (!self.firing_clock.is_some_and(|f| f.source_clock)
                || !self.spatial.is_some_and(|g| {
                    g.step == 1 && g.orb_extensions.is_some_and(|e| e.sentry_flight.is_some())
                }))
        {
            return Err(
                "source sentry phase requires source frame clock and sampled Sentry flight".into(),
            );
        }
        if self.source_orb_physics_ticks > 0
            && (!self.source_sentry_phase
                || self.source_orb_physics_ticks > 300
                || self
                    .spatial
                    .and_then(|g| g.orb_extensions)
                    .and_then(|e| e.sentry_flight)
                    .is_none_or(|f| f.physics_ticks != self.source_orb_physics_ticks))
        {
            return Err("source orb collision grid must match Sentry physics grid".into());
        }
        if let Some(c) = self.source_bh_hit {
            c.validate()?;
            if !self
                .firing_clock
                .is_some_and(|f| f.source_clock && f.ticks_per_second == 300)
                || !self
                    .uw
                    .is_some_and(|u| u.bh_fraction > 0. && u.bh_pulse == 300 && u.consume == 0.)
                || !self
                    .spatial
                    .is_some_and(|g| g.step == 1 && g.hole.count > 0)
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament)
                || c.clock == source_bh::Clock::PoolSlot && !self.source_enemy_pool_order
            {
                return Err("source BH clock requires ordinary source firing, spatial BH, 1s lab pulse and no Consume; slot mode requires FIFO".into());
            }
        }
        if self.source_pool_physics_ticks > 0
            && (!self.source_enemy_pool_order
                || !self.firing_clock.is_some_and(|c| c.source_clock)
                || self.source_pool_physics_ticks > 300)
        {
            return Err("deferred source pool requires FIFO and source frame clock".into());
        }
        if self.source_attack_cache && !self.firing_clock.is_some_and(|c| c.source_clock) {
            return Err("source attack cache requires source firing clock".into());
        }
        if self.firing_clock.is_some_and(|f| f.source_clock)
            && !self.projectile_frames.is_some_and(|p| p.lss)
        {
            return Err("source firing clock requires LSS".into());
        }
        if self.projectile_frames.is_some_and(|p| p.source_grouped)
            && (!self.lss_sequential_targets
                || !self.lss_group_armor
                || self.wall.is_some_and(|w| w.tournament)
                || self.fleet.is_some())
        {
            return Err("source LSS plan requires ordinary sequential farm grouped armor".into());
        }
        if (self.lss_sequential_targets || self.lss_group_armor)
            && !self.projectile_frames.is_some_and(|p| p.lss)
        {
            return Err("source LSS options require LSS frames".into());
        }
        if !self.scatter_cl_amp.is_finite() || !(0.0..=10000.).contains(&self.scatter_cl_amp) {
            return Err("invalid Scatter CL lab benefit".into());
        }
        if !self.energy_shield_repel.is_finite() || !(0. ..=0.5).contains(&self.energy_shield_repel)
        {
            return Err("invalid Energy Shield Repel fraction".into());
        }
        if self.energy_shield_repel > 0.
            && (self.rules.shield_charges == 0 || self.spatial.is_none_or(|g| g.step != 1))
        {
            return Err(
                "Energy Shield Repel requires Energy Shield and step-one spatial geometry".into(),
            );
        }
        if self.second_wind_blast && self.rules.second_wind_ticks == 0 {
            return Err("Second Wind Blast requires enabled Second Wind".into());
        }
        if self.vampire_drain_source_policy && self.spatial.and_then(|g| g.elite).is_none() {
            return Err("vampire drain source policy requires elite rules".into());
        }
        if let Some(c) = self.active_cards {
            c.validate()?;
        }
        if let Some(c) = self.super_tower {
            c.validate()?;
        }
        if let Some(c) = self.berserker {
            c.validate()?;
            if self.wall.is_some_and(|w| w.tournament) {
                return Err("farm-only Berserker rejects tournament Wall policy".into());
            }
        }
        if let Some(c) = self.els_clock {
            c.validate()?;
        }
        if self.els_source_f32_tier < 0
            || (self.els_source_f32_tier > 0
                && (self.els_clock.is_some() || self.wall.is_some_and(|w| w.tournament)))
        {
            return Err("source ELS is fresh-farm effective-profile only; rejects fixed clock and tournament wall".into());
        }
        if self.workshop.is_some_and(|w| w.source_pool.is_some()) && self.els_source_f32_tier <= 0 {
            return Err("source workshop batch requires source ELS profile mode".into());
        }
        if let Some((tier, _)) = self.progression.and_then(|p| p.policy.source_context()) {
            if self.wall.is_some_and(|w| w.tournament)
                || (self.els_source_f32_tier > 0 && tier != self.els_source_f32_tier)
            {
                return Err("source RNG diagnostic requires consistent fresh-farm tier".into());
            }
        }
        if let Some(c) = self.extra {
            c.validate()?;
            if c.gs > 0. && self.economy.is_none() {
                return Err("Gilded Sniper requires economy".into());
            }
            if (c.attack.is_some()
                || c.scout.is_some()
                || c.summon.is_some()
                || c.tactical.is_some())
                && self.spatial.is_none_or(|g| g.step != 1)
            {
                return Err("remaining spatial effects require step-one geometry".into());
            }
            if c.tactical.is_some() && self.ordnance.and_then(|o| o.missiles).is_none() {
                return Err("Tactical Barrage requires Smart Missiles".into());
            }
            if c.summon.is_some() && self.workshop.is_none() {
                return Err("Summon requires cash ledger".into());
            }
        }

        if let Some(c) = self.unique {
            c.validate()?;
            if c.funding_policy.is_some() && self.workshop.is_none() {
                return Err("Project Funding requires in-run workshop cash".into());
            }
            if c.collapse {
                let g = self.spatial.ok_or("Primordial Collapse requires spatial")?;
                if self.uw.is_none() || !(1..=2).contains(&g.hole.count) {
                    return Err(
                        "Primordial Collapse requires dynamic UW and one or two base holes".into(),
                    );
                }
            }
        }

        if self.dome_skip_bonus && (self.rules.dome_cd == 0 || self.progression.is_none()) {
            return Err("Dome skip bonus requires enabled Dome and logical progression".into());
        }
        if let Some(c) = self.fleet {
            c.validate()?;
            if self.spatial.is_none_or(|g| g.step != 1) {
                return Err("fleet requires step-one spatial config".into());
            }
        }
        if let Some(w) = self.wall {
            w.validate()?;
            let g = self.spatial.ok_or("wall requires spatial config")?;
            if g.step != 1 || w.radius <= g.contact_radius || w.radius >= g.spawn_radius {
                return Err("wall radius/timebase invalid".into());
            }
            wall::State::new(w, self.health)?;
        }
        if let Some(c) = self.workshop {
            c.validate()?;
            if c.source_els.is_some() && (self.hskip != 0. || self.askip != 0.) {
                return Err("workshop ELS requires zero scenario skip rates".into());
            }
            if self.economy.is_none() {
                return Err("in-run workshop requires economy".into());
            }
            if let Some(t) = c.source_rend {
                let mut fx = self
                    .effects
                    .ok_or("source Rend requires projectile effects")?;
                if fx.rend_chance != 0. || fx.rend_step != 0. {
                    return Err("source Rend must own the chance and increment inputs".into());
                }
                let a = c.rows[workshop::REND_CHANCE].unwrap();
                let b = c.rows[workshop::REND_INCREMENT].unwrap();
                for r in [
                    t.calculate(a.start, b.start)?,
                    t.calculate(a.free_cap, b.free_cap)?,
                ] {
                    fx.rend_chance = r.chance;
                    fx.rend_step = r.increment;
                    fx.validate()?;
                }
            }
            if c.rows[workshop::SPEED].is_some() && self.firing_clock.is_none() {
                return Err("Attack Speed upgrades require firing clock".into());
            }
        }
        if let Some(c) = self.control {
            c.validate()?;
            if self.uw.is_none() {
                return Err("control bots require dynamic UW clock".into());
            }
            if self
                .firing_clock
                .is_some_and(|f| f.ticks_per_second != c.tps)
            {
                return Err("control timebase mismatch".into());
            }
            if c.bounty.is_some() && self.economy.is_none() {
                return Err("Bounty requires economy".into());
            }
            if c.echo > 1.
                && (!self
                    .support
                    .is_some_and(|s| s.amplify.is_some() && s.maximum_power <= 2.25)
                    || !self.projectile_frames.is_some_and(|p| p.lss))
            {
                return Err("Echo requires Amplify, bounded Maximum Power, and LSS frames".into());
            }
        }
        if let Some(c) = self.support {
            c.validate()?;
            if self.uw.is_none() {
                return Err("support requires dynamic UW clock".into());
            }
            if c.golden.is_some() && self.economy.is_none() {
                return Err("Golden Bot requires economy ledger".into());
            }
        }
        if let Some(e) = self.economy {
            e.validate()?;
            if e.old_initial_wave_reward && self.progression.is_some_and(|p|p.sprint_until!=0 || p.skip!=0. || p.double!=0.) {
                return Err("old initial wave reward requires neutral no-sprint no-skip progression".into());
            }
            if self.uw.is_none() {
                return Err("economy requires dynamic UW clock".into());
            }
        }
        if let Some(o) = self.ordnance {
            o.validate()?;
            if o.spotlight_missiles.is_some() && self.uw.is_none_or(|u| u.sl_count == 0) {
                return Err("Spotlight missiles require an active Spotlight".into());
            }
            if self.uw.is_none() {
                return Err("ordnance requires dynamic UW clock".into());
            }
        }
        if let Some(u) = self.uw {
            u.validate(self.spatial.ok_or("UW clock requires spatial config")?)?;
        }
        if self.source_bh_perk_wave != 0 || self.source_bh_perk_ticks != 0 {
            let u = self.uw.ok_or("BH perk requires dynamic UW clock")?;
            let mut g = self.spatial.ok_or("BH perk requires spatial config")?;
            if !(1..=10000).contains(&self.source_bh_perk_wave)
                || self.source_bh_perk_ticks == 0
                || g.hole.count == 0
                || g.hole.cooldown == 0
                || g.hole.duration == 0
            {
                return Err("invalid BH perk schedule".into());
            }
            g.hole.duration = g
                .hole
                .duration
                .checked_add(self.source_bh_perk_ticks)
                .filter(|v| *v <= 100_000_000)
                .ok_or("BH perk duration overflow")?;
            u.validate(g)?;
        }
        if let Some(c) = self.chrono_loop {
            if self.uw.is_none() {
                return Err("Chrono Loop requires dynamic UW clock".into());
            }
            c.validate(self.spatial.ok_or("Chrono Loop requires spatial config")?)?;
        }
        if let Some(r) = self.recovery_clock {
            r.validate()?;
        }
        if let Some(c) = self.drop_mines {
            c.validate()?;
            if self.spatial.is_none_or(|g| g.step != 1)
                || !self.accounting
                || self.fleet.is_some()
                || self.wall.is_some_and(|w| w.tournament)
            {
                return Err("ordinary mines require farm step-one spatial accounting".into());
            }
        }
        if let Some(e) = self.effects {
            e.validate()?;
            if self.projectile_frames.is_none() {
                return Err("projectile effects require projectile frames".into());
            }
            if let Some(source) = e.source_rend {
                if source.non_lss_unlock15.is_some()
                    && self.projectile_frames.is_none_or(|p| p.lss || p.shots != 1 || p.source_grouped)
                {
                    return Err("source non-LSS Rend requires single non-grouped projectile frames".into());
                }
                if source.lss_unlock15.is_some()
                    && (self.projectile_frames.is_none_or(|p| !p.lss)
                        || !self.lss_sequential_targets || !self.lss_group_armor || !self.lss_residual_cl)
                {
                    return Err("source LSS Rend requires sequential grouped armor/residual frames".into());
                }
                if self.projectile_frames.is_some_and(|p| p.lss) && !self.lss_residual_cl {
                    return Err(
                        "source grouped Rend requires sequential LSS armor/residual budgets".into(),
                    );
                }
                if self.control.is_some_and(|c| c.echo != 1.) {
                    return Err("source Rend contact excludes fractional Echo hit budgets".into());
                }
                if source.gate_proxy
                    && (self.uw.is_none()
                        || self.wall.is_some_and(|w| w.tournament)
                        || self.fleet.is_some())
                {
                    return Err(
                        "standard Rend geometry proxy requires ordinary farm UW context".into(),
                    );
                }
            }
            if e.rb_hold_seconds > 0 && self.firing_clock.is_none() {
                return Err("Restorative Bonus requires firing clock".into());
            }
        }
        if let Some(f) = self.firing_clock {
            f.validate(self.shot_gap)?;
            let p = self
                .projectile_frames
                .ok_or("firing clock requires projectile frames")?;
            if p.shots != 1 {
                return Err("firing clock requires neutral shots_per_frame=1".into());
            }
        }
        if let Some(p) = self.projectile_frames {
            p.validate()?;
            if self.spatial.is_none() {
                return Err("projectile frames require spatial config".into());
            }
        }
        if let Some(p) = self.progression {
            p.validate(self.wave_ticks)?;
        }
        if let Some(g) = self.spatial {
            g.validate()?;
            if self
                .firing_clock
                .is_some_and(|f| f.source_speed_after.is_some())
                && g.step != 1
            {
                return Err("source frame schedule requires step-one spatial sampling".into());
            }
            if self.shot_gap % g.step != 0 {
                return Err("spatial shots must align to motion step".into());
            }
        }
        if !(self.health * self.rules.max_recovery).is_finite() {
            return Err("recovery cap overflow".into());
        }
        if [
            self.wave_ticks,
            self.spawn_gap,
            self.shot_gap,
            self.contact_delay,
            self.attack_gap,
        ]
        .iter()
        .any(|x| *x == 0 || *x > 1_000_000)
            || self.capacity == 0
            || self.capacity > 4096
            || self.shock_cap > 1000
        {
            return Err("interval/capacity out of range".into());
        }
        if [
            self.health,
            self.regen,
            self.package,
            self.package_p,
            self.shock_p,
            self.hskip,
            self.askip,
        ]
        .iter()
        .any(|x| !x.is_finite() || *x < 0.0)
            || self.health <= 0.0
            || [self.package_p, self.shock_p, self.hskip, self.askip]
                .iter()
                .any(|x| *x > 1.0)
        {
            return Err("invalid health, recovery or probability".into());
        }
        Ok(())
    }
}
// Three independent RNG streams keep recovery randomness independent of CL/shock draws.
#[derive(Clone, Copy)]
struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        ((z >> 11) as f64) * (1.0 / 9007199254740992.0)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}
#[derive(Clone, Debug)]
struct Enemy {
    target: Target,
    damage: f64,
    next_attack: u64,
    body: Option<spatial::Body>,
    typed: Option<roster::Spawn>,
    scatter_generation: u8,
    next_drain: u64,
    nmp: f64,
    rend: f64,
    bh_tagged: bool,
    poison: ordnance::Poison,
    missile_hits: u64,
    reward: economy::Reward,
    shockwave: shockwave::Target,
    mine_stunned_until: u64,
    control: control::Enemy,
    wall_thorn_hits: u64,
    fleet: fleet::Enemy,
}
impl Enemy {
    fn stunned_until(&self) -> u64 {
        self.poison
            .stunned_until
            .max(self.mine_stunned_until)
            .max(self.control.thunder_until)
    }
    fn motion(&self, g: spatial::Config) -> spatial::Kinematics {
        let mut motion = self
            .typed
            .map_or_else(|| g.legacy_motion(self.target.boss), |r| r.motion());
        motion.speed *= 1. - self.nmp;
        let buff = self.fleet.buff_speed.max(1.);
        motion.speed *= buff;
        motion.mass *= buff;
        if let Some(b) = self.body {
            motion.speed *= self.control.slow(b.last_tick);
        }
        if self.poison.poisoned() {
            motion.speed *= 0.75;
        }
        if self
            .body
            .is_some_and(|b| b.last_tick < self.stunned_until())
        {
            motion.speed = 0.;
        }
        motion
    }
    fn motion_for(&self, g: spatial::Config, uw: Option<uw::Config>) -> spatial::Kinematics {
        let mut k = self.motion(g);
        if let Some(c) = uw {
            if matches!(
                self.kind(),
                Some(roster::Kind::Vampire | roster::Kind::Scatter | roster::Kind::ScatterChild)
            ) {
                k.bh_immune = true;
            }
            if c.disable_ranged {
                k.allow_held_attack = false;
            }
        }
        k
    }
    fn kind(&self) -> Option<roster::Kind> {
        self.typed.map(|r| r.kind)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// A requested observation boundary; never a death prediction.
    Observation,
    Horizon,
    Dead,
    Capacity,
}
impl End {
    fn label(self) -> &'static str {
        match self {
            Self::Observation => "OBSERVATION_LIMIT",
            Self::Horizon => "HORIZON",
            Self::Dead => "DEAD",
            Self::Capacity => "CAPACITY_LIMIT",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LifetimeDiagnostics {
    unique_cl: u64,
    dead_count: u64,
    dead_ticks: u128,
    live_ticks: u128,
    population_ticks: u128,
    peak_at_pulse: usize,
    pulses: u64,
    empty_pulses: u64,
    pulse_live: u64,
    pulse_new: u64,
    // Counts and summed lifetimes by last-hit Source discriminant.
    source_kills: [u64; attribution::Source::ALL.len()],
    source_ticks: [u128; attribution::Source::ALL.len()],
    // <=0.25, <=0.5, <=1, <=2, <=4, <=8, >8 game seconds at 300 ticks/sec.
    age_bins: [u64; 7],
}
impl LifetimeDiagnostics {
    fn record_cl(&mut self, r: &mut economy::Reward) {
        if !r.cl_seen {
            r.cl_seen = true;
            self.unique_cl += 1;
        }
    }
    fn death(&mut self, age: u64, source: attribution::Source) {
        self.dead_count += 1;
        self.dead_ticks += u128::from(age);
        self.source_kills[source as usize] += 1;
        self.source_ticks[source as usize] += u128::from(age);
        let bin = [75, 150, 300, 600, 1200, 2400]
            .iter()
            .position(|&x| age <= x)
            .unwrap_or(6);
        self.age_bins[bin] += 1;
    }
    fn pulse(&mut self, live: usize, unique: u64) {
        self.pulses += 1;
        self.empty_pulses += u64::from(live == 0);
        self.pulse_live += live as u64;
        self.pulse_new += unique;
        self.peak_at_pulse = self.peak_at_pulse.max(live);
    }
    fn json(&self, dropped_mines: bool, death_ray: bool) -> String {
        format!(
            r#"{{"cl_unique_enemies":{},"dead_count":{},"dead_lifetime_ticks":{},"live_age_ticks":{},"population_ticks":{},"dw_callbacks":{},"dw_empty_callbacks":{},"dw_live_sum":{},"dw_new_sum":{},"dw_max_live":{},"source_kills":{:?},"source_lifetime_ticks":{:?},"age_bins":{:?}}}"#,
            self.unique_cl,
            self.dead_count,
            self.dead_ticks,
            self.live_ticks,
            self.population_ticks,
            self.pulses,
            self.empty_pulses,
            self.pulse_live,
            self.pulse_new,
            self.peak_at_pulse,
            &self.source_kills[..if death_ray {
                attribution::Source::ALL.len()
            } else if dropped_mines {
                18
            } else {
                17
            }],
            &self.source_ticks[..if death_ray {
                attribution::Source::ALL.len()
            } else if dropped_mines {
                18
            } else {
                17
            }],
            self.age_bins
        )
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    end: End,
    wave: usize,
    tick: u64,
    hp: f64,
    spawned: u64,
    killed: u64,
    remaining: usize,
    cl_hits: u64,
    lifetime: Option<LifetimeDiagnostics>,
    cl_procs: u64,
    shock_hits: u64,
    smite_damage: f64,
    cl_damage: f64,
    incoming: f64,
    recoveries: u64,
    enemy_attacks: u64,
    event_ticks: u64,
    projectile_damage: f64,
    thorns_damage: f64,
    dome_blocked: f64,
    death_defies: u64,
    shield_saves: u64,
    second_winds: u64,
    dropped_spawns: u64,
    profile_levels: Option<(usize, usize)>,
    spatial: Option<spatial::Metrics>,
    roster: Option<roster::Metrics>,
    progression: Option<progression::Metrics>,
    els_clock: Option<els::Metrics>,
    source_els: Option<(i32, [f64; 2])>,
    clock_policy: Option<(progression::SkipPolicy, bool, Option<usize>)>,
    accounting: Option<attribution::Ledger>,
    projectile_ledger: Option<Box<projectile_ledger::Ledger>>,
    shockwave: Option<shockwave::Metrics>,
    combat_profile: bool,
    projectile_frames: Option<projectiles::Metrics>,
    firing_clock: Option<firing::Metrics>,
    effects: Option<effects::Metrics>,
    dropped_mines: Option<drop_mines::Metrics>,
    source_cl_contact: Option<(source_cl::Config, source_cl::Metrics)>,
    source_uw_power: Option<source_power::Config>,
    source_target_range: Option<source_targeting::Range>,
    source_pool_metrics: Option<source_targeting::PoolMetrics>,
    source_spawn_metrics: Option<source_lifecycle::SpawnMetrics>,
    contact_audit: Option<Box<contact_audit::Audit>>,
    source_orb_metrics: Option<source_lifecycle::OrbMetrics>,
    source_bh_metrics: Option<source_bh::Metrics>,
    ray_metrics: Option<death_ray::Metrics>,
    source_attack_cache: Option<source_targeting::Cache>,
    source_hit_multiplier: Option<hit_multiplier::Config>,
    source_rend_contact: Option<(effects::SourceRendMetrics, effects::SourceRend)>,
    recovery_clock: Option<recovery::Metrics>,
    uw: Option<uw::Metrics>,
    ordnance: Option<ordnance::Metrics>,
    economy: Option<economy::Metrics>,
    support: Option<support::Metrics>,
    control: Option<control::Metrics>,
    workshop: Option<workshop::Metrics>,
    source_workshop_batch: bool,
    source_workshop_stats: Option<early_stats::Snapshot>,
    wall: Option<wall::Metrics>,
    fleet: Option<fleet::Metrics>,
    dome_skip_bonus: Option<[u64; 3]>,
    dome_health_damage_reset: bool,
    unique: Option<unique::Metrics>,
    extra: Option<extra::Metrics>,
    berserker: Option<berserker::Metrics>,
    active_cards: Option<active_cards::Metrics>,
    chrono_loop: Option<chrono_loop::Metrics>,
    second_wind_blast: Option<second_wind_blast::Metrics>,
    energy_shield_repel: Option<energy_shield_repel::Metrics>,
    survival_trace: Option<survival_trace::Trace>,
}
impl Outcome {
    pub fn json(&self) -> String {
        let model = if self.active_cards.is_some() {
            "experimental-event-v23-active-cards"
        } else if self.berserker.is_some() {
            "experimental-event-v22-berserker-kill-only"
        } else if self.extra.is_some() {
            "experimental-event-v21-guardian-conformance"
        } else if self.unique.is_some() {
            "experimental-event-v19-selected-uniques"
        } else if self.fleet.is_some() {
            "experimental-event-v18-fleet"
        } else if self.wall.is_some() {
            "experimental-event-v17-wall"
        } else if self.workshop.is_some() {
            "experimental-event-v16-workshop"
        } else if self.control.is_some() {
            "experimental-event-v15-control"
        } else if self.support.is_some() {
            "experimental-event-v14-support"
        } else if self.economy.is_some() {
            "experimental-event-v13-economy"
        } else if self.ordnance.is_some() {
            "experimental-event-v12-ordnance"
        } else if self.uw.is_some() {
            "experimental-event-v11-uw-clock"
        } else if self.effects.is_some() || self.recovery_clock.is_some() {
            "experimental-event-v10-projectile-effects"
        } else if self.firing_clock.is_some() {
            "experimental-event-v9-firing-clock"
        } else if self.projectile_frames.is_some() {
            "experimental-event-v8-projectile-frames"
        } else if self.combat_profile {
            "experimental-event-v7-combat-profile"
        } else if self.progression.is_some() {
            "experimental-event-v6-progression"
        } else if self.roster.is_some() {
            "experimental-event-v5-typed"
        } else if self.spatial.is_some() {
            "experimental-event-v4-spatial"
        } else if self.profile_levels.is_some() {
            "experimental-event-v3-profile"
        } else {
            MODEL
        };
        let mut json=format!("{{\"model\":\"{model}\",\"scope\":\"hypothetical-not-game-calibrated\",\"end\":\"{}\",\"wave\":{},\"tick\":{},\"health\":{},\"spawned\":{},\"killed\":{},\"remaining\":{},\"cl_hits\":{},\"cl_procs\":{},\"shock_hits\":{},\"smite_damage\":{},\"cl_damage\":{},\"incoming\":{},\"recoveries\":{},\"enemy_attacks\":{},\"event_ticks\":{},\"projectile_damage\":{},\"thorns_damage\":{},\"dome_blocked\":{},\"death_defies\":{},\"shield_saves\":{},\"second_winds\":{},\"dropped_spawns\":{}}}",self.end.label(),self.wave,self.tick,self.hp,self.spawned,self.killed,self.remaining,self.cl_hits,self.cl_procs,self.shock_hits,self.smite_damage,self.cl_damage,self.incoming,self.recoveries,self.enemy_attacks,self.event_ticks,self.projectile_damage,self.thorns_damage,self.dome_blocked,self.death_defies,self.shield_saves,self.second_winds,self.dropped_spawns);
        if let Some((health, attack)) = self.profile_levels {
            json.pop();
            json.push_str(&format!(
                ",\"health_stat_level\":{health},\"attack_stat_level\":{attack}}}"
            ));
        }
        if let Some(m) = self.spatial {
            json.pop();
            json.push_str(&format!(",\"spatial\":{}}}", m.json()));
        }
        if let Some(m) = self.roster {
            json.pop();
            json.push_str(&format!(",\"roster\":{}}}", m.json(self.fleet.is_some())));
            if self.lifetime.is_some() {
                json.pop();
                json.push_str(&format!(
                    ",\"kills_by_kind_and_source\":{}}}",
                    m.source_json()
                ));
            }
        }
        if let Some(m) = self.progression {
            json.pop();
            json.push_str(&format!(",\"progression\":{}}}", m.json()));
        }
        if let Some(m) = self.els_clock {
            json.pop();
            json.push_str(&format!(",\"els_clock\":{}}}", m.json()));
        }
        if let Some((tier, carry)) = self.source_els {
            json.pop();
            json.push_str(&format!(
                ",\"source_els\":{{\"tier\":{tier},\"health_carry\":{},\"attack_carry\":{}}}}}",
                carry[0], carry[1]
            ));
        }
        if let Some((policy, auto, cancel)) = self.clock_policy {
            json.pop();
            let ctx = policy
                .source_context()
                .map_or(String::new(), |(tier, seed)| {
                    format!(",\"source_tier\":{tier},\"source_round_seed\":{seed}")
                });
            json.push_str(&format!(",\"wave_clock\":{{\"skip_model\":\"{}\"{},\"sprint_stop_on_save\":{},\"sprint_cancelled_at\":{}}}}}",policy.label(),ctx,auto,cancel.map_or("null".into(),|w|w.to_string())));
        }
        if let Some(l) = self.accounting {
            json.pop();
            json.push_str(&format!(
                ",\"attribution\":{}}}",
                l.json(
                    self.uw.is_some(),
                    self.ordnance.is_some(),
                    self.economy.is_some(),
                    self.support.is_some(),
                    self.control.is_some(),
                    self.extra.is_some(),
                    self.active_cards.is_some(),
                    self.second_wind_blast.is_some(),
                    self.dropped_mines.is_some(),
                    self.ray_metrics.is_some()
                )
            ));
        }
        if let Some(r) = self.source_target_range {
            json.pop();
            json.push_str(&format!(",\"source_target_range\":{}}}", r.json()));
        }
        if let Some(m) = self.source_spawn_metrics {
            json.pop();
            json.push_str(&format!(",\"source_spawn_frames\":{}}}", m.json()));
        }
        if let Some(m) = self.ray_metrics {
            json.pop();
            json.push_str(&format!(",\"source_death_ray\":{}}}", m.json()));
        }
        if let Some(m) = &self.contact_audit {
            json.pop();
            json.push_str(&format!(
                ",\"source_contact_audit\":{}}}",
                m.json(
                    self.source_bh_metrics.is_some(),
                    self.source_orb_metrics.is_some(),
                    self.ray_metrics.is_some()
                )
            ));
        }
        if let Some(m) = self.source_orb_metrics {
            json.pop();
            json.push_str(&format!(",\"source_orb_phase\":{}}}", m.json()));
        }
        if let Some(m) = self.source_bh_metrics {
            json.pop();
            json.push_str(&format!(",\"source_bh_damage\":{}}}", m.json()));
        }
        if let Some(m) = self.source_pool_metrics {
            json.pop();
            json.push_str(&format!(",\"source_enemy_pool\":{}}}", m.json()));
        }
        if let Some(c) = self.source_attack_cache {
            json.pop();
            json.push_str(&format!(",\"source_attack_cache\":{}}}", c.json()));
        }
        if let Some(m) = self.projectile_frames {
            json.pop();
            json.push_str(&format!(",\"projectile_frames\":{}}}", m.json()));
        }
        if let Some(m) = self.firing_clock {
            json.pop();
            json.push_str(&format!(",\"firing_clock\":{}}}", m.json()));
        }
        if let Some(m) = self.effects {
            json.pop();
            json.push_str(&format!(",\"projectile_effects\":{}}}", m.json()));
        }
        if let Some((m, gate)) = self.source_rend_contact {
            json.pop();
            json.push_str(&format!(",\"source_rend_contact\":{}}}", m.json(gate)));
        }
        if let Some(c) = self.source_uw_power {
            json.pop();
            json.push_str(&format!(",\"source_uw_power\":{}}}", c.json()));
        }
        if let Some((c, m)) = self.source_cl_contact {
            json.pop();
            json.push_str(&format!(
                ",\"source_cl_contact\":{}}}",
                if self.source_uw_power.is_some() {
                    m.json_extended(c)
                } else {
                    m.json(c)
                }
            ));
        }
        if let Some(c) = self.source_hit_multiplier {
            json.pop();
            json.push_str(&format!(",\"source_hit_multiplier\":{}}}", c.json()));
        }
        if let Some(m) = &self.projectile_ledger {
            json.pop();
            json.push_str(&format!(",\"projectile_ledger\":{}}}", m.json()));
        }
        if let Some(m) = self.shockwave {
            json.pop();
            json.push_str(&format!(",\"shockwave\":{}}}", m.json()));
        }
        if let Some(m) = self.dropped_mines {
            json.pop();
            json.push_str(&format!(",\"dropped_land_mines\":{}}}", m.json()));
        }
        if let Some(m) = self.recovery_clock {
            json.pop();
            json.push_str(&format!(",\"recovery_clock\":{}}}", m.json()));
        }
        if let Some(m) = self.uw {
            json.pop();
            json.push_str(&format!(",\"uw_clock\":{}}}", m.json()));
        }
        if let Some(m) = self.ordnance {
            json.pop();
            json.push_str(&format!(",\"ordnance\":{}}}", m.json()));
        }
        if let Some(m) = self.economy {
            json.pop();
            json.push_str(&format!(",\"economy\":{}}}", m.json()));
        }
        if let Some(m) = self.support {
            json.pop();
            json.push_str(&format!(",\"support\":{}}}", m.json()));
        }
        if let Some(m) = self.control {
            json.pop();
            json.push_str(&format!(",\"control\":{}}}", m.json()));
        }
        if let Some(m) = self.workshop {
            json.pop();
            json.push_str(&format!(",\"workshop\":{}}}", m.json()));
        }
        if let Some(stats) = self.source_workshop_stats {
            json.pop();
            json.push_str(&format!(",\"source_workshop_stats\":{}}}", stats.json()));
        }
        if self.source_workshop_batch {
            json.pop();
            json.push_str(",\"free_upgrade_model\":\"source_pool_batch\",\"free_upgrade_rng\":\"synthetic_splitmix\",\"nativeForecastReady\":false}");
        }
        if let Some(m) = self.wall {
            json.pop();
            json.push_str(&format!(",\"wall\":{}}}", m.json()));
        }
        if let Some(m) = self.fleet {
            json.pop();
            json.push_str(&format!(",\"fleet\":{}}}", m.json()));
        }
        if self.dome_health_damage_reset {
            json.pop();
            json.push_str(",\"dome_reset_policy\":\"official_v30_health_damage\"}");
        }
        if let Some([clock, skip, stacks]) = self.dome_skip_bonus {
            json.pop();
            json.push_str(&format!(",\"dome_skip_bonus\":{{\"clock_activations\":{clock},\"skip_activations\":{skip},\"remaining_stacks\":{stacks}}}}}"));
        }
        if let Some(m) = self.unique {
            json.pop();
            json.push_str(&format!(",\"selected_uniques\":{}}}", m.json()));
        }
        if let Some(m) = self.extra {
            json.pop();
            json.push_str(&format!(",\"remaining_effects\":{}}}", m.json()));
        }
        if let Some(m) = self.berserker {
            json.pop();
            json.push_str(&format!(",\"berserker\":{}}}", m.json()));
        }
        if let Some(m) = self.active_cards {
            json.pop();
            json.push_str(&format!(",\"active_cards\":{}}}", m.json()));
        }
        if let Some(m) = self.chrono_loop {
            json.pop();
            json.push_str(&format!(",\"chrono_loop\":{}}}", m.json()));
        }
        if let Some(m) = self.second_wind_blast {
            json.pop();
            json.push_str(&format!(",\"second_wind_blast\":{}}}", m.json()));
        }
        if let Some(m) = self.energy_shield_repel {
            json.pop();
            json.push_str(&format!(",\"energy_shield_repel\":{}}}", m.json()));
        }
        if let Some(m) = self.lifetime {
            json.pop();
            json.push_str(&format!(
                ",\"lifetime\":{}}}",
                m.json(self.dropped_mines.is_some(), self.ray_metrics.is_some())
            ));
        }
        if let Some(trace) = self.survival_trace {
            json.pop();
            json.push_str(&format!(",\"survival_trace\":{}}}", trace.json()));
        }
        json
    }
}
#[derive(Clone)]
struct Battle<'a> {
    s: Scenario,
    table: &'a [Stat],
    profile: Option<&'a profile::Profile>,
    roster: Option<&'a roster::Plan>,
    roster_index: usize,
    source_spawn_schedule: Option<source_lifecycle::SpawnSchedule>,
    contact_audit: Option<Box<contact_audit::Audit>>,
    source_orb_metrics: Option<source_lifecycle::OrbMetrics>,
    source_bh: Option<source_bh::State>,
    ray: Option<death_ray::State>,
    wave_start: u64,
    progression_metrics: Option<progression::Metrics>,
    els_clock: Option<els::Clock>,
    sprint_cancelled_at: Option<usize>,
    accounting: Option<attribution::Ledger>,
    projectile_ledger: Option<Box<projectile_ledger::Ledger>>,
    shockwave: Option<shockwave::Metrics>,
    frame_metrics: Option<projectiles::Metrics>,
    firing_clock: Option<firing::Clock>,
    effects: Option<effects::State>,
    drop_mines: Option<drop_mines::State>,
    source_cl_metrics: source_cl::Metrics,
    source_enemy_pool: Option<source_targeting::Pool>,
    source_attack_cache: Option<source_targeting::Cache>,
    recovery_clock: Option<recovery::State>,
    uw: Option<uw::State>,
    chrono_loop_frame: Option<chrono_loop::Frame>,
    chrono_loop: Option<chrono_loop::Metrics>,
    chrono_loop_shields: Vec<(spatial::Point, f64)>,
    ordnance: Option<ordnance::State>,
    economy: Option<economy::State>,
    support: Option<support::State>,
    control: Option<control::State>,
    workshop: Option<workshop::State>,
    wall: Option<wall::State>,
    fleet: Option<fleet::State>,
    unique: Option<unique::State>,
    extra: Option<extra::State>,
    berserker: Option<berserker::State>,
    active_cards: Option<active_cards::State>,
    second_wind_blast: Option<second_wind_blast::Metrics>,
    energy_shield_repel: Option<energy_shield_repel::Metrics>,
    survival_trace: Option<survival_trace::Trace>,
    super_tower: super_tower::Factors,
    penalty_rng: Rng,
    fleet_rng: Rng,
    mine_rng: Rng,
    reward_rng: Rng,
    ordnance_rng: Rng,
    rend_rng: Rng,
    rapid_rng: Rng,
    projectile_rng: Rng,
    crit_rng: Rng,
    guaranteed_source_super_crits: u8,
    ultimate_rng: Rng,
    wave_skip_rng: Rng,
    protector_spawned_wave: bool,
    roster_metrics: Option<roster::Metrics>,
    pending_children: Vec<Enemy>,
    effective: Option<profile::Row>,
    // Combat stats change only on landed waves, not intermediate ELS/upgrade rows.
    profile_stats: profile::StatRow,
    profile_uw: profile::UwRow,
    profile_rend: Option<profile::RendRow>,
    profile_ordnance: profile::OrdnanceRow,
    profile_cf_duration_extra: u64,
    variable_h: profile::Counter,
    variable_a: profile::Counter,
    c: [f64; 36],
    chance: f64,
    quantity: f64,
    shock: f64,
    hskip: Skip,
    askip: Skip,
    hl: usize,
    al: usize,
    wave: usize,
    tick: u64,
    survival: Survival,
    enemy: BTreeMap<u64, Enemy>,
    attacks: BinaryHeap<Reverse<(u64, u64)>>,
    next_wave: u64,
    next_spawn: u64,
    next_boss: u64,
    next_shot: u64,
    next_motion: u64,
    spawn_rng: Rng,
    knockback_rng: Rng,
    spatial_metrics: Option<spatial::Metrics>,
    sentry_flight: Option<spatial::SentryFlight>,
    cl_rng: Rng,
    shock_rng: Rng,
    package_rng: Rng,
    smite_rng: Rng,
    dd_rng: Rng,
    dc_rng: Rng,
    boss_rng: Rng,
    spawned: u64,
    killed: u64,
    cl_hits: u64,
    lifetime: Option<LifetimeDiagnostics>,
    cl_procs: u64,
    shock_hits: u64,
    smite_damage: f64,
    cl_damage: f64,
    incoming: f64,
    recoveries: u64,
    enemy_attacks: u64,
    event_ticks: u64,
    projectile_damage: f64,
    thorns_damage: f64,
    dome_blocked: f64,
    death_defies: u64,
    shield_saves: u64,
    second_winds: u64,
    dropped_spawns: u64,
}
impl<'a> Battle<'a> {
    fn new(s: Scenario, table: &'a [Stat], c: [f64; 36]) -> Result<Self, String> {
        Self::with_profile(s, table, c, None)
    }
    fn with_profile(
        mut s: Scenario,
        table: &'a [Stat],
        c: [f64; 36],
        profile: Option<&'a profile::Profile>,
    ) -> Result<Self, String> {
        s.validate()?;
        // Old diagnostic inputs may deliberately isolate just one damage path.
        // A shared run must agree before any in-run multipliers or roll caps.
        if s.source_shared_damage_basis {
            let p = s
                .projectile_frames
                .ok_or("shared damage basis requires projectile frames")?;
            for (field, a, b) in [
                (
                    "ordnance_crit_factor",
                    s.ordnance.map_or(c[2], |o| o.crit_factor),
                    c[2],
                ),
                (
                    "ilm_crit_factor",
                    s.support
                        .and_then(|o| o.mines)
                        .map_or(c[2], |m| m.crit_factor),
                    c[2],
                ),
                ("tower_damage", s.rules.projectile, c[1]),
                ("crit_factor", p.crit_factor, c[2]),
                ("crit_chance_pct", p.crit_chance * 100., c[3]),
                ("super_crit_mult", p.super_factor, c[4]),
                ("super_crit_chance_pct", p.super_chance * 100., c[5]),
            ] {
                if !a.is_finite()
                    || !b.is_finite()
                    || a < 0.
                    || b < 0.
                    || (a - b).abs() > 1e-12 * a.abs().max(b.abs()).max(1.)
                {
                    return Err(format!("shared damage basis mismatch: {field}"));
                }
            }
        }
        if let Some(tb) = s.extra.and_then(|c| c.tactical) {
            let ord = s.ordnance.as_mut().unwrap();
            let sm = ord.missiles.as_mut().unwrap();
            sm.blast += tb.radius_extra;
            sm.amplifier += tb.amp_extra;
            ord.validate()?;
        }
        if s.unique.is_some_and(|c| c.collapse) {
            s.spatial.as_mut().unwrap().hole.count += 1;
            s.spatial.unwrap().validate()?;
        }
        if s.els_source_f32_tier > 0 && profile.is_none() {
            return Err("source ELS requires frozen effective wave profile".into());
        }
        if profile.is_some_and(|p| p.len() != table.len()) {
            return Err("profile horizon mismatch".into());
        }
        if s.workshop.is_some_and(|w| w.source_els.is_some()) {
            let p = profile.ok_or("workshop ELS requires profile")?;
            if (1..=p.len()).any(|i| {
                let r = p.at(i);
                r.health_skip != 0. || r.attack_skip != 0.
            }) {
                return Err("workshop ELS conflicts with nonzero profile skip rates".into());
            }
        }
        if let Some(f) = s.firing_clock.filter(|f| f.source_speed_terms.is_some()) {
            if s.workshop
                .is_some_and(|w| w.rows[workshop::SPEED].is_some())
                || profile.is_some_and(|p| {
                    (1..=p.len()).any(|w| {
                        p.at(w)
                            .firing
                            .is_some_and(|r| r.attack_speed != f.attack_speed)
                    })
                })
            {
                return Err("explicit source Attack Speed terms conflict with dynamic workshop/profile speed".into());
            }
        }
        // Fixed-BC clock owns ELS timing. A simultaneous profile may still
        // supply other wave rules, but must not introduce a second ELS law.
        if let (Some(c), Some(p)) = (s.els_clock, profile) {
            for w in 1..=p.len() {
                let r = p.at(w);
                if (r.health_skip - c.effective(s.hskip)).abs() > 1e-12
                    || (r.attack_skip - c.effective(s.askip)).abs() > 1e-12
                {
                    return Err("fixed ELS clock conflicts with profile ELS".into());
                }
            }
        }

        if let Some(max) = profile.and_then(|p| p.combat_orb_max()) {
            let mut g = s
                .spatial
                .ok_or("combat wave profile requires spatial config")?;
            for (ring, n) in g.rings.iter_mut().zip(max) {
                ring.count = n;
            }
            g.validate()?;
        }
        if let Some(max) = profile.and_then(|p| p.firing_max_hops()) {
            if s.firing_clock.is_none() {
                return Err("firing wave profile requires firing clock".into());
            }
            let mut p = s
                .projectile_frames
                .ok_or("firing wave profile requires projectile frames")?;
            p.bounce_hops = max;
            p.validate()?;
        }
        if let Some(p) = profile.filter(|p| p.rend_max().is_some()) {
            // Validate each effective pair, including skipped rows. Independent
            // maxima could conceal a positive-chance row with zero step.
            for wave in 1..=p.len() {
                let row = p.at(wave).rend.unwrap();
                if s.workshop.is_some_and(|w| w.source_rend.is_some())
                    && (row.chance != 0. || row.increment != 0.)
                {
                    return Err("source Rend conflicts with nonneutral profile Rend".into());
                }
                if let Some(mut cfg) = s.effects {
                    cfg.rend_chance = row.chance;
                    cfg.rend_step = row.increment;
                    cfg.validate()?;
                } else if row.chance != 0. || row.increment != 0. {
                    return Err("nonneutral Rend profile requires projectile effects".into());
                }
            }
        }
        if let Some(max) = profile.and_then(|p| p.uw_max()) {
            if let Some(dw) = s.economy.and_then(|e| e.death) {
                if dw
                    .quantity
                    .checked_add(max.dw_extra_effect_waves)
                    .is_none_or(|n| n > 64)
                {
                    return Err("effective DW quantity exceeds 64".into());
                }
            }
            if let Some(sl) = s.uw.filter(|u| u.sl_count > 0) {
                let bonus = sl.sl_bonus * max.spotlight_bonus_multiplier;
                if !bonus.is_finite() || bonus > 1e6 {
                    return Err("effective Spotlight bonus exceeds 1000000".into());
                }
            }
        }
        if let Some(max) = profile.and_then(|p| p.ordnance_max()) {
            if let Some(mut c) = s.ordnance {
                if let Some(sm) = c.missiles.as_mut() {
                    sm.quantity = sm
                        .quantity
                        .checked_add(max.sm_quantity_extra)
                        .ok_or("effective SM quantity overflow")?;
                }
                if let Some(ps) = c.swamp.as_mut() {
                    *ps = ps.with_radius_multiplier(max.ps_radius_multiplier);
                }
                c.validate()?;
            }
            if let Some(mut c) = s.support {
                if let Some(m) = c.mines.as_mut() {
                    m.extra |= max.ilm_extra_count == 6;
                }
                c.validate()?;
            }
        }
        if let Some(extra) = profile
            .map(|p| p.cf_duration_extra_max())
            .filter(|x| *x > 0)
        {
            let mut g = s
                .spatial
                .ok_or("CF duration profile requires spatial config")?;
            if s.uw.is_none() || g.field.cooldown == 0 || g.field.duration == 0 {
                return Err("CF duration profile requires an active dynamic CF clock".into());
            }
            g.field.duration = g
                .field
                .duration
                .checked_add(extra)
                .ok_or("effective CF duration overflow")?;
            g.validate()?;
        }
        if table.is_empty()
            || table.len() > 10000
            || table.iter().any(|v| {
                !v.hp.is_finite() || !v.damage.is_finite() || v.hp <= 0.0 || v.damage <= 0.0
            })
        {
            return Err("invalid wave table".into());
        }
        let out = combat::checked(&c)?;
        if out[3] > 64.0 {
            return Err("CL target count too large".into());
        } // CL damage is explicit effective hit damage; SDK DPS is not multiplied in.
        Ok(Self {
            s,
            table,
            profile,
            roster: None,
            roster_index: 0,
            source_spawn_schedule: s
                .source_spawn_frames
                .then(source_lifecycle::SpawnSchedule::default),
            contact_audit: s.source_contact_audit.then(Box::default),
            source_orb_metrics: s
                .source_sentry_phase
                .then(source_lifecycle::OrbMetrics::default),
            source_bh: s.source_bh_hit.map(source_bh::State::new),
            ray: s.death_ray.map(|_| death_ray::State::new(s.seed)),
            wave_start: 0,
            progression_metrics: s.progression.map(|_| progression::Metrics::default()),
            els_clock: s.els_clock.map(els::Clock::new),
            sprint_cancelled_at: None,
            accounting: s.accounting.then(attribution::Ledger::default),
            projectile_ledger: s
                .projectile_ledger
                .then(|| Box::new(projectile_ledger::Ledger::new(s.source_rend_report))),
            shockwave: s.shockwave.map(|_| shockwave::Metrics::default()),
            frame_metrics: s.projectile_frames.map(|p| projectiles::Metrics {
                source_plan: p.source_grouped,
                policy: p.policy,
                ..Default::default()
            }),
            firing_clock: s.firing_clock.map(|_| firing::Clock::default()),
            effects: s.effects.map(|_| effects::State::default()),
            recovery_clock: s.recovery_clock.map(|_| recovery::State::default()),
            uw: s.uw.map(|_| {
                let mut g = s.spatial.unwrap();
                g.field.duration += profile.map_or(0, |p| p.at(1).cf_duration_extra_ticks);
                uw::State::new(g)
            }),
            chrono_loop_frame: s.chrono_loop.map(chrono_loop::Config::frame),
            chrono_loop: s.chrono_loop.map(|_| chrono_loop::Metrics::default()),
            chrono_loop_shields: Vec::new(),
            ordnance: s.ordnance.map(|c| ordnance::State::new(c, s.seed)),
            economy: s.economy.map(economy::State::new),
            support: s.support.map(support::State::new),
            control: s.control.map(control::State::new),
            workshop: s.workshop.map(|c| workshop::State::new(c, s.seed)),
            wall: s.wall.map(|c| wall::State::new(c, s.health)).transpose()?,
            fleet: s.fleet.map(|_| fleet::State::default()),
            unique: s.unique.map(|c| {
                unique::State::new(
                    if c.collapse {
                        s.spatial.unwrap().hole.count
                    } else {
                        0
                    },
                    c.funding_policy.is_some(),
                )
            }),
            extra: s.extra.map(|c| extra::State::new(c, s.seed)),
            berserker: s.berserker.map(|_| berserker::State::default()),
            active_cards: s.active_cards.map(active_cards::State::new),
            second_wind_blast: s
                .second_wind_blast
                .then(second_wind_blast::Metrics::default),
            energy_shield_repel: (s.energy_shield_repel > 0.)
                .then(energy_shield_repel::Metrics::default),
            survival_trace: s.survival_trace.then(survival_trace::Trace::default),
            super_tower: s
                .super_tower
                .map_or_else(super_tower::Factors::default, |c| c.at(0)),
            penalty_rng: Rng(s.seed ^ 0xce438253ac9d2787),
            fleet_rng: Rng(s.seed ^ 0x6a9de1c37ba54082),
            mine_rng: Rng(s.seed ^ 0xd163a03492ad7c19),
            drop_mines: s.drop_mines.map(|_| drop_mines::State::new(s.seed)),
            source_cl_metrics: source_cl::Metrics::default(),
            source_enemy_pool: s
                .source_enemy_pool_order
                .then(|| source_targeting::Pool::new().with_deferred(s.source_pool_physics_ticks)),
            source_attack_cache: s.source_attack_cache.then(source_targeting::Cache::default),
            reward_rng: Rng(s.seed ^ 0xafa6b30d8532e715),
            ordnance_rng: Rng(s.seed ^ 0xd828ffc813bb52f5),
            rend_rng: Rng(s.seed ^ 0xda20d61c4cda47b3),
            rapid_rng: Rng(s.seed ^ 0xfbe50d35dc001017),
            projectile_rng: Rng(s.seed ^ 0x30ad55199f197e12),
            crit_rng: Rng(s.seed ^ 0x9ad30001e02dc3d1),
            guaranteed_source_super_crits: 0,
            ultimate_rng: Rng(s.seed ^ 0xa98e5df10d420a1e),
            wave_skip_rng: Rng(s.seed ^ progression::RNG_SALT),
            protector_spawned_wave: false,
            roster_metrics: None,
            pending_children: Vec::new(),
            effective: None,
            profile_stats: profile::StatRow::default(),
            profile_uw: profile::UwRow::default(),
            profile_rend: None,
            profile_ordnance: profile::OrdnanceRow::default(),
            profile_cf_duration_extra: 0,
            variable_h: if s.els_source_f32_tier > 0 {
                profile::Counter::source_f32(
                    native_rng::els_carries(None, s.els_source_f32_tier)[1],
                )
            } else {
                profile::Counter::default()
            },
            variable_a: if s.els_source_f32_tier > 0 {
                profile::Counter::source_f32(
                    native_rng::els_carries(None, s.els_source_f32_tier)[0],
                )
            } else {
                profile::Counter::default()
            },
            c,
            chance: out[2],
            quantity: out[3],
            shock: c[24],
            hskip: Skip::new(s.hskip)?,
            askip: Skip::new(s.askip)?,
            hl: 1,
            al: 1,
            wave: 0,
            tick: 0,
            survival: Survival::new(s.health, s.rules),
            enemy: BTreeMap::new(),
            attacks: BinaryHeap::new(),
            next_wave: 0,
            next_spawn: NEVER,
            next_boss: NEVER,
            next_shot: 0,
            next_motion: NEVER,
            spawn_rng: Rng(s.seed ^ 0x1357ace7),
            knockback_rng: Rng(s.seed ^ 0x2468bdf8),
            sentry_flight: s
                .spatial
                .and_then(|g| g.orb_extensions)
                .and_then(|e| e.sentry_flight)
                .map(|_| spatial::SentryFlight::default()),
            spatial_metrics: s.spatial.map(|g| spatial::Metrics {
                extensions: g.orb_extensions.map(|e| spatial::OrbMetrics {
                    electron_unique_enemies: e.electron_ellipse.map(|_| 0),
                    sentry_flight: e.sentry_flight.map(|_| spatial::FlightMetrics::default()),
                    ..spatial::OrbMetrics::default()
                }),
                ..spatial::Metrics::default()
            }),
            cl_rng: Rng(s.seed ^ 0x123456789abcdef0),
            shock_rng: Rng(s.seed ^ 0x9abcdeffedcba987),
            package_rng: Rng(s.seed ^ 0x3141592653589793),
            smite_rng: Rng(s.seed ^ 0x1111),
            dd_rng: Rng(s.seed ^ 0x2222),
            dc_rng: Rng(s.seed ^ 0x3333),
            boss_rng: Rng(s.seed ^ 0x4444),
            spawned: 0,
            killed: 0,
            cl_hits: 0,
            lifetime: s.lifetime_diagnostics.then(LifetimeDiagnostics::default),
            cl_procs: 0,
            shock_hits: 0,
            smite_damage: 0.,
            cl_damage: 0.,
            incoming: 0.,
            recoveries: 0,
            enemy_attacks: 0,
            event_ticks: 0,
            projectile_damage: 0.,
            thorns_damage: 0.,
            dome_blocked: 0.,
            death_defies: 0,
            shield_saves: 0,
            second_winds: 0,
            dropped_spawns: 0,
        })
    }
    fn with_roster(mut self, plan: Option<&'a roster::Plan>) -> Result<Self, String> {
        if self.s.source_spawn_frames && plan.is_none() {
            return Err("source spawn frames require explicit roster".into());
        }
        if self.s.protector_preselected && (plan.is_none() || self.s.progression.is_none()) {
            return Err("preselected protector requires a fixed progression typed roster".into());
        }
        if plan.is_some() && self.s.spatial.is_none() {
            return Err("typed roster requires spatial config".into());
        }
        if let (Some(plan), Some(p)) = (plan, self.s.progression) {
            plan.validate_progression(p, self.s.wave_ticks, self.table.len())?;
            if self.s.protector_spacing > 0 {
                plan.check_protectors(
                    p,
                    self.s.wave_ticks,
                    self.table.len(),
                    self.s.seed,
                    self.s.protector_spacing,
                )?;
            }
        }
        if plan.is_some_and(|p| p.has_fleet()) && self.fleet.is_none() {
            return Err("fleet trace requires fleet_enabled".into());
        }
        if self.s.extra.is_some_and(|c| c.summon.is_some()) {
            let templates = plan
                .ok_or("Summon requires explicit typed roster")?
                .summon_templates()?;
            self.extra.as_mut().unwrap().templates = Some(templates);
        }
        self.roster = plan;
        self.roster_metrics = plan.map(|_| roster::Metrics::default());
        Ok(self)
    }
    fn stage_source_roster(&mut self, t: u64) -> Result<(), String> {
        let Some(s) = self.source_spawn_schedule.as_mut() else {
            return Ok(());
        };
        let plan = self
            .roster
            .ok_or("source spawn frames require explicit roster")?;
        let mut rows = Vec::new();
        while let Some(r) = plan.get(self.roster_index) {
            if r.tick / self.s.wave_ticks + 1 != self.wave as u64 {
                break;
            }
            rows.push(r);
            self.roster_index += 1;
        }
        let f = self.s.firing_clock.unwrap();
        let gap = if f.source_speed_after.is_some() {
            f.frame_ticks_for(self.wave)?
        } else {
            self.s.shot_gap
        };
        s.stage(
            t,
            self.next_shot.max(t),
            gap,
            self.s.progression.unwrap().spawn_ticks,
            self.s.wave_ticks,
            &rows,
        )
    }
    fn next_roster(&self) -> u64 {
        if let Some(s) = self.source_spawn_schedule.as_ref() {
            return s.next().unwrap_or(NEVER);
        }
        let Some(r) = self.roster.and_then(|p| p.get(self.roster_index)) else {
            return NEVER;
        };
        if self.s.progression.is_none() {
            return r.tick;
        }
        let logical = r.tick / self.s.wave_ticks + 1;
        if logical == self.wave as u64 {
            self.wave_start + r.tick % self.s.wave_ticks
        } else {
            NEVER
        }
    }
    fn discard_skipped_roster(&mut self, through: usize, inclusive: bool) {
        if self.s.progression.is_none() {
            return;
        }
        while let Some(row) = self.roster.and_then(|p| p.get(self.roster_index)) {
            let w = (row.tick / self.s.wave_ticks + 1) as usize;
            if w > through || w == through && !inclusive {
                break;
            }
            self.roster_index += 1;
            self.progression_metrics
                .as_mut()
                .unwrap()
                .skipped_roster_rows += 1;
        }
    }
    fn advance_els(&mut self, w: usize) {
        if let (Some(c), Some(clock)) = (self.s.els_clock, self.els_clock.as_mut()) {
            if let Some(p) = self.profile {
                self.effective = Some(p.at(w));
            }
            let raw = [
                self.s.hskip
                    + self
                        .workshop
                        .as_ref()
                        .map_or(0., |s| s.delta(workshop::EHLS)),
                self.s.askip
                    + self
                        .workshop
                        .as_ref()
                        .map_or(0., |s| s.delta(workshop::EALS)),
            ];
            (self.hl, self.al) = clock.advance(c, w, raw);
            return;
        }

        if let Some(s) = self.workshop.as_ref() {
            let (h, a) = if let Some(p) = self.profile {
                let row = p.at(w);
                self.effective = Some(row);
                (row.health_skip, row.attack_skip)
            } else {
                (self.s.hskip, self.s.askip)
            };
            self.hl = self
                .variable_h
                .advance(w, (h + s.delta(workshop::EHLS)).min(1.));
            self.al = self
                .variable_a
                .advance(w, (a + s.delta(workshop::EALS)).min(1.));
            return;
        }
        if let Some(p) = self.profile {
            let row = p.at(w);
            self.effective = Some(row);
            self.hl = self.variable_h.advance(w, row.health_skip);
            self.al = self.variable_a.advance(w, row.attack_skip);
        } else {
            self.hl = self.hskip.next(w);
            self.al = self.askip.next(w);
        }
    }
    fn uw_view(&self, t: u64) -> Option<uw::View> {
        self.uw.as_ref().map(|s| s.view(t))
    }
    fn next_wall(&self) -> u64 {
        self.wall.as_ref().map_or(NEVER, |w| w.next(self.tick))
    }
    fn wall_radius(&self) -> Option<f64> {
        self.wall
            .as_ref()
            .filter(|w| w.standing())
            .map(|_| self.s.wall.unwrap().radius)
    }
    fn next_control(&self) -> u64 {
        self.control.as_ref().map_or(NEVER, |s| s.next())
    }
    fn next_support(&self) -> u64 {
        self.support.as_ref().map_or(NEVER, |s| s.next())
    }
    fn next_economy(&self) -> u64 {
        self.economy.as_ref().map_or(NEVER, |s| s.next())
    }
    fn reward_at_spawn(&mut self, k: roster::Kind, t: u64) -> economy::Reward {
        let mut reward = if let (Some(c), Some(s)) = (self.s.economy, self.economy.as_ref()) {
            s.reward(c, k, self.wave, t, &mut self.reward_rng)
        } else {
            economy::Reward::default()
        };
        // Summon eligibility is acquired at birth, not at death.
        let factor = self.s.extra.map_or(1., |c| c.cash_factor(t));
        reward.summon_cash_factor = (factor > 1.).then_some(factor);
        reward.born_tick = t;
        reward
    }
    fn upgrade_scale(&self, i: usize) -> f64 {
        self.workshop.as_ref().map_or(1., |s| s.scale(i))
    }
    fn apply_dw_health(&mut self) -> Result<(), String> {
        let max = self.s.health
            * self.upgrade_scale(workshop::HEALTH)
            * self.economy.as_ref().map_or(1., |e| e.metrics.dw_health)
            * self.profile_stats.health;
        if !max.is_finite() || max <= 0. || !(max * self.s.rules.max_recovery).is_finite() {
            return Err("effective health overflow".into());
        }
        if max != self.survival.max_hp {
            let ratio = max / self.survival.max_hp;
            self.survival.hp *= ratio;
            self.survival.max_hp = max;
            if !self.survival.hp.is_finite() {
                return Err("current health overflow".into());
            }
        }
        if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
            w.scale(c, self.survival.max_hp)?;
        }
        Ok(())
    }
    // C23 ordinary branch computes ELS before free upgrades. The current profile
    // probabilities and synthetic upgrade RNG are still approximations; preserve
    // the legacy ordering exactly when the source arithmetic option is disabled.
    fn logical_wave_transition(
        &mut self,
        w: usize,
        card_skip: bool,
        landed: bool,
    ) -> Result<(), String> {
        if self.s.els_source_f32_tier > 0 {
            self.advance_els(w);
            self.workshop_wave(w, card_skip, landed)?;
        } else {
            self.workshop_wave(w, card_skip, landed)?;
            self.advance_els(w);
        }
        Ok(())
    }
    /// All ELS operations precede the entire free-upgrade batch. Capture the
    /// first effective row plus pre-batch workshop delta as a conditional cached
    /// rate, not proof of the actual game refresh timestamp. Native wave one
    /// does not accumulate ELS. Cash remains a separate approximate policy.
    fn logical_wave_batch(
        &mut self,
        first: usize,
        through: usize,
        card_skip: bool,
        landed: bool,
    ) -> Result<(), String> {
        if self
            .workshop
            .as_ref()
            .is_some_and(|w| w.cfg.source_pool.is_some())
        {
            let profile = self.profile.ok_or("source batch requires profile")?;
            let row = profile.at(first);
            let workshop = self.workshop.as_ref().unwrap();
            let (h, a) = if let Some([health, attack]) = workshop.cfg.source_els {
                (
                    health.at(workshop.metrics.levels[workshop::EHLS])?,
                    attack.at(workshop.metrics.levels[workshop::EALS])?,
                )
            } else {
                (
                    (row.health_skip + workshop.delta(workshop::EHLS)).min(1.),
                    (row.attack_skip + workshop.delta(workshop::EALS)).min(1.),
                )
            };
            for w in first..=through {
                self.effective = Some(profile.at(w));
                if w == 1 {
                    self.hl = 1;
                    self.al = 1;
                } else {
                    self.hl = self.variable_h.advance(w, h);
                    self.al = self.variable_a.advance(w, a);
                }
            }
            self.workshop
                .as_mut()
                .unwrap()
                .source_boundary(first, through, card_skip, landed)?;
            self.apply_dw_health()?;
            return Ok(());
        }
        for w in first..=through {
            let final_landing = landed && w == through;
            self.logical_wave_transition(w, card_skip && !final_landing, final_landing)?;
        }
        Ok(())
    }
    fn workshop_wave(&mut self, w: usize, card_skip: bool, landed: bool) -> Result<(), String> {
        if let Some(s) = self.workshop.as_mut() {
            s.wave(w, card_skip, landed)?;
            self.apply_dw_health()?;
        }
        Ok(())
    }
    fn economy_boundary(
        &mut self,
        first: bool,
        landed: bool,
        sprint: bool,
        card_skips: usize,
        sprint_skips: usize,
    ) -> Result<(), String> {
        if let (Some(c), Some(e)) = (self.s.economy, self.economy.as_mut()) {
            let gain = e.boundary(c, first, landed, sprint, card_skips, sprint_skips)?;
            if gain > 0. {
                self.apply_dw_health()?;
            }
        }
        Ok(())
    }
    fn next_ordnance(&self) -> u64 {
        self.ordnance.as_ref().map_or(NEVER, |s| s.next(self.tick))
    }
    fn next_uw(&self) -> u64 {
        self.uw.as_ref().map_or(NEVER, |u| u.next(self.tick))
    }
    fn bh_tagged_at_spawn(&self, b: Option<spatial::Body>) -> bool {
        if let (Some(view), Some(g), Some(b)) = (self.uw_view(self.tick), self.s.spatial, b) {
            g.capture_epoch(b.point, false, view.bh, self.s.seed)
                .is_some()
        } else {
            false
        }
    }
    fn fleet_cl_factor(&self) -> f64 {
        self.s
            .fleet
            .zip(self.fleet.as_ref())
            .map_or(1., |(c, s)| c.cl_factor(s.metrics.active_cl_drains))
    }
    fn fleet_bolt(&self, e: &Enemy) -> Result<f64, String> {
        let cfg = self.s.fleet.ok_or("missing fleet config")?;
        let r = e.typed.ok_or("missing fleet roster")?;
        Ok(fleet::bolt(
            self.table[0].damage * r.attack_mult,
            cfg.overcharge_growth,
            e.fleet.bolts,
        )? * (1. - e.target.thunder_cut(self.s.rules.chain_thunder))
            * (1. - e.control.flame_cut))
    }
    /// Parting blows are committed at the end of the damaging phase; the dead
    /// leader's last state is retained without re-inserting it in the roster.
    fn flush_parting(&mut self, t: u64, rules: Rules) -> Result<bool, String> {
        let card_wall_immune = self.active_wall_immune(t);
        if self.fleet.is_none() {
            return Ok(false);
        }
        loop {
            let pending = std::mem::take(&mut self.fleet.as_mut().unwrap().pending);
            let mut iter = pending.into_iter();
            while let Some(mut b) = iter.next() {
                if let (Some(c), Some(u)) = (self.s.unique, self.unique.as_mut()) {
                    b.raw = u.reduce(c, b.pc_overlap, b.raw);
                }
                let survival_trace_input = if self.survival_trace.is_some() {
                    Some((
                        survival_trace::Site {
                            tick: t,
                            wave: self.wave,
                            attacker_kind: Some(roster::Kind::Overcharge),
                            attacker_id: None,
                            phase: survival_trace::Phase::FleetParting,
                        },
                        survival_trace::Before {
                            health: self.survival.hp,
                            raw_to_survival: b.raw,
                            wall_standing: self.wall.as_ref().is_some_and(|w| w.standing()),
                            shield_meter: self.survival.shield_meter,
                            shield_locked_until: self.survival.shield_locked_until,
                        },
                    ))
                } else {
                    None
                };
                let before = self.wall.as_ref().map_or(0., |w| w.metrics.hp_removed);
                let hit = if let (Some(c), Some(w)) =
                    (self.s.wall, self.wall.as_mut().filter(|w| w.standing()))
                {
                    let (d, dome) = if w.immune(t) || card_wall_immune {
                        (0., 0.)
                    } else {
                        self.survival.wall_hit(b.raw, &self.c, rules)?
                    };
                    w.receive(c, t, self.wave, d, dome)?;
                    v30::HitResult {
                        saver: Saver::None,
                        damage: 0.,
                        dome_blocked: 0.,
                    }
                } else {
                    self.survival.hit(
                        b.raw,
                        &self.c,
                        &mut b.target,
                        self.dd_rng.unit(),
                        t,
                        rules,
                    )?
                };
                if let (Some(trace), Some((site, before))) =
                    (self.survival_trace.as_mut(), survival_trace_input)
                {
                    trace.observe(site, before, hit);
                }
                if let (Some(c), Some(state)) = (self.s.berserker, self.berserker.as_mut()) {
                    state.observe_save(c, hit.saver, t);
                }
                if let Some(p) = self.s.progression {
                    p.observe_save(self.wave, hit.saver, &mut self.sprint_cancelled_at);
                }
                if hit.saver == Saver::SecondWind {
                    if let (Some(c), Some(s)) = (self.s.active_cards, self.active_cards.as_mut()) {
                        s.observe_second_wind(c, self.wave);
                    }
                    if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
                        w.second_wind(c, t);
                    }
                }
                self.incoming += hit.damage;
                self.dome_blocked += hit.dome_blocked;
                self.enemy_attacks += 1;
                match hit.saver {
                    Saver::DeathDefy => self.death_defies += 1,
                    Saver::Shield => self.shield_saves += 1,
                    Saver::SecondWind => self.second_winds += 1,
                    _ => {}
                }
                let f = self.fleet.as_mut().unwrap();
                f.metrics.parting_bolts += 1;
                f.metrics.parting_pending -= 1;
                f.metrics.bolt_raw += b.raw;
                f.metrics.bolt_tower_hp += hit.damage;
                f.metrics.bolt_wall_hp +=
                    self.wall.as_ref().map_or(0., |w| w.metrics.hp_removed) - before;
                if hit.saver == Saver::Dead {
                    f.pending.extend(iter);
                    return Ok(true);
                }
                if hit.saver == Saver::SecondWind && self.s.second_wind_blast {
                    self.apply_second_wind_blast()?;
                }
                if self.s.energy_shield_repel > 0. && hit.saver == Saver::Shield {
                    self.apply_energy_shield_repel(t)?;
                }
            }
            // Only this opt-in clear can enqueue extra parting blows here.
            if !self.s.second_wind_blast || self.fleet.as_ref().unwrap().pending.is_empty() {
                return Ok(false);
            }
        }
    }
    fn next_extra(&self) -> u64 {
        self.extra.as_ref().map_or(NEVER, |u| u.next())
    }
    fn scout_factor(&self) -> f64 {
        self.s.extra.map_or(1., |c| c.distance_factor(self.tick))
    }
    fn next_unique(&self) -> u64 {
        self.unique.as_ref().map_or(NEVER, |u| u.next())
    }
    fn mark_penalty(&mut self, target: &mut Target) {
        if let (Some(c), Some(u)) = (self.s.unique, self.unique.as_mut()) {
            if c.penalty_chance > 0. && self.penalty_rng.chance(c.penalty_chance) {
                target.penalty_marked = true;
                target.penalty_thorns = c.penalty_thorns;
                u.metrics.penalty_marked += 1;
                u.metrics.penalty_live += 1;
            }
        }
    }
    fn strike_factor(&self) -> f64 {
        self.unique.map_or(1., |u| u.factor(self.tick))
    }
    fn berserker_reference_damage(&self) -> f64 {
        // Explicit baseline contract: exclude AS/PF and weapon-specific factors.
        self.s.rules.projectile * self.upgrade_scale(workshop::DAMAGE) * self.profile_stats.damage
    }
    /// Relative to immutable effective damage at the starting workshop level.
    /// Percentage-of-enemy-HP attacks do not use this tower-damage multiplier.
    fn tower_damage_scale(&self) -> f64 {
        let scale =
            self.upgrade_scale(workshop::DAMAGE) * self.strike_factor() * self.profile_stats.damage;
        self.berserker.map_or(scale, |state| {
            scale * state.factor(self.tick, self.berserker_reference_damage())
        }) * self
            .s
            .active_cards
            .zip(self.active_cards)
            .map_or(1., |(c, s)| s.tower_factor(c, self.wave))
    }
    fn active_projectile_factor(&self) -> f64 {
        self.s
            .active_cards
            .zip(self.active_cards)
            .map_or(1., |(c, s)| s.projectile_factor(c, self.tick))
    }
    fn active_attack_factor(&self) -> f64 {
        self.s
            .active_cards
            .zip(self.active_cards)
            .map_or(1., |(c, s)| s.attack_interval_factor(c, self.wave))
    }
    fn active_wall_immune(&self, t: u64) -> bool {
        self.s
            .active_cards
            .zip(self.active_cards)
            .is_some_and(|(c, s)| s.wall_immune(c, t))
    }
    fn activate_cards(&mut self, t: u64) -> Result<(), String> {
        let Some(c) = self.s.active_cards else {
            return Ok(());
        };
        let state = self.active_cards.as_mut().unwrap();
        let a = state.activate(c, self.wave, t);
        if a.second_wind_ready {
            self.survival.second_wind_used = false;
        }
        if a.demon || a.nuke {
            self.survival.immune_until = self.survival.immune_until.max(state.immune_until());
        }
        if a.nuke {
            // Generic source policy: all current on-screen enemies. No damage
            // multiplication, armor hit, or per-enemy random sample.
            let ids: Vec<_> = self.enemy.keys().copied().collect();
            for id in ids {
                let e = self.enemy.get_mut(&id).ok_or("Nuke target disappeared")?;
                let hp = e.target.hp;
                e.target.hp = 0.;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::Nuke, hp);
                }
                let m = &mut self.active_cards.as_mut().unwrap().metrics;
                m.nuke_hits += 1;
                m.nuke_kills += 1;
                m.nuke_hp_removed += hp;
                self.kill_enemy(id, attribution::Source::Nuke)?;
            }
            self.clean_attacks();
        }
        Ok(())
    }
    fn apply_energy_shield_repel(&mut self, t: u64) -> Result<(), String> {
        if self.s.energy_shield_repel == 0. {
            return Ok(());
        }
        let g = self
            .effective_geometry()
            .ok_or("missing ES Repel geometry")?;
        let distance = g.range * self.s.energy_shield_repel;
        let wall_radius = self.wall_radius();
        let uw = self.s.uw;
        let m = self
            .energy_shield_repel
            .as_mut()
            .ok_or("missing ES Repel metrics")?;
        m.activations += 1;
        // After current-hit retaliation, before the next same-tick hit. Only
        // current live bodies move; pending descendants keep the normal phase.
        // ES is not ordinary knockback: no mass, lock, BH/type immunity, or
        // spawn/CF-radius clamp. Hostile projectile flight is not represented.
        for e in self.enemy.values_mut() {
            if e.target.hp <= 0. {
                continue;
            }
            let kind = e.kind();
            let mut motion = e.motion_for(g, uw);
            if let Some(radius) = wall_radius {
                motion.stop = motion.stop.max(radius);
            }
            let point = {
                let b = e.body.as_mut().ok_or("missing ES Repel body")?;
                if b.last_tick != t {
                    return Err("ES Repel requires a current step-one spatial sample".into());
                }
                b.repel_radially(distance)?;
                b.point
            };
            m.moved += 1;
            m.total_distance += distance;
            let was_scheduled = e.next_attack != NEVER;
            if kind == Some(roster::Kind::Ray) {
                m.ray_charge_resets += u64::from(was_scheduled);
                e.next_attack = NEVER;
                // Existing motion/contact code restarts the full row.windup
                // on the next eligible contact, including contact that remains.
            } else if !motion.at_stop(point) {
                e.next_attack = NEVER;
            }
            m.attack_cancellations += u64::from(was_scheduled && e.next_attack == NEVER);
            if kind == Some(roster::Kind::Vampire) {
                let elite = g.elite.ok_or("missing ES Repel Vampire rules")?;
                if point.norm2() > elite.drain_radius * elite.drain_radius * (1. + 1e-12) {
                    m.drain_interruptions += u64::from(e.next_drain != NEVER);
                    e.next_drain = NEVER;
                }
            }
        }
        self.clean_attacks();
        if !self.enemy.is_empty() && self.next_motion == NEVER {
            self.next_motion = t + 1;
        }
        Ok(())
    }
    fn apply_second_wind_blast(&mut self) -> Result<(), String> {
        if !self.s.second_wind_blast {
            return Ok(());
        }
        self.second_wind_blast
            .as_mut()
            .ok_or("missing SW Blast metrics")?
            .activations += 1;
        // Author-qualified policy: 100% of the currently live roster, before
        // retaliation. No unverified type exceptions or partial-clear RNG.
        // Reuse Nuke's clipped-HP accounting and ordinary kill lifecycle, with
        // independent attribution. Existing corpses keep their original owner;
        // Scatter descendants remain deferred to the normal child phase.
        let ids: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| (e.target.hp > 0.).then_some(id))
            .collect();
        for id in ids {
            let e = self
                .enemy
                .get_mut(&id)
                .ok_or("SW Blast target disappeared")?;
            let hp = e.target.hp;
            e.target.hp = 0.;
            if let Some(l) = self.accounting.as_mut() {
                l.hit(attribution::Source::SecondWindBlast, hp);
            }
            let m = self.second_wind_blast.as_mut().unwrap();
            m.kills += 1;
            m.hp_removed += hp;
            self.kill_enemy(id, attribution::Source::SecondWindBlast)?;
        }
        self.clean_attacks();
        Ok(())
    }
    fn kill_enemy(&mut self, id: u64, source: attribution::Source) -> Result<(), String> {
        let e = self.enemy.remove(&id).ok_or("kill target missing")?;
        if let Some(a) = self.contact_audit.as_mut() {
            a.death(source, &e.reward);
        }
        if let Some(pool) = self.source_enemy_pool.as_mut() {
            pool.retire(id, self.tick)?;
        }
        // Native Kill skips TrySpawnLandMine for source 7 (ordinary mine).
        if source != attribution::Source::DroppedLandMines {
            if let (Some(cfg), Some(state)) = (self.s.drop_mines, self.drop_mines.as_mut()) {
                state.death(
                    cfg,
                    self.tick,
                    e.body.ok_or("ordinary mine death position missing")?.point,
                )?;
            }
        }
        if let Some(m) = self.lifetime.as_mut() {
            m.death(
                self.tick
                    .checked_sub(e.reward.born_tick)
                    .ok_or("invalid birth tick")?,
                source,
            );
        }
        if let (Some(c), Some(u)) = (self.s.unique, self.unique.as_mut()) {
            if e.target.penalty_marked {
                u.metrics.penalty_live = u
                    .metrics
                    .penalty_live
                    .checked_sub(1)
                    .ok_or("penalty count underflow")?;
                if e.target.penalty_triggered {
                    u.metrics.penalty_triggered += 1;
                } else {
                    u.metrics.penalty_other_kills += 1;
                }
            }
            u.kill(c, self.tick, e.target.boss, e.kind())?;
        }
        if e.kind() == Some(roster::Kind::Saboteur) {
            let m = &mut self.fleet.as_mut().unwrap().metrics;
            m.active_cl_drains = m
                .active_cl_drains
                .checked_sub(e.fleet.drain)
                .ok_or("Saboteur restoration underflow")?;
            m.cl_levels_restored += e.fleet.drain;
        }
        if e.kind() == Some(roster::Kind::Overcharge) && e.fleet.reached {
            let raw = self.fleet_bolt(&e)?;
            let pc_overlap = self.s.unique.is_some_and(|c| c.collapse)
                && self
                    .s
                    .spatial
                    .zip(e.body)
                    .zip(self.uw_view(self.tick))
                    .is_some_and(|((g, b), v)| {
                        g.capture_epoch(b.point, false, v.bh, self.s.seed).is_some()
                    });
            let f = self.fleet.as_mut().unwrap();
            f.pending.push(fleet::Parting {
                target: e.target.clone(),
                raw,
                pc_overlap,
            });
            f.metrics.parting_queued += 1;
            f.metrics.parting_pending += 1;
        }

        let mut bh_now = false;
        let mut bh_ever = false;
        let mut sl_now = false;
        if let (Some(cfg), Some(g), Some(state), Some(b)) =
            (self.s.uw, self.s.spatial, self.uw.as_mut(), e.body)
        {
            let overlap = g
                .capture_epoch(b.point, false, state.view(self.tick).bh, self.s.seed)
                .is_some();
            let tag = e.bh_tagged || overlap;
            bh_now = overlap;
            bh_ever = tag;
            sl_now = cfg.lit(b.point, e.target.boss, self.tick);
            state.metrics.bh_overlap_kills += u64::from(overlap);
            state.metrics.bh_tagged_kills += u64::from(tag);
            state.metrics.spotlight_kills += u64::from(sl_now);
        }
        let mut bot_coins = 1.;
        let mut bot_cells = 1.;
        if let (Some(c), Some(s), Some(b)) = (self.s.support, self.support.as_mut(), e.body) {
            let (coins, cells, gold, both) = c.golden(self.tick, b.point);
            bot_coins = coins;
            bot_cells = cells;
            s.metrics.golden_kills += u64::from(gold);
            s.metrics.bot_golden_kills += u64::from(both);
            s.metrics.amplify_kills +=
                u64::from(c.amplify.is_some_and(|a| a.contains(self.tick, b.point)));
        }
        let digestor = self.workshop.as_ref().map_or(1., |s| s.digestor());
        let summon = e.reward.summon_cash_factor.unwrap_or(1.);
        if let Some(s) = self.workshop.as_mut() {
            let gt = if self.economy.as_ref().unwrap().gt_active(self.tick) {
                self.s.economy.unwrap().golden.map_or(1., |g| g.bonus)
            } else {
                1.
            };
            let kind = e.kind().unwrap_or(if e.target.boss {
                roster::Kind::Boss
            } else {
                roster::Kind::Basic
            });
            if summon == 1. {
                s.kill(kind, e.reward.born_wave, gt)?;
            } else {
                s.kill_with_summon(kind, e.reward.born_wave, gt, summon)?;
            }
        }
        let gilded = self
            .s
            .extra
            .zip(self.extra.as_mut())
            .is_some_and(|(c, u)| u.gilded(c));
        let bh_active = self.uw_view(self.tick).is_some_and(|v| v.bh.is_some());
        let mut gs_ratio = 1.;
        if let (Some(cfg), Some(state)) = (self.s.economy, self.economy.as_mut()) {
            let mut bh = match cfg.bh_policy {
                economy::BhPolicy::EverTagged => bh_ever,
                economy::BhPolicy::AtDeath => {
                    bh_now
                        || matches!(
                            source,
                            attribution::Source::BlackHole | attribution::Source::Consume
                        )
                }
            };
            let mut reward = e.reward;
            let mut orb = source == attribution::Source::Orb;
            if gilded {
                if !bh && bh_active {
                    bh = true;
                    gs_ratio *= cfg.bh_bonus;
                }
                if reward.dw_tags == 0 && state.dw_effect_active() {
                    reward.dw_coin_override = true;
                    gs_ratio *= cfg.dw_bonus;
                }
                if !orb && self.s.extra.unwrap().gs_orb {
                    orb = true;
                    gs_ratio *= cfg.orb_bonus;
                }
                if bot_coins == 1. {
                    if let Some(a) = self
                        .s
                        .support
                        .and_then(|c| c.golden)
                        .filter(|a| a.active(self.tick))
                    {
                        bot_coins = a.bonus;
                        gs_ratio *= a.bonus;
                    }
                }
            }
            let coins_before = state.metrics.kill_coins;
            let effect = state.kill(
                cfg,
                reward,
                self.wave,
                self.tick,
                bh,
                sl_now,
                orb,
                bot_coins,
                bot_cells,
                1. + self
                    .s
                    .control
                    .and_then(|c| c.bounty)
                    .map_or(0., |b| b.bonus * e.control.bounty_marks as f64),
                digestor,
            )?;
            if gs_ratio > 1. {
                let u = self.extra.as_mut().unwrap();
                u.metrics.gs_extended += 1;
                u.metrics.gs_marginal +=
                    (state.metrics.kill_coins - coins_before) * (1. - 1. / gs_ratio);
            }
            if let Some(c) = self.control.as_mut() {
                c.metrics.bounty_kills += u64::from(e.control.bounty_marks > 0);
                c.metrics.bounty_coins += effect.bounty_marginal;
            }
            if let Some(s) = self.support.as_mut() {
                s.metrics.bot_marginal += effect.bot_marginal;
                s.metrics.bot_cells_marginal += effect.bot_cells_marginal;
            }
            if effect.growth > 0. {
                self.apply_dw_health()?;
            }
        }
        if let Some(m) = self.roster_metrics.as_mut() {
            m.kill(e.kind().ok_or("missing typed enemy")?, source);
        }
        self.killed += 1;
        if let (Some(c), Some(state)) = (self.s.berserker, self.berserker.as_mut()) {
            // The spawn-time stat is unmixed with profile mitigation and hit growth.
            state.kill(c, e.damage)?;
        }
        if let Some(l) = self.accounting.as_mut() {
            l.kill(source);
        }
        if matches!(
            e.kind(),
            Some(roster::Kind::Scatter | roster::Kind::ScatterChild)
        ) && e.scatter_generation < 4
        {
            let g = self.s.spatial.ok_or("missing scatter geometry")?;
            let elite = g.elite.ok_or("missing scatter rules")?;
            let hp = (e.target.max_hp
                * 0.5
                * if e.scatter_generation == 0 {
                    elite.child_health_factor
                } else {
                    1.
                })
            .floor()
            .max(1.);
            if !hp.is_finite() {
                return Err("invalid scatter child health".into());
            }
            let mut row = e.typed.ok_or("missing scatter row")?;
            row.kind = roster::Kind::ScatterChild;
            let parent = e.body.ok_or("missing scatter body")?.point;
            let mut rules = self.s.rules;
            rules.armor = elite.child_armor;
            for point in elite.split_points(parent, e.scatter_generation, g.spawn_radius) {
                let mut body = g.spawn(0., self.tick);
                body.point = point;
                self.pending_children.push(Enemy {
                    target: Target::new(hp, e.target.basic_hp, false, rules),
                    damage: e.damage,
                    next_attack: NEVER,
                    body: Some(body),
                    typed: Some(row),
                    scatter_generation: e.scatter_generation + 1,
                    next_drain: NEVER,
                    nmp: 0.,
                    rend: 1.,
                    bh_tagged: self.bh_tagged_at_spawn(Some(body)),
                    poison: ordnance::Poison::default(),
                    missile_hits: 0,
                    reward: economy::Reward::default(),
                    shockwave: shockwave::Target::default(),
                    mine_stunned_until: 0,
                    control: control::Enemy::default(),
                    wall_thorn_hits: 0,
                    fleet: fleet::Enemy::default(),
                });
            }
        }
        Ok(())
    }
    fn flush_children(&mut self) -> Result<Option<End>, String> {
        let children = std::mem::take(&mut self.pending_children);
        for mut child in children {
            let count = self
                .enemy
                .values()
                .filter(|e| e.kind() == Some(roster::Kind::ScatterChild))
                .count();
            let m = self
                .roster_metrics
                .as_mut()
                .ok_or("missing child metrics")?;
            if count >= roster::Kind::ScatterChild.cap()
                || self
                    .source_enemy_pool
                    .as_mut()
                    .is_some_and(|p| p.pending_blocks(roster::Kind::ScatterChild))
            {
                self.dropped_spawns += 1;
                m.drop(roster::Kind::ScatterChild);
                continue;
            }
            if self.enemy.len() >= self.s.capacity {
                return Ok(Some(End::Capacity));
            }
            self.spawned += 1;
            m.spawn(roster::Kind::ScatterChild);
            child.reward = self.reward_at_spawn(roster::Kind::ScatterChild, self.tick);
            self.mark_penalty(&mut child.target);
            if let Some(pool) = self.source_enemy_pool.as_mut() {
                pool.take(self.spawned, roster::Kind::ScatterChild)?;
            }
            self.enemy.insert(self.spawned, child);
        }
        if !self.enemy.is_empty() && (self.next_motion == NEVER || self.s.source_sentry_phase) {
            if let Some(g) = self.s.spatial {
                self.next_motion = self.next_motion.min((self.tick / g.step + 1) * g.step);
            }
        }
        Ok(None)
    }
    fn next_drain(&self) -> u64 {
        if self.s.spatial.is_some_and(|g| g.elite.is_some()) {
            if self.s.vampire_drain_source_policy {
                self.enemy
                    .values()
                    .filter(|e| e.next_drain >= self.tick && self.tick >= e.stunned_until())
                    .map(|e| e.next_drain)
                    .min()
                    .unwrap_or(NEVER)
            } else {
                self.enemy
                    .values()
                    .map(|e| e.next_drain)
                    .min()
                    .unwrap_or(NEVER)
            }
        } else {
            NEVER
        }
    }
    fn next_vampire_stun_expiry(&self) -> u64 {
        // Unit-step motion already wakes at every expiry. Avoid an extra enemy
        // scan on that production path; coarse motion needs an independent wake.
        if !self.s.vampire_drain_source_policy
            || !self
                .s
                .spatial
                .is_some_and(|g| g.step > 1 && g.elite.is_some())
        {
            return NEVER;
        }
        self.enemy
            .values()
            .filter(|e| e.kind() == Some(roster::Kind::Vampire))
            .map(|e| e.stunned_until())
            .filter(|&until| until > self.tick)
            .min()
            .unwrap_or(NEVER)
    }
    fn drain_vampires(&mut self, t: u64, rules: Rules) -> Result<bool, String> {
        let Some(elite) = self.s.spatial.and_then(|g| g.elite) else {
            return Ok(false);
        };
        let due: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| (e.next_drain == t).then_some(id))
            .collect();
        for id in due {
            let shield = self.shield_at(id).map_or(1., |v| v.1);
            let e = self.enemy.get_mut(&id).ok_or("missing vampire")?;
            let b = e.body.ok_or("missing vampire body")?;
            if b.point.norm2() > elite.drain_radius * elite.drain_radius * (1. + 1e-12)
                || self.s.vampire_drain_source_policy && t < e.stunned_until()
            {
                e.next_drain = NEVER;
                continue;
            }
            let damage = self.survival.max_hp * elite.drain_fraction;
            let immune = t < self.survival.immune_until
                || self.s.vampire_drain_source_policy
                    && self.active_cards.is_some_and(|s| t < s.immune_until());
            if !damage.is_finite() {
                return Err("vampire drain overflow".into());
            }
            if !immune && damage >= self.survival.hp && !self.s.vampire_drain_source_policy {
                return Err("unverified lethal vampire drain life-saver policy".into());
            }
            let survival_trace_input = if self.survival_trace.is_some() {
                Some((
                    survival_trace::Site {
                        tick: t,
                        wave: self.wave,
                        attacker_kind: Some(roster::Kind::Vampire),
                        attacker_id: Some(id),
                        phase: survival_trace::Phase::VampireDrain,
                    },
                    survival_trace::Before {
                        health: self.survival.hp,
                        raw_to_survival: damage,
                        wall_standing: self.wall.as_ref().is_some_and(|w| w.standing()),
                        shield_meter: self.survival.shield_meter,
                        shield_locked_until: self.survival.shield_locked_until,
                    },
                ))
            } else {
                None
            };
            let hit = if immune {
                v30::HitResult {
                    saver: Saver::Immune,
                    damage: 0.,
                    dome_blocked: 0.,
                }
            } else if damage >= self.survival.hp {
                // Qualified author model: reuse DD -> SW, but drain bypasses
                // ES, Wall, Dome and defense. Keep the existing DD stream and
                // per-enemy decay; draw only for lethal, nonimmune drain.
                let mut defense = [0.; 36];
                defense[31..35].fill(1.);
                let mut drain_rules = rules;
                drain_rules.shield_charges = 0;
                drain_rules.dome_cd = 0;
                let dome_stacks = self.survival.dome_stacks;
                let hit = self.survival.hit(
                    damage,
                    &defense,
                    &mut e.target,
                    self.dd_rng.unit(),
                    t,
                    drain_rules,
                )?;
                // Author help explicitly says drain never resets the Dome.
                self.survival.dome_stacks = dome_stacks;
                hit
            } else {
                self.survival.hp -= damage;
                v30::HitResult {
                    saver: Saver::None,
                    damage,
                    dome_blocked: 0.,
                }
            };
            if let (Some(trace), Some((site, before))) =
                (self.survival_trace.as_mut(), survival_trace_input)
            {
                trace.observe(site, before, hit);
            }
            if let (Some(c), Some(state)) = (self.s.berserker, self.berserker.as_mut()) {
                state.observe_save(c, hit.saver, t);
            }
            if let Some(p) = self.s.progression {
                p.observe_save(self.wave, hit.saver, &mut self.sprint_cancelled_at);
            }
            if hit.saver == Saver::SecondWind {
                if let (Some(c), Some(state)) = (self.s.active_cards, self.active_cards.as_mut()) {
                    state.observe_second_wind(c, self.wave);
                }
                if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
                    w.second_wind(c, t);
                }
            }
            match hit.saver {
                Saver::DeathDefy => self.death_defies += 1,
                Saver::SecondWind => self.second_winds += 1,
                _ => {}
            }
            self.incoming += hit.damage;
            if hit.saver == Saver::SecondWind && self.s.second_wind_blast {
                let m = self
                    .roster_metrics
                    .as_mut()
                    .ok_or("missing vampire metrics")?;
                m.vampire_pulses += 1;
                m.vampire_damage += hit.damage;
                self.apply_second_wind_blast()?;
                return Ok(false); // Remaining due IDs were in the live snapshot.
            }
            let garlic = e
                .target
                .thorn_damage(e.target.max_hp * rules.thorns * elite.garlic_fraction * shield)?;
            self.thorns_damage += garlic;
            if let Some(l) = self.accounting.as_mut() {
                l.hit(attribution::Source::GarlicThorns, garlic);
            }
            let m = self
                .roster_metrics
                .as_mut()
                .ok_or("missing vampire metrics")?;
            m.vampire_pulses += 1;
            m.vampire_damage += hit.damage;
            m.garlic_damage += garlic;
            if e.target.hp <= 0. {
                self.kill_enemy(id, attribution::Source::GarlicThorns)?;
            } else {
                e.next_drain = t + elite.drain_interval;
            }
            if hit.saver == Saver::Dead {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Source arithmetic using only existing modeled flags/factors. No new
    /// Spot Reflect, flame-module, net or global RNG state invented.
    fn source_hit_factor(&self, id: u64, t: u64) -> Result<Option<f64>, String> {
        let Some(c) = self.s.source_hit_multiplier else {
            return Ok(None);
        };
        let e = self.enemy.get(&id).ok_or("source hit target missing")?;
        let p = e.body.ok_or("source hit geometry missing")?.point;
        let sl = self.s.uw.filter(|u| u.lit(p, e.target.boss, t));
        let spotlight = sl
            .map(|u| -> Result<_, String> {
                let light = if c.light_range > 0. {
                    Some(hit_multiplier::impetus(
                        c.stat,
                        c.distance(p),
                        c.light_range,
                        self.scout_factor() as f32,
                    )?)
                } else {
                    None
                };
                Ok((
                    u.sl_bonus
                        * self.profile_uw.spotlight_bonus_multiplier
                        * self.super_tower.spotlight,
                    light,
                ))
            })
            .transpose()?;
        let terms = hit_multiplier::Terms {
            shock: (e.target.stacks > 0).then_some((self.shock as f32, e.target.stacks as i32)),
            spotlight,
            amplify: self.s.support.map(|s| s.amplify(t, p) as f32),
            protector: self.shield_at(id).map(|v| v.0 as f32),
            shockwave: self
                .s
                .shockwave
                .and_then(|ring| e.shockwave.multiplier(ring, t)),
            wildfire: Some(e.control.wild(t) as f32),
            ..hit_multiplier::Terms::default()
        };
        Ok(Some(terms.calculate()?))
    }
    fn shield_at(&self, id: u64) -> Option<(f64, f64)> {
        self.roster?;
        let p = self.enemy.get(&id)?.body?.point;
        self.enemy
            .values()
            .filter_map(|e| {
                let spec = e.typed?;
                let center = e.body?.point;
                if spec.kind != roster::Kind::Protector
                    || p.dist2(center) > spec.shield_radius * spec.shield_radius
                {
                    return None;
                }
                Some((spec.shield_damage, spec.shield_thorns))
            })
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
    }
    fn spawn_typed(
        &mut self,
        row: roster::Spawn,
        t: u64,
        rules: Rules,
        preselected: bool,
    ) -> Result<Option<End>, String> {
        let count = self
            .enemy
            .values()
            .filter(|e| e.kind() == Some(row.kind))
            .count();
        let normal = self
            .enemy
            .values()
            .filter(|e| e.kind().is_some_and(|k| k.normal()))
            .count();
        if count >= row.kind.cap()
            || row.kind.normal() && normal >= 120
            || row.kind == roster::Kind::Protector && self.protector_spawned_wave && !preselected
            || self
                .source_enemy_pool
                .as_mut()
                .is_some_and(|p| p.pending_blocks(row.kind))
        {
            self.dropped_spawns += 1;
            self.roster_metrics
                .as_mut()
                .ok_or("missing typed metrics")?
                .drop(row.kind);
            return Ok(None);
        }
        if self.enemy.len() >= self.s.capacity {
            return Ok(Some(End::Capacity));
        }
        let basic = self.table[self.hl - 1].hp;
        let hp = (basic * row.hp_mult).floor();
        let damage = if row.kind == roster::Kind::Overcharge {
            self.table[0].damage
        } else if matches!(row.kind, roster::Kind::Commander | roster::Kind::Saboteur) {
            0.
        } else {
            self.table[self.al - 1].damage
        } * row.attack_mult;
        if !hp.is_finite() || hp <= 0. || !damage.is_finite() || damage < 0. {
            return Err("invalid typed enemy stats".into());
        }
        let g = self.s.spatial.ok_or("missing typed geometry")?;
        let body = g.spawn_sampled(&mut self.spawn_rng, t);
        self.spawned += 1;
        let id = self.spawned;
        if row.kind == roster::Kind::Boss {
            if let Some(r) = self.recovery_clock.as_mut() {
                r.boss_spawned = true;
            }
        }
        if row.kind == roster::Kind::Protector {
            self.protector_spawned_wave = true;
        }
        let reward = self.reward_at_spawn(row.kind, t);
        let mut target = Target::new(hp, basic, row.kind == roster::Kind::Boss, rules);
        self.mark_penalty(&mut target);
        if let Some(pool) = self.source_enemy_pool.as_mut() {
            pool.take(id, row.kind)?;
        }
        self.enemy.insert(
            id,
            Enemy {
                target,
                damage,
                next_attack: NEVER,
                body: Some(body),
                typed: Some(row),
                scatter_generation: 0,
                next_drain: NEVER,
                nmp: 0.,
                rend: 1.,
                bh_tagged: self.bh_tagged_at_spawn(Some(body)),
                poison: ordnance::Poison::default(),
                missile_hits: 0,
                reward,
                shockwave: shockwave::Target::default(),
                mine_stunned_until: 0,
                control: control::Enemy::default(),
                wall_thorn_hits: 0,
                fleet: fleet::Enemy::default(),
            },
        );
        self.roster_metrics
            .as_mut()
            .ok_or("missing typed metrics")?
            .spawn(row.kind);
        if self.next_motion == NEVER || self.s.source_sentry_phase {
            self.next_motion = self.next_motion.min((t / g.step + 1) * g.step);
        }
        Ok(None)
    }
    fn next_recovery(&self) -> u64 {
        self.recovery_clock.as_ref().map_or(NEVER, |r| r.next())
    }
    fn pickup_recovery(&mut self, t: u64) -> Result<(), String> {
        let before = self.survival.hp;
        let amount = self.s.package
            * self.upgrade_scale(workshop::HEALTH)
            * self.economy.as_ref().map_or(1., |s| s.metrics.dw_health)
            * self.profile_stats.health;
        if !amount.is_finite() {
            return Err("DW package overflow".into());
        }
        if self.recovery_clock.is_some() {
            if before < self.survival.max_hp * self.s.rules.max_recovery {
                self.survival.recovery(amount, self.s.rules);
            }
        } else {
            self.survival.recovery(amount, self.s.rules);
        }
        self.recoveries += 1;
        if let Some(r) = self.recovery_clock.as_mut() {
            r.metrics.healed += (self.survival.hp - before).max(0.);
        }
        if let (Some(e), Some(f), Some(state)) =
            (self.s.effects, self.s.firing_clock, self.effects.as_mut())
        {
            state.pickup(t, e, f.ticks_per_second);
        }
        if let (Some(cfg), Some(state)) = (self.s.uw, self.uw.as_mut()) {
            state.pickup(cfg);
            if let Some(s) = self.support.as_mut() {
                s.pickup(cfg.gcomp_cut);
            }
            if let Some(e) = self.economy.as_mut() {
                e.pickup(cfg.gcomp_cut);
            }
            if let Some(o) = self.ordnance.as_mut() {
                o.pickup(cfg.gcomp_cut);
            }
            state.metrics.gcomp_dome_activations += self.survival.cut_dome(
                t,
                cfg.gcomp_cut,
                self.s.dome_schedule.at(self.wave, self.s.rules),
            )?;
        }
        Ok(())
    }
    fn clean_attacks(&mut self) {
        while let Some(&Reverse((t, id))) = self.attacks.peek() {
            if self.enemy.get(&id).map(|e| e.next_attack) == Some(t) {
                break;
            }
            self.attacks.pop();
        }
    }
    fn next_drop_mines(&self) -> u64 {
        self.drop_mines.as_ref().map_or(NEVER, |m| m.next())
    }
    fn next(&mut self) -> u64 {
        self.clean_attacks();
        // A shot with no live target consumes no RNG and cannot change combat state.
        // Keep its global cadence, jumping only to the next spawn or wave boundary.
        if self.firing_clock.is_none() && self.enemy.is_empty() {
            let wake = self
                .next_wave
                .min(self.next_spawn)
                .min(self.next_boss)
                .min(self.next_roster())
                .min(self.next_recovery())
                .min(self.next_uw())
                .min(self.next_ordnance())
                .min(self.next_economy())
                .min(self.next_support())
                .min(self.next_control())
                .min(self.next_wall())
                .min(self.next_unique())
                .min(self.next_extra());
            if self.next_shot < wake {
                let gaps = (wake - self.next_shot).div_ceil(self.s.shot_gap);
                self.next_shot += gaps * self.s.shot_gap;
            }
        }
        let a = self.attacks.peek().map(|x| x.0 .0).unwrap_or(NEVER);
        self.next_wave
            .min(self.next_spawn)
            .min(self.next_boss)
            .min(self.next_shot)
            .min(self.next_motion)
            .min(self.next_roster())
            .min(self.next_drain())
            .min(self.next_vampire_stun_expiry())
            .min(self.next_recovery())
            .min(self.next_uw())
            .min(self.next_ordnance())
            .min(self.next_economy())
            .min(self.next_support())
            .min(self.next_control())
            .min(self.next_wall())
            .min(self.next_unique())
            .min(self.next_extra())
            .min(self.next_drop_mines())
            .min(a)
    }
    fn finish(&self, end: End) -> Result<Outcome, String> {
        if self.source_enemy_pool.as_ref().is_some_and(|p| !p.valid()) {
            return Err("invalid source enemy pool conservation".into());
        }
        let y = Outcome {
            end,
            wave: self.wave,
            tick: self.tick,
            hp: self.survival.hp,
            spawned: self.spawned,
            killed: self.killed,
            remaining: self.enemy.len(),
            cl_hits: self.cl_hits,
            lifetime: self.lifetime.map(|mut m| {
                m.live_ticks = self
                    .enemy
                    .values()
                    .map(|e| u128::from(self.tick.saturating_sub(e.reward.born_tick)))
                    .sum();
                m
            }),
            cl_procs: self.cl_procs,
            shock_hits: self.shock_hits,
            smite_damage: self.smite_damage,
            cl_damage: self.cl_damage,
            incoming: self.incoming,
            recoveries: self.recoveries,
            enemy_attacks: self.enemy_attacks,
            event_ticks: self.event_ticks,
            projectile_damage: self.projectile_damage,
            thorns_damage: self.thorns_damage,
            dome_blocked: self.dome_blocked,
            death_defies: self.death_defies,
            shield_saves: self.shield_saves,
            second_winds: self.second_winds,
            dropped_spawns: self.dropped_spawns,
            profile_levels: if self.profile.is_some()
                || self.s.progression.is_some()
                || self.workshop.is_some()
            {
                Some((self.hl, self.al))
            } else {
                None
            },
            spatial: self.spatial_metrics,
            roster: self.roster_metrics,
            progression: self.progression_metrics,
            els_clock: self.els_clock.map(|s| s.metrics),
            source_els: (self.s.els_source_f32_tier > 0).then(|| {
                (
                    self.s.els_source_f32_tier,
                    [self.variable_h.remainder(), self.variable_a.remainder()],
                )
            }),
            clock_policy: self
                .s
                .progression
                .filter(|p| {
                    p.policy != progression::SkipPolicy::Independent || p.sprint_stop_on_save
                })
                .map(|p| (p.policy, p.sprint_stop_on_save, self.sprint_cancelled_at)),
            accounting: self.accounting,
            projectile_ledger: self.projectile_ledger.clone(),
            shockwave: self.shockwave,
            active_cards: self.active_cards.map(|s| s.metrics),
            chrono_loop: self.chrono_loop,
            second_wind_blast: self.second_wind_blast,
            energy_shield_repel: self.energy_shield_repel,
            survival_trace: self.survival_trace,
            combat_profile: self.profile.is_some_and(|p| p.combat_orb_max().is_some()),
            projectile_frames: self.frame_metrics,
            firing_clock: self.firing_clock.map(|c| c.metrics),
            effects: self.effects.map(|e| e.metrics),
            dropped_mines: self.drop_mines.as_ref().map(|m| m.metrics),
            source_hit_multiplier: self.s.source_hit_multiplier,
            source_uw_power: self.s.source_uw_power,
            source_target_range: self.s.source_target_range,
            source_pool_metrics: self.source_enemy_pool.as_ref().map(|p| p.metrics),
            source_spawn_metrics: self.source_spawn_schedule.as_ref().map(|s| s.metrics),
            contact_audit: self
                .contact_audit
                .as_ref()
                .map(|a| a.snapshot(self.enemy.values().map(|e| &e.reward))),
            source_orb_metrics: self.source_orb_metrics,
            source_bh_metrics: self.source_bh.as_ref().map(|s| s.metrics),
            ray_metrics: self.ray.as_ref().map(|s| s.metrics),
            source_attack_cache: self.source_attack_cache,
            source_cl_contact: self
                .s
                .source_cl_contact
                .map(|c| (c, self.source_cl_metrics)),
            source_rend_contact: self
                .s
                .effects
                .and_then(|e| e.source_rend)
                .zip(self.effects)
                .map(|(c, s)| (s.source_rend, c)),
            recovery_clock: self
                .recovery_clock
                .as_ref()
                .zip(self.s.recovery_clock)
                .map(|(x, c)| x.summary(c)),
            uw: self.uw.as_ref().map(|u| u.metrics),
            ordnance: self.ordnance.as_ref().map(|x| x.snapshot()),
            economy: self.economy.as_ref().map(|x| x.metrics),
            support: self
                .support
                .as_ref()
                .zip(self.s.support)
                .map(|(s, c)| s.snapshot(c, self.tick)),
            control: self.control.as_ref().map(|c| c.metrics),
            workshop: self.workshop.as_ref().map(|s| s.metrics),
            source_workshop_stats: self
                .workshop
                .as_ref()
                .map(|w| w.source_stats())
                .transpose()?
                .flatten(),
            source_workshop_batch: self
                .workshop
                .as_ref()
                .is_some_and(|s| s.cfg.source_pool.is_some()),
            wall: self.wall.as_ref().map(|w| w.metrics),
            fleet: self.fleet.as_ref().map(|f| f.metrics),
            unique: self.unique.map(|u| u.metrics),
            berserker: self
                .berserker
                .map(|state| state.snapshot(self.tick, self.berserker_reference_damage())),
            extra: self
                .extra
                .as_ref()
                .zip(self.s.extra)
                .map(|(u, c)| u.snapshot(c, self.tick)),
            dome_health_damage_reset: self.s.rules.dome_health_damage_reset,
            dome_skip_bonus: self.s.dome_skip_bonus.then_some([
                self.survival.dome_clock_activations,
                self.survival.dome_skip_activations,
                self.survival.dome_stacks,
            ]),
        };
        if let Some(a) = &y.projectile_ledger {
            let f = y.projectile_frames.ok_or("missing projectile metrics")?;
            let k = y
                .accounting
                .ok_or("missing hit accounting")?
                .row(attribution::Source::Projectile)
                .kills;
            if a.first_swamp_contacts > y.spawned
                || a.first_swamp_contacts > y.ordnance.as_ref().map_or(0, |m| m.ps_entries)
                || !a.valid(f.contact_groups, f.landed_hits, k, y.projectile_damage)
            {
                return Err("projectile accounting mismatch".into());
            }
        }
        if y.active_cards.is_some_and(|m| {
            m.demon_active_ticks > y.tick
                || m.nuke_kills > y.killed
                || !m.nuke_hp_removed.is_finite()
                || m.nuke_hp_removed < 0.
        }) || y
            .berserker
            .is_some_and(|m| !m.valid(y.killed, y.death_defies))
            || y.chrono_loop.is_some_and(|m| !m.valid())
            || y.els_clock.is_some_and(|m| !m.valid(y.wave))
            || y.extra.is_some_and(|m| {
                !m.valid(y.tick) || m.attack_kills > y.killed || m.gs_rolls > y.killed
            })
            || y.unique.is_some_and(|m| {
                !m.valid(y.tick)
                    || m.penalty_marked > y.spawned
                    || m.penalty_triggered + m.penalty_other_kills > y.killed
                    || m.penalty_live > y.remaining as u64
            })
            || y.fleet.is_some_and(|m| !m.valid())
            || y.wall.is_some_and(|m| {
                !m.valid(y.tick, y.killed)
                    || m.thorn_hp > y.thorns_damage * (1. + 1e-12)
                    || m.hits > y.enemy_attacks
            })
            || y.workshop
                .is_some_and(|m| !m.valid(self.s.workshop.unwrap()))
            || y.control
                .is_some_and(|m| !m.valid() || m.bounty_kills > y.killed)
            || y.support.is_some_and(|m| {
                !m.valid() || m.golden_kills > y.killed || m.amplify_kills > y.killed
            })
            || y.economy.is_some_and(|m| {
                !m.valid() || m.dw_tagged_kills > y.killed || m.gt_active_ticks > y.tick
            })
            || y.ordnance.is_some_and(|m| !m.valid())
            || y.uw.is_some_and(|m| {
                !m.valid()
                    || m.bh_tagged_kills > y.killed
                    || m.bh_overlap_kills > m.bh_tagged_kills
                    || m.spotlight_kills > y.killed
            })
            || y.recovery_clock
                .is_some_and(|m| !m.valid() || m.arrived != y.recoveries)
            || y.effects.is_some_and(|m| !m.valid())
            || y.source_cl_contact
                .is_some_and(|(_, m)| !m.valid(y.cl_procs, y.cl_hits))
            || y.source_pool_metrics.is_some_and(|m| {
                m.allocations != y.spawned
                    || m.releases + m.pending != y.killed
                    || m.live != y.remaining as u64
            })
            || y.ray_metrics
                .is_some_and(|m| y.accounting.as_ref().is_none_or(|l| !m.valid(l, y.spawned)))
            || y.source_bh_metrics.is_some_and(|m| !m.valid(y.spawned))
            || y.source_spawn_metrics.is_some_and(|m| !m.valid())
            || y.contact_audit.as_ref().is_some_and(|a| {
                y.accounting.as_ref().is_none_or(|l| {
                    y.projectile_frames
                        .is_none_or(|p| !a.valid(l, y.remaining, p.unique_projectile_enemies))
                })
            })
            || y.source_orb_metrics
                .is_some_and(|m| m.unique_hits > m.contact_callbacks || m.unique_hits > y.spawned)
            || y.source_attack_cache.is_some_and(|c| !c.valid())
            || y.dropped_mines.is_some_and(|m| {
                !m.valid()
                    || m.rolls + m.kills != y.killed
                    || y.accounting.is_none_or(|l| {
                        l.row(attribution::Source::DroppedLandMines).kills != m.kills
                    })
            })
            || y.firing_clock.is_some_and(|m| {
                m.due_main_shots
                    != m.frame_limited_shots
                        + m.no_target_shots
                        + y.projectile_frames.unwrap().main_shots
            })
            || y.second_wind_blast
                .is_some_and(|m| !m.valid(y.second_winds, y.killed))
            || y.energy_shield_repel
                .is_some_and(|m| !m.valid(y.shield_saves))
            || y.survival_trace.is_some_and(|trace| {
                !trace.valid(
                    y.end == End::Dead,
                    y.tick,
                    y.wave,
                    y.shield_saves,
                    y.death_defies,
                    y.second_winds,
                )
            })
            || y.accounting.is_some_and(|l| !l.valid(y.killed))
            || y.roster
                .as_ref()
                .zip(y.lifetime.as_ref())
                .is_some_and(|(m, l)| !m.matches_sources(&l.source_kills))
            || y.progression.is_some_and(|m| !m.valid(y.wave))
            || y.roster
                .is_some_and(|m| !m.valid(y.spawned, y.killed, y.dropped_spawns))
            || y.spatial.is_some_and(|m| {
                !m.orb_damage.is_finite()
                    || m.orb_damage < 0.
                    || m.extensions
                        .is_some_and(|e| !e.electron_damage.is_finite() || e.electron_damage < 0.)
            })
            || y.spawned != y.killed + y.remaining as u64
            || [
                y.hp,
                y.smite_damage,
                y.cl_damage,
                y.incoming,
                y.projectile_damage,
                y.thorns_damage,
                y.dome_blocked,
            ]
            .iter()
            .any(|v| !v.is_finite() || *v < 0.0)
        {
            return Err("invalid outcome/conservation".into());
        }
        Ok(y)
    }
    fn priority_rank(c: targeting::Config, u: Option<uw::Config>, e: &Enemy, t: u64) -> u8 {
        let lit = c.needs_spotlight(e.kind(), e.target.boss)
            && e.body
                .is_some_and(|b| u.is_some_and(|u| u.lit(b.point, e.target.boss, t)));
        c.rank(e.kind(), e.target.boss, lit)
    }
    fn scan_rank(&self, id: u64) -> u64 {
        self.source_enemy_pool.as_ref().map_or(id, |p| p.rank(id))
    }
    fn select_target(&self) -> Option<u64> {
        let Some(g) = self.s.spatial else {
            return self.enemy.keys().next().copied();
        };
        self.enemy
            .iter()
            .filter_map(|(&id, e)| {
                let p = e.body?.point;
                if !self
                    .s
                    .source_target_range
                    .map_or_else(|| g.in_range(p), |r| r.main(p))
                {
                    return None;
                }
                Some((
                    id,
                    self.s
                        .targeting
                        .map_or(if g.boss_first && !e.target.boss { 1 } else { 0 }, |c| {
                            Self::priority_rank(c, self.s.uw, e, self.tick)
                        }),
                    self.s
                        .source_target_range
                        .map_or_else(|| p.norm2(), |r| f64::from(r.distance2(p))),
                ))
            })
            .min_by(|a, b| {
                a.1.cmp(&b.1)
                    .then(a.2.total_cmp(&b.2))
                    .then_with(|| self.scan_rank(a.0).cmp(&self.scan_rank(b.0)))
            })
            .map(|x| x.0)
    }
    fn cl_targets(&self, source: u64, origin: Option<spatial::Point>) -> Vec<u64> {
        let n = self.quantity.floor() as usize;
        if let Some(origin) = origin {
            let mut ids: Vec<_> = self
                .enemy
                .iter()
                .filter(|(id, _)| **id != source)
                .filter_map(|(&id, e)| e.body.map(|b| (id, origin.dist2(b.point))))
                .collect();
            if self.source_enemy_pool.is_some() || self.s.source_target_range.is_some() {
                if let Some(r) = self.s.source_target_range {
                    for (id, d) in &mut ids {
                        let p = self.enemy[id].body.unwrap().point;
                        let x = (origin.x / r.units) as f32 - (p.x / r.units) as f32;
                        let y = (origin.y / r.units) as f32 - (p.y / r.units) as f32;
                        *d = f64::from((x * x + y * y).sqrt());
                    }
                }
                ids.sort_by(|a, b| {
                    a.1.total_cmp(&b.1)
                        .then_with(|| self.scan_rank(a.0).cmp(&self.scan_rank(b.0)))
                });
            } else {
                ids.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            }
            ids.into_iter().take(n).map(|x| x.0).collect()
        } else {
            self.enemy
                .keys()
                .filter(|id| **id != source)
                .take(n)
                .copied()
                .collect()
        }
    }
    fn cast_chain(
        &mut self,
        source: u64,
        origin: Option<spatial::Point>,
        cl_damage: f64,
        source_mult: f64,
    ) -> Result<(), String> {
        self.cast_chain_with_hits(source, origin, cl_damage, source_mult, None)
    }
    fn cast_chain_with_hits(
        &mut self,
        source: u64,
        origin: Option<spatial::Point>,
        cl_damage: f64,
        source_mult: f64,
        residual: Option<f32>,
    ) -> Result<(), String> {
        let factor = self.fleet_cl_factor();
        if factor == 0. {
            if let Some(f) = self.fleet.as_mut() {
                f.metrics.cl_disabled_casts += 1;
            }
            return Ok(());
        }
        // With explicit cache terms, reconstruct native origin-power order
        // rather than reverse-engineering a multiplier from observed damage.
        if let Some(cfg) = self.s.source_uw_power {
            let residual = residual.ok_or("integrated CL requires residual budget")?;
            let p = self
                .s
                .projectile_frames
                .ok_or("integrated CL requires projectile stats")?;
            let critical = if p.ultimate_chance > 0.
                && (self.ultimate_rng.unit() as f32) < p.ultimate_chance as f32
            {
                self.frame_metrics.as_mut().unwrap().ultimate_crits += 1;
                Some(p.ultimate_factor as f32)
            } else {
                None
            };
            let power = cfg.cl_power(
                self.c[1] * self.tower_damage_scale(),
                source_mult,
                self.combat_profile_row().map_or(1., |r| r.cl),
                [self.c[2], self.c[3], self.c[4], self.c[5]],
                [self.super_tower.uw, self.super_tower.cl_extra],
                residual,
                critical,
            )?;
            return self.cast_source_chain(source, origin, power, 1., residual);
        }
        let cl_damage = cl_damage * factor * self.super_tower.uw * self.super_tower.cl_extra;
        if self.s.source_cl_contact.is_some() {
            let mut power = cl_damage;
            if let Some(p) = self.s.projectile_frames {
                if p.ultimate_chance > 0.
                    && (self.ultimate_rng.unit() as f32) < p.ultimate_chance as f32
                {
                    power *= f64::from(p.ultimate_factor as f32);
                    self.frame_metrics.as_mut().unwrap().ultimate_crits += 1;
                }
            }
            return self.cast_source_chain(
                source,
                origin,
                power,
                source_mult,
                residual.ok_or("missing source CL residual")?,
            );
        }
        if let Some(p) = self.s.projectile_frames {
            if let Some(factor) = p.ultimate_crit(&mut self.ultimate_rng) {
                self.frame_metrics.as_mut().unwrap().ultimate_crits += 1;
                return self.cast_chain_damage(
                    source,
                    origin,
                    cl_damage * factor,
                    source_mult,
                    residual,
                );
            }
        }
        self.cast_chain_damage(source, origin, cl_damage, source_mult, residual)
    }
    /// Source path: source power only, then each selected target's
    /// normal bolt (armor/HP/Shock/Thunder), then its independent Smite callback.
    /// Dead pending native objects are not retained in this model; skip their
    /// possible post-lethal callbacks instead of creating duplicate kills.
    fn cast_source_chain(
        &mut self,
        source: u64,
        origin: Option<spatial::Point>,
        power: f64,
        source_mult: f64,
        residual: f32,
    ) -> Result<(), String> {
        let cfg = self.s.source_cl_contact.ok_or("missing source CL config")?;
        let cap = if self.s.rules.chain_thunder > 0 {
            cfg.thunder_cap
        } else {
            0.
        };
        self.cl_procs += 1;
        let ids = self.cl_targets(source, origin);
        if ids.is_empty() {
            self.source_cl_metrics.empty_casts += 1;
        }
        for id in ids {
            self.source_cl_target(id, power * source_mult, residual, true, cap)?;
        }
        // Native unique branch is after all ordinary + Smite target callbacks.
        if self.s.rules.dimension_core_p > 0. {
            self.source_cl_metrics.dc_rolls += 1;
            if (self.dc_rng.unit() as f32) <= 0.6_f32 {
                if self.enemy.contains_key(&source) {
                    self.source_cl_metrics.dc_origin_hits += 1;
                    self.source_cl_target(source, power * source_mult, residual, false, cap)?;
                } else {
                    self.source_cl_metrics.dc_missing_origin += 1;
                }
            }
        }
        Ok(())
    }
    fn source_cl_target(
        &mut self,
        id: u64,
        power: f64,
        residual: f32,
        allow_smite: bool,
        cap: f32,
    ) -> Result<(), String> {
        let e = self
            .enemy
            .get_mut(&id)
            .ok_or("source bolt target vanished")?;
        let scatter = (self.s.scatter_cl_amp > 0.
            && matches!(
                e.kind(),
                Some(roster::Kind::Scatter | roster::Kind::ScatterChild)
            ))
        .then_some(self.s.scatter_cl_amp);
        let marked = e.target.penalty_marked;
        let (dealt, raw, armored) = e.target.source_bolt(power, scatter)?;
        self.source_cl_metrics.reported_cl_damage += if armored {
            0.
        } else if marked {
            raw
        } else {
            dealt
        };
        self.cl_damage += dealt;
        self.cl_hits += 1;
        if let Some(l) = self.accounting.as_mut() {
            l.hit(attribution::Source::ChainLightning, dealt);
        }
        if let Some(m) = self.lifetime.as_mut() {
            m.record_cl(&mut e.reward);
        }
        self.source_cl_metrics.ordinary_armor += u64::from(armored);
        if !armored && e.target.hp > 0. {
            if self.c[21] == 1. && self.s.shock_cap > 0 {
                self.source_cl_metrics.ordinary_shock_rolls += 1;
                if source_cl::shock(self.shock_rng.unit() as f32, self.s.shock_p as f32, 1) {
                    e.target.stacks = if self.s.rules.dimension_core_p > 0. {
                        (e.target.stacks + 1).min(self.s.shock_cap)
                    } else {
                        1
                    };
                    self.shock_hits += 1;
                    self.source_cl_metrics.ordinary_shock_successes += 1;
                }
            }
            e.target.source_thunder(raw, cap)?;
        }
        // Native dispatch tests Smite separately after each ordinary
        // callback, even at zero residual. Consume the draw on a killed
        // target, but do not mutate a freed/reused object.
        let smite_ok = if allow_smite && self.c[26] >= 0. {
            self.source_cl_metrics.smite_rolls += 1;
            let ok = f64::from(self.smite_rng.unit() as f32) <= self.chance;
            self.source_cl_metrics.smite_successes += u64::from(ok);
            ok
        } else {
            false
        };
        let mut last = attribution::Source::ChainLightning;
        if e.target.hp > 0. && smite_ok && residual > 0. && e.target.smite_hits < 100 {
            let attempts = (residual.ceil() as u32).min(100 - e.target.smite_hits);
            let absorbed = e.target.armor.min(attempts);
            let remaining = attempts - absorbed;
            let basis = self.s.smite_perks.map_or(e.target.basic_hp, |p| {
                p.basis(e.target.basic_hp, e.target.boss, self.wave)
            });
            let before = e.target.thunder_damage;
            let d = e
                .target
                .smite_group_basis(self.c[26], true, residual, basis)?;
            e.target.thunder_damage = before;
            self.source_cl_metrics.smite_attempts += attempts as u64;
            self.source_cl_metrics.smite_absorbed += absorbed as u64;
            self.smite_damage += d;
            self.source_cl_metrics.reported_smite_damage += if marked {
                combat::smite_hit(self.c[26], basis, remaining as f64)
            } else {
                d
            };
            if let Some(l) = self.accounting.as_mut() {
                l.hit(attribution::Source::Smite, d);
            }
            if d > 0. {
                last = attribution::Source::Smite;
            }
            if remaining > 0 && e.target.hp > 0. {
                if self.c[21] == 1. && self.s.shock_cap > 0 && e.target.stacks == 0 {
                    self.source_cl_metrics.smite_shock_rolls += 1;
                    if source_cl::shock(
                        self.shock_rng.unit() as f32,
                        self.s.shock_p as f32,
                        remaining,
                    ) {
                        e.target.stacks = 1;
                        self.shock_hits += 1;
                        self.source_cl_metrics.smite_shock_successes += 1;
                    }
                }
                e.target
                    .source_thunder(combat::smite_hit(self.c[26], basis, remaining as f64), cap)?;
            }
        }
        if e.target.hp <= 0. {
            self.kill_enemy(id, last)?;
        }
        Ok(())
    }
    fn cast_chain_damage(
        &mut self,
        source: u64,
        origin: Option<spatial::Point>,
        cl_damage: f64,
        source_mult: f64,
        residual: Option<f32>,
    ) -> Result<(), String> {
        self.cl_procs += 1;
        let mut ids = self.cl_targets(source, origin);
        if self.enemy.contains_key(&source) && self.dc_rng.chance(self.s.rules.dimension_core_p) {
            ids.push(source)
        }
        for id in ids {
            let e = self.enemy.get_mut(&id).ok_or("bolt target vanished")?;
            let damage = if self.s.scatter_cl_amp > 0.
                && matches!(
                    e.kind(),
                    Some(roster::Kind::Scatter | roster::Kind::ScatterChild)
                ) {
                e.target
                    .scatter_bolt(cl_damage * source_mult, self.s.scatter_cl_amp)?
            } else {
                e.target.bolt(cl_damage * source_mult)?
            };
            let damage = if residual == Some(0.) && cl_damage == 0. {
                // The regular bolt above still performs Scatter bookkeeping.
                // Model nonnegative zero contacts; negative source residuals
                // are intentionally not allowed to heal targets here.
                e.target.zero_bolt_contact()
            } else {
                damage
            };
            self.cl_damage += damage;
            let mut last_source = attribution::Source::ChainLightning;
            if let Some(l) = self.accounting.as_mut() {
                l.hit(last_source, damage);
            }
            self.cl_hits += 1;
            if let Some(m) = self.lifetime.as_mut() {
                m.record_cl(&mut e.reward);
            }
            if e.target.hp > 0.
                && self.c[21] == 1.0
                && self.s.shock_cap > 0
                && self.shock_rng.chance(self.s.shock_p)
            {
                e.target.stacks = (e.target.stacks + 1).min(self.s.shock_cap);
                self.shock_hits += 1;
            }
            if self.c[26] >= 0.
                && e.target.hp > 0.
                && residual != Some(0.)
                && !(self.s.lss_group_smite && residual.is_some() && id == source)
            {
                let success = self.smite_rng.chance(self.chance);
                let damage = if let Some(n) = residual.filter(|_| self.s.lss_group_smite) {
                    if let Some(p) = self.s.smite_perks {
                        let basis = p.basis(e.target.basic_hp, e.target.boss, self.wave);
                        e.target.smite_group_basis(self.c[26], success, n, basis)?
                    } else {
                        e.target.smite_group(self.c[26], success, n)?
                    }
                } else {
                    e.target.smite(self.c[26], success)?
                };
                self.smite_damage += damage;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::Smite, damage);
                }
                if damage > 0. {
                    last_source = attribution::Source::Smite;
                }
            }
            if e.target.hp <= 0. {
                self.kill_enemy(id, last_source)?;
            }
        }
        Ok(())
    }
    fn projectile_candidates(&self) -> Vec<projectiles::Candidate> {
        let mut candidates: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| {
                e.body
                    .map(|b| projectiles::Candidate { id, point: b.point })
            })
            .collect();
        if self.source_enemy_pool.is_some() {
            candidates.sort_by_key(|c| self.scan_rank(c.id));
        }
        candidates
    }
    /// One aggregated target contact in LSS, or one hit in per-contact proxy.
    /// Returns pre-hit origin and multiplier, plus whether any other enemy existed.
    fn resolve_death_ray(&mut self, t: u64) -> Result<(), String> {
        let Some(cfg) = self.s.death_ray else {
            return Ok(());
        };
        let state = self.ray.as_mut().ok_or("missing Death Ray state")?;
        let Some(arc) = state.advance(cfg, self.wave, t)? else {
            return Ok(());
        };
        let mut contacts = Vec::new();
        for (&id, e) in &self.enemy {
            if e.target.boss || e.kind().is_some_and(|k| k.orb_immune()) {
                continue;
            }
            let p = e.body.ok_or("missing Death Ray position")?.point;
            let n = state.contacts(arc, id, p);
            if n > 0 {
                contacts.push((id, n));
            }
        }
        for (id, n) in contacts {
            if self.shield_at(id).is_some() {
                continue;
            }
            let e = self.enemy.get_mut(&id).ok_or("missing Death Ray enemy")?;
            let metrics = &mut self.ray.as_mut().unwrap().metrics;
            if !e.reward.death_ray_seen {
                metrics.unique += 1;
                e.reward.death_ray_seen = true;
            }
            for _ in 0..n {
                let d = e.target.weapon_hit(e.target.max_hp * cfg.fraction, false)?;
                self.accounting
                    .as_mut()
                    .ok_or("missing Death Ray ledger")?
                    .hit(attribution::Source::DeathRay, d);
                metrics.contacts += 1;
                metrics.hp += d;
                if e.target.hp <= 0. {
                    metrics.kills += 1;
                    self.kill_enemy(id, attribution::Source::DeathRay)?;
                    break;
                }
            }
        }
        Ok(())
    }
    fn projectile_contact(
        &mut self,
        id: u64,
        count: u32,
        weight: f64,
        projectile: f64,
        crit: f64,
    ) -> Result<Option<(spatial::Point, f64, bool, Option<(f32, f32)>)>, String> {
        let Some(e) = self.enemy.get(&id) else {
            return Ok(None);
        };
        let origin = e.body.ok_or("missing frame geometry")?.point;
        let others = self.enemy.len() > 1;
        let shield = self.shield_at(id).map_or(1., |v| v.0);
        let mult = shield
            * if e.target.stacks > 0 {
                combat::shock_stack(self.shock, e.target.stacks as f64)
            } else {
                1.
            };
        let mult = if let Some(cfg) = self.s.uw {
            mult * cfg.spotlight(
                origin,
                e.target.boss,
                self.tick,
                self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
            )
        } else {
            mult
        };
        let mult = mult
            * self.s.support.map_or(1., |c| c.amplify(self.tick, origin))
            * e.control.wild(self.tick);
        let mult = self.source_hit_factor(id, self.tick)?.unwrap_or(mult);
        let echo = self
            .s
            .control
            .map_or(1., |c| c.echo_factor(self.s.support, self.tick, origin));
        if echo > 1. {
            let m = &mut self.control.as_mut().unwrap().metrics;
            m.echo_contacts += 1;
            m.echo_extra_weight += weight * (echo - 1.);
        }
        let f = self.scout_factor();
        let distance = if let Some(c) = self.s.source_hit_multiplier.filter(|c| c.direct) {
            f64::from(hit_multiplier::impetus(
                c.stat,
                c.distance(origin),
                1.,
                f as f32,
            )?)
        } else {
            self.s
                .spatial
                .unwrap()
                .projectile_multiplier_with_scout(origin, f)
        };
        let audit = self.projectile_ledger.is_some();
        let demon = audit && self.active_projectile_factor() > 1.;
        let lit = audit
            && self
                .s
                .uw
                .is_some_and(|u| u.lit(origin, e.target.boss, self.tick));
        let e = self.enemy.get_mut(&id).ok_or("frame target missing")?;
        let previous_projectile_contact = e.reward.projectile_seen;
        if self.s.projectile_frames.is_some_and(|p| p.source_grouped) && !e.reward.projectile_seen {
            e.reward.projectile_seen = true;
            self.frame_metrics
                .as_mut()
                .unwrap()
                .unique_projectile_enemies += 1;
        }
        let base =
            projectile * self.super_tower.projectile * mult * distance * weight * crit * echo;
        // Isolate the direct-damage rule: do not change CL roll/count policy,
        // Rend rolls or knockback here. Keep disabled and no-armor paths exact.
        let original_hits = (count as f32) * (echo as f32);
        let mut remaining_hits = original_hits;
        let base = if self.s.lss_group_armor && e.target.armor > 0 && !e.target.penalty_marked {
            if !base.is_finite() || base < 0. {
                return Err("invalid LSS group damage".into());
            }
            remaining_hits = e.target.consume_lss_armor(original_hits)?;
            base * f64::from(remaining_hits / original_hits)
        } else {
            base
        };
        let without_rend = if e.target.penalty_marked && base > 0. {
            e.target.hp
        } else {
            base.min(e.target.hp)
        };
        let offered = if self.effects.is_some() {
            base * e.rend
        } else {
            base
        };
        let damage = e.target.weapon_hit(offered, true)?;
        if let Some(ledger) = &mut self.projectile_ledger {
            let entry = projectile_ledger::Hit {
                stack: e.rend,
                demon,
                lit,
                hits: count,
                shielded: shield < 1.,
                super_crit: crit > f64::from(self.s.projectile_frames.unwrap().crit_factor as f32),
                killed: e.target.hp <= 0.,
                base,
                offered,
                removed: damage,
                without_rend,
            };
            let range = self.s.spatial.unwrap().range;
            let kind = e.kind().or(e.target.boss.then_some(roster::Kind::Boss));
            ledger.record_target(
                kind,
                previous_projectile_contact,
                origin.norm2() / (range * range),
                &entry,
            );
            ledger.add(entry);
        }
        if let Some(state) = self.effects.as_mut() {
            state.record_hit(damage, without_rend)?;
        }
        self.projectile_damage += damage;
        if let Some(l) = self.accounting.as_mut() {
            l.hit(attribution::Source::Projectile, damage);
        }
        self.spatial_metrics.as_mut().unwrap().projectile_shots += count as u64;
        let m = self.frame_metrics.as_mut().unwrap();
        m.contact_groups += 1;
        m.landed_hits += count as u64;
        if e.target.hp <= 0. {
            self.kill_enemy(id, attribution::Source::Projectile)?;
        }
        Ok(Some((
            origin,
            mult,
            others,
            self.s
                .lss_residual_cl
                .then_some((original_hits, remaining_hits)),
        )))
    }
    fn frame_knockback(&mut self, id: u64, t: u64) -> Result<(), String> {
        let view = self.uw_view(t);
        if let Some(e) = self.enemy.get_mut(&id) {
            let g = self.s.spatial.unwrap();
            if self.knockback_rng.chance(g.knockback_chance) {
                let mut k = e.motion_for(g, self.s.uw);
                if e.kind().is_some_and(|k| k.fleet())
                    && self.s.projectile_frames.is_some_and(|p| p.lss)
                {
                    k.kb_immune = true;
                }
                if {
                    let b = e.body.as_mut().ok_or("missing projectile body")?;
                    if let Some(v) = view {
                        let held = g
                            .capture_epoch(b.point, k.bh_immune, v.bh, self.s.seed)
                            .is_some();
                        g.knockback_if(b, k, t, held)
                    } else {
                        g.knockback_typed(b, k, t, self.s.seed)
                    }
                } {
                    self.spatial_metrics.as_mut().unwrap().knockbacks += 1;
                    e.next_attack = NEVER;
                }
            }
        }
        Ok(())
    }
    fn frame_cl(
        &mut self,
        id: u64,
        origin: spatial::Point,
        mult: f64,
        others: bool,
        n: u32,
        cl_damage: f64,
        t: u64,
        budget: Option<(f32, f32)>,
    ) -> Result<(), String> {
        let n = (n as f64
            * self
                .s
                .control
                .map_or(1., |c| c.echo_factor(self.s.support, t, origin)))
        .floor() as u32;
        if self.s.source_cl_contact.is_some() {
            let (original, residual) = budget.ok_or("source CL requires original/residual hits")?;
            if original > 0.
                && self.chance > 0.
                && self.s.source_uw_power.is_none_or(|c| c.cl_active)
            {
                let (success, draws) =
                    source_cl::first_success(self.chance, original, || self.cl_rng.unit() as f32)?;
                self.frame_metrics.as_mut().unwrap().cl_rolls += 1;
                self.source_cl_metrics.groups += 1;
                self.source_cl_metrics.draws += draws;
                if success {
                    self.source_cl_metrics.successes += 1;
                    let current = if self.enemy.contains_key(&id) {
                        self.source_hit_factor(id, t)?.unwrap_or(mult)
                    } else {
                        self.source_cl_metrics.dead_origin_snapshots += 1;
                        mult
                    };
                    self.cast_chain_with_hits(
                        id,
                        Some(origin),
                        cl_damage * f64::from(residual),
                        current,
                        Some(residual),
                    )?;
                }
            }
        } else if others && self.enemy.keys().any(|other| *other != id) {
            self.frame_metrics.as_mut().unwrap().cl_rolls += 1;
            if self.cl_rng.chance(projectiles::grouped_chance(
                self.chance,
                budget.map_or(n, |(original, _)| original.ceil() as u32),
            )) {
                let residual = budget.map(|(_, remaining)| remaining);
                self.cast_chain_with_hits(
                    id,
                    Some(origin),
                    cl_damage * residual.map_or(n as f64, f64::from),
                    mult,
                    residual,
                )?;
            }
        }
        // Sample the current modeled BH state, not the historical BH reward tag.
        // Native special Tank/Protector and unique-module branches are not
        // included in the ordinary gate proxy; no global Unity RNG parity.
        let source = self.s.effects.and_then(|fx| fx.source_rend);
        let grouped = self.s.projectile_frames.is_some_and(|p| p.lss);
        let eligible =
            source.is_none_or(|c| {
                self.enemy.get(&id).is_some_and(|e| {
                    let in_bh = self.s.spatial.zip(e.body).zip(self.uw_view(t)).is_some_and(
                        |((g, b), v)| {
                            g.capture_epoch(
                                b.point,
                                e.motion_for(g, self.s.uw).bh_immune,
                                v.bh,
                                self.s.seed,
                            )
                            .is_some()
                        },
                    );
                    c.eligible(e.kind(), e.target.boss, in_bh, grouped)
                })
            });
        self.frame_knockback(id, t)?;
        if let (Some(mut cfg), Some(state), Some(enemy)) = (
            self.s.effects,
            self.effects.as_mut(),
            self.enemy.get_mut(&id),
        ) {
            let cached_rend = self
                .source_attack_cache
                .and_then(|c| c.current)
                .map_or(self.profile_rend, |s| s.rend);
            if let Some(row) = cached_rend {
                cfg.rend_chance = row.chance;
                cfg.rend_step = row.increment;
            }
            if let Some(source) = source {
                if !eligible {
                    state.source_rend.gated += 1;
                    return Ok(());
                }
                let (original, remaining) = if grouped {
                    budget.ok_or("source Rend group missing residual budget")?
                } else {
                    (1., 1.)
                };
                let r = source.apply(
                    enemy.rend,
                    cfg.rend_chance,
                    cfg.rend_step,
                    original,
                    remaining,
                    || (self.rend_rng.unit() * 100.) as u32,
                )?;
                enemy.rend = r.next;
                state.metrics.rend_procs += u64::from(r.proc);
                state.source_rend.eligible += 1;
                state.source_rend.draws += r.draws;
                state.source_rend.cap_assignments += u64::from(r.cap_assignment);
                state.source_rend.zero_residual_successes += u64::from(r.proc && remaining == 0.);
            } else {
                let (next, proc, havoc) = cfg.rend(enemy.rend, &mut self.rend_rng);
                enemy.rend = next;
                state.metrics.rend_procs += u64::from(proc);
                state.metrics.havoc_jumps += u64::from(havoc);
            }
        }
        Ok(())
    }
    fn resolve_projectile_frame(
        &mut self,
        p: projectiles::Config,
        t: u64,
        projectile: f64,
        cl_damage: f64,
    ) -> Result<(), String> {
        if projectile == 0. {
            if let Some(clock) = self.firing_clock.as_mut() {
                clock.no_target(p.shots);
            }
            return Ok(());
        }
        let Some(main) = self.select_target() else {
            if let Some(clock) = self.firing_clock.as_mut() {
                clock.no_target(p.shots);
            }
            return Ok(());
        };
        let candidates = self.projectile_candidates();
        let g = self.s.spatial.unwrap();
        let mut roots = vec![(main, p.shots)];
        let multi = if p.source_grouped {
            (self.projectile_rng.unit() * 100.) as f32 <= (p.multi_chance * 100.) as f32
        } else {
            self.projectile_rng.chance(p.multi_chance)
        };
        if multi {
            roots.extend(
                if let Some(r) = self.s.source_target_range {
                    let closest = candidates
                        .iter()
                        .filter(|c| r.main(c.point))
                        .min_by(|a, b| {
                            r.distance2(a.point)
                                .total_cmp(&r.distance2(b.point))
                                .then_with(|| self.scan_rank(a.id).cmp(&self.scan_rank(b.id)))
                        })
                        .map(|c| c.id);
                    candidates
                        .iter()
                        .filter(|c| Some(c.id) != closest && r.multi(c.point))
                        .take((p.multi_targets - 1) as usize)
                        .map(|c| c.id)
                        .collect::<Vec<_>>()
                } else {
                    projectiles::additional(&candidates, g.range, (p.multi_targets - 1) as usize)
                }
                .into_iter()
                .map(|id| (id, if p.source_grouped { p.shots } else { 1 })),
            );
        }
        if let (Some(clock), Some(cfg)) = (self.firing_clock.as_mut(), self.s.firing_clock) {
            clock.fired(t, cfg, roots.len(), &mut self.rapid_rng);
        }
        let m = self.frame_metrics.as_mut().unwrap();
        m.frames += 1;
        m.main_shots += p.shots as u64;
        m.multishot_shots +=
            (roots.len() - 1) as u64 * if p.source_grouped { p.shots as u64 } else { 1 };
        if p.source_grouped {
            let circles = if p.source_raycast_units > 0. {
                candidates
                    .iter()
                    .filter_map(|c| {
                        let e = self.enemy.get(&c.id)?;
                        Some((
                            *c,
                            spatial::enemy_collider_radius(
                                e.kind().unwrap_or(if e.target.boss {
                                    roster::Kind::Boss
                                } else {
                                    roster::Kind::Basic
                                }),
                                e.scatter_generation,
                                p.source_raycast_units,
                            ),
                        ))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let mut direct = Vec::new();
            for (id, count) in roots {
                if self.contact_audit.is_some() {
                    self.enemy
                        .get_mut(&id)
                        .ok_or("missing audit root")?
                        .reward
                        .exposure
                        .selected();
                }
                let origin = candidates
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or("missing source root")?
                    .point;
                let target = if circles.is_empty() {
                    id
                } else if p.policy == projectiles::ContactPolicy::Legacy {
                    projectiles::legacy_raycast_target(id, origin, &circles)
                } else {
                    projectiles::raycast_target(id, origin, &circles)
                };
                self.frame_metrics.as_mut().unwrap().raycast_redirects += u64::from(target != id);
                direct.push(projectiles::Contact {
                    id: target,
                    count,
                    weight: count as f64,
                });
            }
            let direct = projectiles::source_groups(direct);
            let mut contacts = direct
                .iter()
                .map(|(id, g)| projectiles::Contact {
                    id: *id,
                    count: g.count,
                    weight: g.weight,
                })
                .collect::<Vec<_>>();
            let mut cursor = p
                .policy
                .cyclic()
                .then(|| projectiles::PoolCursor::new(self.s.seed, t));
            for (id, root) in direct {
                let offset = cursor.as_mut().map_or(0, |c| c.advance(candidates.len()));
                let mut from = candidates
                    .iter()
                    .find(|c| c.id == id)
                    .copied()
                    .ok_or("missing source bounce root")?;
                let mut seen = std::collections::BTreeSet::from([id]);
                let hops = projectiles::source_hops(p.bounce_chance, p.bounce_hops, || {
                    (self.projectile_rng.unit() * 100.) as u32
                });
                for hop in 1..=hops {
                    let next = if let Some((stat, units)) = p.source_bounce_stat {
                        projectiles::source_bounce_bound(
                            &candidates,
                            from.point,
                            &seen,
                            stat,
                            units,
                            offset,
                        )
                    } else {
                        projectiles::source_bounce(&candidates, from.point, &seen, p.bounce_radius)
                    };
                    let Some(next) = next else {
                        break;
                    };
                    seen.insert(next.id);
                    from = next;
                    contacts.push(projectiles::Contact {
                        id: next.id,
                        count: root.count,
                        weight: root.weight
                            * f64::from((1_f32 + p.bounce_bonus as f32).powi(hop as i32)),
                    });
                    self.frame_metrics.as_mut().unwrap().bounce_hits += root.count as u64;
                }
            }
            for (id, group) in projectiles::source_groups(contacts) {
                let crit =
                    p.source_crit(&mut self.crit_rng, &mut self.guaranteed_source_super_crits);
                if let Some((origin, mult, others, budget)) =
                    self.projectile_contact(id, group.count, group.weight, projectile, crit)?
                {
                    self.frame_cl(id, origin, mult, others, group.count, cl_damage, t, budget)?;
                }
            }
        } else if p.lss {
            // One direct group and at most one bounce chain per distinct direct root.
            // Snapshot planning, equal target-frame crit, and grouped armor contact are model conventions.
            let direct = projectiles::groups(
                roots
                    .into_iter()
                    .map(|(id, count)| projectiles::Contact {
                        id,
                        count,
                        weight: count as f64,
                    })
                    .collect(),
            );
            let mut contacts = Vec::new();
            for (id, root) in direct {
                contacts.push(projectiles::Contact {
                    id,
                    count: root.count,
                    weight: root.weight,
                });
                let Some(mut from) = candidates.iter().find(|c| c.id == id).copied() else {
                    continue;
                };
                let mut seen = std::collections::BTreeSet::from([id]);
                for hop in 1..=p.bounce_hops {
                    if !self.projectile_rng.chance(p.bounce_chance) {
                        break;
                    }
                    let Some(next) =
                        projectiles::bounce(&candidates, from.point, &seen, p.bounce_radius)
                    else {
                        break;
                    };
                    seen.insert(next.id);
                    from = next;
                    contacts.push(projectiles::Contact {
                        id: next.id,
                        count: root.count,
                        weight: root.weight * (1. + p.bounce_bonus).powi(hop as i32),
                    });
                    self.frame_metrics.as_mut().unwrap().bounce_hits += root.count as u64;
                }
            }
            let mut landed = Vec::new();
            for (id, group) in projectiles::groups(contacts) {
                let crit = p.crit(&mut self.crit_rng);
                if let Some((origin, mult, others, budget)) =
                    self.projectile_contact(id, group.count, group.weight, projectile, crit)?
                {
                    if self.s.lss_sequential_targets {
                        // Source local order: complete one target callback, then
                        // advance the outer collection iterator. The model's
                        // stable ID ordering is still not Unity enumerator parity.
                        self.frame_cl(id, origin, mult, others, group.count, cl_damage, t, budget)?;
                    } else {
                        landed.push((id, origin, mult, others, group.count, budget));
                    }
                }
            }
            for (id, origin, mult, others, n, budget) in landed {
                self.frame_cl(id, origin, mult, others, n, cl_damage, t, budget)?;
            }
        } else {
            // Instant-contact approximation for non-LSS, not a projectile-flight simulation.
            for (id, _) in roots {
                let crit = p.crit(&mut self.crit_rng);
                let Some((mut origin, mult, others, budget)) =
                    self.projectile_contact(id, 1, 1., projectile, crit)?
                else {
                    continue;
                };
                self.frame_cl(id, origin, mult, others, 1, cl_damage, t, budget)?;
                let mut seen = std::collections::BTreeSet::from([id]);
                for hop in 1..=p.bounce_hops {
                    if !self.projectile_rng.chance(p.bounce_chance) {
                        break;
                    }
                    let Some(next) = projectiles::bounce(
                        &self.projectile_candidates(),
                        origin,
                        &seen,
                        p.bounce_radius,
                    ) else {
                        break;
                    };
                    seen.insert(next.id);
                    let Some((point, mult, others, budget)) = self.projectile_contact(
                        next.id,
                        1,
                        (1. + p.bounce_bonus).powi(hop as i32),
                        projectile,
                        crit,
                    )?
                    else {
                        break;
                    };
                    self.frame_metrics.as_mut().unwrap().bounce_hits += 1;
                    self.frame_cl(next.id, point, mult, others, 1, cl_damage, t, budget)?;
                    origin = point;
                }
            }
        }
        let draining = if self.effects.is_some() {
            self.next_drain() != NEVER
        } else {
            false
        };
        if let (Some(cfg), Some(state)) = (self.s.effects, self.effects.as_mut()) {
            state.heal_frame(cfg, &mut self.survival.hp, self.survival.max_hp, draining)?;
        }
        Ok(())
    }
    fn combat_profile_row(&self) -> Option<profile::CombatRow> {
        self.effective.and_then(|r| r.combat)
    }
    fn bh_perk_ticks(&self) -> u64 {
        if self.s.source_bh_perk_wave > 0 && self.wave >= self.s.source_bh_perk_wave {
            self.s.source_bh_perk_ticks
        } else {
            0
        }
    }
    fn effective_geometry(&self) -> Option<spatial::Config> {
        self.s.spatial.map(|mut g| {
            g.field.duration += self.profile_cf_duration_extra;
            g.hole.duration += self.bh_perk_ticks();
            if let Some(r) = self.combat_profile_row() {
                for (ring, n) in g.rings.iter_mut().zip(r.orbs) {
                    ring.count = n;
                }
            }
            g
        })
    }
    fn reset_changed_ring_latches(&mut self, previous: Option<spatial::Config>) {
        if let (Some(a), Some(b)) = (previous, self.effective_geometry()) {
            for i in 0..2 {
                if a.rings[i].count != b.rings[i].count {
                    for e in self.enemy.values_mut() {
                        if let Some(body) = e.body.as_mut() {
                            body.reset_orb_ring(i);
                        }
                    }
                }
            }
        }
    }
    fn bh_damage(&mut self, g: spatial::Config, u: uw::Update) -> Result<(), String> {
        let Some(cfg) = self.s.uw else { return Ok(()) };
        if self.source_bh.is_some() {
            return Ok(());
        }
        for (epoch, consume) in [(u.pulse, false), (u.closed, true)] {
            let Some(epoch) = epoch else { continue };
            let fraction = if consume {
                cfg.consume
            } else {
                cfg.bh_fraction
            };
            if fraction == 0. {
                continue;
            }
            let holes = g.hole_frame(Some(epoch), self.s.seed);
            let mut dead = Vec::new();
            for (&id, e) in &mut self.enemy {
                let k = e.motion_for(g, Some(cfg));
                let b = e.body.ok_or("missing BH body")?;
                if k.bh_immune || holes.center(b.point).is_none() {
                    continue;
                }
                e.bh_tagged = true;
                let damage = if consume {
                    if let Some(d) = e.target.trigger_penalty() {
                        d
                    } else {
                        let d = (e.target.basic_hp * fraction).min(e.target.hp);
                        e.target.hp -= d;
                        d
                    }
                } else {
                    e.target.weapon_hit(e.target.max_hp * fraction, false)?
                };
                let m = &mut self.uw.as_mut().unwrap().metrics;
                let source = if consume {
                    m.consume_hits += 1;
                    m.consume_hp += damage;
                    attribution::Source::Consume
                } else {
                    m.bh_hits += 1;
                    m.bh_hp += damage;
                    attribution::Source::BlackHole
                };
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(source, damage);
                }
                if e.target.hp <= 0. {
                    dead.push((id, source));
                }
            }
            for (id, source) in dead {
                self.kill_enemy(id, source)?;
            }
        }
        Ok(())
    }
    // The game's collider entry sets a lifetime unique flag even for immune
    // types. A center-overlap sample is only our declared geometry proxy.
    fn source_bh_collider_sample(&mut self, g: spatial::Config, t: u64) {
        let Some(state) = self.source_bh.as_mut() else {
            return;
        };
        let physics = self.s.source_pool_physics_ticks.max(1);
        if t % physics != 0 {
            return;
        }
        let epoch = self.uw.as_ref().and_then(|u| u.view(t).bh);
        let holes = g.hole_frame(epoch, self.s.seed);
        for e in self.enemy.values_mut() {
            if e.body.is_some_and(|b| holes.center(b.point).is_some()) && !e.reward.bh_seen {
                e.reward.bh_seen = true;
                state.metrics.unique_collider_hits += 1;
            }
        }
    }
    fn source_bh_update(&mut self, t: u64) -> Result<(), String> {
        let Some(cfg) = self.s.source_bh_hit else {
            return Ok(());
        };
        let g = self
            .effective_geometry()
            .ok_or("missing source BH geometry")?;
        let u = self.s.uw.unwrap();
        let epoch = self.uw_view(t).and_then(|v| v.bh);
        let holes = g.hole_frame(epoch, self.s.seed);
        let protect = self.source_bh.as_ref().unwrap().protector_active;
        let shields: Vec<_> = if protect {
            self.enemy
                .values()
                .filter_map(|e| {
                    if e.kind() == Some(roster::Kind::Protector) {
                        e.body.map(|b| b.point)
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut ids: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| {
                let p = e.body?.point;
                let k = e.kind().unwrap_or(if e.target.boss {
                    roster::Kind::Boss
                } else {
                    roster::Kind::Basic
                });
                (source_bh::eligible(k) && holes.center(p).is_some()).then_some(id)
            })
            .collect();
        if self.source_enemy_pool.is_some() {
            ids.sort_by_key(|id| self.scan_rank(*id));
        }
        {
            let m = &mut self.source_bh.as_mut().unwrap().metrics;
            m.update_frames += 1;
            m.protector_frames += u64::from(protect);
        }
        for id in ids {
            let slot = self.scan_rank(id);
            let Some(e) = self.enemy.get_mut(&id) else {
                continue;
            };
            let k = e.kind().unwrap_or(roster::Kind::Basic);
            let state = self.source_bh.as_mut().unwrap();
            if !state.due(t, &mut e.reward.bh_deadline, slot)? {
                continue;
            }
            // For the ordinary T16 proxy use the explicitly supplied protector
            // radius while the BC flag is on; exact inProtector collider unbound.
            let protected = protect
                && (k == roster::Kind::Protector
                    || e.body.is_some_and(|b| {
                        shields.iter().any(|p| {
                            b.point.dist2(*p) <= cfg.protector_radius * cfg.protector_radius
                        })
                    }));
            if protected {
                state.metrics.protector_skips += 1;
                continue;
            }
            if e.motion_for(g, Some(u)).bh_immune {
                state.metrics.immune_skips += 1;
                continue;
            }
            e.bh_tagged = true;
            if !e.reward.bh_seen {
                e.reward.bh_seen = true;
                state.metrics.unique_collider_hits += 1;
            }
            if !e.reward.bh_damage_seen {
                e.reward.bh_damage_seen = true;
                state.metrics.unique_damage_hits += 1;
            }
            let (damage, reported, armor) = source_bh::hit(&mut e.target, u.bh_fraction)?;
            state.metrics.armor_hits += u64::from(armor);
            state.metrics.hp_hits += u64::from(!armor);
            state.metrics.hp_removed += damage;
            state.metrics.reported_damage += reported;
            let m = &mut self.uw.as_mut().unwrap().metrics;
            m.bh_hits += 1;
            m.bh_hp += damage;
            if let Some(l) = self.accounting.as_mut() {
                l.hit(attribution::Source::BlackHole, damage);
            }
            if e.target.hp <= 0. {
                self.kill_enemy(id, attribution::Source::BlackHole)?;
            }
        }
        self.source_bh.as_mut().unwrap().end_update(t);
        Ok(())
    }
    /// A separate UW hit: destination-target shock, protection and Spotlight;
    /// no projectile Rend or CL proc. Effective base damage is supplied explicitly.
    fn ordnance_hit(
        &mut self,
        id: u64,
        base: f64,
        source: attribution::Source,
    ) -> Result<(), String> {
        let Some(cfg) = self.s.ordnance else {
            return Err("missing ordnance config".into());
        };
        let Some(e) = self.enemy.get(&id) else {
            return Ok(());
        };
        let p = e.body.ok_or("missing ordnance body")?.point;
        let poison_factor = if source == attribution::Source::PoisonSwamp {
            let step = if cfg.ps_rend_fraction > 0.
                && cfg
                    .swamp
                    .and_then(|s| s.rule)
                    .is_some_and(ordnance::SwampRule::product)
            {
                Some(
                    self.source_attack_cache
                        .and_then(|cache| cache.current)
                        .and_then(|snapshot| snapshot.rend)
                        .or(self.profile_rend)
                        .ok_or("missing live Swamp Rend increment")?
                        .increment,
                )
            } else {
                None
            };
            cfg.swamp_rend(e.kind(), e.target.boss, e.rend, step)
        } else {
            1.
        };
        let mut amount = base
            * self.tower_damage_scale()
            * self.super_tower.uw
            * self.shield_at(id).map_or(1., |r| r.0);
        if source == attribution::Source::PoisonSwamp {
            amount *= poison_factor;
        }
        if e.target.stacks > 0 {
            amount *= combat::shock_stack(self.shock, e.target.stacks as f64);
        }
        if let Some(u) = self.s.uw {
            amount *= u.spotlight(
                p,
                e.target.boss,
                self.tick,
                self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
            );
        }
        amount *=
            self.s.support.map_or(1., |c| c.amplify(self.tick, p)) * e.control.wild(self.tick);
        if let Some(factor) = self.source_hit_factor(id, self.tick)? {
            amount = base * self.tower_damage_scale() * self.super_tower.uw * factor;
            if source == attribution::Source::PoisonSwamp {
                amount *= poison_factor;
            }
        }
        if e.target.armor == 0 && cfg.crit_chance > 0. && self.ordnance_rng.chance(cfg.crit_chance)
        {
            amount *= cfg.crit_factor;
            self.ordnance.as_mut().unwrap().metrics.ultimate_crits += 1;
        }
        let e = self.enemy.get_mut(&id).unwrap();
        let damage = e.target.weapon_hit(amount, false)?;
        let m = &mut self.ordnance.as_mut().unwrap().metrics;
        match source {
            attribution::Source::PoisonSwamp => m.ps_hp += damage,
            attribution::Source::SmartMissiles => {
                m.sm_hits += 1;
                m.sm_hp += damage;
            }
            _ => return Err("invalid ordnance source".into()),
        }
        if let Some(l) = self.accounting.as_mut() {
            l.hit(source, damage);
        }
        if e.target.hp <= 0. {
            self.kill_enemy(id, source)?;
        }
        Ok(())
    }
    fn swamp_effects(&mut self, t: u64, c: ordnance::Swamp) -> Result<(), String> {
        let mut ids = std::mem::take(&mut self.ordnance.as_mut().unwrap().scratch_ids);
        ids.clear();
        ids.extend(self.enemy.keys().copied());
        for id in ids.iter().copied() {
            let point = self.enemy[&id].body.ok_or("missing poison body")?.point;
            let mask = self.ordnance.as_ref().unwrap().mask(point);
            let poison = &mut self.enemy.get_mut(&id).unwrap().poison;
            let first = !poison.poisoned();
            let n = poison.enter(mask, t, c);
            // Poison persists across exits. Count the enemy once before a
            // possible lethal entry, even when multiple zones overlap.
            if first && n > 0 {
                if let Some(ledger) = &mut self.projectile_ledger {
                    ledger.first_swamp_contacts += 1;
                }
            }
            for zone in 0..n {
                if !self.enemy.contains_key(&id) {
                    break;
                }
                self.ordnance.as_mut().unwrap().metrics.ps_entries += 1;
                // A new zone can stun an already poisoned enemy. It does not
                // grant a second initial hit or restart the existing timer.
                if c.rule.is_none()
                    || c.rule == Some(ordnance::SwampRule::Product)
                    || (first && zone == 0)
                {
                    self.ordnance.as_mut().unwrap().metrics.ps_entry_hits += 1;
                    self.ordnance_hit(id, c.damage, attribution::Source::PoisonSwamp)?;
                }
                if let Some(e) = self.enemy.get_mut(&id) {
                    if c.stun_chance > 0. && self.ordnance_rng.chance(c.stun_chance) {
                        let duration = e.control.stun_duration(
                            self.s.control,
                            if e.kind().is_some_and(|k| k.fleet()) {
                                c.stun_ticks / 2
                            } else {
                                c.stun_ticks
                            },
                        );
                        e.poison.stunned_until = e.poison.stunned_until.max(t + duration);
                        e.next_attack = NEVER;
                        self.ordnance.as_mut().unwrap().metrics.ps_stuns += 1;
                    }
                }
            }
            if let Some(e) = self.enemy.get_mut(&id) {
                if let Some(d) = e.poison.pulse(t, c, t == self.next_shot) {
                    self.ordnance.as_mut().unwrap().metrics.ps_pulses += 1;
                    self.ordnance_hit(id, d, attribution::Source::PoisonSwamp)?;
                }
            }
        }
        ids.clear();
        self.ordnance.as_mut().unwrap().scratch_ids = ids;
        Ok(())
    }
    fn missile_effects(&mut self, t: u64, c: ordnance::Missiles) -> Result<(), String> {
        let state = self.ordnance.as_mut().unwrap();
        let mut flight = std::mem::take(&mut state.flight);
        let mut surviving = std::mem::take(&mut state.scratch_flight);
        surviving.clear();
        let mut targets = std::mem::take(&mut state.scratch_targets);
        targets.clear();
        if !flight.is_empty() {
            targets.extend(
                self.enemy.iter().filter_map(|(&id, e)| {
                    e.body.map(|b| ordnance::TargetPoint { id, p: b.point })
                }),
            );
        }
        let mut redirect = None;
        for mut m in flight.drain(..) {
            if let Some(id) = redirect {
                if !m.tactical {
                    m.lock(id);
                    self.extra.as_mut().unwrap().metrics.tactical_retargets += 1;
                }
            }
            if t >= m.expires {
                self.ordnance.as_mut().unwrap().metrics.sm_expired += 1;
                continue;
            }

            if let Some(hit) = m.travel(c, &targets) {
                self.ordnance.as_mut().unwrap().metrics.sm_impacts += 1;
                let victims: Vec<_> = targets
                    .iter()
                    .filter(|x| {
                        x.id == hit.direct
                            || c.blast > 0. && x.p.dist2(hit.point) <= c.blast * c.blast
                    })
                    .map(|x| x.id)
                    .collect();
                let killed_before = self.killed;
                for id in victims {
                    if let Some(e) = self.enemy.get_mut(&id) {
                        let multiplier = ordnance::missile_multiplier(e.missile_hits, c.amplifier);
                        e.missile_hits += 1;
                        self.ordnance_hit(
                            id,
                            c.damage * multiplier,
                            attribution::Source::SmartMissiles,
                        )?;
                    }
                }
                if self.killed != killed_before {
                    targets.retain(|x| self.enemy.contains_key(&x.id));
                }
                if m.tactical {
                    let u = self.extra.as_mut().ok_or("tactical impact without state")?;
                    u.metrics.tactical_impacts += 1;
                    if self.enemy.contains_key(&hit.direct) {
                        redirect = Some(hit.direct);
                        for m in &mut surviving {
                            if !m.tactical {
                                m.lock(hit.direct);
                                u.metrics.tactical_retargets += 1;
                            }
                        }
                    }
                }
            } else {
                surviving.push(m);
            }
        }
        let state = self.ordnance.as_mut().unwrap();
        state.flight = surviving;
        state.scratch_flight = flight;
        state.scratch_targets = targets;
        state.launch(t, c);
        Ok(())
    }
    fn resolve_extra(&mut self, t: u64, rules: Rules) -> Result<Option<End>, String> {
        let Some(c) = self.s.extra else {
            return Ok(None);
        };
        if c.summon.is_some() && self.extra.as_ref().unwrap().templates.is_none() {
            return Err("Summon requires bound ordinary trace templates".into());
        }
        let (tb, attack, spawn) = self.extra.as_mut().unwrap().due(c, t);
        if let Some(row) = spawn {
            let before = self.spawned;
            if let Some(end) = self.spawn_typed(row, t, rules, false)? {
                self.extra.as_mut().unwrap().metrics.summon_dropped += 1;
                return Ok(Some(end));
            }
            let m = &mut self.extra.as_mut().unwrap().metrics;
            if self.spawned > before {
                m.summon_accepted += 1;
            } else {
                m.summon_dropped += 1;
            }
        }
        if attack {
            let a = c.attack.unwrap();
            let center = a.pulse.center(t);
            let mut ids: Vec<_> = self
                .enemy
                .iter()
                .filter_map(|(&id, e)| {
                    let p = e.body?.point;
                    let d = p.dist2(center);
                    (d <= a.pulse.radius * a.pulse.radius).then_some((d, id))
                })
                .collect();
            ids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, id) in ids.into_iter().take(a.targets as usize) {
                let e = self.enemy.get_mut(&id).unwrap();
                let raw = (e.target.max_hp - e.target.hp).max(0.)
                    * a.fraction
                    * if e.target.boss { 0.5 } else { 1. };
                let damage = e.target.weapon_hit(raw, false)?;
                let m = &mut self.extra.as_mut().unwrap().metrics;
                m.attack_hits += 1;
                m.attack_hp += damage;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::GuardianAttack, damage);
                }
                if e.target.hp <= 0. {
                    m.attack_kills += 1;
                    self.kill_enemy(id, attribution::Source::GuardianAttack)?;
                }
            }
        }
        if tb {
            let boss_first = self.s.spatial.unwrap().boss_first;
            let target = self
                .enemy
                .iter()
                .filter_map(|(&id, e)| {
                    Some((
                        id,
                        e.missile_hits,
                        if boss_first && !e.target.boss { 1 } else { 0 },
                        e.body?.point.norm2(),
                    ))
                })
                .min_by(|a, b| {
                    b.1.cmp(&a.1)
                        .then(a.2.cmp(&b.2))
                        .then(a.3.total_cmp(&b.3))
                        .then(a.0.cmp(&b.0))
                })
                .map(|x| x.0);
            if let Some(id) = target {
                let sm = self.s.ordnance.unwrap().missiles.unwrap();
                if self.ordnance.as_mut().unwrap().launch_tactical(t, sm, id) {
                    self.extra.as_mut().unwrap().metrics.tactical_launched += 1;
                }
            }
        }
        Ok(None)
    }
    fn resolve_control(&mut self, t: u64) -> Result<(), String> {
        let Some(c) = self.s.control else {
            return Ok(());
        };
        let (f, h, b) = self.control.as_mut().unwrap().due(c, t);
        if b {
            let cfg = c.bounty.unwrap();
            let center = cfg.pulse.center(t);
            let mut ids: Vec<_> = self
                .enemy
                .iter()
                .filter_map(|(&id, e)| {
                    if e.kind()
                        .map_or(!e.target.boss, |k| k == roster::Kind::Basic || k.fleet())
                    {
                        return None;
                    }
                    let p = e.body?.point;
                    let d = p.dist2(center);
                    (d <= cfg.pulse.radius * cfg.pulse.radius).then_some((d, id))
                })
                .collect();
            ids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, id) in ids.into_iter().take(cfg.targets as usize) {
                let e = self.enemy.get_mut(&id).unwrap();
                e.control.bounty_marks += 1;
                self.control.as_mut().unwrap().metrics.bounty_marks += 1;
            }
        }
        if f {
            let cfg = c.flame.unwrap();
            for e in self.enemy.values_mut() {
                let p = e.body.ok_or("missing Flame Bot body")?.point;
                if cfg.pulse.covers(t, p) {
                    let bot = self.s.support.map_or(1., |s| s.bot_factor(t, p));
                    e.control
                        .flame(cfg, t, c.tps, bot, control::power(self.s.support, t, p));
                    self.control.as_mut().unwrap().metrics.flame_marks += 1;
                }
            }
        }
        if h {
            let cfg = c.thunder.unwrap();
            for e in self.enemy.values_mut() {
                let p = e.body.ok_or("missing Thunder Bot body")?.point;
                if cfg.pulse.covers(t, p) {
                    let half = e.target.boss
                        || matches!(
                            e.kind(),
                            Some(
                                roster::Kind::Ray
                                    | roster::Kind::Vampire
                                    | roster::Kind::Scatter
                                    | roster::Kind::ScatterChild
                            )
                        );
                    let mass = e.motion(self.s.spatial.unwrap()).mass;
                    let bot = self.s.support.map_or(1., |s| s.bot_factor(t, p));
                    let is_fleet = e.kind().is_some_and(|k| k.fleet());
                    let mut cfg = cfg;
                    if is_fleet {
                        cfg.stun = 0;
                        cfg.slow *= 0.25;
                    }
                    let duration = e.control.thunder(
                        c,
                        cfg,
                        t,
                        half,
                        mass,
                        bot,
                        control::power(self.s.support, t, p),
                    );
                    let m = &mut self.control.as_mut().unwrap().metrics;
                    m.thunder_marks += 1;
                    if duration > 0 {
                        m.thunder_stuns += 1;
                        e.next_attack = NEVER;
                    }
                    m.titan_marks += u64::from(e.control.titan_cut > 0.);
                }
            }
        }
        if let Some(cfg) = c.flame {
            let ids: Vec<_> = self
                .enemy
                .iter()
                .filter_map(|(&id, e)| (e.control.burn_next == Some(t)).then_some(id))
                .collect();
            for id in ids {
                let e = &self.enemy[&id];
                let p = e.body.ok_or("missing burn body")?.point;
                let mut amount = cfg.damage
                    * self.shield_at(id).map_or(1., |r| r.0)
                    * e.control.wild(t)
                    * self.s.support.map_or(1., |s| s.amplify(t, p));
                if e.target.stacks > 0 {
                    amount *= combat::shock_stack(self.shock, e.target.stacks as f64);
                }
                if let Some(u) = self.s.uw {
                    amount *= u.spotlight(
                        p,
                        e.target.boss,
                        t,
                        self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
                    );
                }
                let e = self.enemy.get_mut(&id).unwrap();
                e.control.burn(t, c.tps);
                let damage = e.target.weapon_hit(amount, false)?;
                let m = &mut self.control.as_mut().unwrap().metrics;
                m.burn_hits += 1;
                m.burn_hp += damage;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::FlameBot, damage);
                }
                if e.target.hp <= 0. {
                    self.kill_enemy(id, attribution::Source::FlameBot)?;
                }
            }
        }
        Ok(())
    }
    fn resolve_drop_mines(&mut self, t: u64) -> Result<(), String> {
        if self.next_drop_mines() != t {
            return Ok(());
        }
        let cfg = self.s.drop_mines.ok_or("missing ordinary mine config")?;
        let targets: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| {
                e.body.map(|b| drop_mines::Contact {
                    id,
                    point: b.point,
                    radius: spatial::enemy_collider_radius(
                        e.kind().unwrap_or(if e.target.boss {
                            roster::Kind::Boss
                        } else {
                            roster::Kind::Basic
                        }),
                        e.scatter_generation,
                        cfg.units_per_world,
                    ),
                })
            })
            .collect();
        let blasts = self
            .drop_mines
            .as_mut()
            .unwrap()
            .advance(cfg, t, &targets)?;
        if blasts.is_empty() {
            return Ok(());
        }
        let level = self.workshop.as_ref().and_then(|w| {
            w.cfg.rows[workshop::LAND_MINE_DAMAGE]
                .map(|_| w.metrics.levels[workshop::LAND_MINE_DAMAGE])
        });
        let level = self
            .source_attack_cache
            .and_then(|c| c.current)
            .map_or(level, |s| s.mine_level);
        let power = cfg.power(
            self.wave,
            level,
            self.c[1] * self.tower_damage_scale(),
            [self.c[2], self.c[3], self.c[4], self.c[5]],
        )?;
        for center in blasts {
            for target in &targets {
                if target.point.dist2(center) > (cfg.blast() + target.radius).powi(2) {
                    continue;
                }
                let Some(e) = self.enemy.get(&target.id) else {
                    continue;
                };
                let p = e.body.ok_or("ordinary mine target missing body")?.point;
                // Reuse existing target modifier proxy. Do not apply core UW
                // multiplier or Ultimate Crit / ILM charge to ordinary mines.
                let mut factor = self.shield_at(target.id).map_or(1., |v| v.0);
                if e.target.stacks > 0 {
                    factor *= combat::shock_stack(self.shock, e.target.stacks as f64);
                }
                if let Some(u) = self.s.uw {
                    factor *= u.spotlight(
                        p,
                        e.target.boss,
                        t,
                        self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
                    );
                }
                factor *= self.s.support.map_or(1., |c| c.amplify(t, p)) * e.control.wild(t);
                let factor = self.source_hit_factor(target.id, t)?.unwrap_or(factor);
                let amount = (power * factor) * e.rend.max(1.);
                if !amount.is_finite() || amount < 0. {
                    return Err("invalid ordinary mine hit".into());
                }
                let e = self.enemy.get_mut(&target.id).unwrap();
                let armored = e.target.armor > 0;
                let dealt = e.target.weapon_hit(amount, false)?;
                let m = &mut self.drop_mines.as_mut().unwrap().metrics;
                m.hits += 1;
                m.armor_blocks += u64::from(armored);
                m.hp_removed += dealt;
                self.accounting
                    .as_mut()
                    .unwrap()
                    .hit(attribution::Source::DroppedLandMines, dealt);
                if e.target.hp <= 0. {
                    self.drop_mines.as_mut().unwrap().metrics.kills += 1;
                    self.kill_enemy(target.id, attribution::Source::DroppedLandMines)?;
                }
            }
        }
        Ok(())
    }
    fn resolve_mines(&mut self, t: u64) -> Result<(), String> {
        let Some(mut cfg) = self.s.support.and_then(|s| s.mines) else {
            return Ok(());
        };
        // The next re-arm fills new slots; existing mine timers/charge are retained.
        cfg.extra |= self.profile_ordnance.ilm_extra_count == 6;
        self.support.as_mut().unwrap().prepare(cfg, t);
        if self.enemy.is_empty() {
            return Ok(());
        }
        for i in 0..cfg.spots() {
            let Some(armed) = self.support.as_ref().unwrap().armed_at(i) else {
                continue;
            };
            let center = cfg.point(i, t);
            if !self.enemy.values().any(|e| {
                e.body
                    .is_some_and(|b| b.point.dist2(center) <= cfg.trigger * cfg.trigger)
            }) {
                continue;
            }
            self.support
                .as_mut()
                .unwrap()
                .detonate(i)
                .ok_or("missing armed mine")?;
            let base = cfg.damage_at(armed, t) * self.tower_damage_scale() * self.super_tower.uw;
            if !base.is_finite() {
                return Err("mine charge overflow".into());
            }
            let ids: Vec<_> = self
                .enemy
                .iter()
                .filter_map(|(&id, e)| {
                    e.body
                        .filter(|b| b.point.dist2(center) <= cfg.blast * cfg.blast)
                        .map(|_| id)
                })
                .collect();
            for id in ids {
                let e = &self.enemy[&id];
                let p = e.body.ok_or("mine body missing")?.point;
                let mut amount = base * self.shield_at(id).map_or(1., |r| r.0);
                if e.target.stacks > 0 {
                    amount *= combat::shock_stack(self.shock, e.target.stacks as f64);
                }
                if let Some(u) = self.s.uw {
                    amount *= u.spotlight(
                        p,
                        e.target.boss,
                        t,
                        self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
                    );
                }
                amount *= self.s.support.unwrap().amplify(t, p) * e.control.wild(t);
                if let Some(factor) = self.source_hit_factor(id, t)? {
                    amount = base * factor;
                }
                let crit = e.target.armor == 0
                    && cfg.crit_chance > 0.
                    && self.mine_rng.chance(cfg.crit_chance);
                if crit {
                    amount *= cfg.crit_factor;
                }
                let e = self.enemy.get_mut(&id).unwrap();
                let dealt = e.target.weapon_hit(amount, false)?;
                let m = &mut self.support.as_mut().unwrap().metrics;
                m.ilm_hits += 1;
                m.ilm_hp += dealt;
                m.ilm_crits += u64::from(crit);
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::InnerLandMines, dealt);
                }
                if e.target.hp <= 0. {
                    self.kill_enemy(id, attribution::Source::InnerLandMines)?;
                } else if cfg.stun > 0 {
                    let duration = e.control.stun_duration(
                        self.s.control,
                        if e.kind().is_some_and(|k| k.fleet()) {
                            cfg.stun / 2
                        } else {
                            cfg.stun
                        },
                    );
                    e.mine_stunned_until = e.mine_stunned_until.max(t + duration);
                    e.next_attack = NEVER;
                    self.support.as_mut().unwrap().metrics.ilm_stuns += 1;
                }
            }
        }
        Ok(())
    }
    fn resolve_death_wave(&mut self, t: u64) -> Result<(), String> {
        let Some(mut cfg) = self.s.economy.and_then(|e| e.death) else {
            return Ok(());
        };
        // Validated at preparation. Quantity is consumed only when the economy
        // state dequeues a new volley; active/scheduled dw_left is not reshaped.
        cfg.quantity += self.profile_uw.dw_extra_effect_waves;
        let callback = self.economy.as_mut().unwrap().take_dw_effect(t);
        let due = self.economy.as_mut().unwrap().prepare_dw(cfg, t)?;
        let delay = cfg.effect_delay.map_or(0, |n| {
            cfg.early_delay
                .filter(|(w, _)| self.wave < *w)
                .map_or(n, |(_, early)| early)
        });
        if callback || (due && delay == 0) {
            let mut tags = 0;
            let mut unique = 0;
            let mut eligible = 0;
            for e in self.enemy.values_mut() {
                if cfg.effect_delay.is_some() && e.target.hp <= 0. {
                    continue;
                }
                eligible += 1;
                unique += u64::from(e.reward.dw_tags == 0);
                let n = self
                    .s
                    .control
                    .zip(e.body)
                    .map_or(1, |(c, b)| c.dw_echo(self.s.support, t, b.point));
                e.reward.dw_tags = e
                    .reward
                    .dw_tags
                    .checked_add(n as u64)
                    .ok_or("DW tag overflow")?;
                e.target.armor = e
                    .target
                    .armor
                    .saturating_sub(cfg.armor_strip.saturating_mul(n));
                tags += n as u64;
                if self.s.dw_source_amplifier {
                    e.reward.effect_wave_amp(cfg.amplifier as f32, n);
                }
                if let Some(s) = self.control.as_mut() {
                    s.metrics.echo_dw_extra_tags += n as u64 - 1;
                }
            }
            self.economy.as_mut().unwrap().record_dw_unique(unique);
            if let Some(m) = self.lifetime.as_mut() {
                m.pulse(eligible, unique);
            }
            if due && delay == 0 {
                let mut scaled = cfg;
                scaled.pool = if let Some(p) = self.s.source_uw_power {
                    p.dw_power(
                        self.c[1] * self.tower_damage_scale(),
                        [self.c[2], self.c[3], self.c[4], self.c[5]],
                        self.super_tower.uw,
                    )?
                } else {
                    scaled.pool * (self.tower_damage_scale() * self.super_tower.uw)
                };
                self.economy.as_mut().unwrap().tag_done(scaled, t, tags)?;
            } else {
                self.economy.as_mut().unwrap().metrics.dw_tags += tags;
            }
        }
        if due && delay > 0 {
            let mut scaled = cfg;
            scaled.pool = if let Some(p) = self.s.source_uw_power {
                p.dw_power(
                    self.c[1] * self.tower_damage_scale(),
                    [self.c[2], self.c[3], self.c[4], self.c[5]],
                    self.super_tower.uw,
                )?
            } else {
                scaled.pool * (self.tower_damage_scale() * self.super_tower.uw)
            };
            let state = self.economy.as_mut().unwrap();
            state.schedule_dw_effect(t, delay)?;
            state.tag_done(scaled, t, 0)?;
        }
        let Some(wall) = self.economy.as_ref().unwrap().wall else {
            return Ok(());
        };
        // Native DeathwaveFinalWave advances on FixedUpdate; the damage path is a
        // Collider2D enter callback. An explicit phase selects a fixed-grid proxy.
        // Do not gate activation or effect-wave callbacks above, and do not infer
        // the physical phase or claim arbitrary event-order/overlap parity.
        let elapsed = match self.s.dw_scene_contact_phase_ticks {
            Some(phase) => match economy::dw_scene_contact_elapsed(
                wall.started,
                t,
                self.s.dw_scene_physics_ticks,
                phase,
            ) {
                Some(elapsed) => elapsed,
                None => return Ok(()),
            },
            None => t - wall.started,
        };
        let radius = if self.s.dw_scene_units > 0. {
            economy::dw_scene_radius(
                cfg.wall_radius,
                self.s.dw_scene_units,
                self.s.dw_scene_physics_ticks,
                elapsed,
            )
            .ok_or("invalid DW scene radius")?
        } else {
            ((t - wall.started) as f64 * cfg.wall_speed).min(cfg.wall_radius)
        };
        let mut ids: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| {
                let p = e.body?.point;
                let contact_radius = if self.s.dw_scene_units > 0. {
                    if radius <= 0. {
                        return None;
                    }
                    radius
                        + spatial::enemy_collider_radius(
                            e.kind().unwrap_or(roster::Kind::Basic),
                            e.scatter_generation,
                            self.s.dw_scene_units,
                        )
                } else {
                    radius
                };
                if e.reward.wall_epoch != wall.epoch && p.norm2() <= contact_radius * contact_radius
                {
                    Some((p.norm2(), id))
                } else {
                    None
                }
            })
            .collect();
        ids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, id) in ids {
            let Some(w) = self.economy.as_ref().unwrap().wall else {
                break;
            };
            // Only source-supported shock, spotlight, Amplify Bot and
            // Wildfire components. Existing approximations of those effects
            // are retained; this is not the complete native HitMultiplier.
            let target_mult = if self.s.dw_target_multiplier {
                let e = self.enemy.get(&id).ok_or("DW target vanished")?;
                let p = e.body.ok_or("DW geometry missing")?.point;
                let shock = if e.target.stacks > 0 {
                    combat::shock_stack(self.shock, e.target.stacks as f64)
                } else {
                    1.
                };
                let spotlight = self.s.uw.map_or(1., |u| {
                    u.spotlight(
                        p,
                        e.target.boss,
                        t,
                        self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
                    )
                });
                shock
                    * spotlight
                    * self.s.support.map_or(1., |c| c.amplify(t, p))
                    * e.control.wild(t)
            } else {
                1.
            };
            let target_mult = if self.s.dw_target_multiplier {
                self.source_hit_factor(id, t)?.unwrap_or(target_mult)
            } else {
                target_mult
            };
            let e = self.enemy.get_mut(&id).ok_or("DW wall target vanished")?;
            let amp = if self.s.dw_source_amplifier {
                e.reward.source_dw_amp()
            } else if e.reward.dw_tags > 0 {
                cfg.amplifier * e.reward.dw_tags as f64
            } else {
                1.
            };
            let amp = amp * target_mult;
            let raw = w.pool * amp;
            if !amp.is_finite() || amp <= 0. || !raw.is_finite() {
                return Err("DW wall damage overflow".into());
            }
            let before = e.target.hp;
            let penalty = e.target.trigger_penalty();
            let damage = if let Some(d) = penalty {
                d
            } else {
                let d = before.min(raw);
                e.target.hp -= d;
                d
            };
            e.reward.wall_epoch = w.epoch;
            let first_tag = e.reward.dw_tags == 0;
            e.reward.dw_tags = e.reward.dw_tags.max(1);
            let state = self.economy.as_mut().unwrap();
            state.record_dw_unique(u64::from(first_tag));
            state.metrics.dw_wall_hits += 1;
            state.metrics.dw_hp += damage;
            if damage >= before {
                let remaining = if penalty.is_some() {
                    w.pool
                } else {
                    (w.pool - damage / amp).max(0.)
                };
                if remaining > 0. {
                    state.wall.as_mut().unwrap().pool = remaining;
                } else {
                    state.wall = None;
                }
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::DeathWave, damage);
                }
                self.kill_enemy(id, attribution::Source::DeathWave)?;
            } else {
                state.wall = None;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::DeathWave, damage);
                }
            }
        }
        Ok(())
    }
    fn resolve_ordnance(&mut self, t: u64) -> Result<(), String> {
        let Some(mut c) = self.s.ordnance else {
            return Ok(());
        };
        if let Some(sm) = c.missiles.as_mut() {
            sm.quantity += self.profile_ordnance.sm_quantity_extra;
        }
        if let Some(ps) = c.swamp.as_mut() {
            *ps = ps.with_radius_multiplier(self.profile_ordnance.ps_radius_multiplier);
        }
        let reset = self.ordnance.as_mut().unwrap().prepare(t, c, self.s.seed)?;
        if reset != 0 {
            for e in self.enemy.values_mut() {
                e.poison.mask &= !reset;
            }
        }
        if let Some(ps) = c.swamp {
            self.swamp_effects(t, ps)?;
        }
        if let Some(sm) = c.missiles {
            // Launch after the current movement phase so new missiles first
            // travel on the next tick, as normal SM volleys already do.
            self.missile_effects(t, sm)?;
            if self.ordnance.as_ref().unwrap().spotlight_due(t) {
                let u = self.s.uw.unwrap();
                let targets: Vec<_> = self
                    .enemy
                    .iter()
                    .filter_map(|(&id, e)| {
                        e.body
                            .filter(|b| u.lit(b.point, e.target.boss, t))
                            .map(|_| id)
                    })
                    .collect();
                self.ordnance
                    .as_mut()
                    .unwrap()
                    .launch_spotlight(t, c, &targets);
            }
        }
        Ok(())
    }
    fn move_enemies(
        &mut self,
        t: u64,
        previous: Option<uw::View>,
        update: uw::Update,
    ) -> Result<(), String> {
        let card_attack_factor = self.active_attack_factor();
        let current = self.uw_view(t);
        let wall_radius = self.wall_radius();
        let mut g = self.effective_geometry().ok_or("missing spatial config")?;
        g.aura_slow = self
            .s
            .active_cards
            .map_or(0., |c| c.slow_aura_speed_reduction);
        let timed = previous.zip(current).map(|(prev, now)| {
            (
                prev.cf,
                g.hole_frame(prev.bh, self.s.seed),
                g.hole_frame(now.bh, self.s.seed),
            )
        });
        let loop_frame = self
            .chrono_loop_frame
            .filter(|_| previous.is_some_and(|v| v.cf));
        if loop_frame.is_some() {
            // Snapshot before any motion; avoid order-dependent protection and
            // retain capacity across samples. No scan/allocation when disabled.
            self.chrono_loop_shields.clear();
            self.chrono_loop_shields
                .extend(self.enemy.values().filter_map(|e| {
                    let r = e.typed?;
                    (e.target.hp > 0. && r.kind == roster::Kind::Protector)
                        .then(|| (e.body.unwrap().point, r.shield_radius * r.shield_radius))
                }));
        }
        let m = self
            .spatial_metrics
            .as_mut()
            .ok_or("missing spatial metrics")?;
        m.motion_samples += 1;
        let ring = self.s.shockwave.and_then(|c| c.at(t));
        let orbs = g.orb_frame(t);
        let mut dead = Vec::new();
        for (&id, e) in &mut self.enemy {
            if let Some(s) = self.control.as_mut() {
                let old = e.control.stunned_ticks;
                e.control.record_stun(
                    e.body.ok_or("missing stun body")?.last_tick,
                    t,
                    e.stunned_until(),
                );
                s.metrics.stun_ticks += e.control.stunned_ticks - old;
            }
            let is_fleet = e.kind().is_some_and(|k| k.fleet());
            let mut geom = g;
            if is_fleet {
                geom.field.slow *= 0.5;
            }
            let mut motion = e.motion_for(g, self.s.uw);
            if g.motion_unit_scale != 1. {
                motion.speed *= g.motion_unit_scale;
            }
            if let Some(r) = wall_radius {
                motion.stop = motion.stop.max(r);
            }
            let kind = e.kind();
            let drain_stunned = kind == Some(roster::Kind::Vampire)
                && self.s.vampire_drain_source_policy
                && t < e.stunned_until();
            let b = e.body.as_mut().ok_or("missing spatial body")?;
            let old_point = b.point;
            let mut moved = if let Some((prev_cf, old_holes, new_holes)) = &timed {
                e.bh_tagged |= old_holes.center(b.point).is_some();
                let frame = loop_frame.filter(|_| {
                    !self
                        .chrono_loop_shields
                        .iter()
                        .any(|(p, r2)| b.point.dist2(*p) <= *r2)
                });
                let moved = if let Some(frame) = frame {
                    geom.advance_timed_with_loop(
                        b,
                        motion,
                        t,
                        *prev_cf,
                        old_holes,
                        new_holes,
                        Some(frame),
                    )
                } else {
                    geom.advance_timed(b, motion, t, *prev_cf, old_holes, new_holes)
                };
                e.bh_tagged |=
                    old_holes.center(b.point).is_some() || new_holes.center(b.point).is_some();
                moved
            } else {
                geom.advance_typed(b, motion, t, self.s.seed)
            };
            if let Some(front) = ring {
                if front.apply(
                    &mut e.shockwave,
                    self.shockwave.as_mut().unwrap(),
                    old_point,
                    &mut b.point,
                    e.target.boss || is_fleet,
                    moved.held,
                ) {
                    moved.contact = b.point.norm2() <= motion.stop * motion.stop;
                }
            }
            if let Some(metrics) = self.chrono_loop.as_mut() {
                metrics.eligible_moves += u64::from(moved.loop_applied);
                metrics.rotations += u64::from(moved.loop_rotated);
            }
            m.cf_slowed_steps += u64::from(moved.slowed);
            m.bh_capture_entries += u64::from(moved.captured);
            m.bh_held_steps += u64::from(moved.held);
            if kind == Some(roster::Kind::Vampire) {
                let elite = g.elite.ok_or("missing vampire rules")?;
                if !drain_stunned
                    && b.point.norm2() <= elite.drain_radius * elite.drain_radius * (1. + 1e-12)
                {
                    if e.next_drain == NEVER
                        || self.s.vampire_drain_source_policy && e.next_drain < t
                    {
                        // A stun may expire between motion samples. Discard its
                        // missed deadline, without replaying suppressed pulses.
                        e.next_drain = t + elite.drain_interval;
                    }
                } else {
                    e.next_drain = NEVER;
                }
            }
            if moved.contact && kind == Some(roster::Kind::Overcharge) {
                e.fleet.reached = true;
            }
            if moved.contact && t >= e.stunned_until() {
                if e.next_attack == NEVER {
                    let delay = e.typed.map_or(0, |r| r.windup);
                    let delay = if kind == Some(roster::Kind::Overcharge) && e.fleet.bolts == 0 {
                        e.control.attack_interval(delay)
                    } else {
                        delay
                    };
                    e.next_attack = t + (delay as f64 * card_attack_factor).ceil() as u64;
                    if delay > 0 && card_attack_factor > 1. {
                        self.active_cards
                            .as_mut()
                            .unwrap()
                            .metrics
                            .slowed_attack_schedules += 1;
                    }
                    self.attacks.push(Reverse((e.next_attack, id)));
                }
            } else {
                e.next_attack = NEVER;
            }
        }
        if self.uw.is_some() {
            self.bh_damage(g, update)?;
        }
        self.source_bh_collider_sample(g, t);
        let m = self
            .spatial_metrics
            .as_mut()
            .ok_or("missing spatial metrics")?;
        // Snapshot shields after every body has moved; no order-dependent movement/coverage.
        let shields: Vec<_> = self
            .enemy
            .values()
            .filter_map(|e| {
                let r = e.typed?;
                if r.kind != roster::Kind::Protector {
                    return None;
                }
                Some((e.body?.point, r.shield_radius * r.shield_radius))
            })
            .collect();
        let flight_enabled = self.sentry_flight.is_some();
        let sentry = g.orb_extensions.filter(|e| e.sentry_minis > 0).map(|e| {
            if let (Some(state), Some(cfg)) = (self.sentry_flight.as_mut(), e.sentry_flight) {
                if (self.s.source_sentry_phase || t % cfg.frame_ticks != 0)
                    && t % cfg.physics_ticks != 0
                {
                    return BTreeMap::new();
                }
                let targets: Vec<_> = self
                    .enemy
                    .iter()
                    .filter_map(|(&id, en)| {
                        let b = en.body?;
                        if en.target.hp <= 0. {
                            return None;
                        }
                        let kind = en.kind().unwrap_or(if en.target.boss {
                            roster::Kind::Boss
                        } else {
                            roster::Kind::Basic
                        });
                        Some(spatial::OrbCandidate {
                            id,
                            point: b.point,
                            radius: spatial::enemy_collider_radius(
                                kind,
                                en.scatter_generation,
                                e.enemy_radius_scale,
                            ),
                        })
                    })
                    .collect();
                let speed = self.s.firing_clock.map_or(0., |c| {
                    let old = self
                        .effective
                        .and_then(|r| r.firing)
                        .map_or(c.attack_speed, |r| r.attack_speed);
                    if self.s.source_sentry_phase {
                        c.bound_speed(old)
                    } else {
                        old
                    }
                }) + self
                    .workshop
                    .as_ref()
                    .map_or(0., |s| s.delta(workshop::SPEED));
                let out = if self.s.source_sentry_phase {
                    state.advance_phased(t, &orbs, e, speed, &targets, true, false)
                } else {
                    state.advance(t, &orbs, e, speed, &targets)
                };
                let ext = m.extensions.as_mut().expect("sentry metrics");
                ext.sentry_shots = state.metrics.launched;
                ext.sentry_flight = Some(state.metrics);
                return out;
            }
            if !orbs.sentry_due(t, e) {
                // Keep Sentry mode: None would re-enable ordinary orb contacts.
                return BTreeMap::new();
            }
            let targets: Vec<_> = self
                .enemy
                .iter()
                .filter_map(|(&id, enemy)| {
                    enemy.body.map(|b| {
                        (
                            id,
                            b.point,
                            self.s
                                .targeting
                                .map_or(0, |c| Self::priority_rank(c, self.s.uw, enemy, t)),
                        )
                    })
                })
                .collect();
            orbs.sentry_targets(t, e, &targets)
        });
        let collision_due =
            self.s.source_orb_physics_ticks == 0 || t % self.s.source_orb_physics_ticks == 0;
        let electrons = if collision_due {
            g.electron_frame(t)
        } else {
            None
        };
        if collision_due {
            if let Some(m) = self.source_orb_metrics.as_mut() {
                m.physics_contact_samples += 1;
            }
        }
        let oa_v30 = g
            .orb_extensions
            .is_some_and(|e| e.electron_ellipse.is_some());
        for (&id, e) in &mut self.enemy {
            let kind = e.kind();
            let b = e.body.as_mut().ok_or("missing orb body")?;
            let touches = if let Some(shots) = &sentry {
                let n = shots.get(&id).copied().unwrap_or(0);
                if !flight_enabled {
                    m.extensions
                        .as_mut()
                        .ok_or("missing orb extension metrics")?
                        .sentry_shots += n as u64;
                }
                n
            } else {
                orbs.hits(b)
            };
            if let Some(m) = self.source_orb_metrics.as_mut() {
                m.contact_callbacks += u64::from(touches);
                if touches > 0 && !e.reward.orb_seen {
                    e.reward.orb_seen = true;
                    m.unique_hits += 1;
                }
            }
            let protected = shields.iter().any(|(p, r2)| b.point.dist2(*p) <= *r2);
            let immune = kind.is_some_and(|k| k.orb_immune());
            if touches > 0 && (protected || immune) {
                if protected {
                    if let Some(r) = self.roster_metrics.as_mut() {
                        r.protected_orb_contacts += touches as u64;
                    }
                }
            } else {
                for _ in 0..touches {
                    if e.target.hp <= 0. {
                        break;
                    }
                    if let Some(x) = g.orb_extensions {
                        if x.nmp_fraction > 0. {
                            e.nmp = (e.nmp + x.nmp_fraction).min(0.5);
                            m.extensions
                                .as_mut()
                                .ok_or("missing NMP metrics")?
                                .nmp_touches += 1;
                        }
                    }
                    let fraction = if e.target.boss {
                        g.orb_boss_hit
                    } else {
                        1. - g.orb_resistance
                    };
                    if fraction == 0. {
                        continue;
                    }
                    m.orb_hits += 1;
                    let damage = e.target.weapon_hit(e.target.max_hp * fraction, false)?;
                    m.orb_damage += damage;
                    if let Some(l) = self.accounting.as_mut() {
                        l.hit(attribution::Source::Orb, damage);
                    }
                    if e.target.hp <= 0. {
                        m.orb_kills += 1;
                        dead.push((id, attribution::Source::Orb));
                    }
                }
            }
            if e.target.hp > 0. && (oa_v30 || !kind.is_some_and(|k| k.fleet())) {
                if let Some(frame) = &electrons {
                    let radius = g.orb_extensions.map_or(0., |ex| {
                        if oa_v30 && ex.enemy_radius_scale > 0. {
                            spatial::enemy_collider_radius(
                                kind.unwrap_or(if e.target.boss {
                                    roster::Kind::Boss
                                } else {
                                    roster::Kind::Basic
                                }),
                                e.scatter_generation,
                                ex.enemy_radius_scale,
                            )
                        } else {
                            0.
                        }
                    });
                    for _ in 0..frame.electron_hits(b, radius) {
                        let dealt = if let Some(d) = e.target.trigger_penalty() {
                            d
                        } else {
                            let fraction = if oa_v30 {
                                spatial::electron_fraction_v30(
                                    e.target.boss || kind.is_some_and(|k| k.fleet()),
                                )
                            } else if e.target.boss {
                                0.0375
                            } else {
                                0.15
                            };
                            let d = e.target.hp * fraction;
                            e.target.hp -= d;
                            d
                        };
                        let ext = m.extensions.as_mut().ok_or("missing electron metrics")?;
                        ext.electron_hits += 1;
                        if let Some(n) = ext.electron_unique_enemies.as_mut() {
                            if b.mark_electron_seen() {
                                *n += 1;
                            }
                        }
                        ext.electron_damage += dealt;
                        if let Some(l) = self.accounting.as_mut() {
                            l.hit(attribution::Source::OrbitalAugment, dealt);
                        }
                        if e.target.hp <= 0. {
                            dead.push((id, attribution::Source::OrbitalAugment));
                            break;
                        }
                    }
                }
            }
        }
        for (id, source) in dead {
            self.kill_enemy(id, source)?;
        }
        self.next_motion = if self.enemy.is_empty() {
            if self.source_sentry_pending() {
                let p = g
                    .orb_extensions
                    .unwrap()
                    .sentry_flight
                    .unwrap()
                    .physics_ticks;
                (t / p + 1) * p
            } else {
                NEVER
            }
        } else {
            t + g.step
        };
        Ok(())
    }
    // Fixed tie order: wave boundary/recovery -> spawn -> shot -> enemy attacks in ascending ID.
    // A dead enemy cannot attack. Spawn HP/damage and basic HP remain fixed for that enemy.
    /// Main.Update runs SentryProtocolUpdate after tower fire. Physics flight
    /// is sampled separately; no same-call launch and movement. The ordinary
    /// motion model is still step-one; exact collider ordering remains open.
    fn source_sentry_pending(&self) -> bool {
        self.s.source_sentry_phase && self.sentry_flight.as_ref().is_some_and(|s| s.has_active())
    }
    fn source_sentry_update(&mut self, t: u64) -> Result<(), String> {
        if !self.s.source_sentry_phase {
            return Ok(());
        }
        let g = self
            .effective_geometry()
            .ok_or("source sentry geometry missing")?;
        let ext = g.orb_extensions.ok_or("source sentry extensions missing")?;
        let targets: Vec<_> = self
            .enemy
            .iter()
            .filter_map(|(&id, e)| {
                let p = e.body?.point;
                let kind = e.kind().unwrap_or(if e.target.boss {
                    roster::Kind::Boss
                } else {
                    roster::Kind::Basic
                });
                (e.target.hp > 0.).then_some(spatial::OrbCandidate {
                    id,
                    point: p,
                    radius: spatial::enemy_collider_radius(
                        kind,
                        e.scatter_generation,
                        ext.enemy_radius_scale,
                    ),
                })
            })
            .collect();
        let f = self.s.firing_clock.unwrap();
        let speed = self
            .source_attack_cache
            .and_then(|c| c.current)
            .map_or_else(
                || {
                    f.bound_speed(
                        self.effective
                            .and_then(|r| r.firing)
                            .map_or(f.attack_speed, |r| r.attack_speed),
                    ) + self
                        .workshop
                        .as_ref()
                        .map_or(0., |w| w.delta(workshop::SPEED))
                },
                |c| c.speed,
            )
            * self
                .effects
                .as_ref()
                .and_then(|s| s.restorative)
                .map_or(1., |r| r.factor(t));
        let state = self
            .sentry_flight
            .as_mut()
            .ok_or("source sentry flight missing")?;
        let out = state.advance_phased(t, &g.orb_frame(t), ext, speed, &targets, false, true);
        debug_assert!(out.is_empty());
        let m = self
            .spatial_metrics
            .as_mut()
            .unwrap()
            .extensions
            .as_mut()
            .unwrap();
        m.sentry_shots = state.metrics.launched;
        m.sentry_flight = Some(state.metrics);
        self.source_orb_metrics.as_mut().unwrap().update_frames += 1;
        if self.next_motion == NEVER && self.source_sentry_pending() {
            let p = ext.sentry_flight.unwrap().physics_ticks;
            self.next_motion = (t / p + 1) * p;
        }
        Ok(())
    }
    fn stage_source_attack_stats(&mut self, t: u64) {
        if self.source_attack_cache.is_none() {
            return;
        }
        let p = self.s.projectile_frames.unwrap();
        let f = self.s.firing_clock.unwrap();
        let row = self.effective.and_then(|r| r.firing);
        let speed = f.bound_speed(row.map_or(f.attack_speed, |r| r.attack_speed))
            + self
                .workshop
                .as_ref()
                .map_or(0., |w| w.delta(workshop::SPEED));
        let mine_level = self.workshop.as_ref().and_then(|w| {
            w.cfg.rows[workshop::LAND_MINE_DAMAGE]
                .map(|_| w.metrics.levels[workshop::LAND_MINE_DAMAGE])
        });
        self.source_attack_cache.as_mut().unwrap().stage(
            t,
            source_targeting::AttackStats {
                speed,
                multi: row.map_or(p.multi_targets, |r| r.multi_targets),
                bounce: row.map_or(p.bounce_hops, |r| r.bounce_hops),
                rend: self.profile_rend,
                mine_level,
            },
        );
    }
    fn step(&mut self, t: u64) -> Result<Option<End>, String> {
        let source_update = t == self.next_shot;
        if t < self.tick {
            return Err("time reversal".into());
        }
        if let Some(c) = self.active_cards.as_mut() {
            c.account(self.tick, t);
        }
        if let Some(u) = self.unique.as_mut() {
            u.account(self.tick, t);
        }
        if let Some(m) = self.lifetime.as_mut() {
            m.population_ticks += u128::from(t - self.tick) * self.enemy.len() as u128;
        }
        let previous_uw = self.uw_view(self.tick);
        if let Some(e) = self.economy.as_mut() {
            e.account(self.tick, t);
        }
        if let Some(u) = self.uw.as_mut() {
            u.account(self.tick, t);
        }
        if let (Some(clock), Some(cfg)) = (self.firing_clock.as_mut(), self.s.firing_clock) {
            let speed = self
                .effective
                .and_then(|r| r.firing)
                .map_or(cfg.attack_speed, |r| r.attack_speed)
                + self
                    .workshop
                    .as_ref()
                    .map_or(0., |s| s.delta(workshop::SPEED));
            if !firing::valid_speed(speed) {
                return Err("effective Attack Speed exceeds model bound".into());
            }
            if let Some(state) = self.effects.as_mut() {
                state.account_window(self.tick, t);
                if cfg.source_clock {
                    clock.advance_source(t);
                } else {
                    clock.advance_restorative(t, speed, state.restorative);
                }
            } else {
                if cfg.source_clock {
                    clock.advance_source(t);
                } else {
                    clock.advance(t, speed);
                }
            }
        }
        let draining = self.next_drain() != NEVER;
        if draining {
            if let Some(m) = self.roster_metrics.as_mut() {
                m.regen_blocked_ticks += t - self.tick;
            }
        }
        let regen = self.s.regen
            * self.upgrade_scale(workshop::REGEN)
            * self.profile_stats.regen
            * self
                .s
                .active_cards
                .zip(self.active_cards)
                .map_or(1., |(c, s)| s.regen_factor(c, self.wave));
        if !regen.is_finite() {
            return Err("effective regeneration overflow".into());
        }
        if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
            w.advance(c, t, self.wave, regen)?;
        }
        // Settle the elapsed interval before adopting a perk on this landing.
        let previous_rules = self.s.dome_schedule.at(self.wave, self.s.rules);
        if let Some(c) = self.s.wall {
            self.survival.advance_with_cap(
                t,
                if draining { 0. } else { regen },
                previous_rules,
                c.tower_regen_cap(self.survival.max_hp, self.s.rules.max_recovery),
            )?;
        } else {
            self.survival
                .advance(t, if draining { 0. } else { regen }, previous_rules)?;
        }
        self.tick = t;
        // Disabled factors remain the neutral values established by new().
        if let Some(c) = self.s.super_tower {
            self.super_tower = c.at(t);
        }
        if t == self.next_wave {
            let previous_geometry = if self.profile.is_some_and(|p| p.combat_orb_max().is_some()) {
                self.effective_geometry()
            } else {
                None
            };
            if self.wave == self.table.len() {
                return Ok(Some(End::Horizon));
            }
            let mut sprint = false;
            let first = self.wave == 0;
            if !first {
                if let Some(s) = self.workshop.as_mut() {
                    s.close_played();
                }
            }
            if let Some(p) = self.s.progression {
                let advance = p.after_cancel(self.sprint_cancelled_at.is_some()).advance(
                    self.wave,
                    self.table.len(),
                    &mut self.wave_skip_rng,
                );
                if self.s.dome_skip_bonus {
                    self.survival.close_dome_wave(advance.card_skips)?;
                }
                self.logical_wave_batch(
                    self.wave + 1,
                    advance.through,
                    advance.card_skips > 0,
                    advance.landed,
                )?;

                self.wave = advance.through;
                self.progression_metrics.as_mut().unwrap().record(advance);
                self.discard_skipped_roster(self.wave, !advance.landed);
                self.economy_boundary(
                    first,
                    advance.landed,
                    advance.sprint,
                    advance.card_skips,
                    advance.sprint_skips,
                )?;
                if !advance.landed {
                    return Ok(Some(End::Horizon));
                }
                sprint = advance.sprint;
            } else {
                self.wave += 1;
                self.logical_wave_batch(self.wave, self.wave, false, true)?;
                self.economy_boundary(first, true, false, 0, 0)?;
            }
            let current = self.s.dome_schedule.at(self.wave, self.s.rules);
            self.survival.start_dome(t, previous_rules, current)?;
            // Integrate the previous interval before adopting the final landed row.
            // Workshop and ELS may have traversed skipped rows without playing them.
            if let Some(stats) = self.effective.and_then(|r| r.stats) {
                let health_changed = self.profile_stats.health != stats.health;
                self.profile_stats = stats;
                if health_changed {
                    self.apply_dw_health()?;
                }
            }
            if let Some(uw) = self.effective.and_then(|r| r.uw) {
                self.profile_uw = uw;
            }
            if let Some(rend) = self.effective.and_then(|r| r.rend) {
                self.profile_rend = Some(rend);
            }
            if let Some(rend) = self
                .workshop
                .as_ref()
                .map(|w| w.source_stats())
                .transpose()?
                .flatten()
                .and_then(|s| s.rend)
            {
                self.profile_rend = Some(rend);
            }
            self.stage_source_attack_stats(t);
            if let Some(ordnance) = self.effective.and_then(|r| r.ordnance) {
                self.profile_ordnance = ordnance;
            }
            self.profile_cf_duration_extra =
                self.effective.map_or(0, |r| r.cf_duration_extra_ticks);
            if previous_geometry.is_some() {
                self.reset_changed_ring_latches(previous_geometry);
            }
            self.activate_cards(t)?;
            self.protector_spawned_wave = false;
            self.wave_start = t;
            self.next_wave = t + self.s.wave_ticks;
            self.stage_source_roster(t)?;
            self.next_spawn = if self.roster.is_some() { NEVER } else { t };
            self.next_boss = if self.roster.is_none()
                && (sprint
                    || self.effective.map_or_else(
                        || self.s.boss_every > 0 && self.wave as u64 % self.s.boss_every == 0,
                        |r| r.boss_spawn,
                    )) {
                let spawn_ticks = self
                    .s
                    .progression
                    .map_or(self.s.wave_ticks, |p| p.spawn_ticks);
                let offset =
                    ((0.05 + 0.70 * self.boss_rng.unit()) * spawn_ticks as f64).floor() as u64;
                t + offset.min(spawn_ticks - 1)
            } else {
                NEVER
            };
            if let (Some(cfg), Some(state)) = (self.s.recovery_clock, self.recovery_clock.as_mut())
            {
                state.schedule(
                    cfg,
                    t,
                    self.wave == 1,
                    self.s.package_p,
                    &mut self.package_rng,
                );
            } else if self.wave > 1 && self.package_rng.chance(self.s.package_p) {
                self.pickup_recovery(t)?;
            }
        }
        if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
            w.activate(c, t, self.wave);
        }
        while self.next_recovery() == t {
            if !self.recovery_clock.as_mut().unwrap().pop(t)? {
                return Err("recovery queue mismatch".into());
            }
            self.pickup_recovery(t)?;
        }
        // Updating the geometry only changes a new activation's duration:
        // State::update leaves existing BH/CF end ticks alone without a recast.
        let bh_perk_ticks = self.bh_perk_ticks();
        let update = if let (Some(cfg), Some(mut g), Some(state)) =
            (self.s.uw, self.s.spatial, self.uw.as_mut())
        {
            // Retain the old static UW inputs; no profile/ring lookup per event.
            if self.profile_cf_duration_extra > 0 {
                g.field.duration += self.profile_cf_duration_extra;
            }
            g.hole.duration += bh_perk_ticks;
            state.update(t, g, cfg)
        } else {
            uw::Update::default()
        };
        if let (Some(c), Some(e)) = (self.s.economy, self.economy.as_mut()) {
            if let Some(mult) = e.update_gt(c, t)? {
                if let Some(s) = self.workshop.as_mut() {
                    s.gt_close(mult)?;
                }
            }
        }
        if let (Some(c), Some(u)) = (self.s.unique, self.unique.as_mut()) {
            if c.funding_policy.is_some() {
                u.sample(c, t, self.workshop.as_ref().unwrap().metrics.balance)?;
            }
        }
        let card_wall_immune = self.active_wall_immune(t);
        let card_attack_factor = self.active_attack_factor();
        self.event_ticks += 1;
        if t == self.next_motion {
            self.move_enemies(t, previous_uw, update)?;
        }
        // Armor is captured on spawn. DD/thorns use current effective wave values.
        // Already scheduled enemy attacks are not rescaled; the next interval uses current wave.
        let mut effective_rules = self.s.dome_schedule.at(self.wave, self.s.rules);
        let attack_interval = if let Some(r) = self.effective {
            effective_rules.armor = r.armor;
            effective_rules.dd = r.death_defy;
            effective_rules.thorns *= r.thorns_multiplier;
            r.attack_interval
        } else {
            self.s.attack_gap
        };
        let spawn_ordinary = t == self.next_spawn;
        let spawn_boss = t == self.next_boss;
        if spawn_ordinary {
            let n = t + self.s.spawn_gap;
            self.next_spawn = if n < self.wave_start
                + self
                    .s
                    .progression
                    .map_or(self.s.wave_ticks, |p| p.spawn_ticks)
            {
                n
            } else {
                NEVER
            };
        }
        if spawn_boss {
            self.next_boss = NEVER;
        }
        for boss in [false, true] {
            if (boss && !spawn_boss) || (!boss && !spawn_ordinary) {
                continue;
            }
            // Two documented population caps for modeled kinds. Resource guard remains distinct.
            let population = self
                .enemy
                .values()
                .filter(|e| e.target.boss == boss)
                .count();
            if population >= if boss { 10 } else { 120 }
                || self.source_enemy_pool.as_mut().is_some_and(|p| {
                    p.pending_blocks(if boss {
                        roster::Kind::Boss
                    } else {
                        roster::Kind::Basic
                    })
                })
            {
                self.dropped_spawns += 1;
                continue;
            }
            if self.enemy.len() >= self.s.capacity {
                return Ok(Some(End::Capacity));
            }
            let basic = self.table[self.hl - 1].hp;
            let attack = self.table[self.al - 1].damage;
            let hp = (basic * if boss { 20.0 } else { 1.0 }).floor();
            if !hp.is_finite() || hp <= 0.0 {
                return Err("invalid enemy health".into());
            }
            if boss {
                if let Some(r) = self.recovery_clock.as_mut() {
                    r.boss_spawned = true;
                }
            }
            self.spawned += 1;
            let id = self.spawned;
            let body = self
                .s
                .spatial
                .map(|g| g.spawn_sampled(&mut self.spawn_rng, t));
            let due = if body.is_some() {
                NEVER
            } else {
                t + self.s.contact_delay
            };
            let reward = self.reward_at_spawn(
                if boss {
                    roster::Kind::Boss
                } else {
                    roster::Kind::Basic
                },
                t,
            );
            let mut target = Target::new(hp, basic, boss, effective_rules);
            self.mark_penalty(&mut target);
            if let Some(pool) = self.source_enemy_pool.as_mut() {
                pool.take(
                    id,
                    if boss {
                        roster::Kind::Boss
                    } else {
                        roster::Kind::Basic
                    },
                )?;
            }
            self.enemy.insert(
                id,
                Enemy {
                    target,
                    damage: attack,
                    next_attack: due,
                    body,
                    typed: None,
                    scatter_generation: 0,
                    next_drain: NEVER,
                    nmp: 0.,
                    rend: 1.,
                    bh_tagged: self.bh_tagged_at_spawn(body),
                    poison: ordnance::Poison::default(),
                    missile_hits: 0,
                    reward,
                    shockwave: shockwave::Target::default(),
                    mine_stunned_until: 0,
                    control: control::Enemy::default(),
                    wall_thorn_hits: 0,
                    fleet: fleet::Enemy::default(),
                },
            );
            if due != NEVER {
                self.attacks.push(Reverse((due, id)));
            }
            if let Some(g) = self.s.spatial {
                if self.next_motion == NEVER || self.s.source_sentry_phase {
                    self.next_motion = self.next_motion.min((t / g.step + 1) * g.step);
                }
            }
        }
        while self.next_roster() == t {
            let row = if let Some(s) = self.source_spawn_schedule.as_mut() {
                s.pop(t)?
            } else {
                let r = self
                    .roster
                    .and_then(|p| p.get(self.roster_index))
                    .ok_or("typed roster entry disappeared")?;
                self.roster_index += 1;
                r
            };
            if let Some(end) =
                self.spawn_typed(row, t, effective_rules, self.s.protector_preselected)?
            {
                return Ok(Some(end));
            }
        }
        self.resolve_control(t)?;
        self.resolve_death_wave(t)?;
        self.resolve_mines(t)?;
        self.resolve_drop_mines(t)?;
        self.resolve_ordnance(t)?;
        if let Some(end) = self.resolve_extra(t, effective_rules)? {
            return Ok(Some(end));
        }
        let row = self.combat_profile_row();
        let enemy_attack_multiplier = row.map_or(1., |r| r.enemy_attack);
        if t == self.next_shot {
            self.resolve_death_ray(t)?;
            if let Some(ledger) = &mut self.projectile_ledger {
                // Projectile damage is sampled once for the frame. An earlier
                // contact can start the buff, but later contacts in that same
                // frame still receive the already-computed damage.
                ledger.strike_on_at_frame = self.unique.is_some_and(|u| u.strike_active(t));
            }
            let damage_scale = self.tower_damage_scale();
            let projectile = self.s.rules.projectile
                * self.active_projectile_factor()
                * row.map_or(1., |r| r.projectile)
                * damage_scale;
            let cl_damage = self.c[15] * row.map_or(1., |r| r.cl) * damage_scale;
            self.next_shot = t + if let Some(f) = self
                .s
                .firing_clock
                .filter(|f| f.source_speed_after.is_some())
            {
                f.frame_ticks_for(self.wave)?
            } else {
                self.s.shot_gap
            };
            if let Some(mut p) = self.s.projectile_frames {
                if let Some(f) = self.effective.and_then(|r| r.firing) {
                    p.multi_targets = f.multi_targets;
                    p.bounce_hops = f.bounce_hops;
                }
                let cache = self.source_attack_cache.and_then(|c| c.current);
                if let Some(c) = cache {
                    p.multi_targets = c.multi;
                    p.bounce_hops = c.bounce;
                }
                if let Some(cfg) = self.s.firing_clock {
                    if cfg.source_clock {
                        let has_target = projectile > 0. && self.select_target().is_some();
                        let speed = cache.map_or_else(
                            || {
                                cfg.bound_speed(
                                    self.effective
                                        .and_then(|r| r.firing)
                                        .map_or(cfg.attack_speed, |r| r.attack_speed),
                                ) + self
                                    .workshop
                                    .as_ref()
                                    .map_or(0., |s| s.delta(workshop::SPEED))
                            },
                            |c| c.speed,
                        ) * self
                            .effects
                            .as_ref()
                            .and_then(|s| s.restorative)
                            .map_or(1., |r| r.factor(t));
                        p.shots = self
                            .firing_clock
                            .as_mut()
                            .unwrap()
                            .source_due(cfg, speed, has_target)?;
                    } else {
                        p.shots = self.firing_clock.as_mut().unwrap().take_due(cfg, p.lss);
                    }
                }
                if self.contact_audit.is_some() && projectile > 0. {
                    // Sample the same strict main-target test, even if the
                    // frame clock issued zero shots. No RNG or target changes.
                    let range = self.s.source_target_range.unwrap();
                    for e in self.enemy.values_mut() {
                        if e.body.is_some_and(|b| range.main(b.point)) {
                            e.reward.exposure.sample(p.shots > 0);
                        }
                    }
                }
                if p.shots > 0 {
                    self.resolve_projectile_frame(p, t, projectile, cl_damage)?;
                }
            } else if let Some(source) = if self.s.spatial.is_some() && projectile == 0. {
                None
            } else {
                self.select_target()
            } {
                let others = self.enemy.len() > 1;
                let shield = self.shield_at(source).map_or(1., |v| v.0);
                let scout = self.scout_factor();
                let e = self.enemy.get_mut(&source).ok_or("source vanished")?;
                let origin = e.body.map(|b| b.point);
                let source_mult = shield
                    * if e.target.stacks > 0 {
                        combat::shock_stack(self.shock, e.target.stacks as f64)
                    } else {
                        1.
                    };
                let source_mult = if let (Some(cfg), Some(p)) = (self.s.uw, origin) {
                    source_mult
                        * cfg.spotlight(
                            p,
                            e.target.boss,
                            t,
                            self.profile_uw.spotlight_bonus_multiplier * self.super_tower.spotlight,
                        )
                } else {
                    source_mult
                };
                let source_mult = source_mult
                    * self
                        .s
                        .support
                        .zip(origin)
                        .map_or(1., |(c, p)| c.amplify(t, p));
                let source_mult = source_mult * e.control.wild(t);
                let distance_mult = self
                    .s
                    .spatial
                    .zip(origin)
                    .map_or(1., |(g, p)| g.projectile_multiplier_with_scout(p, scout));
                let damage = e.target.weapon_hit(
                    projectile * self.super_tower.projectile * source_mult * distance_mult,
                    true,
                )?;
                self.projectile_damage += damage;
                if let Some(l) = self.accounting.as_mut() {
                    l.hit(attribution::Source::Projectile, damage);
                }
                if let Some(m) = self.spatial_metrics.as_mut() {
                    m.projectile_shots += 1;
                }
                if e.target.hp <= 0. {
                    self.kill_enemy(source, attribution::Source::Projectile)?;
                }
                if others && self.cl_rng.chance(self.chance) {
                    self.cast_chain(source, origin, cl_damage, source_mult)?;
                }
                // Knockback applies after CL resolution to a surviving projectile target only.
                let view = self.uw_view(t);
                if let (Some(g), Some(e)) = (self.s.spatial, self.enemy.get_mut(&source)) {
                    if projectile > 0. && self.knockback_rng.chance(g.knockback_chance) {
                        let k = e.motion_for(g, self.s.uw);
                        let b = e.body.as_mut().ok_or("missing spatial target")?;
                        if if let Some(v) = view {
                            let held = g
                                .capture_epoch(b.point, k.bh_immune, v.bh, self.s.seed)
                                .is_some();
                            g.knockback_if(b, k, t, held)
                        } else {
                            g.knockback_typed(b, k, t, self.s.seed)
                        } {
                            self.spatial_metrics.as_mut().unwrap().knockbacks += 1;
                            e.next_attack = NEVER;
                        }
                    }
                }
            }
        }
        if source_update {
            self.source_sentry_update(t)?;
            self.source_bh_update(t)?;
        }
        if t == self.next_drain() && self.drain_vampires(t, effective_rules)? {
            return Ok(Some(End::Dead));
        }
        if self.flush_parting(t, effective_rules)? {
            return Ok(Some(End::Dead));
        }
        self.clean_attacks();
        while let Some(&Reverse((due, id))) = self.attacks.peek() {
            if due < t {
                return Err("missed scheduled attack".into());
            }
            if due != t {
                break;
            }
            self.attacks.pop();
            let thorn_shield = self.shield_at(id).map_or(1., |v| v.1);
            let view = self.uw_view(t);
            let mut wall_radius = self.wall_radius();
            let mut cf_mult = 1.;
            let mut pc_overlap = false;
            let e = self.enemy.get_mut(&id).ok_or("attack target vanished")?;
            if let Some(g) = self.s.spatial {
                let b = e.body.ok_or("missing spatial attacker")?;
                let mut k = e.motion_for(g, self.s.uw);
                if let Some(r) = wall_radius {
                    k.stop = k.stop.max(r);
                }
                let held = if let Some(v) = view {
                    if self.s.unique.is_some_and(|c| c.collapse) {
                        pc_overlap = g.capture_epoch(b.point, false, v.bh, self.s.seed).is_some();
                    }
                    if v.cf && b.point.norm2() <= g.field.radius * g.field.radius {
                        cf_mult = 1. - self.s.uw.unwrap().cf_reduction;
                    }
                    g.capture_epoch(b.point, k.bh_immune, v.bh, self.s.seed)
                        .is_some()
                } else {
                    g.capture(b.point, k.bh_immune, t, self.s.seed).is_some()
                };
                if t < e.stunned_until() || !k.at_stop(b.point) || (!k.allow_held_attack && held) {
                    e.next_attack = NEVER;
                    self.clean_attacks();
                    continue;
                }
            }
            let mut attacker_rules = effective_rules;
            let kind = e.kind();
            if kind == Some(roster::Kind::Commander) {
                let cfg = self.s.fleet.unwrap();
                let point = e.body.unwrap().point;
                let interval = e.typed.unwrap().interval;
                e.next_attack = t + (interval as f64 * card_attack_factor).ceil() as u64;
                if card_attack_factor > 1. {
                    self.active_cards
                        .as_mut()
                        .unwrap()
                        .metrics
                        .slowed_attack_schedules += 1;
                }
                self.attacks.push(Reverse((e.next_attack, id)));
                let basic = self.table[self.hl - 1].hp;
                let mut buffs = 0;
                for target in self.enemy.values_mut() {
                    if target.target.boss || target.kind().is_some_and(|k| k.fleet()) {
                        continue;
                    }
                    if let (Some(b), Some(r)) = (target.body, target.typed) {
                        if b.point.dist2(point) <= cfg.commander_radius * cfg.commander_radius {
                            target.fleet.stacks += 1;
                            let hp = basic * r.hp_mult * cfg.buff(target.fleet.stacks);
                            if !hp.is_finite() {
                                return Err("Commander HP overflow".into());
                            }
                            target.target.max_hp = hp;
                            target.target.hp = hp;
                            target.fleet.buff_speed = cfg.buff(target.fleet.stacks.min(8));
                            buffs += 1;
                        }
                    }
                }
                let m = &mut self.fleet.as_mut().unwrap().metrics;
                m.commander_pulses += 1;
                m.commander_buffs += buffs;
                self.clean_attacks();
                continue;
            }
            if kind == Some(roster::Kind::Saboteur) {
                let cfg = self.s.fleet.unwrap();
                if wall_radius.is_some() && self.fleet_rng.chance(cfg.saboteur_wall_bypass) {
                    wall_radius = None;
                }
                let m = &mut self.fleet.as_mut().unwrap().metrics;
                if wall_radius.is_some() {
                    m.saboteur_wall_hits += 1;
                } else if self.fleet_rng.chance(cfg.saboteur_miss) {
                    m.saboteur_misses += 1;
                } else {
                    m.saboteur_hits += 1;
                    if e.fleet.drain <= cfg.saboteur_levels as u64 {
                        e.fleet.drain += 1;
                        m.cl_levels_drained += 1;
                        m.active_cl_drains += 1;
                    }
                }
            }

            if kind.is_some_and(|k| k.ranged()) {
                attacker_rules.melee_growth = false;
            }
            let overcharge = kind == Some(roster::Kind::Overcharge);
            let saboteur = kind == Some(roster::Kind::Saboteur);
            let before_cf = if overcharge {
                let cfg = self.s.fleet.unwrap();
                let raw = fleet::bolt(e.damage, cfg.overcharge_growth, e.fleet.bolts)?
                    * (1. - e.target.thunder_cut(effective_rules.chain_thunder));
                e.fleet.bolts += 1;
                raw
            } else if saboteur {
                0.
            } else {
                e.target.attack_raw(
                    e.damage * enemy_attack_multiplier * (1. - e.nmp),
                    attacker_rules,
                )?
            };
            if overcharge {
                cf_mult = 1.;
            }
            let after_cf = before_cf * cf_mult;
            let after_flame = after_cf * (1. - e.control.flame_cut);
            let raw = if let (Some(c), Some(u)) = (self.s.unique, self.unique.as_mut()) {
                u.reduce(c, pc_overlap, after_flame)
            } else {
                after_flame
            };
            if let Some(s) = self.control.as_mut() {
                s.metrics.flame_raw_removed += after_cf - after_flame;
            }
            if cf_mult < 1. {
                if let Some(u) = self.uw.as_mut() {
                    u.metrics.cf_reduced_attacks += 1;
                    u.metrics.cf_raw_damage_removed += before_cf - after_cf;
                }
            }
            let survival_trace_input = if self.survival_trace.is_some() {
                Some((
                    survival_trace::Site {
                        tick: t,
                        wave: self.wave,
                        attacker_kind: kind,
                        attacker_id: Some(id),
                        phase: survival_trace::Phase::Attack,
                    },
                    survival_trace::Before {
                        health: self.survival.hp,
                        raw_to_survival: raw,
                        wall_standing: self.wall.as_ref().is_some_and(|w| w.standing()),
                        shield_meter: self.survival.shield_meter,
                        shield_locked_until: self.survival.shield_locked_until,
                    },
                ))
            } else {
                None
            };
            let wall_before = self.wall.as_ref().map_or(0., |w| w.metrics.hp_removed);
            let hit = if saboteur {
                if wall_radius.is_some() {
                    let c = self.s.wall.unwrap();
                    self.wall
                        .as_mut()
                        .unwrap()
                        .receive(c, t, self.wave, 0., 0.)?;
                }
                v30::HitResult {
                    saver: Saver::None,
                    damage: 0.,
                    dome_blocked: 0.,
                }
            } else if let (Some(c), Some(w)) =
                (self.s.wall, self.wall.as_mut().filter(|w| w.standing()))
            {
                let (damage, dome) = if w.immune(t) || card_wall_immune {
                    (0., 0.)
                } else {
                    self.survival.wall_hit(raw, &self.c, effective_rules)?
                };
                w.receive(c, t, self.wave, damage, dome)?;
                v30::HitResult {
                    saver: Saver::None,
                    damage: 0.,
                    dome_blocked: 0.,
                }
            } else {
                self.survival.hit(
                    raw,
                    &self.c,
                    &mut e.target,
                    self.dd_rng.unit(),
                    t,
                    effective_rules,
                )?
            };
            if let (Some(trace), Some((site, before))) =
                (self.survival_trace.as_mut(), survival_trace_input)
            {
                trace.observe(site, before, hit);
            }
            if let (Some(c), Some(state)) = (self.s.berserker, self.berserker.as_mut()) {
                state.observe_save(c, hit.saver, t);
            }
            if let Some(p) = self.s.progression {
                p.observe_save(self.wave, hit.saver, &mut self.sprint_cancelled_at);
            }
            if hit.saver == Saver::SecondWind {
                if let (Some(c), Some(s)) = (self.s.active_cards, self.active_cards.as_mut()) {
                    s.observe_second_wind(c, self.wave);
                }
                if let (Some(c), Some(w)) = (self.s.wall, self.wall.as_mut()) {
                    w.second_wind(c, t);
                }
            }
            if overcharge {
                let m = &mut self.fleet.as_mut().unwrap().metrics;
                m.overcharge_bolts += 1;
                m.bolt_raw += raw;
                m.bolt_tower_hp += hit.damage;
                m.bolt_wall_hp +=
                    self.wall.as_ref().map_or(0., |w| w.metrics.hp_removed) - wall_before;
            }
            self.incoming += hit.damage;
            self.dome_blocked += hit.dome_blocked;
            self.enemy_attacks += 1;
            if let Some(m) = self.roster_metrics.as_mut() {
                m.ranged_attacks += u64::from(kind == Some(roster::Kind::Ranged));
                m.ray_attacks += u64::from(kind == Some(roster::Kind::Ray));
            }
            match hit.saver {
                Saver::DeathDefy => self.death_defies += 1,
                Saver::Shield => self.shield_saves += 1,
                Saver::SecondWind => self.second_winds += 1,
                _ => {}
            }
            if hit.saver == Saver::SecondWind && self.s.second_wind_blast {
                self.apply_second_wind_blast()?;
                if self.flush_parting(t, effective_rules)? {
                    return Ok(Some(End::Dead));
                }
                self.clean_attacks();
                continue; // Current attacker and its future heap entries are gone.
            }
            let mut thorn_rules = effective_rules;
            if kind.is_some_and(|k| k.fleet()) {
                thorn_rules.thorns = self.s.rules.thorns * 0.15;
            }
            thorn_rules.thorns *= thorn_shield;
            if wall_radius.is_some() {
                let c = self.s.wall.unwrap();
                thorn_rules.thorns *= c.thorns * (1. + c.sharp * e.wall_thorn_hits as f64);
                if thorn_rules.thorns > 0. {
                    e.wall_thorn_hits += 1;
                    self.wall.as_mut().unwrap().metrics.thorn_hits += 1;
                }
            }
            let damage = if kind.is_some_and(|k| k.fleet()) {
                e.target.thorn_damage(e.target.hp * thorn_rules.thorns)?
            } else {
                e.target.thorn_hit(thorn_rules)?
            };
            if wall_radius.is_some() {
                let m = &mut self.wall.as_mut().unwrap().metrics;
                m.thorn_hp += damage;
                m.thorn_kills += u64::from(e.target.hp <= 0.);
            }
            self.thorns_damage += damage;
            if let Some(l) = self.accounting.as_mut() {
                l.hit(attribution::Source::Thorns, damage);
            }
            if e.target.hp <= 0. {
                self.kill_enemy(id, attribution::Source::Thorns)?;
            } else {
                let interval = e.typed.map_or(attack_interval, |r| r.interval);
                let interval = if overcharge {
                    interval
                } else {
                    e.control.attack_interval(interval)
                };
                e.next_attack = t + (interval as f64 * card_attack_factor).ceil() as u64;
                if card_attack_factor > 1. {
                    self.active_cards
                        .as_mut()
                        .unwrap()
                        .metrics
                        .slowed_attack_schedules += 1;
                }
                self.attacks.push(Reverse((e.next_attack, id)));
            }
            if self.s.energy_shield_repel > 0. && hit.saver == Saver::Shield {
                self.apply_energy_shield_repel(t)?;
            }
            if hit.saver == Saver::Dead || self.flush_parting(t, effective_rules)? {
                return Ok(Some(End::Dead));
            }
            self.clean_attacks();
        }
        if !self.pending_children.is_empty() {
            if let Some(end) = self.flush_children()? {
                return Ok(Some(end));
            }
        }
        if self.s.spatial.is_some() && self.enemy.is_empty() && !self.source_sentry_pending() {
            self.next_motion = NEVER;
        }
        if source_update {
            if let Some(p) = self.source_enemy_pool.as_mut() {
                p.commit_frame(t);
            }
            if let Some(c) = self.source_attack_cache.as_mut() {
                c.commit(t);
            }
        }
        Ok(None)
    }
    // A checkpoint between events advances a disposable copy. Advancing
    // the live clocks there would change integration, RNG and frame counts.
    fn series(mut self, stops: &[u64]) -> Result<Vec<Outcome>, String> {
        let horizon = self.table.len() as u64 * self.s.wave_ticks;
        if stops.is_empty()
            || stops.len() > 128
            || stops.windows(2).any(|w| w[0] >= w[1])
            || stops[stops.len() - 1] > 100_000_000
            || horizon > 100_000_000
        {
            return Err("need 1 to 128 strictly increasing observation ticks within budget".into());
        }
        let mut out = Vec::with_capacity(stops.len());
        for &stop in stops {
            loop {
                let t = self.next();
                if t > stop {
                    let mut copy = self.clone();
                    let end = copy.step(stop)?.unwrap_or(End::Observation);
                    out.push(copy.finish(end)?);
                    if end != End::Observation {
                        return Ok(out);
                    }
                    break;
                }
                if t > horizon {
                    return Err("missing horizon event".into());
                }
                if let Some(end) = self.step(t)? {
                    out.push(self.finish(end)?);
                    return Ok(out);
                }
                if t == stop {
                    out.push(self.finish(End::Observation)?);
                    break;
                }
            }
        }
        Ok(out)
    }
    fn simulate(self, mode: &str) -> Result<Outcome, String> {
        self.simulate_until(mode, None)
    }
    /// Observe after all events at the requested tick. Earlier terminal outcomes
    /// retain their identity; a stopped observation is not a completed battle.
    fn simulate_until(mut self, mode: &str, stop_tick: Option<u64>) -> Result<Outcome, String> {
        if stop_tick.is_some_and(|t| t > 100_000_000) {
            return Err("observation tick budget exceeded".into());
        }
        let horizon = self.table.len() as u64 * self.s.wave_ticks;
        if horizon > 100_000_000 {
            return Err("tick budget exceeded".into());
        }
        match mode {
            "event" => loop {
                let t = self.next();
                if let Some(stop) = stop_tick.filter(|stop| t > *stop) {
                    // Advance continuous clocks/regen to the observation without
                    // executing a future spawn, shot, or attack.
                    if let Some(end) = self.step(stop)? {
                        return self.finish(end);
                    }
                    return self.finish(End::Observation);
                }
                if t > horizon {
                    return Err("missing horizon event".into());
                }
                if let Some(end) = self.step(t)? {
                    return self.finish(end);
                }
                if stop_tick == Some(t) {
                    return self.finish(End::Observation);
                }
            },
            "tick" => {
                for t in 0..=horizon {
                    // Independent frame scan: advance individual empty shot slots, not a heap jump.
                    if self.firing_clock.is_none()
                        && self.enemy.is_empty()
                        && self.next_shot == t
                        && self.next_wave != t
                        && self.next_spawn != t
                        && self.next_boss != t
                        && self.next_motion != t
                        && self.next_roster() != t
                        && self.next_drain() != t
                        && self.next_vampire_stun_expiry() != t
                        && self.next_recovery() != t
                        && self.next_uw() != t
                        && self.next_ordnance() != t
                        && self.next_economy() != t
                        && self.next_support() != t
                        && self.next_control() != t
                        && self.next_wall() != t
                        && self.next_unique() != t
                        && self.next_extra() != t
                        && self.next_drop_mines() != t
                    {
                        self.next_shot += self.s.shot_gap;
                    }
                    if stop_tick == Some(t)
                        || self.next_wave == t
                        || self.next_spawn == t
                        || self.next_boss == t
                        || self.next_shot == t
                        || self.next_motion == t
                        || self.next_roster() == t
                        || self.next_drain() == t
                        || self.next_vampire_stun_expiry() == t
                        || self.next_recovery() == t
                        || self.next_uw() == t
                        || self.next_ordnance() == t
                        || self.next_economy() == t
                        || self.next_support() == t
                        || self.next_control() == t
                        || self.next_wall() == t
                        || self.next_unique() == t
                        || self.next_extra() == t
                        || self.next_drop_mines() == t
                        || self.enemy.values().any(|e| e.next_attack == t)
                    {
                        if let Some(end) = self.step(t)? {
                            return self.finish(end);
                        }
                        if stop_tick == Some(t) {
                            return self.finish(End::Observation);
                        }
                    }
                }
                Err("missing terminal event".into())
            }
            _ => Err("mode must be event or tick".into()),
        }
    }
}
fn load_combat(p: &str) -> Result<[f64; 36], String> {
    let s = fs::read_to_string(p).map_err(|e| e.to_string())?;
    let mut it = s.lines();
    if it.next() != Some(combat::HEADER) {
        return Err("combat header mismatch".into());
    }
    let row = it.next().ok_or("missing combat row")?;
    if it.next().is_some() {
        return Err("exactly one effective combat row required".into());
    }
    let v = row
        .split('\t')
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    v.try_into()
        .map_err(|_| "combat row must have 36 columns".into())
}
/// Both schedulers implement the same experimental state transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheduler {
    Event,
    Tick,
}
impl Scheduler {
    fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Tick => "tick",
        }
    }
}
/// Immutable inputs shared by independent jobs. Not a calibrated game build.
#[derive(Clone, Debug)]
pub struct PreparedBattle {
    scenario: Scenario,
    table: Vec<Stat>,
    combat: [f64; 36],
    profile: Option<profile::Profile>,
    roster: Option<roster::Plan>,
}
impl PreparedBattle {
    pub fn load(stats: &str, combat: &str, scenario: &str) -> Result<Self, String> {
        let prepared = Self {
            scenario: Scenario::load(scenario)?,
            table: wave::load(stats)?,
            combat: load_combat(combat)?,
            profile: None,
            roster: None,
        };
        // load() is a staging step: the profile is attached by the caller.
        // Validate the real scenario first, then run the existing no-profile
        // bootstrap checks. Final validation/observe/simulate require the profile.
        prepared.scenario.validate()?;
        let mut bootstrap = prepared.scenario;
        bootstrap.els_source_f32_tier = 0;
        if let Some(workshop) = bootstrap.workshop.as_mut() {
            workshop.source_pool = None;
            workshop.source_els = None;
            workshop.free_perks = None;
        }
        Battle::new(bootstrap, &prepared.table, prepared.combat)?;
        Ok(prepared)
    }
    pub fn with_wave_profile(mut self, path: &str) -> Result<Self, String> {
        self.profile = Some(profile::Profile::load(path, self.table.len())?);
        Ok(self)
    }
    pub fn with_typed_roster(mut self, path: &str) -> Result<Self, String> {
        let g = self
            .scenario
            .spatial
            .ok_or("typed roster requires spatial config")?;
        let horizon = self.table.len() as u64 * self.scenario.wave_ticks;
        let plan = roster::Plan::load(path, g, horizon)?;
        self.roster = Some(if let Some(p) = self.scenario.progression {
            plan.bind_progression(p, self.scenario.wave_ticks, self.table.len())?
        } else {
            plan
        });
        Ok(self)
    }
    pub fn validate_inputs(&self) -> Result<(), String> {
        Battle::with_profile(
            self.scenario,
            &self.table,
            self.combat,
            self.profile.as_ref(),
        )?
        .with_roster(self.roster.as_ref())?;
        Ok(())
    }
    pub fn seed(&self) -> u64 {
        self.scenario.seed
    }
    /// Conditional prefix measurement, inclusive of events at `stop_tick`.
    /// The existing simulate method and its terminal semantics are unchanged.
    pub fn observe(
        &self,
        seed: u64,
        scheduler: Scheduler,
        stop_tick: u64,
    ) -> Result<Outcome, String> {
        let mut scenario = self.scenario;
        scenario.seed = seed;
        Battle::with_profile(scenario, &self.table, self.combat, self.profile.as_ref())?
            .with_roster(self.roster.as_ref())?
            .simulate_until(scheduler.as_str(), Some(stop_tick))
    }
    /// Inclusive event-scheduler observations. A terminal outcome takes
    /// precedence and ends the series, even when more ticks were requested.
    pub fn observe_series(&self, seed: u64, stops: &[u64]) -> Result<Vec<Outcome>, String> {
        let mut scenario = self.scenario;
        scenario.seed = seed;
        Battle::with_profile(scenario, &self.table, self.combat, self.profile.as_ref())?
            .with_roster(self.roster.as_ref())?
            .series(stops)
    }
    pub fn simulate(&self, seed: u64, scheduler: Scheduler) -> Result<Outcome, String> {
        let mut scenario = self.scenario;
        scenario.seed = seed;
        Battle::with_profile(scenario, &self.table, self.combat, self.profile.as_ref())?
            .with_roster(self.roster.as_ref())?
            .simulate(scheduler.as_str())
    }
}
impl Outcome {
    pub fn end(&self) -> End {
        self.end
    }
}

pub fn run_cli(a: &[String]) -> Result<(), String> {
    if a.get(1).map(String::as_str) == Some("workshop-probe") {
        return workshop_probe::run_cli(a);
    }
    let series = a.get(1).map(String::as_str) == Some("observe-series");
    if series || a.get(1).map(String::as_str) == Some("observe") {
        if a.len() != 9 && a.len() != 10 {
            return Err("usage: observe STATS COMBAT SCENARIO TICK SEED PROFILE_OR_- ROSTER_OR_- [event|tick]".into());
        }
        let stops = if series {
            if a[5].len() > 2048 {
                return Err("oversize observation list".into());
            }
            a[5].split(',')
                .map(|x| x.parse::<u64>().map_err(|_| "invalid observation tick"))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            vec![a[5]
                .parse::<u64>()
                .map_err(|_| "invalid observation tick")?]
        };
        let seed = a[6]
            .parse::<u64>()
            .map_err(|_| "invalid observation seed")?;
        let scheduler = match a.get(9).map_or("event", String::as_str) {
            "event" => Scheduler::Event,
            "tick" => Scheduler::Tick,
            _ => return Err("observation scheduler must be event or tick".into()),
        };
        let mut prepared = PreparedBattle::load(&a[2], &a[3], &a[4])?;
        if a[7] != "-" {
            prepared = prepared.with_wave_profile(&a[7])?;
        }
        if a[8] != "-" {
            prepared = prepared.with_typed_roster(&a[8])?;
        }
        if series {
            if scheduler.as_str() != "event" {
                return Err("observe-series requires event scheduler".into());
            }
            let rows = prepared.observe_series(seed, &stops)?;
            for (stop, row) in stops.iter().zip(rows) {
                println!("{{\"requested_observation_tick\":{stop},\"seed\":\"{seed}\",\"scheduler\":\"event\",\"outcome\":{}}}",row.json());
            }
            return Ok(());
        }
        let stop = stops[0];
        let outcome = prepared.observe(seed, scheduler, stop)?;
        println!(
            "{{\"requested_observation_tick\":{stop},\"seed\":\"{seed}\",\"scheduler\":\"{}\",\"outcome\":{}}}",
            scheduler.as_str(), outcome.json()
        );
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("validate-combat-1330") {
        return combat1330::validate_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("validate-input") {
        if a.len() != 7 {
            return Err(
                "usage: validate-input STATS COMBAT SCENARIO PROFILE_OR_- ROSTER_OR_-".into(),
            );
        }
        let mut p = PreparedBattle::load(&a[2], &a[3], &a[4])?;
        if a[5] != "-" {
            p = p.with_wave_profile(&a[5])?;
        }
        if a[6] != "-" {
            p = p.with_typed_roster(&a[6])?;
        }
        p.validate_inputs()?;
        println!(
            "{{\"status\":\"PASS\",\"waves\":{},\"nativeForecastReady\":false}}",
            p.table.len()
        );
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("guardian-formulas") {
        return extra::guardian_formula_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("golden-combo") {
        return economy::combo_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("firing-curve") {
        return firing::curve_cli(a);
    }
    if matches!(
        a.get(1).map(String::as_str),
        Some("rend-source-stat" | "mine-source-stat")
    ) {
        return early_stats::run_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("els-source-rate") {
        return els::source_rate_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("els-interval") {
        return els::run_cli(a);
    }
    if matches!(
        a.get(1).map(String::as_str),
        Some("spawn-counts" | "spawn-offers")
    ) {
        return spawn::run_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("wave-plan") {
        return progression::run_cli(a);
    }
    if matches!(a.get(1).map(String::as_str), Some("batch" | "typed-batch")) {
        return batch::run_cli(a);
    }
    if a.get(1).map(String::as_str) == Some("rayon-bench") {
        return batch::benchmark_cli(a);
    }
    let typed = a.get(1).map(String::as_str) == Some("typed-compare");
    let profiled = a.get(1).map(String::as_str) == Some("profile-compare");
    if (!profiled && !typed && a.len() != 5 && a.len() != 6)
        || (profiled && a.len() != 6)
        || (typed && a.len() != 6 && a.len() != 7)
    {
        return Err("usage: event|tick|compare STATS COMBAT SCENARIO [repeats]; profile-compare STATS COMBAT SCENARIO PROFILE; typed-compare STATS COMBAT SCENARIO ROSTER [PROFILE]".into());
    }
    for p in &a[2..5] {
        if !Path::new(p).is_file() {
            return Err("missing input file".into());
        }
    }
    let mut prepared = PreparedBattle::load(&a[2], &a[3], &a[4])?;
    if profiled {
        prepared = prepared.with_wave_profile(&a[5])?;
    }
    if typed {
        prepared = prepared.with_typed_roster(&a[5])?;
        if a.len() == 7 {
            prepared = prepared.with_wave_profile(&a[6])?;
        }
    }
    let n = if a.len() == 6 && !profiled && !typed {
        a[5].parse::<usize>().map_err(|e| e.to_string())?
    } else {
        1
    };
    if n == 0 || n > 20 {
        return Err("repeats must be 1–20".into());
    }
    let modes = if a[1] == "compare" || profiled || typed {
        vec!["event", "tick"]
    } else {
        vec![a[1].as_str()]
    };
    let mut results = vec![];
    for mode in modes {
        let mut times = Vec::new();
        let mut outcome = None;
        for _ in 0..n {
            let t = Instant::now();
            let scheduler = match mode {
                "event" => Scheduler::Event,
                "tick" => Scheduler::Tick,
                _ => return Err("mode must be event or tick".into()),
            };
            let r = prepared.simulate(prepared.seed(), scheduler)?;
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            if let Some(ref prev) = outcome {
                if *prev != r {
                    return Err("nondeterministic result".into());
                }
            }
            outcome = Some(r);
        }
        times.sort_by(f64::total_cmp);
        let median = if n % 2 == 1 {
            times[n / 2]
        } else {
            (times[n / 2 - 1] + times[n / 2]) / 2.
        };
        let r = outcome.unwrap();
        println!(
            "{{\"scheduler\":\"{mode}\",\"median_ms\":{median},\"repeats\":{n},\"outcome\":{}}}",
            r.json()
        );
        results.push(r);
    }
    if results.len() == 2 && results[0] != results[1] {
        return Err("scheduler outcome mismatch".into());
    }
    Ok(())
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    pub(super) fn scenario() -> Scenario {
        Scenario {
            wave_ticks: 10,
            spawn_gap: 10,
            shot_gap: 100,
            contact_delay: 2,
            attack_gap: 3,
            boss_every: 0,
            capacity: 16,
            health: 100.,
            regen: 0.,
            package: 0.,
            package_p: 0.,
            shock_p: 0.,
            shock_cap: 0,
            scatter_cl_amp: 0.,
            hskip: 0.,
            askip: 0.,
            seed: 123,
            spatial: None,
            progression: None,
            els_clock: None,
            els_source_f32_tier: 0,
            accounting: false,
            projectile_frames: None,
            lss_sequential_targets: false,
            lss_group_armor: false,
            lss_residual_cl: false,
            lss_group_smite: false,
            smite_perks: None,
            protector_preselected: false,
            lifetime_diagnostics: false,
            dw_source_amplifier: false,
            dw_scene_units: 0.,
            dw_scene_physics_ticks: 6,
            dw_scene_contact_phase_ticks: None,
            dw_target_multiplier: false,
            source_hit_multiplier: None,
            source_cl_contact: None,
            source_shared_damage_basis: false,
            source_uw_power: None,
            source_target_range: None,
            source_enemy_pool_order: false,
            source_pool_physics_ticks: 0,
            source_spawn_frames: false,
            source_contact_audit: false,
            shockwave: None,
            projectile_ledger: false,
            source_rend_report: false,
            source_sentry_phase: false,
            source_orb_physics_ticks: 0,
            source_bh_perk_wave: 0,
            source_bh_perk_ticks: 0,
            source_bh_hit: None,
            death_ray: None,
            source_attack_cache: false,
            firing_clock: None,
            effects: None,
            drop_mines: None,
            recovery_clock: None,
            uw: None,
            chrono_loop: None,
            ordnance: None,
            economy: None,
            support: None,
            control: None,
            workshop: None,
            wall: None,
            fleet: None,
            dome_skip_bonus: false,
            dome_schedule: v30::DomeSchedule::default(),
            protector_spacing: 0,
            unique: None,
            extra: None,
            berserker: None,
            super_tower: None,
            targeting: None,
            active_cards: None,
            vampire_drain_source_policy: false,
            second_wind_blast: false,
            energy_shield_repel: 0.,
            survival_trace: false,
            rules: Rules {
                projectile: 100.,
                ..Rules::default()
            },
        }
    }
    pub(super) fn combat() -> [f64; 36] {
        [
            100., 100., 0., 0., 0., 0., 1., 0., 0., 0., 1., 0., 1., 0., 0., 100., 1., 1., 1., 1.,
            5., 0., 0., 0., 1., 0., -1., 0., 0., 0., 0., 1., 1., 1., 1., 0.,
        ]
    }
    fn both(s: Scenario, t: &[Stat], c: [f64; 36]) -> Outcome {
        let a = Battle::new(s, t, c).unwrap().simulate("event").unwrap();
        let b = Battle::new(s, t, c).unwrap().simulate("tick").unwrap();
        assert_eq!(a, b);
        a
    }
    #[test]
    fn series_matches_individual_limits_and_stops_at_terminal_state() {
        let mut s = scenario();
        s.health = 1e12;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1e8,
            damage: 1.,
        }; 4];
        let stops = [0, 1, 2, 3, 5, 9, 10, 14, 35, 80, 90];
        let build = || Battle::new(s, &table, c).unwrap();
        let obs = build().series(&stops).unwrap();
        for (o, &t) in obs.iter().zip(&stops) {
            assert_eq!(*o, build().simulate_until("event", Some(t)).unwrap());
        }
        assert_eq!(obs.last().unwrap().end, End::Horizon);
        assert_eq!(
            obs.len(),
            stops.iter().take_while(|&&x| x < s.wave_ticks * 4).count() + 1
        );
        for bad in [
            vec![],
            vec![8, 8],
            vec![3, 1],
            (0..129).collect(),
            vec![100_000_001],
        ] {
            assert!(build().series(&bad).is_err());
        }
        s.health = 1.;
        s.rules.projectile = 0.;
        let dead = Battle::new(s, &table, c)
            .unwrap()
            .series(&[1, 2, 3, 9])
            .unwrap();
        assert_eq!(dead.len(), 2);
        assert_eq!(dead[1].tick, 2);
        assert_ne!(dead[1].end, End::Observation);
    }
    #[test]
    fn death_ray_matches_schedulers_and_reconciles_contact_ledger() {
        let mut s = contact_scenario();
        s.shot_gap = 20;
        s.firing_clock.as_mut().unwrap().ticks_per_second = 300;
        s.wave_ticks = 240;
        s.spawn_gap = 60;
        s.death_ray = Some(death_ray::Config {
            first_wave: 1,
            period: 120,
            duration: 80,
            degrees: 360.,
            double: 1.,
            fraction: 1.,
        });
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1e15,
            damage: 1.,
        }; 4];
        let o = both(s, &table, c);
        let m = o.ray_metrics.unwrap();
        assert!(m.kills > 0 && m.hp > 0.);
        assert_eq!(m.casts, m.doubles);
        assert_eq!(m.unique, m.kills);
        let stops = [0, 1, 19, 20, 41, 95, 101, 300, 480, 910];
        let build = || Battle::new(s, &table, c).unwrap();
        for (o, t) in build().series(&stops).unwrap().iter().zip(stops) {
            assert_eq!(*o, build().simulate_until("event", Some(t)).unwrap());
        }
        s.death_ray.as_mut().unwrap().duration = 105;
        assert!(s.validate().is_err());
        s.death_ray.as_mut().unwrap().duration = 80;
        s.source_contact_audit = false;
        assert!(s.validate().is_err());
    }
    #[test]
    fn observation_stops_between_events_and_keeps_death_precedence() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 100.,
            damage: 40.,
        }];
        for stop in [0, 1, 2, 3, 5, 7, 8, 9, 11] {
            let run = |mode| {
                Battle::new(s, &table, c)
                    .unwrap()
                    .simulate_until(mode, Some(stop))
                    .unwrap()
            };
            let event = run("event");
            assert_eq!(event, run("tick"));
            if stop < 8 {
                let attacks = if stop < 2 {
                    0
                } else if stop < 5 {
                    1
                } else {
                    2
                };
                assert_eq!(
                    (event.end, event.tick, event.enemy_attacks, event.hp),
                    (End::Observation, stop, attacks, 100. - 40. * attacks as f64)
                );
            } else {
                assert_eq!(
                    (event.end, event.tick, event.enemy_attacks),
                    (End::Dead, 8, 3)
                );
            }
        }
    }
    #[test]
    fn observation_advances_regen_without_future_events_and_preserves_horizon() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.regen = 2.;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 100.,
            damage: 10.,
        }];
        let run = |mode, stop| {
            Battle::new(s, &table, c)
                .unwrap()
                .simulate_until(mode, stop)
                .unwrap()
        };
        let at_three = run("event", Some(3));
        assert_eq!(at_three, run("tick", Some(3)));
        assert_eq!(
            (
                at_three.end,
                at_three.tick,
                at_three.enemy_attacks,
                at_three.hp
            ),
            (End::Observation, 3, 1, 92.)
        );
        let full = run("event", None);
        assert_eq!(full.end, End::Horizon);
        assert_eq!(full, run("event", Some(10)));
        assert_eq!(full, run("tick", Some(11)));
        assert!(Battle::new(s, &table, c)
            .unwrap()
            .simulate_until("event", Some(u64::MAX))
            .is_err());
    }
    #[test]
    fn observation_never_masks_capacity_failure() {
        let mut s = scenario();
        s.capacity = 1;
        s.spawn_gap = 1;
        s.rules.projectile = 0.;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        for mode in ["event", "tick"] {
            let result = Battle::new(s, &table, c)
                .unwrap()
                .simulate_until(mode, Some(1))
                .unwrap();
            assert_eq!(
                (result.end, result.tick, result.spawned),
                (End::Capacity, 1, 1)
            );
        }
    }
    #[test]
    fn kill_prevents_contact() {
        let t = [Stat {
            hp: 100.,
            damage: 1000.,
        }];
        let r = both(scenario(), &t, combat());
        assert_eq!(
            (r.end, r.spawned, r.killed, r.enemy_attacks, r.hp),
            (End::Horizon, 1, 1, 0, 100.)
        );
    }
    #[test]
    fn attack_and_death_exact() {
        let mut c = combat();
        c[10] = 0.;
        let t = [Stat {
            hp: 100.,
            damage: 40.,
        }];
        let mut s = scenario();
        s.rules.projectile = 0.;
        let r = both(s, &t, c);
        assert_eq!(
            (r.end, r.tick, r.enemy_attacks, r.hp, r.incoming),
            (End::Dead, 8, 3, 0., 100.)
        );
    }
    #[test]
    fn equal_timestamp_spawn_shot_attack() {
        let mut s = scenario();
        s.shot_gap = 2;
        s.rules.projectile = 50.;
        let mut c = combat();
        c[15] = 50.;
        let t = [Stat {
            hp: 100.,
            damage: 1000.,
        }];
        let r = both(s, &t, c);
        assert_eq!(
            (r.end, r.killed, r.enemy_attacks, r.hp),
            (End::Horizon, 1, 0, 100.)
        );
    }
    #[test]
    fn capacity_is_not_death() {
        let mut s = scenario();
        s.capacity = 1;
        s.spawn_gap = 1;
        s.rules.projectile = 0.;
        let mut c = combat();
        c[10] = 0.;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let r = both(s, &t, c);
        assert_eq!(
            (r.end, r.tick, r.spawned, r.killed, r.remaining),
            (End::Capacity, 1, 1, 0, 1)
        );
    }
    #[test]
    fn shock_and_smite_exact() {
        let mut s = scenario();
        s.shock_p = 1.;
        s.shock_cap = 2;
        s.rules.projectile = 1.;
        s.wave_ticks = 3;
        s.spawn_gap = 1;
        s.shot_gap = 2;
        s.contact_delay = 100;
        let mut c = combat();
        c[15] = 10.;
        c[21] = 1.;
        c[22] = 10.;
        c[24] = 1.5;
        c[26] = 0.;
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let r = both(s, &t, c);
        assert_eq!(
            (r.cl_hits, r.shock_hits, r.cl_damage, r.smite_damage),
            (1, 1, 10., 0.5)
        );
    }
    #[test]
    fn recovery_and_els() {
        let mut s = scenario();
        s.health = 1000.;
        s.package = 20.;
        s.package_p = 1.;
        s.hskip = 1.;
        s.askip = 1.;
        s.shot_gap = 10;
        let t = [
            Stat {
                hp: 100.,
                damage: 10.,
            },
            Stat {
                hp: 1e10,
                damage: 1e10,
            },
            Stat {
                hp: 1e20,
                damage: 1e20,
            },
        ];
        let r = both(s, &t, combat());
        assert_eq!(
            (r.end, r.wave, r.spawned, r.killed, r.recoveries, r.hp),
            (End::Horizon, 3, 3, 3, 2, 1000.)
        );
    }
    #[test]
    fn boss_hp_is_not_basic_hp() {
        let mut s = scenario();
        s.boss_every = 1;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let r = both(s, &t, combat());
        assert_eq!(
            (r.spawned, r.killed, r.remaining, r.projectile_damage),
            (2, 1, 1, 100.)
        );
    }
    #[test]
    fn reject_bad_scenario() {
        let mut s = scenario();
        s.shot_gap = 0;
        assert!(Battle::new(s, &[Stat { hp: 1., damage: 1. }], combat()).is_err());
        s = scenario();
        s.package_p = 1.1;
        assert!(s.validate().is_err());
    }
    #[test]
    fn randomized_scheduler_equivalence() {
        for seed in 0..64 {
            let mut s = scenario();
            s.seed = seed;
            s.wave_ticks = 67;
            s.spawn_gap = 7;
            s.shot_gap = 4;
            s.attack_gap = 5;
            s.contact_delay = 9;
            s.health = 700.;
            s.regen = 0.25;
            s.package = 50.;
            s.package_p = 0.55;
            s.shock_p = 0.3;
            s.shock_cap = 4;
            s.hskip = 0.43;
            s.askip = 0.67;
            s.capacity = 96;
            s.boss_every = 3;
            s.rules = Rules {
                projectile: 25.,
                armor: seed as u32 % 4,
                chain_thunder: 20,
                melee_growth: true,
                thorns: 0.05,
                max_recovery: 2.,
                dome_block: 0.4,
                dome_amp: 0.03,
                dome_cd: 20,
                preservation: 2,
                dd: 0.2,
                shield_charges: 2,
                shield_ticks: 40,
                shield_lock_ticks: 7,
                second_wind_ticks: 12,
                dimension_core_p: 0.6,
                ..Rules::default()
            };
            let mut c = combat();
            c[10] = 0.37;
            c[12] = 2.;
            c[14] = 1.;
            c[15] = 25.;
            c[21] = 1.;
            c[22] = 8.;
            c[26] = 3.;
            let t = (0..40)
                .map(|i| Stat {
                    hp: 60. + i as f64 * 15.,
                    damage: 1. + i as f64,
                })
                .collect::<Vec<_>>();
            both(s, &t, c);
        }
    }
    fn rows_profile(rows: &[(f64, f64, u32, f64, f64, u64, bool)]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for (i, &(h, a, armor, dd, thorns, interval, boss)) in rows.iter().enumerate() {
            text.push_str(&format!(
                "{}\t{h}\t{a}\t{armor}\t{dd}\t{thorns}\t{interval}\t{}\n",
                i + 1,
                u8::from(boss)
            ));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    #[test]
    fn profile_preserves_constant_model_outcome() {
        let mut s = scenario();
        s.wave_ticks = 67;
        s.spawn_gap = 7;
        s.shot_gap = 4;
        s.contact_delay = 9;
        s.attack_gap = 5;
        s.health = 1000.;
        s.boss_every = 3;
        s.hskip = 0.43;
        s.askip = 0.67;
        s.rules.projectile = 25.;
        s.rules.armor = 2;
        s.rules.dd = 0.2;
        s.rules.thorns = 0.05;
        let table = vec![
            Stat {
                hp: 60.,
                damage: 1.
            };
            40
        ];
        let rows = (1..=40)
            .map(|w| {
                (
                    s.hskip,
                    s.askip,
                    s.rules.armor,
                    s.rules.dd,
                    1.,
                    s.attack_gap,
                    w % 3 == 0,
                )
            })
            .collect::<Vec<_>>();
        let p = rows_profile(&rows);
        for seed in 0..8 {
            s.seed = seed;
            let expected = Battle::new(s, &table, combat())
                .unwrap()
                .simulate("event")
                .unwrap();
            let mut a = Battle::with_profile(s, &table, combat(), Some(&p))
                .unwrap()
                .simulate("event")
                .unwrap();
            let b = Battle::with_profile(s, &table, combat(), Some(&p))
                .unwrap()
                .simulate("tick")
                .unwrap();
            assert_eq!(a, b);
            assert!(a.profile_levels.take().is_some());
            assert_eq!(a, expected);
        }
    }
    #[test]
    fn profile_armor_is_spawn_local_and_current_interval_applies_to_next_attack() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.rules.thorns = 0.5;
        s.health = 10000.;
        let mut c = combat();
        c[10] = 0.;
        let table = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            2
        ];
        let p = rows_profile(&[
            (0., 0., 2, 0., 1., 9, false),
            (0., 0., 0, 0., 0.5, 2, false),
        ]);
        let mut b = Battle::with_profile(s, &table, c, Some(&p)).unwrap();
        assert_eq!(b.step(0).unwrap(), None);
        assert_eq!(b.enemy[&1].target.armor, 2);
        assert_eq!(b.step(2).unwrap(), None);
        assert_eq!(b.enemy[&1].target.armor, 1);
        assert_eq!(b.enemy[&1].next_attack, 11);
        assert_eq!(b.step(10).unwrap(), None);
        assert_eq!(b.enemy[&1].target.armor, 1);
        assert_eq!(b.enemy[&2].target.armor, 0);
        assert_eq!(b.step(11).unwrap(), None);
        assert_eq!(b.enemy[&1].target.armor, 0);
        assert_eq!(b.enemy[&1].next_attack, 13);
        assert_eq!(b.step(12).unwrap(), None);
        assert_eq!(b.enemy[&2].target.hp, 75.);
        assert_eq!(b.enemy[&2].next_attack, 14);
    }
    #[test]
    fn profile_death_defy_down_changes_lethal_outcome() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.attack_gap = 100;
        let mut c = combat();
        c[10] = 0.;
        let table = vec![
            Stat {
                hp: 100.,
                damage: 1000.
            };
            2
        ];
        let p = rows_profile(&[
            (0., 0., 0, 1., 1., 100, false),
            (0., 0., 0, 0., 1., 100, false),
        ]);
        let a = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("event")
            .unwrap();
        let b = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(
            (a.end, a.wave, a.tick, a.death_defies),
            (End::Dead, 2, 12, 1)
        );
    }
    #[test]
    fn profile_changes_els_axes_and_boss_schedule() {
        let mut s = scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.contact_delay = 100;
        s.health = 1e9;
        s.rules.projectile = 0.;
        let mut c = combat();
        c[10] = 0.;
        let table = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            6
        ];
        let p = rows_profile(&[
            (0.5, 0., 0, 0., 1., 3, false),
            (0.5, 1., 0, 0., 1., 3, true),
            (1., 1., 0, 0., 1., 3, false),
            (0., 1., 0, 0., 1., 3, true),
            (0., 0., 0, 0., 1., 3, false),
            (1., 0., 0, 0., 1., 3, true),
        ]);
        let a = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("event")
            .unwrap();
        let b = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(a.profile_levels, Some((4, 4)));
        assert_eq!((a.end, a.spawned, a.killed), (End::Horizon, 9, 0));
    }
    fn space_scenario() -> Scenario {
        let mut s = scenario();
        s.shot_gap = 1;
        s.contact_delay = 100;
        s.health = 1000.;
        s.rules.projectile = 1.;
        let mut g = spatial::fixture();
        g.knockback_chance = 0.;
        s.spatial = Some(g);
        s
    }
    #[test]
    fn spatial_range_contact_and_knockback_change_battle() {
        let mut s = space_scenario();
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let a = both(s, &table, c);
        assert_eq!((a.end, a.enemy_attacks, a.hp), (End::Horizon, 1, 990.));
        assert_eq!(a.spatial.unwrap().projectile_shots, 8);
        assert_eq!(a.spatial.unwrap().motion_samples, 9);
        s.spatial.as_mut().unwrap().knockback_chance = 1.;
        let b = both(s, &table, c);
        assert_eq!((b.enemy_attacks, b.hp), (0, 1000.));
        assert!(b.spatial.unwrap().knockbacks > 0);
    }
    #[test]
    fn spatial_target_priority_and_cl_neighbors() {
        let mut s = space_scenario();
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        let template = b.enemy[&1].clone();
        let place = |x: f64, y: f64, boss: bool| {
            let mut e = template.clone();
            e.body.as_mut().unwrap().point = spatial::Point { x, y };
            e.target.boss = boss;
            e
        };
        b.enemy.insert(1, place(7., 0., false));
        b.enemy.insert(2, place(3., 0., false));
        b.enemy.insert(3, place(5., 0., true));
        b.enemy.insert(4, place(9., 0., true));
        b.enemy.insert(5, place(3., 0., false));
        assert_eq!(b.select_target(), Some(2));
        s.spatial.as_mut().unwrap().boss_first = true;
        b.s = s;
        assert_eq!(b.select_target(), Some(3));
        b.quantity = 2.;
        assert_eq!(
            b.cl_targets(1, Some(spatial::Point { x: 7., y: 0. })),
            vec![3, 4]
        );
    }
    #[test]
    fn spatial_orb_kill_prevents_contact() {
        let mut s = space_scenario();
        s.rules.projectile = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.rings[0] = spatial::Ring {
            count: 1,
            radius: 5.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 0.1;
        let t = [Stat {
            hp: 100.,
            damage: 1000.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
            spatial::Point { x: 10., y: 0. };
        let r = b.simulate("event").unwrap();
        assert_eq!((r.end, r.killed, r.enemy_attacks), (End::Horizon, 1, 0));
        assert_eq!(r.spatial.unwrap().orb_kills, 1);
        assert_eq!(r.spatial.unwrap().orb_damage, 100.);
    }
    #[test]
    fn spatial_perma_bh_holds_basic_but_not_boss() {
        let mut s = space_scenario();
        s.wave_ticks = 40;
        s.spawn_gap = 40;
        s.rules.projectile = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.boss_speed = 2.;
        g.hole = spatial::Hole {
            count: 3,
            cooldown: 10,
            duration: 10,
            center_radius: 6.,
            radius: 12.,
            pull_per_tick: 1.,
        };
        g.field = spatial::Field {
            cooldown: 10,
            duration: 10,
            radius: 8.,
            slow: 0.5,
        };
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let a = both(s, &table, combat());
        assert_eq!(a.enemy_attacks, 0);
        assert!(a.spatial.unwrap().bh_held_steps > 0);
        assert_eq!(a.spatial.unwrap().cf_slowed_steps, 0);
        s.boss_every = 1;
        let b = both(s, &table, combat());
        assert!(b.spatial.unwrap().cf_slowed_steps > 0);
        assert!(b.enemy_attacks > 0);
    }
    #[test]
    fn spatial_distance_damage_only_on_projectile() {
        let mut s = space_scenario();
        s.shot_gap = 2;
        let g = s.spatial.as_mut().unwrap();
        g.damage_per_distance2 = 0.25;
        let table = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &table, c);
        let expected = [8., 6., 4., 2.]
            .into_iter()
            .map(|d| 1. + 0.25 * d * d)
            .sum::<f64>();
        assert!((a.projectile_damage - expected).abs() < 1e-10);
        assert_eq!(a.cl_damage, 0.);
    }
    #[test]
    fn spatial_scheduler_and_profile_equivalence() {
        let mut s = space_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 7;
        s.shot_gap = 2;
        s.health = 500.;
        s.boss_every = 3;
        let g = s.spatial.as_mut().unwrap();
        g.knockback_chance = 0.5;
        g.hole = spatial::Hole {
            count: 2,
            cooldown: 27,
            duration: 13,
            center_radius: 6.,
            radius: 3.,
            pull_per_tick: 0.4,
        };
        g.field = spatial::Field {
            cooldown: 23,
            duration: 13,
            radius: 8.,
            slow: 0.5,
        };
        g.rings[0] = spatial::Ring {
            count: 3,
            radius: 5.,
            radians_per_tick: 0.1,
        };
        g.orb_collision_radius = 0.4;
        let table = vec![
            Stat {
                hp: 1000.,
                damage: 2.
            };
            12
        ];
        let p = rows_profile(
            &(1..=12)
                .map(|w| (0.2, 0.5, w as u32 % 3, 0., 1., 3, w % 3 == 0))
                .collect::<Vec<_>>(),
        );
        for seed in 0..16 {
            s.seed = seed;
            let a = Battle::with_profile(s, &table, combat(), Some(&p))
                .unwrap()
                .simulate("event")
                .unwrap();
            let b = Battle::with_profile(s, &table, combat(), Some(&p))
                .unwrap()
                .simulate("tick")
                .unwrap();
            assert_eq!(a, b);
            assert_eq!(a.spawned, a.killed + a.remaining as u64);
        }
    }
    fn typed_plan(s: Scenario, waves: usize, rows: &str) -> roster::Plan {
        let h="tick\tkind\thp_multiplier\tattack_multiplier\tspeed_per_tick\tmass\tstop_radius\tfirst_attack_delay\tattack_interval\tshield_radius\tshield_damage_multiplier\tshield_thorns_multiplier";
        roster::Plan::parse(
            &format!("{h}\n{rows}\n"),
            s.spatial.unwrap(),
            waves as u64 * s.wave_ticks,
        )
        .unwrap()
    }
    fn typed_both(s: Scenario, t: &[Stat], c: [f64; 36], p: &roster::Plan) -> Outcome {
        let a = Battle::new(s, t, c)
            .unwrap()
            .with_roster(Some(p))
            .unwrap()
            .simulate("event")
            .unwrap();
        let b = Battle::new(s, t, c)
            .unwrap()
            .with_roster(Some(p))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(a, b);
        a
    }
    #[test]
    fn c32_lifetime_cl_first_contact_and_occupancy_accounting() {
        let mut m = LifetimeDiagnostics::default();
        let mut a = economy::Reward::default();
        m.record_cl(&mut a);
        m.record_cl(&mut a);
        let mut b = economy::Reward::default();
        m.record_cl(&mut b);
        assert_eq!(m.unique_cl, 2);
        m.death(150, attribution::Source::ChainLightning);
        m.death(601, attribution::Source::Orb);
        m.pulse(3, 1);
        m.pulse(0, 0);
        assert_eq!(m.dead_ticks, 751);
        assert_eq!(m.age_bins, [0, 1, 0, 0, 1, 0, 0]);
        assert_eq!(
            (m.pulse_live, m.pulse_new, m.empty_pulses, m.peak_at_pulse),
            (3, 1, 1, 3)
        );
    }
    #[test]
    fn preselected_spacing_uses_only_played_waves_and_one_identical_copy() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        let p = progression::Config {
            sprint_until: 0,
            skip: 0.,
            double: 0.,
            spawn_ticks: 20,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        };
        let check = |p, ticks: &[u64]| {
            let rows = ticks
                .iter()
                .map(|tick| format!("{tick}\tProtector\t1\t1\t0.001\t1\t1\t0\t20\t1\t1\t1"))
                .collect::<Vec<_>>()
                .join("\n");
            typed_plan(s, 20, &rows).check_protectors(p, 20, 20, 17, 7)
        };
        assert!(check(p, &[120, 120, 260, 260]).is_ok());
        assert!(check(p, &[100]).is_err());
        assert!(check(p, &[120, 120, 120]).is_err());
        assert!(check(p, &[120, 121]).is_err());
        assert!(check(p, &[120, 240]).is_err());
        let sprint = progression::Config {
            sprint_until: 20,
            ..p
        };
        assert!(check(sprint, &[20, 100, 180, 200, 380]).is_ok());
        let different = "120\tProtector\t1\t1\t0.001\t1\t1\t0\t20\t1\t1\t1\n120\tProtector\t2\t1\t0.001\t1\t1\t0\t20\t1\t1\t1";
        assert!(typed_plan(s, 20, different)
            .check_protectors(p, 20, 20, 17, 7)
            .is_err());
    }
    #[test]
    fn c30_preselected_preserves_same_type_protector_copy() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 0.,
            double: 0.,
            spawn_ticks: 20,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let row = "0\tProtector\t1\t1\t0.001\t1\t1\t0\t20\t1\t1\t1";
        let plan = typed_plan(s, 1, &format!("{row}\n{row}"));
        let old = typed_both(s, &t, combat(), &plan);
        assert_eq!((old.spawned, old.dropped_spawns), (1, 1));
        s.protector_preselected = true;
        let new = typed_both(s, &t, combat(), &plan);
        assert_eq!((new.spawned, new.dropped_spawns), (2, 0));
        assert!(Battle::new(s, &t, combat())
            .unwrap()
            .with_roster(None)
            .is_err());
    }
    #[test]
    fn typed_ranged_windup_and_no_melee_ramp() {
        let mut s = space_scenario();
        s.wave_ticks = 15;
        s.rules.projectile = 0.;
        s.rules.melee_growth = true;
        s.rules.thorns = 0.;
        let t = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let p = typed_plan(s, 1, "0\tRanged\t1\t1\t1\t1\t6\t2\t3\t0\t1\t1");
        let a = typed_both(s, &t, combat(), &p);
        assert_eq!(a.spawned, 1);
        assert_eq!(a.enemy_attacks, 3);
        assert_eq!(a.incoming, 30.);
        assert_eq!(a.roster.unwrap().ranged_attacks, 3);
    }
    #[test]
    fn typed_ray_no_knockback_or_orb_damage() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 1.;
        let g = s.spatial.as_mut().unwrap();
        g.knockback_chance = 1.;
        g.rings[0] = spatial::Ring {
            count: 1,
            radius: 7.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 20.;
        g.hole = spatial::Hole {
            count: 3,
            cooldown: 1,
            duration: 1,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 1.,
        };
        let p = typed_plan(s, 1, "0\tRay\t1\t2\t1\t2\t6\t3\t4\t0\t1\t1");
        let a = typed_both(
            s,
            &[Stat {
                hp: 1e6,
                damage: 10.,
            }],
            combat(),
            &p,
        );
        assert_eq!(a.spatial.unwrap().knockbacks, 0);
        assert_eq!(a.spatial.unwrap().orb_hits, 0);
        assert_eq!(a.spatial.unwrap().bh_capture_entries, 0);
        assert_eq!(a.roster.unwrap().ray_attacks, 4);
        assert_eq!(a.incoming, 80.);
    }
    #[test]
    fn typed_protector_shields_and_single_spawn_per_wave() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 10.;
        s.rules.thorns = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.rings[0] = spatial::Ring {
            count: 1,
            radius: 7.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 20.;
        let p=typed_plan(s,1,"0\tProtector\t0.6\t1\t1\t2\t1\t0\t10\t30\t0.6\t0.7\n0\tBasic\t1\t1\t1\t1\t1\t0\t10\t0\t1\t1\n1\tProtector\t0.6\t1\t1\t2\t1\t0\t10\t30\t0.6\t0.7");
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(
            s,
            &[Stat {
                hp: 1000.,
                damage: 1.,
            }],
            c,
            &p,
        );
        assert_eq!((a.spawned, a.dropped_spawns, a.killed), (2, 1, 0));
        assert_eq!(a.spatial.unwrap().orb_kills, 0);
        assert!(a.roster.unwrap().protected_orb_contacts > 0);
        assert_eq!(a.projectile_damage, 108.);
    }
    #[test]
    fn typed_tank_1330_static_packet_does_not_inherit_legacy_half() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        let stats = [Stat {
            hp: 100.125,
            damage: 44_133_336_949.6339,
        }];
        let inspect = |hp_factor: f64, attack_factor: f64| {
            let rows = format!("0\tTank\t{hp_factor}\t{attack_factor}\t0.5\t5\t1\t0\t20\t0\t1\t1");
            let plan = typed_plan(s, 1, &rows);
            let mut battle = Battle::new(s, &stats, combat())
                .unwrap()
                .with_roster(Some(&plan))
                .unwrap();
            battle.step(0).unwrap();
            let e = &battle.enemy[&1];
            (e.target.max_hp, e.damage)
        };
        let legacy = inspect(5., 0.5);
        let native = inspect(4.699999988079071, 0.9879999756813049);
        assert_eq!(legacy.1, stats[0].damage * 0.5);
        assert_eq!(native.1, stats[0].damage * 0.9879999756813049);
        assert_eq!(native.0, 470.); // Legacy typed boundary floors. Native does not.
        assert!(native.1 > legacy.1);
    }

    #[test]
    fn typed_fast_and_tank_move_at_distinct_rates() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        let p = typed_plan(
            s,
            1,
            "0\tFast\t1\t1\t2\t1\t1\t0\t20\t0\t1\t1\n0\tTank\t5\t1\t0.5\t5\t1\t0\t20\t0\t1\t1",
        );
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat())
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        for tick in 1..=5 {
            b.step(tick).unwrap();
        }
        assert!(b.enemy[&1].body.unwrap().point.norm2() < b.enemy[&2].body.unwrap().point.norm2());
        assert_eq!(b.enemy[&2].target.max_hp, 500.);
        assert_eq!(b.enemy_attacks, 1);
        assert_eq!(b.enemy[&1].target.max_hp, 100.);
    }
    fn elite_scenario() -> Scenario {
        let mut s = space_scenario();
        let g = s.spatial.as_mut().unwrap();
        g.elite = Some(spatial::EliteRules {
            drain_radius: 8.,
            drain_interval: 2,
            drain_fraction: 0.002,
            garlic_fraction: 0.,
            child_health_factor: 1.,
            child_spawn_units: None,
            child_armor: 0,
        });
        s
    }
    #[test]
    fn typed_vampire_bypasses_shield_and_blocks_regen() {
        let mut s = elite_scenario();
        s.wave_ticks = 12;
        s.rules.projectile = 0.;
        s.rules.dd = 1.;
        s.rules.shield_charges = 2;
        s.rules.shield_ticks = 100;
        s.rules.dome_block = 0.5;
        s.rules.dome_cd = 1;
        s.regen = 100.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t0\t20\t0\t1\t1");
        let a = typed_both(
            s,
            &[Stat {
                hp: 1000.,
                damage: 100.,
            }],
            combat(),
            &p,
        );
        let m = a.roster.unwrap();
        assert_eq!(m.vampire_pulses, 3);
        assert_eq!(m.vampire_damage, 6.);
        assert_eq!(a.hp, 994.);
        assert_eq!(a.shield_saves, 0);
        assert_eq!(a.dome_blocked, 0.);
        assert_eq!(m.regen_blocked_ticks, 8);
    }
    #[test]
    fn typed_lethal_vampire_drain_is_explicitly_unresolved() {
        let mut s = elite_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        s.spatial
            .as_mut()
            .unwrap()
            .elite
            .as_mut()
            .unwrap()
            .drain_fraction = 1.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t2\t20\t1\t0\t20\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let r = Battle::new(s, &t, combat())
            .unwrap()
            .with_roster(Some(&p))
            .unwrap()
            .simulate("event");
        assert!(r.unwrap_err().contains("lethal vampire"));
    }
    fn vampire_source_cards() -> active_cards::Config {
        active_cards::Config {
            demon: None,
            nuke: None,
            slow_aura_interval: 1.,
            slow_aura_speed_reduction: 0.,
            second_wind_recharge: 400,
            second_wind_regen: 10.,
            second_wind_regen_waves: 400,
        }
    }
    #[test]
    fn vampire_source_nonlethal_preserves_legacy_outcome_and_requires_elites() {
        let mut s = elite_scenario();
        s.wave_ticks = 12;
        s.rules.projectile = 0.;
        s.rules.dd = 1.;
        s.rules.shield_charges = 2;
        s.rules.shield_ticks = 100;
        s.rules.dome_block = 0.5;
        s.rules.dome_cd = 1;
        s.regen = 100.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t0\t20\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let old = typed_both(s, &table, combat(), &p);
        s.vampire_drain_source_policy = true;
        assert_eq!(old, typed_both(s, &table, combat(), &p));
        s.spatial.as_mut().unwrap().elite = None;
        assert!(s.validate().unwrap_err().contains("requires elite rules"));
    }
    #[test]
    fn vampire_source_lethal_reports_dead_through_wall_shield_and_defense() {
        let mut s = elite_scenario();
        s.vampire_drain_source_policy = true;
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        s.rules.shield_charges = 2;
        s.rules.shield_ticks = 100;
        s.rules.dome_block = 0.85;
        s.rules.dome_amp = 0.5;
        s.rules.dome_cd = 1;
        s.wall = Some(wall::fixture());
        s.spatial
            .as_mut()
            .unwrap()
            .elite
            .as_mut()
            .unwrap()
            .drain_fraction = 1.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t2\t20\t1\t100\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        c[30] = 98.;
        c[31..35].fill(0.1);
        c[35] = 1e20;
        let a = typed_both(
            s,
            &[Stat {
                hp: 1000.,
                damage: 1.,
            }],
            c,
            &p,
        );
        assert_eq!(a.end, End::Dead);
        assert_eq!(a.hp, 0.);
        assert_eq!(a.shield_saves, 0);
        assert_eq!(a.dome_blocked, 0.);
        assert_eq!(a.roster.unwrap().vampire_damage, s.health);
        assert_eq!(a.wall.unwrap().hp_removed, 0.);
    }
    #[test]
    fn vampire_source_dd_then_second_wind_preserves_dome_rng_and_mastery_semantics() {
        let mut s = elite_scenario();
        s.vampire_drain_source_policy = true;
        s.wave_ticks = 30;
        s.rules.projectile = 0.;
        s.rules.dd = 1.;
        s.rules.shield_charges = 2;
        s.rules.shield_ticks = 100;
        s.rules.second_wind_ticks = 12;
        s.rules.dome_cd = 10;
        s.wall = Some(wall::fixture());
        let cards = vampire_source_cards();
        s.active_cards = Some(cards);
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 6., y: 0. };
        b.enemy.get_mut(&1).unwrap().next_drain = 1;
        b.survival.dome_stacks = 7;
        let mut expected_rng = b.dd_rng;
        b.tick = 1;
        assert!(!b.drain_vampires(1, s.rules).unwrap());
        assert_eq!(b.survival.hp, 998.);
        assert_eq!(b.dd_rng.0, expected_rng.0); // Nonlethal drain draws nothing.
        b.survival.hp = 1.;
        b.tick = 3;
        assert!(!b.drain_vampires(3, s.rules).unwrap());
        expected_rng.unit();
        assert_eq!(b.dd_rng.0, expected_rng.0);
        assert_eq!(b.enemy[&1].target.dd_saves, 1);
        assert_eq!((b.death_defies, b.second_winds, b.shield_saves), (1, 0, 0));
        assert_eq!(b.survival.hp, 1.);
        assert_eq!((b.survival.shield_meter, b.survival.dome_stacks), (200, 7));
        b.wall
            .as_mut()
            .unwrap()
            .receive(s.wall.unwrap(), 3, 1, 1e6, 0.)
            .unwrap();
        let mut failed_dd = s.rules;
        failed_dd.dd = 0.;
        b.tick = 5;
        assert!(!b.drain_vampires(5, failed_dd).unwrap());
        expected_rng.unit();
        assert_eq!(b.dd_rng.0, expected_rng.0);
        assert_eq!((b.second_winds, b.shield_saves), (1, 0));
        assert_eq!(b.survival.hp, 500.); // Base SW only: mastery adds no instant heal.
        assert_eq!(b.survival.immune_until, 17);
        assert_eq!(b.active_cards.unwrap().regen_factor(cards, b.wave), 10.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.second_wind_rebuilds, 1);
        assert!(b.wall.as_ref().unwrap().standing());
        assert_eq!((b.survival.shield_meter, b.survival.dome_stacks), (200, 7));
        b.tick = 7;
        assert!(!b.drain_vampires(7, failed_dd).unwrap());
        assert_eq!(b.survival.hp, 500.);
        assert_eq!(b.dd_rng.0, expected_rng.0); // SW immunity precedes lethal logic.
    }
    #[test]
    fn vampire_source_checks_sw_demon_and_nuke_immunity_before_lethal_and_at_expiry() {
        for source in 0..3 {
            let mut s = elite_scenario();
            s.vampire_drain_source_policy = true;
            s.wave_ticks = 30;
            s.rules.projectile = 0.;
            s.rules.shield_charges = 2;
            s.rules.shield_ticks = 100;
            let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            b.step(0).unwrap();
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: 6., y: 0. };
            b.enemy.get_mut(&1).unwrap().next_drain = 2;
            b.survival.hp = 1.;
            if source == 0 {
                b.survival.immune_until = 10;
            } else {
                let mut cards = vampire_source_cards();
                if source == 1 {
                    cards.demon = Some(active_cards::Demon {
                        first_wave: 1,
                        recharge_waves: 300,
                        duration: 10,
                        projectile: 3.,
                        revenge: 6.,
                        revenge_waves: 300,
                        protects_wall: true,
                    });
                } else {
                    cards.nuke = Some(active_cards::Nuke {
                        first_wave: 1,
                        recharge_waves: 300,
                        radiation_interval: 2.,
                        radiation_waves: 300,
                        protection: 10,
                        protects_wall: true,
                    });
                }
                let mut state = active_cards::State::new(cards);
                state.activate(cards, 1, 0);
                b.s.active_cards = Some(cards);
                b.active_cards = Some(state);
                // Isolate the active-card clock even if the shared mirror is stale.
                assert_eq!(b.survival.immune_until, 0);
            }
            let rng_before = b.dd_rng.0;
            b.tick = 2;
            assert!(!b.drain_vampires(2, s.rules).unwrap());
            assert_eq!((b.survival.hp, b.dd_rng.0), (1., rng_before));
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_damage, 0.);
            b.enemy.get_mut(&1).unwrap().next_drain = 10;
            b.tick = 10;
            assert!(b.drain_vampires(10, s.rules).unwrap());
            assert_eq!(b.survival.hp, 0.);
            assert_eq!(b.survival.shield_meter, 200);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_damage, 1.);
        }
    }
    #[test]
    fn vampire_source_poison_mine_and_control_stun_suspend_drain_and_resume_clock() {
        for source in 0..3 {
            let mut s = elite_scenario();
            s.vampire_drain_source_policy = true;
            s.wave_ticks = 30;
            s.rules.projectile = 0.;
            s.rules.thorns = 1.;
            s.regen = 3.;
            s.spatial
                .as_mut()
                .unwrap()
                .elite
                .as_mut()
                .unwrap()
                .garlic_fraction = 0.1;
            let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            b.step(0).unwrap();
            b.survival.hp = 900.;
            let e = b.enemy.get_mut(&1).unwrap();
            e.body.as_mut().unwrap().point = spatial::Point { x: 6., y: 0. };
            e.next_drain = 1;
            match source {
                0 => e.poison.stunned_until = 5,
                1 => e.mine_stunned_until = 5,
                _ => e.control.thunder_until = 5,
            }
            let rng_before = b.dd_rng.0;
            assert_eq!(b.next_drain(), NEVER);
            for tick in 1..=5 {
                assert_eq!(b.step(tick).unwrap(), None);
            }
            assert_eq!(b.survival.hp, 915.);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 0);
            assert_eq!(b.roster_metrics.as_ref().unwrap().garlic_damage, 0.);
            assert_eq!(b.enemy[&1].next_drain, 7); // Fresh interval after unstun; no backlog.
            for tick in 6..=7 {
                assert_eq!(b.step(tick).unwrap(), None);
            }
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 1);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_damage, 2.);
            assert!(b.roster_metrics.as_ref().unwrap().garlic_damage > 0.);
            assert_eq!(b.survival.hp, 913.);
            assert_eq!(b.dd_rng.0, rng_before);
        }
    }
    #[test]
    fn vampire_source_short_stun_never_replays_a_stale_drain_clock() {
        for source in 0..3 {
            let mut s = elite_scenario();
            s.vampire_drain_source_policy = true;
            s.wave_ticks = 30;
            s.shot_gap = 10;
            s.rules.projectile = 0.;
            s.rules.thorns = 0.;
            s.spatial.as_mut().unwrap().step = 5;
            let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            b.step(0).unwrap();
            let e = b.enemy.get_mut(&1).unwrap();
            e.body.as_mut().unwrap().point = spatial::Point { x: 6., y: 0. };
            e.next_drain = 2;
            match source {
                0 => e.poison.stunned_until = 4,
                1 => e.mine_stunned_until = 4,
                _ => e.control.thunder_until = 4,
            }
            let rng_before = b.dd_rng.0;
            assert_eq!(b.step(1).unwrap(), None);
            assert_eq!(b.next_drain(), NEVER);
            assert_eq!(b.next(), 4); // No drain/shot/motion at expiry.
            assert_eq!(b.step(4).unwrap(), None);
            assert_eq!(b.next_drain(), NEVER); // Missed deadline2 is stale.
            assert_eq!(b.next(), 5);
            assert_eq!(b.step(5).unwrap(), None);
            assert_eq!(b.enemy[&1].next_drain, 7);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 0);
            assert_eq!(b.dd_rng.0, rng_before);
            assert_eq!(b.next(), 7);
            assert_eq!(b.step(7).unwrap(), None);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 1);
            assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_damage, 2.);
            assert_eq!(b.survival.hp, 998.);
            assert_eq!(b.dd_rng.0, rng_before);
            assert!(b.next() >= b.tick);
        }
    }
    #[test]
    fn vampire_source_exact_due_at_stun_expiry_wakes_both_schedulers() {
        for motion_step in [5, 10] {
            let run = |mode| {
                let mut s = elite_scenario();
                s.vampire_drain_source_policy = true;
                s.wave_ticks = 30;
                s.shot_gap = 10;
                s.rules.projectile = 0.;
                s.rules.thorns = 0.;
                s.regen = 3.;
                s.spatial.as_mut().unwrap().step = motion_step;
                let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
                let table = [Stat {
                    hp: 1000.,
                    damage: 1.,
                }];
                let mut c = combat();
                c[10] = 0.;
                let mut b = Battle::new(s, &table, c)
                    .unwrap()
                    .with_roster(Some(&p))
                    .unwrap();
                b.step(0).unwrap();
                b.survival.hp = 900.;
                let e = b.enemy.get_mut(&1).unwrap();
                e.body.as_mut().unwrap().point = spatial::Point { x: 6., y: 0. };
                e.next_drain = 5;
                e.poison.stunned_until = 5;
                assert_eq!(b.step(1).unwrap(), None);
                assert_eq!(b.next_drain(), NEVER);
                assert!(b.control.is_none());
                assert_eq!(b.next_shot, 10); // No artificial shot wake at5.
                assert_eq!(b.next(), 5);
                let outcome = b.simulate(mode).unwrap();
                assert_eq!(outcome.roster.as_ref().unwrap().vampire_pulses, 13);
                assert_eq!(outcome.hp, 889.); // 15 regen while stunned, then13*2 drain.
                outcome
            };
            assert_eq!(run("event"), run("tick"));
        }
    }
    #[test]
    fn vampire_source_multiple_same_tick_uses_new_immunity_and_stops_on_death() {
        for second_wind in [false, true] {
            let mut s = elite_scenario();
            s.vampire_drain_source_policy = true;
            s.wave_ticks = 30;
            s.rules.projectile = 0.;
            s.rules.thorns = 0.;
            s.rules.dd = 0.;
            s.rules.shield_charges = 2;
            s.rules.shield_ticks = 100;
            s.rules.second_wind_ticks = if second_wind { 12 } else { 0 };
            let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            b.step(0).unwrap();
            let e = b.enemy.get_mut(&1).unwrap();
            e.body.as_mut().unwrap().point = spatial::Point { x: 6., y: 0. };
            e.next_drain = 2;
            let second = e.clone();
            b.enemy.insert(2, second);
            b.survival.hp = 1.;
            b.tick = 2;
            let mut expected_rng = b.dd_rng;
            expected_rng.unit();
            assert_eq!(b.drain_vampires(2, s.rules).unwrap(), !second_wind);
            assert_eq!(b.dd_rng.0, expected_rng.0);
            assert_eq!(b.shield_saves, 0);
            assert_eq!(b.survival.shield_meter, 200);
            assert_eq!(b.enemy[&1].next_drain, 4);
            let m = b.roster_metrics.as_ref().unwrap();
            if second_wind {
                assert_eq!(
                    (b.second_winds, b.survival.hp, b.survival.immune_until),
                    (1, 500., 14)
                );
                assert_eq!((m.vampire_pulses, m.vampire_damage), (2, 0.));
                assert_eq!(b.enemy[&2].next_drain, 4);
            } else {
                assert_eq!((b.second_winds, b.survival.hp), (0, 0.));
                assert_eq!((m.vampire_pulses, m.vampire_damage), (1, 1.));
                assert_eq!(b.enemy[&2].next_drain, 2); // Lethal first pulse terminates immediately.
            }
        }
    }
    #[test]
    fn optional_split_geometry_is_bounded_and_preserves_legacy_points() {
        use spatial::Point;
        let g = elite_scenario().spatial.unwrap();
        let mut c = g.elite.unwrap();
        let arbitrary = Point { x: 3., y: -4. };
        assert_eq!(c.split_points(arbitrary, 0, 10.), [arbitrary; 2]);
        c.child_spawn_units = Some(2.);
        for generation in 0..4 {
            let b = spatial::enemy_collider_radius(roster::Kind::ScatterChild, generation + 1, 2.);
            for radius in [0., 1., 7., 9.999, 10.] {
                for i in 0..48 {
                    let parent = Point::polar(radius, i as f64 / 7.);
                    let [l, r] = c.split_points(parent, generation, 10.);
                    assert!((l.dist2(r).sqrt() - 2. * b).abs() < 1e-10);
                    for child in [l, r] {
                        assert!(
                            child.norm2() >= parent.norm2() - 1e-10
                                && child.norm2() <= 100. + 1e-10
                        );
                        if radius < 9. {
                            assert!(child.norm2() > parent.norm2());
                            let k = if generation == 0 {
                                roster::Kind::Scatter
                            } else {
                                roster::Kind::ScatterChild
                            };
                            let a = spatial::enemy_collider_radius(k, generation, 2.);
                            assert!((child.dist2(parent).sqrt() - a - b).abs() < 1e-10);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn scatter_scale_validation_and_initial_split() {
        let mut s = es_repel_scenario();
        s.rules.thorns = 1.;
        let g = s.spatial.as_mut().unwrap();
        for units in [0., -1., f64::NAN, f64::INFINITY, g.spawn_radius + 1.] {
            g.elite.as_mut().unwrap().child_spawn_units = Some(units);
            assert!(g.validate().is_err());
        }
        g.elite.as_mut().unwrap().child_spawn_units = Some(2.);
        assert!(g.validate().is_ok());
        let p=typed_plan(s,1,"0\tScatter\t2\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t100\t20\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut battle = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=3 {
            battle.step(tick).unwrap();
        }
        let positions: Vec<_> = battle
            .enemy
            .values()
            .filter(|e| e.kind() == Some(roster::Kind::ScatterChild))
            .map(|e| e.body.unwrap().point)
            .collect();
        assert_eq!(positions.len(), 2);
        assert_ne!(positions[0], positions[1]);
        assert!(positions.iter().all(|p| p.norm2() > 1.));
        assert_eq!(
            (
                battle.shield_saves,
                battle.spawned,
                battle.killed,
                battle.enemy.len()
            ),
            (1, 4, 1, 3)
        );
        assert!(battle.pending_children.is_empty());
        assert!(battle.finish(End::Observation).is_ok());
    }
    #[test]
    fn typed_ray_1330_birth_stat_and_per_life_packet_stay_separate() {
        let mut s = elite_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        let stats = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let inspect = |hp_factor: f64, attack_factor: f64| {
            let rows = format!("0\tRay\t{hp_factor}\t{attack_factor}\t1\t2\t6\t3\t4\t0\t1\t1");
            let plan = typed_plan(s, 1, &rows);
            let mut battle = Battle::new(s, &stats, combat())
                .unwrap()
                .with_roster(Some(&plan))
                .unwrap();
            battle.step(0).unwrap();
            let e = &battle.enemy[&1];
            (e.target.max_hp, e.damage)
        };
        assert_eq!(inspect(1., 2.), (1000., 200.));
        let birth = inspect(0.9959999918937683, 0.9959999918937683);
        assert_eq!(birth, (995., 99.59999918937683));
        assert_eq!(v30::ray_pre_mitigation1330(birth.1, 0), Some(birth.1));
        assert_eq!(
            v30::ray_pre_mitigation1330(birth.1, 1),
            Some(birth.1 * 1.0399999618530273)
        );
        assert_eq!(v30::ray_pre_mitigation1330(birth.1, -1), None);
        assert_eq!(v30::ray_pre_mitigation1330(f64::NAN, 0), None);
    }

    #[test]
    fn typed_scatter_parent_1330_admits_bound_base_stats() {
        let mut s = elite_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        let stats = [Stat {
            hp: 100.125,
            damage: 44_133_336_949.6339,
        }];
        let inspect = |hp_factor: f64, attack_factor: f64| {
            let rows =
                format!("0\tScatter\t{hp_factor}\t{attack_factor}\t0.5\t5\t1\t0\t20\t0\t1\t1");
            let plan = typed_plan(s, 1, &rows);
            let mut battle = Battle::new(s, &stats, combat())
                .unwrap()
                .with_roster(Some(&plan))
                .unwrap();
            battle.step(0).unwrap();
            let e = &battle.enemy[&1];
            (e.target.max_hp, e.damage)
        };
        let old_proxy = inspect(2., 1.);
        let native = inspect(1.9919999837875366, 0.49799999594688416);
        assert_eq!(old_proxy, (200., stats[0].damage));
        assert_eq!(native.1, stats[0].damage * 0.49799999594688416);
        assert_eq!(native.0, 199.); // Base admission only; native itself doesn't floor.
    }

    #[test]
    fn typed_scatter_four_generations_conserve_counts() {
        let mut s = elite_scenario();
        s.wave_ticks = 100;
        s.rules.projectile = 10000.;
        s.rules.thorns = 0.;
        let mut c = combat();
        c[10] = 0.;
        let p = typed_plan(s, 1, "0\tScatter\t2\t0.5\t2\t20\t1\t0\t20\t0\t1\t1");
        let a = typed_both(
            s,
            &[Stat {
                hp: 1000.,
                damage: 1.,
            }],
            c,
            &p,
        );
        assert_eq!(
            (a.spawned, a.killed, a.remaining, a.dropped_spawns),
            (31, 31, 0, 0)
        );
        assert_eq!(a.spatial.unwrap().projectile_shots, 31);
    }
    #[test]
    fn sentry_replaces_touch_and_nmp_caps_and_slows() {
        let mut s = space_scenario();
        s.wave_ticks = 40;
        s.spawn_gap = 40;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.rings[0] = spatial::Ring {
            count: 1,
            radius: 5.,
            radians_per_tick: 0.1,
        };
        g.orb_collision_radius = 0.1;
        g.orb_resistance = 1.;
        g.orb_extensions = Some(spatial::OrbExtensions {
            sentry_nearest: false,
            enemy_radius_scale: 0.,
            sentry_flight: None,
            electron_ellipse: None,
            sentry_minis: 1,
            sentry_range: 30.,
            sentry_period: [1, 1],
            nmp_fraction: 0.025,
            electron_rings: [spatial::Ring::default(); 4],
            electron_radius: 0.,
        });
        let t = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        for tick in 1..=22 {
            b.step(tick).unwrap();
        }
        let e = &b.enemy[&1];
        assert!((e.nmp - 0.5).abs() < 1e-12);
        assert_eq!(e.motion(s.spatial.unwrap()).speed, 0.5);
        let m = b.spatial_metrics.unwrap().extensions.unwrap();
        assert_eq!(m.sentry_shots, 22);
        assert_eq!(m.nmp_touches, 22);
        assert_eq!(b.spatial_metrics.unwrap().orb_damage, 0.);
    }
    #[test]
    fn orbital_augment_bypasses_armor_uses_current_health() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        s.rules.armor = 10;
        let g = s.spatial.as_mut().unwrap();
        g.orb_extensions = Some(spatial::OrbExtensions {
            sentry_nearest: false,
            enemy_radius_scale: 0.,
            sentry_flight: None,
            electron_ellipse: None,
            sentry_minis: 0,
            sentry_range: 0.,
            sentry_period: [0, 0],
            nmp_fraction: 0.,
            electron_rings: [
                spatial::Ring {
                    count: 2,
                    radius: 5.,
                    radians_per_tick: 0.,
                },
                spatial::Ring::default(),
                spatial::Ring::default(),
                spatial::Ring::default(),
            ],
            electron_radius: 0.1,
        });
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
            spatial::Point { x: 10., y: 0. };
        for tick in 1..=5 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.enemy[&1].target.hp, 85.);
        assert_eq!(b.enemy[&1].target.armor, 10);
        assert_eq!(
            b.spatial_metrics
                .unwrap()
                .extensions
                .unwrap()
                .electron_damage,
            15.
        );
    }
    fn clock_scenario() -> Scenario {
        let mut s = scenario();
        s.wave_ticks = 10;
        s.shot_gap = 1;
        s.health = 1e9;
        s.spawn_gap = 3;
        s.boss_every = 5;
        s.rules.projectile = 1e6;
        s.hskip = 0.5;
        s.askip = 0.25;
        s.progression = Some(progression::Config {
            sprint_until: 23,
            skip: 0.,
            double: 0.,
            spawn_ticks: 6,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        s
    }
    #[test]
    fn progression_sprint_cooldown_and_els_integrated() {
        let s = clock_scenario();
        let table = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            26
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &table, c);
        let m = a.progression.unwrap();
        assert_eq!(
            (a.end, a.wave, a.tick, a.spawned, a.killed),
            (End::Horizon, 26, 70, 19, 19)
        );
        assert_eq!(
            (m.played, m.sprint_played, m.sprint_skips, m.card_skips),
            (7, 4, 19, 0)
        );
        assert_eq!(a.profile_levels, Some((14, 20)));
    }
    #[test]
    fn progression_profile_updates_skipped_logical_waves() {
        let mut s = clock_scenario();
        s.progression.as_mut().unwrap().skip = 1.;
        s.progression.as_mut().unwrap().double = 1.;
        let table = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            26
        ];
        let p = rows_profile(
            &(1..=26)
                .map(|w| {
                    (
                        if w % 2 == 0 { 1. } else { 0. },
                        if w % 4 == 0 { 1. } else { 0. },
                        0,
                        0.,
                        1.,
                        3,
                        false,
                    )
                })
                .collect::<Vec<_>>(),
        );
        let mut c = combat();
        c[10] = 0.;
        let a = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("event")
            .unwrap();
        let b = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(a, b);
        let m = a.progression.unwrap();
        assert_eq!(
            (a.wave, a.tick, m.played, m.sprint_skips, m.card_skips),
            (26, 40, 4, 19, 3)
        );
        assert_eq!(a.profile_levels, Some((14, 21)));
        assert_eq!(a.spawned, 12);
    }
    #[test]
    fn progression_typed_roster_remaps_only_played_waves() {
        let mut s = clock_scenario();
        s.spatial = Some(spatial::fixture());
        s.shot_gap = 1;
        s.rules.projectile = 1e6;
        s.spatial.as_mut().unwrap().knockback_chance = 0.;
        let mut rows = Vec::new();
        for w in 1..=26u64 {
            let t = (w - 1) * 10;
            rows.push(format!("{t}\tBasic\t1\t1\t2\t1\t1\t0\t20\t0\t1\t1"));
            if [1, 5, 10, 20, 23, 25].contains(&w) {
                rows.push(format!("{}\tBoss\t20\t1\t2\t20\t1\t0\t20\t0\t1\t1", t + 1));
            }
        }
        let p = typed_plan(s, 26, &rows.join("\n"));
        let mut c = combat();
        c[10] = 0.;
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            26
        ];
        let a = typed_both(s, &t, c, &p);
        assert_eq!((a.wave, a.tick, a.spawned, a.killed), (26, 70, 12, 12));
        assert_eq!(a.progression.unwrap().skipped_roster_rows, 20);
        let bad = typed_plan(s, 26, "0\tBasic\t1\t1\t2\t1\t1\t0\t20\t0\t1\t1");
        assert!(Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&bad))
            .is_err());
        let bad = typed_plan(s, 26, "6\tBasic\t1\t1\t2\t1\t1\t0\t20\t0\t1\t1");
        assert!(Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&bad))
            .is_err());
    }
    #[test]
    fn progression_surviving_enemy_keeps_state_on_jump() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.shot_gap = 1;
        s.rules.projectile = 0.;
        s.spatial.as_mut().unwrap().basic_speed = 0.1;
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            10
        ];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        let hp = b.enemy[&1].target.hp;
        while b.tick < 10 {
            let time = b.next();
            b.step(time).unwrap();
        }
        assert_eq!(b.wave, 10);
        assert_eq!(b.tick, 10);
        assert_eq!(b.enemy[&1].target.hp, hp);
        assert!((b.enemy[&1].body.unwrap().point.norm2().sqrt() - 9.).abs() < 1e-10);
    }
    #[test]
    fn accounting_tracks_sources_without_changing_combat() {
        let mut s = space_scenario();
        s.wave_ticks = 120;
        s.spawn_gap = 7;
        s.shot_gap = 2;
        s.rules.projectile = 25.;
        s.rules.thorns = 0.2;
        s.health = 1e9;
        let g = s.spatial.as_mut().unwrap();
        g.rings[0] = spatial::Ring {
            count: 4,
            radius: 5.,
            radians_per_tick: 0.1,
        };
        g.orb_collision_radius = 0.8;
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            8
        ];
        for seed in 0..16 {
            s.seed = seed;
            let original = both(s, &t, combat());
            s.accounting = true;
            let mut result = both(s, &t, combat());
            let ledger = result.accounting.take().unwrap();
            assert!(ledger.valid(result.killed));
            assert_eq!(
                ledger.row(attribution::Source::Projectile).hp_removed,
                result.projectile_damage
            );
            assert_eq!(
                ledger.row(attribution::Source::ChainLightning).hp_removed,
                result.cl_damage
            );
            assert_eq!(
                ledger.row(attribution::Source::Smite).hp_removed,
                result.smite_damage
            );
            assert_eq!(
                ledger.row(attribution::Source::Orb).kills,
                result.spatial.unwrap().orb_kills
            );
            assert_eq!(result, original);
            s.accounting = false;
        }
    }
    #[test]
    fn accounting_split_smite_and_cl_last_hit() {
        let mut s = scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 1;
        s.shot_gap = 2;
        s.contact_delay = 100;
        s.rules.projectile = 1.;
        s.health = 1e9;
        s.accounting = true;
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 1.;
        c[12] = 1.;
        c[15] = 999.;
        c[26] = 9.;
        let r = both(s, &table, c);
        let l = r.accounting.unwrap();
        assert!(l.valid(r.killed));
        assert!(l.row(attribution::Source::Smite).kills > 0);
        assert!(l.row(attribution::Source::ChainLightning).hp_removed > 0.);
        assert!(l.row(attribution::Source::Smite).hp_removed > 0.);
    }
    fn combat_rows(rows: &[(f64, f64, f64, u32, u32)]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\n".to_string();
        for (i, &(p, cl, e, o1, o2)) in rows.iter().enumerate() {
            text.push_str(&format!(
                "{}\t0\t0\t0\t0\t1\t10\t0\t{p}\t{cl}\t{e}\t{o1}\t{o2}\n",
                i + 1
            ));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    fn profiled_both(s: Scenario, t: &[Stat], c: [f64; 36], p: &profile::Profile) -> Outcome {
        let a = Battle::with_profile(s, t, c, Some(p))
            .unwrap()
            .simulate("event")
            .unwrap();
        let b = Battle::with_profile(s, t, c, Some(p))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(a, b);
        a
    }
    #[test]
    fn combat_profile_changes_projectile_cl_but_not_smite() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.shot_gap = 1;
        s.rules.projectile = 10.;
        s.rules.thorns = 0.;
        s.health = 1e9;
        s.accounting = true;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.01;
        g.range = g.spawn_radius;
        let t = vec![
            Stat {
                hp: 1e9,
                damage: 1.
            };
            2
        ];
        let mut c = combat();
        c[10] = 1.;
        c[15] = 100.;
        c[26] = 4.;
        let neutral = combat_rows(&[(1., 1., 1., 0, 0); 2]);
        let reduced = combat_rows(&[(1., 1., 1., 0, 0), (0.5, 0.5, 1., 0, 0)]);
        let a = profiled_both(s, &t, c, &neutral);
        let b = profiled_both(s, &t, c, &reduced);
        assert_eq!(a.projectile_damage, 200.);
        assert_eq!(b.projectile_damage, 150.);
        assert_eq!(a.cl_hits, 10);
        assert_eq!(a.cl_damage, 1000.);
        assert_eq!(b.cl_damage, 500.);
        assert!(a.smite_damage > 0.);
        assert_eq!(a.smite_damage, b.smite_damage);
        assert_eq!(a.spawned, b.spawned);
        assert_eq!(a.killed, 0);
    }
    #[test]
    fn combat_profile_current_enemy_attack_scale_keeps_existing_enemies() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.spawn_gap = 20;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.melee_growth = false;
        s.health = 10000.;
        s.regen = 0.;
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 10.
            };
            2
        ];
        let a = profiled_both(s, &t, combat(), &combat_rows(&[(1., 1., 1., 0, 0); 2]));
        let b = profiled_both(
            s,
            &t,
            combat(),
            &combat_rows(&[(1., 1., 1., 0, 0), (1., 1., 0.5, 0, 0)]),
        );
        assert_eq!(a.enemy_attacks, 6);
        assert_eq!(b.enemy_attacks, 6);
        assert_eq!(a.incoming, 60.);
        assert_eq!(b.incoming, 40.);
    }
    #[test]
    fn combat_profile_enables_orb_ring_without_resetting_enemy() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.rules.projectile = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.1;
        g.rings[0] = spatial::Ring {
            count: 0,
            radius: 5.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 100.;
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            2
        ];
        let p = combat_rows(&[(1., 1., 1., 0, 0), (1., 1., 1., 1, 0)]);
        let mut b = Battle::with_profile(s, &t, combat(), Some(&p)).unwrap();
        while b.tick < 9 {
            let next = b.next();
            assert_eq!(b.step(next).unwrap(), None);
        }
        assert_eq!(b.enemy[&1].target.hp, 100.);
        assert_eq!(b.killed, 0);
        assert_eq!(b.step(10).unwrap(), None);
        assert_eq!(b.killed, 1);
        assert!(!b.enemy.contains_key(&1));
        assert_eq!(b.enemy.len(), 1);
        assert_eq!(b.spatial_metrics.unwrap().orb_kills, 1);
        let a = profiled_both(s, &t, combat(), &p);
        assert_eq!(a.killed, 2);
        let mut bad = s;
        bad.spatial.as_mut().unwrap().rings[0].radius = 0.;
        assert!(Battle::with_profile(bad, &t, combat(), Some(&p)).is_err());
        bad.spatial = None;
        assert!(Battle::with_profile(bad, &t, combat(), Some(&p)).is_err());
    }
    #[test]
    fn combat_profile_skipped_wave_effect_not_applied() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.shot_gap = 1;
        s.rules.projectile = 0.;
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.1;
        g.rings[0] = spatial::Ring {
            count: 0,
            radius: 5.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 100.;
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            10
        ];
        let mut rows = vec![(1., 1., 1., 0, 0); 10];
        rows[1] = (1., 1., 1., 2, 0);
        let p = combat_rows(&rows);
        let a = profiled_both(s, &t, combat(), &p);
        assert_eq!(a.spatial.unwrap().orb_kills, 0);
        assert_eq!(a.progression.unwrap().played, 2);
    }
    fn frame_fixture<'a>(
        p: projectiles::Config,
        table: &'a [Stat],
        mut c: [f64; 36],
        points: &[f64],
    ) -> Battle<'a> {
        let mut s = space_scenario();
        s.accounting = true;
        s.projectile_frames = Some(p);
        s.rules.projectile = 10.;
        s.health = 1e9;
        c[12] = 2.;
        let mut b = Battle::new(s, table, c).unwrap();
        b.step(0).unwrap();
        let template = b.enemy[&1].clone();
        b.enemy.clear();
        for (i, &x) in points.iter().enumerate() {
            let mut e = template.clone();
            e.body.as_mut().unwrap().point = spatial::Point { x, y: 0. };
            b.enemy.insert(i as u64 + 1, e);
        }
        b.spawned = points.len() as u64;
        b
    }
    #[test]
    fn native_event_tick_neutral_ordinary_locked_crit_receipt(){
        let mut s=space_scenario();
        s.wave_ticks=1000;s.spawn_gap=1000;s.shot_gap=1;s.health=1e9;s.rules.projectile=3.;s.rules.thorns=0.;s.accounting=true;
        let mut p=projectiles::fixture();
        p.lss=false;p.shots=1;p.crit_chance=0.01;p.crit_factor=f64::from(1.2_f32);p.source_neutral_ordinary_crit=true;
        s.projectile_frames=Some(p);
        let table=[Stat{hp:1e9,damage:1.};2];
        let mut c=combat();c[1]=3.;c[2]=p.crit_factor;c[3]=1.;c[10]=0.;c[15]=3.;
        let a=both(s,&table,c);
        assert_eq!(a.end,End::Horizon);assert_eq!(a.killed,0);
        let hits=a.projectile_frames.unwrap().landed_hits;
        let increment=3.*(p.crit_factor-1.);
        let count=((a.projectile_damage-3.*hits as f64)/increment).round();
        assert!(count>0.&&count<hits as f64);
        assert!((a.projectile_damage-(3.*hits as f64+increment*count)).abs()<1e-6);
        println!("neutral actual core sampled instant-contact event/tick equal hits {hits}, damage {}, in-packet ordinary crit count {count}",a.projectile_damage);
    }
    #[test]
    fn lss_grouped_cl_and_ultimate_crit_apply_once_per_cast() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.ultimate_chance = 1.;
        p.crit_chance = 1.;
        p.super_chance = 1.;
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3., 4.]);
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let m = b.frame_metrics.unwrap();
        assert_eq!(
            (
                m.main_shots,
                m.landed_hits,
                m.contact_groups,
                m.cl_rolls,
                m.ultimate_crits
            ),
            (3, 3, 1, 1, 1)
        );
        assert_eq!(b.projectile_damage, 180.);
        assert_eq!((b.cl_procs, b.cl_hits, b.cl_damage), (1, 2, 2400.));
        let smite = b.smite_damage;
        assert!(smite > 0.);
        p.ultimate_chance = 0.;
        let mut a = frame_fixture(p, &t, c, &[2., 3., 4.]);
        a.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        assert_eq!(a.cl_damage, 600.);
        assert_eq!(a.smite_damage, smite);
    }
    #[test]
    fn per_contact_bounce_carries_crit_without_recursive_multishot() {
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.lss = false;
        p.shots = 1;
        p.bounce_chance = 1.;
        p.bounce_hops = 3;
        p.bounce_radius = 2.1;
        p.bounce_bonus = 0.5;
        p.crit_chance = 1.;
        let mut c = combat();
        c[10] = 0.;
        let mut b = frame_fixture(p, &t, c, &[2., 3., 4., 5.]);
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let m = b.frame_metrics.unwrap();
        assert_eq!(
            (
                m.main_shots,
                m.multishot_shots,
                m.bounce_hits,
                m.contact_groups,
                m.landed_hits,
                m.cl_rolls
            ),
            (1, 0, 3, 4, 4, 4)
        );
        assert_eq!(b.projectile_damage, 162.5);
    }
    #[test]
    fn fixed_crit_grouped_and_per_contact_use_current_target_distance() {
        let table = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.lss = false;
        p.shots = 1;
        p.bounce_chance = 1.;
        p.bounce_hops = 1;
        p.bounce_radius = 3.;
        p.bounce_bonus = 0.5;
        p.crit_chance = 1.;
        p.super_chance = 1.;
        let mut results = Vec::new();
        for grouped in [false, true] {
            let mut c = combat();
            c[10] = 0.;
            let mut b = frame_fixture(p, &table, c, &[1., 3.]);
            b.s.spatial.as_mut().unwrap().knockback_chance = 0.;
            b.s.source_hit_multiplier = Some(hit_multiplier::Config {
                stat: 100.,
                light_range: 0.,
                units_per_world: 1.,
                squared: true,
                direct: true,
            });
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point.x = 2.;
            b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point.x = 4.;
            let before = [b.enemy[&1].target.hp, b.enemy[&2].target.hp];
            let mut mode = p;
            mode.lss = grouped;
            mode.source_grouped = grouped;
            b.s.projectile_frames = Some(mode);
            b.frame_metrics.as_mut().unwrap().source_plan = grouped;
            b.resolve_projectile_frame(mode, 0, 10., 0.).unwrap();
            let m = b.frame_metrics.as_ref().unwrap();
            assert_eq!((m.main_shots, m.bounce_hits, m.landed_hits), (1, 1, 2));
            let direct = before[0] - b.enemy[&1].target.hp;
            let bounce = before[1] - b.enemy[&2].target.hp;
            let base = 10. * p.crit_factor * p.super_factor;
            assert_eq!(direct, base * (1. + 2_f64.powi(2)));
            assert_eq!(bounce, base * (1. + p.bounce_bonus) * (1. + 4_f64.powi(2)));
            assert_eq!(bounce / (1. + p.bounce_bonus) - base, 4. * (direct - base));
            assert_eq!(b.projectile_damage, direct + bounce);
            results.push((direct, bounce, b.projectile_damage));
        }
        assert_eq!(results[0], results[1]);
    }
    #[test]
    fn lss_multishot_can_hit_priority_target_twice_and_merges_bounce_groups() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.multi_chance = 1.;
        p.multi_targets = 3;
        p.bounce_chance = 1.;
        p.bounce_hops = 1;
        p.bounce_radius = 10.;
        let mut c = combat();
        c[10] = 1.;
        let mut b = frame_fixture(p, &t, c, &[3., 2., 4.]);
        b.s.spatial.as_mut().unwrap().boss_first = true;
        b.enemy.get_mut(&1).unwrap().target.boss = true;
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let m = b.frame_metrics.unwrap();
        assert_eq!(
            (
                m.main_shots,
                m.multishot_shots,
                m.bounce_hits,
                m.landed_hits,
                m.contact_groups,
                m.cl_rolls
            ),
            (3, 2, 5, 10, 3, 3)
        );
        assert_eq!(b.projectile_damage, 100.);
        assert_eq!((b.cl_procs, b.cl_hits, b.cl_damage), (3, 6, 2000.));
    }
    #[test]
    fn source_cl_armor_blocks_ordinary_shock_but_smite_can_apply_it() {
        let t = [Stat {
            hp: 100000.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[21] = 1.;
        c[24] = 2.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.source_cl_contact = Some(source_cl::Config { thunder_cap: 0.9 });
        b.s.shock_p = 1.;
        b.s.shock_cap = 1;
        b.s.rules.chain_thunder = 30;
        b.enemy.get_mut(&2).unwrap().target.armor = 2;
        b.cast_source_chain(1, Some(spatial::Point { x: 2., y: 0. }), 100., 4., 3.)
            .unwrap();
        let e = &b.enemy[&2].target;
        assert_eq!(e.armor, 0);
        assert_eq!(e.smite_hits, 3);
        assert_eq!(e.stacks, 1);
        assert_eq!(b.cl_damage, 0.);
        assert_eq!(b.smite_damage, 500.);
        assert_eq!(b.source_cl_metrics.ordinary_armor, 1);
        assert_eq!(b.source_cl_metrics.ordinary_shock_rolls, 0);
        assert_eq!(b.source_cl_metrics.smite_shock_successes, 1);
        assert_eq!(e.thunder_damage, 500.);
        assert_eq!(
            e.thunder_cut(30),
            f64::from(source_cl::thunder(500., 100000., 0.9).unwrap())
        );
    }
    #[test]
    fn source_cl_does_not_reapply_destination_shock_or_spotlight() {
        let t = [Stat {
            hp: 100000.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[26] = -1.;
        let mut b = frame_fixture(p, &t, c, &[-2., 3.]);
        b.s.source_cl_contact = Some(source_cl::Config { thunder_cap: 0.9 });
        b.enemy.get_mut(&2).unwrap().target.stacks = 10;
        let mut u = uw::fixture();
        u.sl_count = 1;
        u.sl_angle = 20.;
        u.sl_bonus = 10.;
        u.sl_turn = 0.;
        b.s.uw = Some(u);
        b.s.source_hit_multiplier = Some(hit_multiplier::Config {
            stat: 100.,
            light_range: 0.,
            units_per_world: 1.,
            squared: true,
            direct: false,
        });
        assert!(b.source_hit_factor(2, 0).unwrap().unwrap() > 1.);
        b.cast_source_chain(1, Some(spatial::Point { x: -2., y: 0. }), 100., 4., 1.)
            .unwrap();
        assert_eq!(b.cl_damage, 400.);
    }
    #[test]
    fn integrated_dimension_core_origin_hit_after_targets_without_smite() {
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[21] = 1.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.source_cl_contact = Some(source_cl::Config { thunder_cap: 0.9 });
        b.s.rules.dimension_core_p = f64::from(0.6_f32);
        b.s.shock_cap = 5;
        b.s.shock_p = 1.;
        for _ in 0..20 {
            b.cast_source_chain(1, Some(spatial::Point { x: 2., y: 0. }), 1., 1., 1.)
                .unwrap();
        }
        assert_eq!(b.source_cl_metrics.dc_rolls, 20);
        assert!(b.source_cl_metrics.dc_origin_hits > 0);
        assert_eq!(b.enemy[&1].target.smite_hits, 0);
        assert_eq!(b.enemy[&1].target.stacks, 5);
        assert_eq!(b.source_cl_metrics.smite_rolls, 20);
    }
    #[test]
    fn source_cl_zero_residual_still_consumes_armor_and_smite_draw() {
        let t = [Stat {
            hp: 100000.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.source_cl_contact = Some(source_cl::Config { thunder_cap: 0.9 });
        b.enemy.get_mut(&2).unwrap().target.armor = 2;
        let before = b.smite_rng.0;
        b.cast_source_chain(1, Some(spatial::Point { x: 2., y: 0. }), 0., 1., 0.)
            .unwrap();
        assert_ne!(b.smite_rng.0, before);
        assert_eq!(b.enemy[&2].target.armor, 1);
        assert_eq!(b.enemy[&2].target.smite_hits, 0);
        assert_eq!(b.source_cl_metrics.smite_rolls, 1);
    }
    #[test]
    fn c28_residual_power_and_smite_use_same_budget() {
        let t = [Stat {
            hp: 100000.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.lss_sequential_targets = true;
        b.s.lss_group_armor = true;
        b.s.lss_residual_cl = true;
        b.s.lss_group_smite = true;
        b.enemy.get_mut(&1).unwrap().target.armor = 2;
        let (origin, mult, others, budget) =
            b.projectile_contact(1, 5, 5., 10., 1.).unwrap().unwrap();
        assert_eq!(budget, Some((5., 3.)));
        b.frame_cl(1, origin, mult, others, 5, 100., 0, budget)
            .unwrap();
        assert_eq!(b.cl_damage, 300.);
        assert_eq!(b.enemy[&2].target.smite_hits, 3);
        assert_eq!(b.smite_damage, 750.);
    }
    #[test]
    fn c28_zero_residual_retains_ordinary_contact_without_smite() {
        let t = [Stat {
            hp: 100000.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.lss_sequential_targets = true;
        b.s.lss_group_armor = true;
        b.s.lss_residual_cl = true;
        b.s.lss_group_smite = true;
        b.enemy.get_mut(&1).unwrap().target.armor = 5;
        b.enemy.get_mut(&2).unwrap().target.armor = 2;
        let (origin, mult, others, budget) =
            b.projectile_contact(1, 3, 3., 10., 1.).unwrap().unwrap();
        assert_eq!(budget, Some((3., 0.)));
        b.frame_cl(1, origin, mult, others, 3, 100., 0, budget)
            .unwrap();
        assert_eq!(b.cl_procs, 1);
        assert_eq!(b.cl_damage, 0.);
        assert_eq!(b.enemy[&2].target.armor, 1);
        assert_eq!(b.enemy[&2].target.smite_hits, 0);
    }
    #[test]
    fn c27_lss_group_applies_remaining_direct_damage() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut old = frame_fixture(p, &t, combat(), &[2.]);
        let mut new = frame_fixture(p, &t, combat(), &[2.]);
        for b in [&mut old, &mut new] {
            b.enemy.get_mut(&1).unwrap().target.armor = 2;
        }
        new.s.lss_group_armor = true;
        let d0 = old.projectile_damage;
        let d1 = new.projectile_damage;
        old.projectile_contact(1, 3, 3., 10., 1.).unwrap();
        new.projectile_contact(1, 3, 3., 10., 1.).unwrap();
        assert_eq!(old.projectile_damage - d0, 0.);
        assert_eq!(old.enemy[&1].target.armor, 1);
        assert!((new.projectile_damage - d1 - 30. * f64::from(1_f32 / 3.)).abs() < 1e-9);
        assert_eq!(new.enemy[&1].target.armor, 0);
    }
    #[test]
    fn c27_fully_absorbed_group_no_extra_armor_decrement() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut b = frame_fixture(p, &t, combat(), &[2.]);
        b.s.lss_group_armor = true;
        b.enemy.get_mut(&1).unwrap().target.armor = 5;
        let d = b.projectile_damage;
        let hp = b.enemy[&1].target.hp;
        b.projectile_contact(1, 3, 3., 10., 1.).unwrap();
        assert_eq!(b.projectile_damage, d);
        assert_eq!(b.enemy[&1].target.hp, hp);
        assert_eq!(b.enemy[&1].target.armor, 2);
    }
    #[test]
    fn c26_lss_finishes_chain_before_next_target_contact() {
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        p.multi_chance = 1.;
        p.multi_targets = 2;
        let mut c = combat();
        c[10] = 1.;
        let mut old = frame_fixture(p, &t, c, &[2., 3.]);
        old.resolve_projectile_frame(p, 0, 10., 1000.).unwrap();
        assert_eq!(old.frame_metrics.unwrap().contact_groups, 2);
        let mut new = frame_fixture(p, &t, c, &[2., 3.]);
        new.s.lss_sequential_targets = true;
        new.resolve_projectile_frame(p, 0, 10., 1000.).unwrap();
        assert_eq!(new.frame_metrics.unwrap().contact_groups, 1);
        assert_eq!(new.killed, 1);
        assert_eq!(new.cl_procs, 1);
        assert!(new.enemy.contains_key(&1));
    }
    #[test]
    fn projectile_killing_hit_still_casts_but_last_enemy_does_not() {
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 1.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.resolve_projectile_frame(p, 0, 100., 100.).unwrap();
        assert_eq!((b.killed, b.cl_procs, b.cl_hits), (2, 1, 1));
        assert!(b.accounting.unwrap().valid(2));
        let mut single = frame_fixture(p, &t, c, &[2.]);
        single.resolve_projectile_frame(p, 0, 100., 100.).unwrap();
        assert_eq!((single.killed, single.cl_procs, single.cl_hits), (1, 0, 0));
    }
    #[test]
    fn mixed_frame_model_event_tick_and_profile_parity() {
        let mut s = space_scenario();
        s.wave_ticks = 50;
        s.spawn_gap = 5;
        s.shot_gap = 2;
        s.health = 1e9;
        s.rules.projectile = 5.;
        s.accounting = true;
        let mut p = projectiles::fixture();
        p.multi_chance = 0.5;
        p.multi_targets = 3;
        p.bounce_chance = 0.7;
        p.bounce_hops = 3;
        p.bounce_radius = 8.;
        p.crit_chance = 0.6;
        p.super_chance = 0.2;
        p.ultimate_chance = 0.03;
        s.projectile_frames = Some(p);
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1.
            };
            8
        ];
        let rows = combat_rows(
            &(1..=8)
                .map(|w| {
                    if w < 5 {
                        (1., 1., 1., 0, 0)
                    } else {
                        (0.5, 0.5, 0.5, 0, 0)
                    }
                })
                .collect::<Vec<_>>(),
        );
        for seed in 0..16 {
            s.seed = seed;
            let a = profiled_both(s, &t, combat(), &rows);
            assert!(a.accounting.unwrap().valid(a.killed));
            assert!(a.projectile_frames.unwrap().landed_hits > 0);
        }
    }
    fn firing_scenario() -> Scenario {
        let mut s = space_scenario();
        s.wave_ticks = 60;
        s.spawn_gap = 60;
        s.shot_gap = 4;
        s.rules.projectile = 1.;
        s.health = 1e12;
        s.rules.thorns = 0.;
        s.accounting = true;
        let g = s.spatial.as_mut().unwrap();
        g.range = g.spawn_radius;
        g.basic_speed = 0.001;
        let mut p = projectiles::fixture();
        p.shots = 1;
        p.bounce_radius = 100.;
        p.bounce_chance = 1.;
        p.multi_chance = 1.;
        s.projectile_frames = Some(p);
        s.firing_clock = Some(firing::Config {
            attack_speed: 100.,
            displayed_speed: 5.,
            fps: 60,
            ticks_per_second: 60,
            chance: 0.,
            duration: 0.,
            source_clock: false,
            source_speed_terms: None,
            source_speed_after: None,
        });
        s
    }
    fn firing_rows(rows: &[(f64, u32, u32)]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\n".to_string();
        for (i, &(aspeed, multi, bounce)) in rows.iter().enumerate() {
            text.push_str(&format!(
                "{}\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t{aspeed}\t{multi}\t{bounce}\n",
                i + 1
            ));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    #[test]
    fn shared_damage_basis_checks_five_inputs_before_caps() {
        let mut s = contact_scenario();
        s.projectile_frames.as_mut().unwrap().crit_chance = 1.19;
        let p = s.projectile_frames.unwrap();
        let mut c = combat();
        c[1..6].copy_from_slice(&[
            s.rules.projectile,
            p.crit_factor,
            119.,
            p.super_factor,
            p.super_chance * 100.,
        ]);
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }; 4];
        s.source_shared_damage_basis = true;
        Battle::new(s, &t, c).unwrap();
        for i in 1..6 {
            let mut bad = c;
            bad[i] = if i == 3 { 100. } else { bad[i] + 1. };
            let error = Battle::new(s, &t, bad)
                .err()
                .expect("mismatched basis passed");
            assert!(error.contains("shared damage basis mismatch"), "{error}");
        }
        s.source_shared_damage_basis = false;
        c[3] = 100.;
        Battle::new(s, &t, c).unwrap();
    }
    fn contact_scenario() -> Scenario {
        let mut s = firing_scenario();
        s.lss_sequential_targets = true;
        s.lss_group_armor = true;
        s.projectile_frames.as_mut().unwrap().source_grouped = true;
        s.firing_clock.as_mut().unwrap().source_clock = true;
        s.source_target_range = Some(source_targeting::Range {
            units: 10.,
            level: 79,
            selected: 39,
            lab_base: 1.,
            lab_inc: 0.02,
            card_mult: 1.,
            module_add: 0.,
            disabled: false,
        });
        s.source_contact_audit = true;
        s
    }
    #[test]
    fn projectile_group_consumes_one_guaranteed_super_and_multiplies_hp_damage() {
        let mut s = contact_scenario();
        let p = s.projectile_frames.as_mut().unwrap();
        p.shots = 1;
        p.multi_chance = 0.;
        p.bounce_chance = 0.;
        p.crit_chance = 0.;
        p.super_chance = 0.;
        p.crit_factor = 2.;
        p.super_factor = 3.;
        p.source_1320_being_annihilator = true;
        let p = *p;
        let table = [Stat {
            hp: 1e8,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        b.guaranteed_source_super_crits = 5;
        let rng = b.crit_rng.0;
        let old_hp = b.enemy[&1].target.hp;
        b.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
        assert_eq!(b.guaranteed_source_super_crits, 4);
        assert_eq!(b.crit_rng.0, rng);
        assert_eq!(old_hp - b.enemy[&1].target.hp, 60.);
    }
    #[test]
    fn projectile_partition_observes_both_schedulers_without_changing_contacts() {
        let mut s = contact_scenario();
        let table = [Stat {
            hp: 1e8,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let before = both(s, &table, c);
        s.projectile_ledger = true;
        let mut after = both(s, &table, c);
        assert!(after.projectile_frames.unwrap().contact_groups > 0);
        assert!(after
            .projectile_ledger
            .take()
            .unwrap()
            .json()
            .contains("first_swamp_contacts"));
        assert_eq!(after, before);
        s.projectile_frames.as_mut().unwrap().source_grouped = false;
        assert!(Battle::new(s, &table, c).is_err());
    }
    #[test]
    fn contact_audit_observes_without_mutating_either_scheduler() {
        let mut s = contact_scenario();
        let table = [Stat {
            hp: 1e8,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut result = both(s, &table, c);
        let audit = result.contact_audit.take().unwrap();
        let contacts = result.projectile_frames.unwrap().unique_projectile_enemies;
        assert!(contacts > 0);
        assert!(audit.valid(
            result.accounting.as_ref().unwrap(),
            result.remaining,
            contacts
        ));
        assert_eq!(audit.sampled_hits(), contacts);
        s.source_contact_audit = false;
        let plain = both(s, &table, c);
        assert_eq!(result, plain);
    }
    #[test]
    fn contact_repair_preserves_group_budget_and_scheduler_parity() {
        let mut s = contact_scenario();
        let p = s.projectile_frames.as_mut().unwrap();
        p.source_raycast_units = 10.;
        p.source_bounce_stat = Some((8., 10.));
        p.bounce_chance = 1.;
        p.bounce_hops = 5;
        p.policy = projectiles::ContactPolicy::FirstSurfaceCyclic;
        assert!(s.validate().unwrap_err().contains("pool order"));
        s.source_enemy_pool_order = true;
        let table = [Stat {
            hp: 1e8,
            damage: 1.,
        }; 4];
        let mut c = combat();
        c[10] = 0.;
        let out = both(s, &table, c);
        let metrics = out.projectile_frames.unwrap();
        assert!(metrics.bounce_hits > 0);
        assert_eq!(
            metrics.main_shots + metrics.multishot_shots + metrics.bounce_hits,
            metrics.landed_hits
        );
        assert_eq!(
            out.contact_audit.unwrap().sampled_hits(),
            metrics.unique_projectile_enemies
        );
        assert!(metrics
            .json()
            .contains("\"source_lss_contact_policy\":\"first_surface_cyclic\""));
        s.projectile_frames.as_mut().unwrap().policy = projectiles::ContactPolicy::ReachTrial;
        assert!(s.validate().unwrap_err().contains("reach trial"));
    }
    #[test]
    fn contact_audit_requires_dependencies() {
        let s = contact_scenario();
        s.validate().unwrap();
        for broken in [
            Scenario {
                accounting: false,
                ..s
            },
            Scenario {
                source_target_range: None,
                ..s
            },
            Scenario {
                firing_clock: None,
                ..s
            },
        ] {
            assert!(broken.validate().unwrap_err().contains("contact audit"));
        }
        let mut bad = s;
        bad.projectile_frames.as_mut().unwrap().source_grouped = false;
        assert!(bad.validate().is_err());
    }
    #[test]
    fn source_pool_release_at_frame_end_in_battle() {
        let mut s = firing_scenario();
        s.lss_sequential_targets = true;
        s.lss_group_armor = true;
        s.projectile_frames.as_mut().unwrap().source_grouped = true;
        s.firing_clock.as_mut().unwrap().source_clock = true;
        s.source_enemy_pool_order = true;
        s.source_pool_physics_ticks = 6;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        b.tick = 1;
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert_eq!(b.source_enemy_pool.as_ref().unwrap().metrics.pending, 1);
        b.step(4).unwrap();
        assert_eq!(b.source_enemy_pool.as_ref().unwrap().metrics.pending, 1);
        b.step(8).unwrap();
        let p = b.source_enemy_pool.as_ref().unwrap();
        assert_eq!(p.metrics.pending, 0);
        assert_eq!(p.metrics.releases, 1);
        assert_eq!(p.metrics.max_release_delay, 7);
        assert!(p.valid());
    }
    #[test]
    fn source_attack_cache_commits_only_after_sampled_update() {
        let mut s = firing_scenario();
        s.wave_ticks = 61;
        s.spawn_gap = 61;
        s.lss_sequential_targets = true;
        s.lss_group_armor = true;
        s.projectile_frames.as_mut().unwrap().source_grouped = true;
        s.firing_clock.as_mut().unwrap().source_clock = true;
        s.source_attack_cache = true;
        s.source_enemy_pool_order = true;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let p = firing_rows(&[(100., 1, 0), (50., 3, 2), (50., 3, 2)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&p)).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.source_attack_cache.unwrap().current.unwrap().speed, 100.);
        step_profile_until(&mut b, 61);
        assert_eq!(b.wave, 2);
        assert_eq!(b.source_attack_cache.unwrap().current.unwrap().speed, 100.);
        assert_eq!(b.source_attack_cache.unwrap().staged, 1);
        step_profile_until(&mut b, 64);
        let z = b.source_attack_cache.unwrap();
        assert_eq!(z.current.unwrap().speed, 50.);
        assert_eq!(z.current.unwrap().multi, 3);
        assert_eq!(z.current.unwrap().bounce, 2);
        assert_eq!(z.max_delay, 3);
        assert!(b.source_enemy_pool.as_ref().unwrap().valid());
        assert_eq!(
            b.source_enemy_pool.as_ref().unwrap().metrics.allocations,
            b.spawned
        );
        let a = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate_until("event", Some(100))
            .unwrap();
        let b = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .simulate_until("tick", Some(100))
            .unwrap();
        assert_eq!(a, b);
    }
    #[test]
    fn source_grouped_multishot_carries_entire_batch_and_unique_hits() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.source_grouped = true;
        p.multi_chance = 1.;
        p.multi_targets = 3;
        p.shots = 4;
        let mut legacy = p;
        legacy.source_grouped = false;
        let mut b = frame_fixture(legacy, &table, combat(), &[2., 3., 4.]);
        b.s.lss_sequential_targets = true;
        b.s.lss_group_armor = true;
        b.s.projectile_frames = Some(p);
        b.frame_metrics.as_mut().unwrap().source_plan = true;
        b.resolve_projectile_frame(p, 0, 1., 0.).unwrap();
        let m = b.frame_metrics.unwrap();
        assert_eq!(m.main_shots, 4);
        assert_eq!(m.multishot_shots, 8);
        assert_eq!(m.landed_hits, 12);
        assert_eq!(m.unique_projectile_enemies, 3);
        b.resolve_projectile_frame(p, 1, 1., 0.).unwrap();
        assert_eq!(b.frame_metrics.unwrap().unique_projectile_enemies, 3);
    }
    #[test]
    fn firing_clock_profile_preserves_credit_and_applies_new_targets() {
        let s = firing_scenario();
        let t = vec![
            Stat {
                hp: 1e12,
                damage: 1.
            };
            2
        ];
        let mut c = combat();
        c[10] = 0.;
        let p = firing_rows(&[(100., 1, 0), (200., 2, 2)]);
        let a = profiled_both(s, &t, c, &p);
        let clock = a.firing_clock.unwrap();
        let frame = a.projectile_frames.unwrap();
        assert_eq!(a.tick, 120);
        assert_eq!(clock.sampled_frames, 30);
        assert_eq!(clock.due_main_shots, 107);
        assert_eq!(frame.main_shots, 107);
        assert_eq!(clock.frame_limited_shots + clock.no_target_shots, 0);
        assert_eq!(frame.multishot_shots, 15);
        assert!(frame.bounce_hits > 0);
        assert!(a.accounting.unwrap().valid(a.killed));
        let bad = Scenario {
            firing_clock: None,
            ..s
        };
        assert!(Battle::with_profile(bad, &t, c, Some(&p)).is_err());
        let mut bad = s;
        bad.projectile_frames.as_mut().unwrap().bounce_radius = 0.;
        assert!(Battle::with_profile(bad, &t, c, Some(&p)).is_err());
    }
    #[test]
    fn firing_clock_rapid_fire_works_with_ordinary_frame_cap() {
        let mut s = firing_scenario();
        s.wave_ticks = 600;
        s.spawn_gap = 600;
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let off = both(s, &t, c);
        let f = s.firing_clock.as_mut().unwrap();
        f.chance = 1.;
        f.duration = 1.;
        let on = both(s, &t, c);
        let m = on.firing_clock.unwrap();
        assert!(
            on.projectile_frames.unwrap().main_shots > off.projectile_frames.unwrap().main_shots
        );
        assert!(
            m.rapid_activations > 1
                && m.rapid_rolls == m.rapid_activations
                && m.rapid_active_ticks > 0
        );
        s.projectile_frames.as_mut().unwrap().lss = false;
        let capped = both(s, &t, c);
        let m = capped.firing_clock.unwrap();
        assert_eq!(capped.projectile_frames.unwrap().main_shots, 149);
        assert!(m.frame_limited_shots > 0);
        assert!(m.rapid_activations > 1);
    }
    #[test]
    fn firing_clock_no_targets_consume_credits_not_bank() {
        let mut s = firing_scenario();
        s.spatial.as_mut().unwrap().range = 2.;
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let a = both(s, &t, combat());
        let m = a.firing_clock.unwrap();
        assert_eq!(m.due_main_shots, 35);
        assert_eq!(m.no_target_shots, 35);
        assert_eq!(a.projectile_frames.unwrap().main_shots, 0);
        assert_eq!(m.rapid_activations, 0);
    }
    #[test]
    fn portal_mark_multiplies_shared_hit_only_inside_its_window() {
        let table = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut b = frame_fixture(projectiles::fixture(), &table, combat(), &[2.]);
        let cfg = shockwave::Config {
            first: 0,
            wait: 10,
            travel: 1,
            radius: 3.,
            push_held: false,
            acp: 15.,
            duration: 7,
        };
        b.s.shockwave = Some(cfg);
        b.s.source_hit_multiplier = Some(hit_multiplier::Config {
            stat: 0.,
            light_range: 0.,
            units_per_world: 1.,
            squared: false,
            direct: false,
        });
        assert_eq!(b.source_hit_factor(1, 1).unwrap(), Some(1.));
        let mut p = spatial::Point { x: 2., y: 0. };
        let mut metrics = shockwave::Metrics::default();
        // A movement-immune target may still carry a mark.
        cfg.at(1).unwrap().apply(
            &mut b.enemy.get_mut(&1).unwrap().shockwave,
            &mut metrics,
            p,
            &mut p,
            true,
            false,
        );
        assert_eq!(metrics.marks, 1);
        assert_eq!(b.source_hit_factor(1, 1).unwrap(), Some(15.));
        assert_eq!(b.source_hit_factor(1, 7).unwrap(), Some(15.));
        assert_eq!(b.source_hit_factor(1, 8).unwrap(), Some(1.));
    }
    #[test]
    fn source_hit_spotlight_plus_applies_only_to_lit_target() {
        let table = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut b = frame_fixture(p, &table, combat(), &[2.]);
        let mut u = uw::fixture();
        u.sl_count = 1;
        u.sl_angle = 20.;
        u.sl_bonus = 5.;
        u.sl_turn = 0.;
        b.s.uw = Some(u);
        b.s.source_hit_multiplier = Some(hit_multiplier::Config {
            stat: 100.,
            light_range: 0.5,
            units_per_world: 1.,
            squared: false,
            direct: false,
        });
        assert_eq!(b.source_hit_factor(1, 0).unwrap(), Some(10.));
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 0., y: 2. };
        assert_eq!(b.source_hit_factor(1, 0).unwrap(), Some(1.));
        b.s.source_hit_multiplier = None;
        assert_eq!(b.source_hit_factor(1, 0).unwrap(), None);
    }
    #[test]
    fn ordinary_mine_kill_accounting_no_self_chain() {
        let table = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let p = projectiles::fixture();
        let mut c = combat();
        c[10] = 0.;
        c[1] = 1e12;
        let mut b = frame_fixture(p, &table, c, &[2., 2.]);
        let mut cfg = drop_mines::fixture();
        cfg.chance_module_pct = 69.;
        cfg.units_per_world = 10.;
        b.s.drop_mines = Some(cfg);
        b.drop_mines = Some(drop_mines::State::new(4));
        b.enemy.get_mut(&1).unwrap().target.hp = 0.;
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert_eq!(b.drop_mines.as_ref().unwrap().metrics.rolls, 1);
        b.tick = 6;
        b.resolve_drop_mines(6).unwrap();
        b.tick = 12;
        b.resolve_drop_mines(12).unwrap();
        let m = b.drop_mines.as_ref().unwrap().metrics;
        assert_eq!(m.kills, 1);
        assert_eq!(m.rolls, 1);
        assert_eq!(b.killed, 2);
        assert!(m.valid());
        assert!(b.accounting.unwrap().valid(2));
        assert_eq!(
            b.accounting
                .unwrap()
                .row(attribution::Source::DroppedLandMines)
                .kills,
            1
        );
    }
    #[test]
    fn source_rend_group_consumes_original_budget_but_only_residual_increment() {
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 3;
        let mut c = combat();
        c[10] = 0.;
        let mut b = frame_fixture(p, &t, c, &[2.]);
        let mut fx = effects::fixture();
        fx.rend_max = 30.;
        fx.source_rend = Some(effects::SourceRend {
            lab_additive: 15.5,
            module_additive: 0.,
            enhancement: 1.89,
            gate_proxy: false,
            non_lss_unlock15: None,
            lss_unlock15: None,
        });
        b.s.effects = Some(fx);
        b.effects = Some(effects::State::default());
        b.s.lss_sequential_targets = true;
        b.s.lss_group_armor = true;
        b.s.lss_residual_cl = true;
        b.enemy.get_mut(&1).unwrap().target.armor = 2;
        b.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
        assert_eq!(b.enemy[&1].rend, 1.5);
        assert_eq!(b.effects.unwrap().source_rend.draws, 1);
        assert_eq!(b.effects.unwrap().metrics.rend_procs, 1);
        b.enemy.get_mut(&1).unwrap().target.armor = 3;
        b.resolve_projectile_frame(p, 1, 10., 0.).unwrap();
        assert_eq!(b.enemy[&1].rend, 1.5);
        assert_eq!(b.effects.unwrap().source_rend.zero_residual_successes, 1);
        let previous = b.rend_rng.0;
        b.s.effects
            .as_mut()
            .unwrap()
            .source_rend
            .as_mut()
            .unwrap()
            .gate_proxy = true;
        b.s.uw = None;
        b.resolve_projectile_frame(p, 2, 10., 0.).unwrap();
        assert_eq!(b.rend_rng.0, previous);
        assert_eq!(b.effects.unwrap().source_rend.gated, 1);
    }
    #[test]
    fn public_actual_w1_damage_pair_conditional_native_packet_differential() {
        // Exact old no-account public W1 T5 A/B changes only Damage level0
        // to1. Reproduce conditional packet subtotal, not shared seed or full
        // old battle: supply actual observed hit count to native no-crit,
        // no-Rend packet path; old Rend report separated where available.
        let mut p=projectiles::fixture();
        p.lss=false;
        p.shots=1;
        let mut c=combat();
        c[10]=0.;
        let table=[Stat {hp:564.,damage:1.}];
        let data=include_bytes!("../fixtures/workshop-sdk-0141.bin");
        let mut baselines=std::collections::BTreeMap::new();
        let mut deltas=Vec::new();
        for line in include_str!("../fixtures/public-w1-damage-pair.tsv").lines().skip(1) {
            let r=line.split('\t').collect::<Vec<_>>();
            let seed=r[0].parse::<u64>().unwrap();
            let level=r[1].parse::<usize>().unwrap();
            let births=r[2].parse::<u64>().unwrap();
            let hits=r[3].parse::<usize>().unwrap();
            assert_eq!(r[4],"0");
            let original=r[5].parse::<f64>().unwrap();
            let extra=r[6].parse::<f64>().ok();
            // No reported Rend row means unadjusted subtotal, not proof of
            // actual locked flag or absent internal random draw.
            let reported=original-extra.unwrap_or(0.);
            // Main.CalculateDamageUpgradeBonuses VA1ea3079..1ea309f:
            // f32 square, widen, then f64 .077*L² + 2.8*L + 3.
            assert!(level<=1);
            let l=level as f32;
            let packet=0.077*f64::from(l*l)+2.8*level as f64+3.;
            let sdk=f64::from_le_bytes(data[level*16..level*16+8].try_into().unwrap());
            assert!((packet-sdk).abs()<1e-12);
            let mut b=frame_fixture(p,&table,c,&[2.]);
            for tick in 0..hits {
                b.resolve_projectile_frame(p,tick as u64,packet,0.).unwrap();
            }
            assert_eq!(b.frame_metrics.unwrap().landed_hits,hits as u64);
            assert_eq!(b.killed,0);
            let native=b.projectile_damage;
            assert!((native-reported).abs()<=0.010001);
            if level==0 {
                baselines.insert(seed,(births,hits,reported,native));
            } else {
                let (ab,ah,ar,an)=baselines[&seed];
                assert_eq!((births,hits),(ab,ah));
                let old_delta=reported-ar;
                let native_delta=native-an;
                let error=native_delta-old_delta;
                deltas.push(error);
                println!("old battle conditional seed={seed} hits={hits} old_delta={old_delta:.6} native_delta={native_delta:.6} signed_error={error:.9}");
                assert!(old_delta>0.02&&native_delta>0.&&error.abs()<=0.020001);
            }
        }
        assert_eq!(deltas.len(),3);
        println!("three decisive damage subtotal pairs, no reversals; max error {:.9}",deltas.iter().fold(0.0f64,|a,b|a.max(b.abs())));
    }

    #[test]
    fn mature_motion_corrected_projection_changes_actual_native_arrival() {
        // Synthetic one-enemy geometry; speed rows are independently verified
        // W1801 C-source values, not a W1 game forecast or owner replay.
        let mut s = space_scenario();
        s.wave_ticks = 180;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.health = 1e9;
        let table = [Stat { hp: 500., damage: 1. }];
        let mut c = combat();
        c[10] = 0.;
        let run = |speed: f64| {
            let line = format!("0\tBasic\t1\t1\t{}\t1\t1\t0\t20\t0\t1\t1",speed);
            let p = typed_plan(s,1,&line);
            let make=|| Battle::new(s,&table,c).unwrap().with_roster(Some(&p)).unwrap();
            let mut b=make();
            let mut first_attack=None;
            loop {
                let t=b.next();
                let ended=b.step(t).unwrap();
                if b.enemy_attacks>0 && first_attack.is_none() { first_attack=Some(t); }
                if ended.is_some() { break; }
            }
            let event=make().simulate("event").unwrap();
            let tick=make().simulate("tick").unwrap();
            assert_eq!(event,tick);
            (first_attack.unwrap(),event)
        };
        let (a, old)=run(0.07192996417426188);
        let (b, corrected)=run(0.10863583192008722);
        println!("mature motion conditional old first={} corrected first={} old attacks={} corrected attacks={} old incoming={} corrected incoming={}",a,b,old.enemy_attacks,corrected.enemy_attacks,old.incoming,corrected.incoming);
        assert_eq!(old.spawned,1);
        assert_eq!(corrected.spawned,1);
        assert_eq!((a,b),(126,83));
        assert_eq!((old.enemy_attacks,corrected.enemy_attacks),(3,5));
        assert_eq!((old.incoming,corrected.incoming),(3.,5.));
    }

    #[test]
    fn source_rend_unlock_two_arm_conditional_static_differential() {
        // Native-only new static synthetic fixture, not old-engine or game parity.
        // Two legal gates, same fixed scheduler inputs. Non-activation and
        // sensitivity controls are independently specified, not fitted.
        let table = [Stat { hp: 500., damage: 1. }; 4];
        let mut c = combat();
        c[10] = 0.;
        let evaluate = |enabled, chance| {
            let mut s = space_scenario();
            s.wave_ticks = 120;
            s.spawn_gap = 30;
            s.health = 1e9;
            s.rules.projectile = 10.;
            s.accounting = true;
            s.projectile_frames = Some(projectiles::fixture());
            s.lss_sequential_targets = true;
            s.lss_group_armor = true;
            s.lss_residual_cl = true;
            let mut fx = effects::fixture();
            fx.rend_chance = chance;
            fx.lifesteal = 0.;
            fx.source_rend = Some(effects::SourceRend {
                lab_additive: 2., module_additive: 0., enhancement: 1.,
                gate_proxy: false, non_lss_unlock15: None, lss_unlock15: Some(enabled),
            });
            s.effects = Some(fx);
            both(s, &table, c)
        };
        for chance in [0., 0.001, 1.] {
            let a = evaluate(false, chance);
            let b = evaluate(true, chance);
            let ap = a.effects.unwrap();
            let bp = b.effects.unwrap();
            let am = a.source_rend_contact.unwrap().0;
            let bm = b.source_rend_contact.unwrap().0;
            println!("conditional chance={} locked: end={:?} wave={} tick={} births={} kills={} remaining={} hits={} projectile={} incoming={} hp={} procs={} extra={} draws={} gated={}; unlocked: end={:?} wave={} tick={} births={} kills={} remaining={} hits={} projectile={} incoming={} hp={} procs={} extra={} draws={} gated={}",
                chance,a.end,a.wave,a.tick,a.spawned,a.killed,a.remaining,a.projectile_frames.unwrap().landed_hits,a.projectile_damage,a.incoming,a.hp,ap.rend_procs,ap.rend_extra_hp,am.draws,am.gated,
                b.end,b.wave,b.tick,b.spawned,b.killed,b.remaining,b.projectile_frames.unwrap().landed_hits,b.projectile_damage,b.incoming,b.hp,bp.rend_procs,bp.rend_extra_hp,bm.draws,bm.gated);
            assert_eq!(a.end, End::Horizon);
            assert_eq!(b.end, End::Horizon);
            assert_eq!(a.spawned, b.spawned);
            assert_eq!(am.draws, 0);
            assert!(bm.draws > 0);
            assert_eq!(ap.rend_procs,0);
            if chance == 0. || bp.rend_procs == 0 {
                assert_eq!(bp.rend_procs,0);
                assert_eq!(a.killed,b.killed);
                assert_eq!(a.projectile_damage,b.projectile_damage);
                assert_eq!(a.incoming,b.incoming);
                assert_eq!(a.hp,b.hp);
                assert_eq!(a.projectile_frames,b.projectile_frames);
            } else if chance == 1. {
                assert!(bp.rend_procs > 0 && bp.rend_extra_hp > 0.);
                assert_ne!(a.projectile_frames,b.projectile_frames);
            }
            if chance == 0.001 {
                // Exact sealed synthetic receipt (no fitting): same completed
                // kills, different work and incoming damage.
                assert_eq!((a.killed,b.killed), (16,16));
                assert_eq!((a.projectile_frames.unwrap().landed_hits,b.projectile_frames.unwrap().landed_hits), (816,765));
                assert_eq!((a.incoming,b.incoming), (48.,44.));
                assert_eq!((bp.rend_procs,bp.rend_extra_hp,bm.draws), (4,505.,711));
            }
            if chance == 1. { assert!(bp.rend_procs > 0); }
        }
    }

    #[test]
    fn lss_source_rend_surviving_ordinary_contact_and_unlock_gate() {
        let t = [Stat { hp: 1e9, damage: 1. }];
        let mut p = projectiles::fixture();
        p.shots = 3;
        let mut c = combat();
        c[10] = 0.;
        for unlocked in [true, false] {
            let mut b = frame_fixture(p, &t, c, &[2.]);
            let mut fx = effects::fixture();
            fx.rend_chance = 1.;
            fx.source_rend = Some(effects::SourceRend {
                lab_additive: 2., module_additive: 0., enhancement: 1.,
                gate_proxy: false, non_lss_unlock15: None, lss_unlock15: Some(unlocked),
            });
            b.s.effects = Some(fx);
            b.effects = Some(effects::State::default());
            b.s.lss_sequential_targets = true;
            b.s.lss_group_armor = true;
            b.s.lss_residual_cl = true;
            b.s.validate().unwrap();
            let mut wrong = b.s;
            wrong.projectile_frames.as_mut().unwrap().lss = false;
            wrong.lss_sequential_targets = false;
            wrong.lss_group_armor = false;
            wrong.lss_residual_cl = false;
            assert!(wrong.validate().unwrap_err().contains("source LSS Rend"));
            wrong = b.s;
            wrong.lss_group_armor = false;
            assert!(wrong.validate().is_err());
            let rng = b.rend_rng.0;
            b.enemy.get_mut(&1).unwrap().target.armor = 2;
            b.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
            assert_eq!(b.enemy[&1].rend, if unlocked {1.5} else {1.});
            assert_eq!(b.effects.unwrap().source_rend.draws, u64::from(unlocked));
            assert_eq!(b.rend_rng.0 != rng, unlocked);
            b.enemy.get_mut(&1).unwrap().target.armor = 3;
            b.resolve_projectile_frame(p, 1, 10., 0.).unwrap();
            assert_eq!(b.enemy[&1].rend, if unlocked {1.5} else {1.});
            assert_eq!(b.effects.unwrap().source_rend.zero_residual_successes, u64::from(unlocked));
            let count = b.effects.unwrap().source_rend.draws;
            let rng = b.rend_rng.0;
            b.enemy.get_mut(&1).unwrap().target.armor = 0;
            b.enemy.get_mut(&1).unwrap().target.hp = 1.;
            b.resolve_projectile_frame(p, 2, 10., 0.).unwrap();
            assert_eq!(b.effects.unwrap().source_rend.draws, count);
            assert_eq!(b.rend_rng.0, rng);
        }
    }

    #[test]
    fn non_lss_source_rend_surviving_ordinary_contact_and_unlock_gate() {
        let t = [Stat { hp: 1000., damage: 1. }];
        let mut p = projectiles::fixture();
        p.lss = false;
        p.shots = 1;
        let mut c = combat();
        c[10] = 0.;
        for unlocked in [true, false] {
            let mut b = frame_fixture(p, &t, c, &[2.]);
            let mut fx = effects::fixture();
            fx.rend_chance = 1.;
            fx.source_rend = Some(effects::SourceRend { lab_additive: 2., module_additive: 0., enhancement: 1., gate_proxy: false, non_lss_unlock15: Some(unlocked), lss_unlock15: None });
            b.s.effects = Some(fx);
            b.effects = Some(effects::State::default());
            b.s.validate().unwrap();
            let mut invalid = b.s;
            invalid.projectile_frames.as_mut().unwrap().lss = true;
            assert!(invalid.validate().unwrap_err().contains("source non-LSS Rend"));
            invalid.projectile_frames = Some(p);
            invalid.projectile_frames.as_mut().unwrap().source_grouped = true;
            assert!(invalid.validate().is_err());
            invalid.projectile_frames = Some(p);
            invalid.projectile_frames.as_mut().unwrap().shots = 2;
            assert!(invalid.validate().is_err());
            let rng = b.rend_rng.0;
            b.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
            let m = b.effects.as_ref().unwrap();
            assert_eq!(m.source_rend.draws, u64::from(unlocked));
            assert_eq!(m.metrics.rend_procs, u64::from(unlocked));
            assert_eq!(m.source_rend.gated, u64::from(!unlocked));
            assert_eq!(b.rend_rng.0 != rng, unlocked);
            assert_eq!(b.enemy[&1].rend, if unlocked {1.5} else {1.});
            // Damage on the next contact uses prior Rend; locked flag has no proc.
            let before = b.projectile_damage;
            b.resolve_projectile_frame(p, 1, 10., 0.).unwrap();
            assert_eq!(b.projectile_damage - before, if unlocked {15.} else {10.});
            // Lethal contact must not consume a Rend draw.
            let rng = b.rend_rng.0;
            let n = b.effects.as_ref().unwrap().source_rend.draws;
            b.enemy.get_mut(&1).unwrap().target.hp = 1.;
            b.resolve_projectile_frame(p, 2, 10., 0.).unwrap();
            assert_eq!(b.rend_rng.0, rng);
            assert_eq!(b.effects.as_ref().unwrap().source_rend.draws, n);
        }
    }
    #[test]
    fn rend_applies_only_on_later_projectile_contacts() {
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 0.;
        let mut b = frame_fixture(p, &t, c, &[2.]);
        let cfg = effects::fixture();
        b.s.effects = Some(cfg);
        b.effects = Some(effects::State::default());
        for (i, expected) in [10., 15., 20., 25., 30.].into_iter().enumerate() {
            let prev = b.projectile_damage;
            b.resolve_projectile_frame(p, i as u64, 10., 100.).unwrap();
            assert_eq!(b.projectile_damage - prev, expected);
        }
        assert_eq!(b.enemy[&1].rend, 3.);
        let m = b.effects.unwrap().metrics;
        assert_eq!(m.rend_procs, 4);
        assert_eq!(m.rend_extra_hp, 50.);
        assert_eq!(b.cl_damage, 0.);
    }
    #[test]
    fn lifesteal_uses_clipped_projectile_only_and_blocks_during_drain() {
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 1.;
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        let mut cfg = effects::fixture();
        cfg.rend_chance = 0.;
        b.s.effects = Some(cfg);
        b.effects = Some(effects::State::default());
        b.enemy.get_mut(&1).unwrap().target.hp = 10.;
        b.survival.hp = 10.;
        b.survival.max_hp = 100.;
        b.resolve_projectile_frame(p, 0, 100., 1000.).unwrap();
        assert_eq!(
            (b.projectile_damage, b.cl_damage, b.killed),
            (10., 1000., 2)
        );
        assert_eq!(b.survival.hp, 11.);
        assert_eq!(b.effects.unwrap().metrics.lifesteal_healed, 1.);
        let mut b = frame_fixture(p, &t, c, &[2., 3.]);
        b.s.effects = Some(cfg);
        b.effects = Some(effects::State::default());
        b.s.spatial = elite_scenario().spatial;
        b.enemy.get_mut(&2).unwrap().next_drain = 5;
        b.survival.hp = 10.;
        b.survival.max_hp = 100.;
        b.resolve_projectile_frame(p, 0, 10., 1.).unwrap();
        assert_eq!(b.survival.hp, 10.);
        assert_eq!(b.effects.unwrap().metrics.lifesteal_blocked_frames, 1);
    }
    #[test]
    fn restorative_pickups_refresh_firing_clock_without_stacking() {
        let mut s = firing_scenario();
        s.package_p = 1.;
        s.package = 0.;
        let mut e = effects::fixture();
        e.rb_hold_seconds = 15;
        e.rend_chance = 0.;
        e.lifesteal = 0.;
        s.effects = Some(e);
        let t = vec![
            Stat {
                hp: 1e12,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.effects.unwrap();
        assert_eq!(a.recoveries, 2);
        assert_eq!(m.restorative_pickups, 2);
        assert_eq!(m.restorative_hold_ticks, 120);
        assert_eq!(m.restorative_decay_ticks, 0);
        assert_eq!(a.firing_clock.unwrap().due_main_shots, 146);
        assert_eq!(a.projectile_frames.unwrap().main_shots, 146);
    }
    #[test]
    fn neutral_effects_do_not_change_v9_outcome() {
        let mut s = firing_scenario();
        s.package_p = 0.6;
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.5;
        let old = both(s, &t, c);
        let mut cfg = effects::fixture();
        cfg.rend_chance = 0.;
        cfg.lifesteal = 0.;
        s.effects = Some(cfg);
        let mut new = both(s, &t, c);
        assert_eq!(new.effects.take(), Some(effects::Metrics::default()));
        assert_eq!(old, new);
    }
    #[test]
    fn recovery_clock_delays_rb_and_preserves_pending_at_horizon() {
        let mut s = firing_scenario();
        s.boss_every = 1;
        s.package = 0.;
        s.package_p = 0.;
        let mut e = effects::fixture();
        e.rb_hold_seconds = 15;
        e.rend_chance = 0.;
        e.lifesteal = 0.;
        s.effects = Some(e);
        s.recovery_clock = Some(recovery::Config {
            care_chance: None,
            delay: 10,
            first_wave: false,
            guarantee: recovery::Guarantee::ReplaceMiss,
        });
        let t = vec![
            Stat {
                hp: 1e12,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        assert_eq!(a.recoveries, 2);
        let m = a.recovery_clock.unwrap();
        assert_eq!(
            (m.rolls, m.normal, m.guaranteed, m.arrived, m.pending),
            (2, 0, 2, 2, 0)
        );
        assert_eq!(a.effects.unwrap().restorative_hold_ticks, 110);
        assert_eq!(a.effects.unwrap().restorative_pickups, 2);
        s.recovery_clock.as_mut().unwrap().delay = 120;
        let b = both(s, &t, c);
        assert_eq!(b.recoveries, 0);
        assert_eq!(b.recovery_clock.unwrap().pending, 2);
        assert_eq!(b.effects.unwrap().restorative_pickups, 0);
    }
    #[test]
    fn recovery_clock_uses_prior_played_boss_not_skipped_wave() {
        let mut s = clock_scenario();
        s.package_p = 0.;
        s.recovery_clock = Some(recovery::Config {
            care_chance: None,
            delay: 1,
            first_wave: false,
            guarantee: recovery::Guarantee::ReplaceMiss,
        });
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            26
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        assert_eq!(a.progression.unwrap().played, 7);
        assert_eq!(a.recovery_clock.unwrap().rolls, 6);
        assert_eq!(a.recovery_clock.unwrap().guaranteed, 5);
        assert_eq!(a.recoveries, 5);
    }
    #[test]
    fn uw_bh_pulses_and_consume_use_old_epoch_armor_and_immune_boss() {
        let mut s = space_scenario();
        s.wave_ticks = 9;
        s.spawn_gap = 9;
        s.boss_every = 1;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.armor = 3;
        s.accounting = true;
        s.health = 1e9;
        let g = s.spatial.as_mut().unwrap();
        g.boss_speed = 0.01;
        g.hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 1.,
        };
        let mut u = uw::fixture();
        u.bh_pulse = 2;
        u.bh_fraction = 0.2;
        u.consume = 0.75;
        s.uw = Some(u);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let a = both(s, &t, combat());
        let m = a.uw.unwrap();
        assert_eq!((a.spawned, a.killed, a.remaining), (2, 1, 1));
        assert_eq!(
            (
                m.bh_fires,
                m.bh_starts,
                m.bh_pulses,
                m.bh_hits,
                m.consume_hits
            ),
            (3, 3, 4, 4, 2)
        );
        assert_eq!((m.bh_hp, m.consume_hp), (20., 80.));
        let l = a.accounting.unwrap();
        assert_eq!(l.row(attribution::Source::BlackHole).kills, 0);
        assert_eq!(l.row(attribution::Source::Consume).kills, 1);
        assert_eq!(m.bh_tagged_kills, 1);
        assert!(l.valid(a.killed));
    }
    #[test]
    fn uw_gcomp_delayed_pickups_advance_bh_cf_and_dome() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.health = 1e9;
        s.rules.projectile = 0.;
        s.rules.dome_cd = 15;
        s.rules.dome_block = 0.5;
        s.package_p = 1.;
        s.package = 0.;
        s.recovery_clock = Some(recovery::Config {
            care_chance: None,
            delay: 2,
            first_wave: false,
            guarantee: recovery::Guarantee::None,
        });
        let g = s.spatial.as_mut().unwrap();
        g.hole = spatial::Hole {
            count: 1,
            cooldown: 30,
            duration: 8,
            center_radius: 6.,
            radius: 2.,
            pull_per_tick: 1.,
        };
        g.field = spatial::Field {
            cooldown: 30,
            duration: 12,
            radius: 8.,
            slow: 0.5,
        };
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        u.gcomp_cut = 12;
        s.uw = Some(u);
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            4
        ];
        let a = both(s, &t, combat());
        let m = a.uw.unwrap();
        assert_eq!(
            (a.recoveries, m.gcomp_pickups, m.gcomp_dome_activations),
            (3, 3, 3)
        );
        assert_eq!(
            (
                m.bh_fires,
                m.bh_starts,
                m.bh_active_ticks,
                m.cf_fires,
                m.cf_active_ticks
            ),
            (2, 2, 16, 2, 20)
        );
    }
    #[test]
    fn uw_cf_damage_reduction_only_when_active_and_in_range() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.spawn_gap = 20;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.melee_growth = false;
        let g = s.spatial.as_mut().unwrap();
        g.field = spatial::Field {
            cooldown: 5,
            duration: 5,
            radius: 10.,
            slow: 0.,
        };
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        let t = [Stat {
            hp: 100.,
            damage: 10.,
        }];
        let a = both(s, &t, combat());
        s.uw.as_mut().unwrap().cf_reduction = 0.25;
        let b = both(s, &t, combat());
        assert!(a.enemy_attacks > 0);
        assert_eq!(a.enemy_attacks, b.enemy_attacks);
        assert_eq!(a.incoming * 0.75, b.incoming);
        assert_eq!(b.uw.unwrap().cf_active_ticks, 20);
    }
    #[test]
    fn uw_spotlight_scales_source_cl_not_smite_or_destination() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut a = frame_fixture(p, &t, c, &[2., 3., 4.]);
        a.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        u.sl_count = 1;
        u.sl_angle = 30.;
        u.sl_bonus = 4.;
        let mut b = frame_fixture(p, &t, c, &[2., 3., 4.]);
        b.s.uw = Some(u);
        b.uw = Some(uw::State::new(b.s.spatial.unwrap()));
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        assert_eq!(b.projectile_damage, a.projectile_damage * 4.);
        assert_eq!(b.cl_damage, a.cl_damage * 4.);
        assert_eq!(b.smite_damage, a.smite_damage);
        let mut d = frame_fixture(p, &t, c, &[-2., 3., 4.]);
        d.s.uw = Some(u);
        d.uw = Some(uw::State::new(d.s.spatial.unwrap()));
        d.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        assert_eq!(d.cl_damage, a.cl_damage);
    }
    #[test]
    fn uw_bh_tags_uncatchable_boss_on_kill() {
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 0.;
        let mut b = frame_fixture(p, &t, c, &[2.]);
        b.enemy.get_mut(&1).unwrap().target.boss = true;
        let g = b.s.spatial.as_mut().unwrap();
        g.hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 1.,
        };
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        b.s.uw = Some(u);
        let mut state = uw::State::new(*g);
        state.update(0, *g, u);
        b.uw = Some(state);
        b.resolve_projectile_frame(p, 0, 100., 100.).unwrap();
        assert_eq!(b.killed, 1);
        assert_eq!(b.uw.unwrap().metrics.bh_tagged_kills, 1);
    }
    #[test]
    fn uw_disabled_timers_and_geometry_validation() {
        let mut s = space_scenario();
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            2
        ];
        let a = both(s, &t, combat());
        assert_eq!(a.uw, Some(uw::Metrics::default()));
        let mut bad = s;
        bad.spatial.as_mut().unwrap().step = 2;
        assert!(Battle::new(bad, &t, combat()).is_err());
        bad = s;
        bad.spatial = None;
        assert!(Battle::new(bad, &t, combat()).is_err());
    }
    fn ordnance_scenario() -> Scenario {
        let mut s = space_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.health = 1e9;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.accounting = true;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.01;
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        s.ordnance = Some(ordnance::fixture());
        s
    }
    #[test]
    fn source_rend_report_rejects_incomplete_configuration() {
        let mut s = scenario();
        s.source_rend_report = true;
        assert!(s.validate().unwrap_err().contains("Rend report"));
        s.projectile_ledger = true;
        assert!(s.validate().unwrap_err().contains("Rend report"));
    }
    #[test]
    fn source_swamp_reentry_keeps_stun_and_timer_without_a_new_hit() {
        use ordnance::SwampRule;
        let mut s = ordnance_scenario();
        s.wave_ticks = 12;
        let c = s.ordnance.as_mut().unwrap();
        c.missiles = None;
        let ps = c.swamp.as_mut().unwrap();
        ps.cd = 4;
        ps.duration = 2;
        ps.pulse = 3;
        ps.stun_chance = 1.;
        ps.stun_ticks = 1;
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let run = |mut s: Scenario, rule| {
            s.ordnance.as_mut().unwrap().swamp.as_mut().unwrap().rule = rule;
            both(s, &t, combat()).ordnance.unwrap()
        };
        let a = run(s, None);
        assert!(!a.json().contains("source_swamp"));
        assert!(a.ps_entries > 1);
        assert_eq!(a.ps_entry_hits, a.ps_entries);
        let b = run(s, Some(SwampRule::Both));
        assert_eq!(b.ps_entry_hits, 1);
        assert_eq!(b.ps_entries, a.ps_entries);
        assert_eq!(b.ps_stuns, b.ps_entries);
        assert_eq!(b.ps_pulses, a.ps_pulses);
        assert!(b.ps_hp < a.ps_hp);
        assert!(b.json().contains("first_and_product"));
        let c = s.ordnance.as_mut().unwrap();
        c.swamp.as_mut().unwrap().rule = Some(SwampRule::Frame);
        assert!(s.validate().unwrap_err().contains("source frames"));
        let c = s.ordnance.as_mut().unwrap();
        c.ps_rend_fraction = 0.9;
        c.swamp.as_mut().unwrap().rule = Some(SwampRule::Both);
        assert!(s.validate().unwrap_err().contains("live source workshop"));
    }
    #[test]
    fn swamp_reentry_is_not_a_second_unique_contact() {
        let mut s = ordnance_scenario();
        let mut c = s.ordnance.unwrap();
        c.missiles = None;
        let ps = c.swamp.as_mut().unwrap();
        ps.cd = 4;
        ps.duration = 2;
        ps.pulse = 3;
        s.ordnance = Some(c);
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.projectile_ledger = Some(Box::default());
        b.step(0).unwrap();
        while b.tick < 8 {
            let n = b.next();
            b.step(n).unwrap();
        }
        let entries = b.ordnance.as_ref().unwrap().metrics.ps_entries;
        let contacts = b.projectile_ledger.unwrap().first_swamp_contacts;
        assert!(contacts > 0 && entries > contacts);
    }
    #[test]
    fn ordnance_poison_persists_after_zone_expires_and_slow_is_per_enemy() {
        let mut s = ordnance_scenario();
        s.wave_ticks = 12;
        let mut c = s.ordnance.unwrap();
        c.missiles = None;
        let ps = c.swamp.as_mut().unwrap();
        ps.cd = 4;
        ps.duration = 2;
        ps.pulse = 3;
        s.ordnance = Some(c);
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        while b.tick < 7 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.tick, 7);
        assert!(b.enemy[&1].poison.poisoned());
        assert_eq!(b.enemy[&1].poison.mask, 0);
        assert_eq!(b.enemy[&1].poison.pulses, 1);
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.ps_hp, 25.);
        assert_eq!(b.enemy[&1].motion(s.spatial.unwrap()).speed, 0.0075);
        let a = both(s, &t, combat());
        assert!(a.ordnance.unwrap().ps_pulses >= 2);
        assert!(a.accounting.unwrap().valid(a.killed));
    }
    #[test]
    fn ordnance_swamp_stun_suppresses_attack_then_recovers() {
        let mut s = ordnance_scenario();
        s.wave_ticks = 20;
        s.spatial.as_mut().unwrap().basic_speed = 2.;
        let mut cfg = s.ordnance.unwrap();
        cfg.missiles = None;
        let ps = cfg.swamp.as_mut().unwrap();
        ps.cd = 20;
        ps.duration = 20;
        ps.stun_chance = 1.;
        ps.stun_ticks = 6;
        s.ordnance = Some(cfg);
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let a = both(s, &t, combat());
        assert_eq!(a.ordnance.unwrap().ps_stuns, 1);
        assert!(a.enemy_attacks > 0);
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.enemy[&1].poison.stunned_until, 6);
        while b.tick < 6 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.enemy_attacks, 0);
        assert!(
            (b.enemy[&1].body.unwrap().point.norm2().sqrt() - s.spatial.unwrap().spawn_radius)
                .abs()
                < 1e-10
        );
    }
    #[test]
    fn ordnance_missile_amplifier_and_armor_crit() {
        let mut s = ordnance_scenario();
        let mut cfg = s.ordnance.unwrap();
        cfg.swamp = None;
        cfg.crit_chance = 1.;
        cfg.crit_factor = 2.;
        s.ordnance = Some(cfg);
        s.rules.armor = 1;
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        let sm = cfg.missiles.unwrap();
        for n in 0..3 {
            let e = b.enemy.get_mut(&1).unwrap();
            let m = ordnance::missile_multiplier(e.missile_hits, sm.amplifier);
            e.missile_hits += 1;
            b.ordnance_hit(1, sm.damage * m, attribution::Source::SmartMissiles)
                .unwrap();
            assert_eq!(b.enemy[&1].missile_hits, n + 1);
        }
        let m = b.ordnance.as_ref().unwrap().metrics;
        assert_eq!(m.sm_hits, 3);
        assert_eq!(m.ultimate_crits, 2);
        assert_eq!(m.sm_hp, 180.);
        assert_eq!(b.enemy[&1].target.hp, 9820.);
    }
    #[test]
    fn ordnance_inflight_survives_waves_and_carries_at_horizon() {
        let mut s = ordnance_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        let mut cfg = s.ordnance.unwrap();
        cfg.swamp = None;
        let m = cfg.missiles.as_mut().unwrap();
        m.cd = 4;
        m.gap = 1;
        m.lifetime = 40;
        m.search = 0.01;
        m.collision = 0.001;
        m.speed = 0.001;
        s.ordnance = Some(cfg);
        let t = vec![
            Stat {
                hp: 10000.,
                damage: 1.
            };
            2
        ];
        let a = both(s, &t, combat());
        let m = a.ordnance.unwrap();
        assert_eq!(
            (
                m.sm_volleys,
                m.sm_scheduled,
                m.sm_launched,
                m.sm_in_flight,
                m.sm_impacts,
                m.sm_expired
            ),
            (4, 8, 8, 8, 0, 0)
        );
        assert!(m.valid());
    }
    #[test]
    fn ordnance_same_seed_gcomp_only_accelerates_missiles() {
        let mut s = ordnance_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 10;
        s.package_p = 1.;
        s.package = 0.;
        let t = vec![
            Stat {
                hp: 10000.,
                damage: 1.
            };
            4
        ];
        let a = both(s, &t, combat());
        s.uw.as_mut().unwrap().gcomp_cut = 7;
        let b = both(s, &t, combat());
        let (a, b) = (a.ordnance.unwrap(), b.ordnance.unwrap());
        assert_eq!(a.ps_activations, b.ps_activations);
        assert_eq!(a.max_swamps, b.max_swamps);
        assert!(b.sm_volleys > a.sm_volleys);
        assert!(a.sm_impacts > 0 && b.sm_impacts > 0);
        assert!(a.valid() && b.valid());
    }
    #[test]
    fn ordnance_swamp_kill_and_missile_aoe_use_exclusive_sources() {
        let mut s = ordnance_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        let mut cfg = s.ordnance.unwrap();
        cfg.missiles = None;
        cfg.swamp.as_mut().unwrap().damage = 1000.;
        s.ordnance = Some(cfg);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let a = both(s, &t, combat());
        assert_eq!(a.killed, 1);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::PoisonSwamp)
                .kills,
            1
        );
        cfg.swamp = None;
        let mut m = ordnance::fixture().missiles.unwrap();
        m.damage = 1000.;
        m.blast = 20.;
        m.cd = 4;
        cfg.missiles = Some(m);
        s.ordnance = Some(cfg);
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            2
        ];
        s.spawn_gap = 2;
        let a = both(s, &t, combat());
        assert!(a.ordnance.unwrap().sm_hits > a.ordnance.unwrap().sm_impacts);
        assert!(
            a.accounting
                .unwrap()
                .row(attribution::Source::SmartMissiles)
                .kills
                > 0
        );
        assert!(a.accounting.unwrap().valid(a.killed));
    }
    fn economy_scenario() -> Scenario {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.shot_gap = 1;
        s.health = 1e6;
        s.rules.projectile = 10000.;
        s.rules.thorns = 0.;
        s.boss_every = 0;
        s.package_p = 0.;
        s.accounting = true;
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        s.economy = Some(economy::fixture());
        s
    }
    #[test]
    fn joint_uw_bot_guardian_perk_module_scheduler_matrix_v2() {
        let mut s = economy_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 6;
        s.shot_gap = 3;
        s.boss_every = 2;
        s.rules.projectile = 20.;
        s.rules.armor = 0;
        s.health = 1e8;
        let g = s.spatial.as_mut().unwrap();
        g.range = g.spawn_radius;
        g.basic_speed = 0.05;
        g.boss_speed = 0.05;
        g.hole = spatial::Hole { count: 1, cooldown: 10, duration: 5,
            center_radius: 6., radius: 20., pull_per_tick: 0.1 };
        s.source_bh_perk_wave = 2;
        s.source_bh_perk_ticks = 2;
        let u = s.uw.as_mut().unwrap();
        u.sl_count=4; u.sl_angle=180.; u.sl_bonus=3.;
        let mut bots = support::fixture();
        bots.mines=None;
        s.support=Some(bots);
        let mut controls=control::fixture();
        controls.bounty.as_mut().unwrap().pulse.cd=2;
        s.control=Some(controls);
        s.unique=Some(unique::Config {strike_ticks: 5, ..unique::Config::default()});
        let t = vec![Stat {hp:100.,damage:1.};12];
        let mut c = combat(); c[10]=0.;
        let mut coverage=[0u64;8];
        for seed in 712001..712017 {
            s.seed=seed;
            let a=both(s,&t,c);
            let e=a.economy.unwrap();
            let u=a.uw.unwrap();
            let b=a.support.unwrap();
            let g=a.control.unwrap();
            let m=a.unique.unwrap();
            assert!(e.valid()&&u.valid()&&b.valid()&&g.valid()&&m.valid(a.tick));
            assert!(a.accounting.unwrap().valid(a.killed));
            let vals=[e.gt_starts,e.dw_fires,u.bh_tagged_kills,u.spotlight_kills,
                b.golden_kills,g.bounty_marks,m.strike_triggers,e.combo_paid];
            for (x,y) in coverage.iter_mut().zip(vals){*x+=y;}
        }
        println!("SYNTHETIC joint activation coverage: {coverage:?}");
        assert!(coverage.into_iter().all(|x|x>0),"vacuous combined fixture");
    }

    #[test]
    fn economy_old_first_normal_wave_retained_reference() {
        let mut s=economy_scenario();
        s.wave_ticks=120;
        s.spawn_gap=120;
        s.rules.projectile=0.;
        s.rules.thorns=0.;
        s.regen=0.;
        s.shock_p=0.;
        s.shock_cap=0;
        let cfg=s.economy.as_mut().unwrap();
        cfg.golden=None;cfg.death=None;cfg.dw_bonus=1.;cfg.dw_cells=1.;cfg.wave_coins=f64::from(4.2_f32);
        cfg.basic_coin=0.;cfg.kill_scale=1.;
        let mut c=combat();c[1]=0.;c[10]=0.;c[15]=0.;
        for n in [1,2,3] {
            let table=vec![Stat{hp:1e9,damage:1.};n];
            let a=both(s,&table,c);
            assert_eq!(a.end,End::Horizon);
            assert_eq!(a.killed,0);
            assert_eq!(a.economy.unwrap().coins(),f64::from(4.2_f32)*(n-1) as f64);
            let mut fixed=s;fixed.economy.as_mut().unwrap().old_initial_wave_reward=true;
            let b=both(fixed,&table,c);
            assert_eq!(b.end,End::Horizon);
            assert_eq!(b.killed,0);
            println!("horizon {n}: legacy {}, opt-in {}",a.economy.unwrap().coins(),b.economy.unwrap().coins());
            assert_eq!(b.economy.unwrap().coins(),f64::from(4.2_f32)*n as f64);
        }
    }
    #[test]
    fn economy_old_initial_wave_early_death_and_policy_gate() {
        let mut s=economy_scenario();s.wave_ticks=120;s.spawn_gap=120;s.health=1.;
        s.rules.projectile=0.;s.rules.thorns=0.;s.rules.dd=0.;s.regen=0.;
        let cfg=s.economy.as_mut().unwrap();
        cfg.golden=None;cfg.death=None;cfg.dw_bonus=1.;cfg.dw_cells=1.;cfg.wave_coins=1.;cfg.basic_coin=0.;
        let table=[Stat{hp:1e9,damage:1e6}];
        let mut c=combat();c[1]=0.;c[10]=0.;c[15]=0.;
        let a=both(s,&table,c);assert_eq!(a.end,End::Dead);assert_eq!(a.wave,1);assert!(a.tick<120);
        assert_eq!(a.economy.unwrap().wave_coins,0.);
        s.economy.as_mut().unwrap().old_initial_wave_reward=true;
        let b=both(s,&table,c);assert_eq!(b.end,End::Dead);assert_eq!(b.wave,1);assert_eq!(a.tick,b.tick);
        assert_eq!(b.economy.unwrap().wave_coins,1.);
        println!("early death W{} tick {} legacy {} old-compatible {}",a.wave,a.tick,a.economy.unwrap().wave_coins,b.economy.unwrap().wave_coins);
        for (sprint,skip) in [(10,0.),(0,0.1)] {
            s.progression=Some(progression::Config{sprint_until:sprint,skip,double:0.,spawn_ticks:90,policy:progression::SkipPolicy::Independent,sprint_stop_on_save:false});
            assert!(s.validate().unwrap_err().contains("old initial wave reward requires"));
        }
    }
    #[test]
    fn economy_gt_queued_windows_multiplication_and_no_terminal_payout() {
        let mut s = economy_scenario();
        let cfg = s.economy.as_mut().unwrap();
        cfg.death = None;
        cfg.dw_bonus = 1.;
        cfg.dw_cells = 1.;
        cfg.golden = Some(economy::Golden {
            cd: 4,
            duration: 6,
            bonus: 5.,
            combo_rate: 0.001,
        });
        let mut c = combat();
        c[10] = 0.;
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let a = both(s, &t, c);
        let m = a.economy.unwrap();
        assert_eq!(a.killed, 1);
        assert_eq!(m.kill_coins, 50.);
        assert_eq!(m.gt_marginal, 40.);
        assert_eq!(
            (m.gt_fires, m.gt_starts, m.gt_pending, m.gt_active_ticks),
            (3, 2, 1, 10)
        );
        assert_eq!(m.combo_paid, 1);
        assert_eq!(m.combo_coins, 40. * economy::combo_multiplier(0.001, 1));
        assert_eq!(m.wave_coins, 0.);
        assert!(m.valid());
    }
    #[test]
    fn economy_wall_spends_pool_ignores_armor_and_grows_health() {
        let mut s = economy_scenario();
        s.rules.projectile = 0.;
        s.rules.armor = 5;
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.spatial.as_mut().unwrap().basic_speed = 0.01;
        let cfg = s.economy.as_mut().unwrap();
        cfg.golden = None;
        let d = cfg.death.as_mut().unwrap();
        d.cd = 4;
        d.quantity = 2;
        d.gap = 1;
        d.pool = 20.;
        d.wall_radius = 20.;
        d.wall_speed = 20.;
        d.health_step = 0.1;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 5 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.enemy[&1].target.armor, 3);
        assert_eq!(b.enemy[&1].reward.dw_tags, 2);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 20.);
        let t6 = b.next();
        assert_eq!(t6, 6);
        b.step(t6).unwrap();
        assert_eq!(b.killed, 1);
        let m = b.economy.as_ref().unwrap().metrics;
        assert_eq!(m.dw_hp, 100.);
        assert_eq!(m.dw_tagged_kills, 1);
        assert_eq!(m.kill_coins, 20.);
        assert_eq!(m.dw_health, 1.1);
        assert!((b.survival.max_hp - 1.1e6).abs() < 1e-6);
        assert!((b.economy.as_ref().unwrap().wall.unwrap().pool - 10.).abs() < 1e-10);
        let a = both(s, &t, c);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::DeathWave)
                .kills,
            1
        );
        assert_eq!(a.economy.unwrap().dw_tagged_kills, 1);
    }
    #[test]
    fn dw_scene_contact_grid_gates_wall_not_off_grid_effect_callbacks() {
        let stats = [
            Stat {
                hp: 100.,
                damage: 1.,
            },
            Stat {
                hp: 100.,
                damage: 1.,
            },
        ];
        for phase in [None, Some(0)] {
            let mut s = economy_scenario();
            s.rules.projectile = 0.;
            s.spatial.as_mut().unwrap().step = 1;
            s.dw_source_amplifier = true;
            s.dw_scene_units = 1.;
            s.dw_scene_contact_phase_ticks = phase;
            let cfg = s.economy.as_mut().unwrap();
            cfg.golden = None;
            let d = cfg.death.as_mut().unwrap();
            d.cd = 7;
            d.quantity = 1;
            d.pool = 0.;
            d.wall_radius = 10.;
            d.wall_speed = 1.;
            d.effect_delay = None;
            let mut combat = combat();
            combat[10] = 0.;
            let mut b = Battle::new(s, &stats, combat).unwrap();
            b.step(0).unwrap();
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: 0., y: 0. };
            b.economy.as_mut().unwrap().wall = Some(economy::Wall {
                epoch: 1,
                started: 1,
                pool: 1e4,
            });
            b.tick = 7;
            b.resolve_death_wave(7).unwrap();
            let metrics = b.economy.as_ref().unwrap().metrics;
            assert_eq!(metrics.dw_tags, 1, "the off-grid effect wave must execute");
            if phase.is_none() {
                assert_eq!(
                    metrics.dw_wall_hits, 1,
                    "historical immediate contact preserved"
                );
                assert_eq!(b.killed, 1);
            } else {
                assert_eq!(metrics.dw_wall_hits, 0, "off-grid wall must not damage");
                assert_eq!(b.killed, 0);
                assert_eq!(b.enemy[&1].reward.dw_tags, 1);
                b.tick = 12;
                b.resolve_death_wave(12).unwrap();
                assert_eq!(b.economy.as_ref().unwrap().metrics.dw_wall_hits, 1);
                assert_eq!(b.killed, 1);
            }
        }
    }
    #[test]
    fn dw_scene_contact_grid_rejects_unknown_phase_and_sparse_motion() {
        let mut s = economy_scenario();
        s.dw_scene_contact_phase_ticks = Some(0);
        assert!(s.validate().unwrap_err().contains("DW contact grid"));
        s.dw_scene_units = 1.;
        s.dw_source_amplifier = true;
        s.economy
            .as_mut()
            .unwrap()
            .death
            .as_mut()
            .unwrap()
            .wall_radius = 10.;
        s.dw_scene_contact_phase_ticks = Some(s.dw_scene_physics_ticks);
        assert!(s.validate().unwrap_err().contains("DW contact grid"));
        s.dw_scene_contact_phase_ticks = Some(0);
        s.spatial.as_mut().unwrap().step = 2;
        assert!(s.validate().unwrap_err().contains("DW contact grid"));
    }
    #[test]
    fn economy_copy_skips_excludes_wave_income_and_sprint_kills() {
        let mut s = economy_scenario();
        let cfg = s.economy.as_mut().unwrap();
        cfg.golden = None;
        cfg.death = None;
        cfg.dw_bonus = 1.;
        cfg.dw_cells = 1.;
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 1.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            4
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.economy.unwrap();
        assert_eq!(a.wave, 4);
        assert_eq!(a.killed, 1);
        assert_eq!(m.kill_coins, 10.);
        assert!((m.skip_coins - 33.).abs() < 1e-10);
        assert_eq!(m.wave_coins, 9.);
        s.progression.as_mut().unwrap().skip = 0.;
        s.progression.as_mut().unwrap().sprint_until = 10;
        let a = both(s, &t, c);
        assert_eq!(a.economy.unwrap().coins(), 0.);
    }
    #[test]
    fn economy_disabled_uwworker_compatibility_and_invalid_inputs() {
        let mut s = economy_scenario();
        let cfg = s.economy.unwrap();
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.;
        s.uw = None;
        assert!(Battle::new(s, &t, c).is_err());
        s.uw = Some(uw::fixture());
        s.economy = Some(economy::Config {
            crit_coin: 0.,
            crit_double: 1.,
            ..cfg
        });
        assert!(Battle::new(s, &t, c).is_err());
    }
    fn mines_scenario() -> Scenario {
        let mut s = economy_scenario();
        s.economy = None;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.armor = 1;
        s.spatial.as_mut().unwrap().basic_speed = 0.01;
        let mut c = support::fixture();
        c.golden = None;
        c.amplify = None;
        c.bot = None;
        c.maximum_power = 1.;
        let m = c.mines.as_mut().unwrap();
        m.count = 1;
        m.cd = 4;
        m.trigger = 20.;
        m.blast = 20.;
        s.support = Some(c);
        s
    }
    #[test]
    fn support_mines_rearm_armor_and_stun_without_poison() {
        let s = mines_scenario();
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.enemy[&1].target.armor, 0);
        assert_eq!(b.enemy[&1].mine_stunned_until, 3);
        assert!(!b.enemy[&1].poison.poisoned());
        while b.tick < 3 {
            let time = b.next();
            b.step(time).unwrap();
        }
        assert!(
            (b.enemy[&1].body.unwrap().point.norm2().sqrt() - s.spatial.unwrap().spawn_radius)
                .abs()
                < 1e-10
        );
        let a = both(s, &t, c);
        let m = a.support.unwrap();
        assert_eq!(
            (
                m.ilm_armed,
                m.ilm_explosions,
                m.ilm_hits,
                m.ilm_stuns,
                m.ilm_remaining
            ),
            (3, 3, 3, 3, 0)
        );
        assert_eq!(m.ilm_hp, 20.);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::InnerLandMines)
                .hp_removed,
            20.
        );
    }
    #[test]
    fn support_mine_lethal_exclusive_accounting() {
        let mut s = mines_scenario();
        s.rules.armor = 0;
        let m = s.support.as_mut().unwrap().mines.as_mut().unwrap();
        m.damage = 10000.;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.support.unwrap();
        assert_eq!(
            (
                a.killed,
                m.ilm_explosions,
                m.ilm_hits,
                m.ilm_stuns,
                m.ilm_remaining
            ),
            (1, 1, 1, 0, 1)
        );
        assert_eq!(m.ilm_hp, 100.);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::InnerLandMines)
                .kills,
            1
        );
        assert!(m.valid());
    }
    #[test]
    fn support_golden_bot_multiplies_gt_share_before_combo() {
        let mut s = economy_scenario();
        let e = s.economy.as_mut().unwrap();
        e.death = None;
        e.dw_bonus = 1.;
        e.dw_cells = 1.;
        let mut bots = support::fixture();
        bots.mines = None;
        bots.amplify = None;
        s.support = Some(bots);
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.economy.unwrap();
        let b = a.support.unwrap();
        assert_eq!(a.killed, 1);
        assert_eq!(m.kill_coins, 300.);
        assert_eq!(m.gt_marginal, 240.);
        assert!((b.bot_marginal - 250.).abs() < 1e-10);
        assert_eq!(m.combo_coins, 240. * economy::combo_multiplier(0.001, 1));
        assert_eq!(
            (
                b.golden_kills,
                b.bot_golden_kills,
                b.golden_ticks,
                b.bot_ticks
            ),
            (1, 1, 6, 6)
        );
    }
    #[test]
    fn support_amplify_source_cl_and_projectile_not_smite() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut a = frame_fixture(p, &t, c, &[2., 3., 4.]);
        a.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let mut b = frame_fixture(p, &t, c, &[2., 3., 4.]);
        let mut cfg = support::fixture();
        cfg.mines = None;
        cfg.golden = None;
        b.s.support = Some(cfg);
        b.support = Some(support::State::new(cfg));
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        assert_eq!(b.projectile_damage, a.projectile_damage * 8.);
        assert_eq!(b.cl_damage, a.cl_damage * 8.);
        assert_eq!(b.smite_damage, a.smite_damage);
    }
    #[test]
    fn support_gcomp_advances_mines_but_not_bot_uptime() {
        let mut s = economy_scenario();
        s.rules.projectile = 0.;
        s.package_p = 1.;
        s.package = 0.;
        s.recovery_clock = Some(recovery::Config {
            care_chance: None,
            delay: 2,
            first_wave: false,
            guarantee: recovery::Guarantee::None,
        });
        let mut cfg = support::fixture();
        let m = cfg.mines.as_mut().unwrap();
        m.cd = 30;
        m.initial_armed = false;
        m.count = 1;
        m.ring = 100.;
        m.trigger = 0.1;
        m.blast = 0.1;
        s.support = Some(cfg);
        s.uw.as_mut().unwrap().gcomp_cut = 12;
        let t = vec![
            Stat {
                hp: 10000.,
                damage: 1.
            };
            4
        ];
        let a = both(s, &t, combat());
        let m = a.support.unwrap();
        assert_eq!(
            (
                m.ilm_activations,
                m.ilm_armed,
                m.ilm_wasted,
                m.ilm_remaining
            ),
            (2, 1, 1, 1)
        );
        assert_eq!((m.golden_ticks, m.amplify_ticks, m.bot_ticks), (24, 24, 24));
        s.uw.as_mut().unwrap().gcomp_cut = 0;
        let b = both(s, &t, combat());
        let n = b.support.unwrap();
        assert_eq!(n.ilm_activations, 1);
        assert_eq!((n.golden_ticks, n.amplify_ticks, n.bot_ticks), (24, 24, 24));
    }
    #[test]
    fn control_flame_burn_and_reduction_persist_after_leaving_zone() {
        let mut s = economy_scenario();
        s.economy = None;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.melee_growth = false;
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.spatial.as_mut().unwrap().basic_speed = 2.;
        let mut cfg = control::fixture();
        cfg.thunder = None;
        cfg.bounty = None;
        cfg.flame.as_mut().unwrap().pulse.cd = 100;
        cfg.flame.as_mut().unwrap().damage = 10.;
        cfg.flame.as_mut().unwrap().wildfire = 1.;
        cfg.flame.as_mut().unwrap().wildfire_ticks = 0;
        s.control = Some(cfg);
        let t = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.control.unwrap();
        assert_eq!(m.flame_marks, 1);
        assert_eq!(m.burn_hits, 5);
        assert_eq!(m.burn_hp, 50.);
        assert!(a.enemy_attacks > 0 && m.flame_raw_removed > 0.);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::FlameBot)
                .hp_removed,
            50.
        );
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.enemy[&1].control.flame_cut, 0.25);
        while b.tick < 10 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.enemy[&1].control.flame_cut, 0.25);
        assert_eq!(b.enemy[&1].target.hp, 980.);
    }
    #[test]
    fn control_thunder_stun_and_titan_delay_attacks() {
        let mut s = economy_scenario();
        s.economy = None;
        s.wave_ticks = 50;
        s.spawn_gap = 50;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.melee_growth = false;
        s.spatial.as_mut().unwrap().basic_speed = 2.;
        let mut cfg = control::fixture();
        cfg.flame = None;
        cfg.bounty = None;
        cfg.thunder.as_mut().unwrap().pulse.cd = 100;
        cfg.thunder.as_mut().unwrap().titan = 0.25;
        cfg.thunder.as_mut().unwrap().titan_mass_slope = 0.;
        s.control = Some(cfg);
        let t = [Stat {
            hp: 10000.,
            damage: 10.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.control.unwrap();
        assert_eq!(
            (
                m.thunder_marks,
                m.thunder_stuns,
                m.titan_marks,
                m.stun_ticks
            ),
            (1, 1, 1, 6)
        );
        assert!(a.enemy_attacks > 0);
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.enemy[&1].control.thunder_until, 6);
        while b.tick < 6 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.enemy_attacks, 0);
        assert_eq!(b.enemy[&1].control.titan_cut, 0.25);
        assert_eq!(b.enemy[&1].control.attack_interval(9), 12);
        s.control = None;
        let off = both(s, &t, c);
        assert!(a.enemy_attacks < off.enemy_attacks);
    }
    #[test]
    fn control_echo_multiplies_lss_contacts_and_dw_tags_not_smite() {
        let t = [Stat {
            hp: 1e6,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        let mut c = combat();
        c[10] = 1.;
        c[26] = 4.;
        let mut a = frame_fixture(p, &t, c, &[2., 3., 4.]);
        let mut bots = support::fixture();
        bots.mines = None;
        bots.golden = None;
        a.s.support = Some(bots);
        a.support = Some(support::State::new(bots));
        a.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        let mut b = frame_fixture(p, &t, c, &[2., 3., 4.]);
        b.s.support = Some(bots);
        b.support = Some(support::State::new(bots));
        let mut cfg = control::fixture();
        cfg.flame = None;
        cfg.thunder = None;
        cfg.bounty = None;
        cfg.echo = 6.;
        b.s.control = Some(cfg);
        b.control = Some(control::State::new(cfg));
        b.resolve_projectile_frame(p, 0, 10., 100.).unwrap();
        assert_eq!(b.projectile_damage, a.projectile_damage * 9.);
        assert_eq!(b.cl_damage, a.cl_damage * 9.);
        assert_eq!(b.smite_damage, a.smite_damage);
        assert_eq!(
            b.frame_metrics.unwrap().landed_hits,
            a.frame_metrics.unwrap().landed_hits
        );
        assert_eq!(b.control.as_ref().unwrap().metrics.echo_extra_weight, 8.);
        let mut ec = economy::fixture();
        ec.death.as_mut().unwrap().quantity = 1;
        ec.death.as_mut().unwrap().cd = 1;
        ec.death.as_mut().unwrap().pool = 0.;
        b.s.economy = Some(ec);
        b.economy = Some(economy::State::new(ec));
        for e in b.enemy.values_mut() {
            e.target.armor = 5;
        }
        b.resolve_death_wave(1).unwrap();
        assert!(b
            .enemy
            .values()
            .all(|e| e.reward.dw_tags == 3 && e.target.armor == 2));
        assert_eq!(b.control.unwrap().metrics.echo_dw_extra_tags, 6);
    }
    #[test]
    fn control_guardian_bounty_selects_nonbasic_and_pays_once_with_gt() {
        let mut s = economy_scenario();
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.spatial.as_mut().unwrap().basic_speed = 0.01;
        let mut ec = s.economy.unwrap();
        ec.death = None;
        ec.dw_bonus = 1.;
        ec.dw_cells = 1.;
        s.economy = Some(ec);
        let mut cfg = control::fixture();
        cfg.flame = None;
        cfg.thunder = None;
        cfg.bounty.as_mut().unwrap().pulse.first = 1;
        s.control = Some(cfg);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        let mut boss = b.enemy[&1].clone();
        boss.target.boss = true;
        boss.reward.base = 5.;
        b.enemy.insert(2, boss);
        b.spawned = 2;
        b.step(1).unwrap();
        assert_eq!(b.enemy[&1].control.bounty_marks, 0);
        assert_eq!(b.enemy[&2].control.bounty_marks, 1);
        b.kill_enemy(2, attribution::Source::Projectile).unwrap();
        assert_eq!(b.economy.as_ref().unwrap().metrics.kill_coins, 375.);
        assert!((b.control.as_ref().unwrap().metrics.bounty_coins - 125.).abs() < 1e-10);
        assert_eq!(b.control.as_ref().unwrap().metrics.bounty_kills, 1);
        assert!(b.accounting.unwrap().valid(b.killed));
    }
    fn workshop_scenario() -> Scenario {
        let mut s = economy_scenario();
        let ec = s.economy.as_mut().unwrap();
        ec.death = None;
        ec.dw_bonus = 1.;
        ec.dw_cells = 1.;
        ec.golden = None;
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        s.rules.projectile = 1.;
        s.spatial.as_mut().unwrap().basic_speed = 0.001;
        s.workshop = Some(workshop::fixture());
        s
    }
    fn upgrade_row(start: u32, cap: u32, free: bool, paid: bool, slope: f64) -> workshop::Row {
        workshop::Row {
            start,
            free_cap: cap,
            buy_cap: cap,
            free,
            paid,
            slope,
        }
    }
    fn workshop_damage_test_config(paid: bool) -> workshop::Config {
        let mut w = workshop::fixture();
        w.policy = if paid {
            workshop::Policy::Cheapest
        } else {
            workshop::Policy::None
        };
        w.wave = 0.;
        w.interest = 0.;
        w.kill_cash = false;
        w.rows[workshop::DAMAGE] = Some(upgrade_row(0, 1, false, true, 1. / 3.));
        w
    }
    #[test]
    fn workshop_damage_reaches_ordnance_without_scaling_black_hole() {
        let mut s = workshop_scenario();
        s.rules.projectile = 0.;
        s.rules.armor = 0;
        s.ordnance = Some(ordnance::fixture());
        s.spatial.as_mut().unwrap().hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 0.01,
        };
        let u = s.uw.as_mut().unwrap();
        u.bh_pulse = 2;
        u.bh_fraction = 0.001;
        s.workshop = Some(workshop_damage_test_config(false));
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let base = both(s, &t, c);
        s.workshop = Some(workshop_damage_test_config(true));
        let upgraded = both(s, &t, c);
        let (a, b) = (base.ordnance.unwrap(), upgraded.ordnance.unwrap());
        assert!(a.sm_hp > 0. && a.ps_hp > 0.);
        assert_eq!(b.sm_hits, a.sm_hits);
        assert_eq!(b.ps_pulses, a.ps_pulses);
        assert!(
            (b.sm_hp / a.sm_hp - 1.959).abs() < 1e-10,
            "SM baseline={} upgraded={}",
            a.sm_hp,
            b.sm_hp
        );
        assert!((b.ps_hp / a.ps_hp - 1.959).abs() < 1e-10);
        assert_eq!(upgraded.workshop.unwrap().paid_levels[workshop::DAMAGE], 1);
        let source = attribution::Source::BlackHole;
        let bh = base.accounting.unwrap().row(source).hp_removed;
        assert!(bh > 0.);
        assert_eq!(upgraded.accounting.unwrap().row(source).hp_removed, bh);
        assert!(upgraded.accounting.unwrap().valid(upgraded.killed));

        // An actual purchase with an explicitly neutral slope must not change hits.
        s.workshop.as_mut().unwrap().rows[workshop::DAMAGE]
            .as_mut()
            .unwrap()
            .slope = 0.;
        let neutral = both(s, &t, c);
        assert_eq!(neutral.workshop.unwrap().paid_levels[workshop::DAMAGE], 1);
        assert_eq!(neutral.ordnance.unwrap().sm_hp, a.sm_hp);
        assert_eq!(neutral.ordnance.unwrap().ps_hp, a.ps_hp);
    }
    #[test]
    fn workshop_damage_reaches_mines_after_armor_is_consumed() {
        let mut s = workshop_scenario();
        s.rules.projectile = 0.;
        s.rules.armor = 1;
        s.support = mines_scenario().support;
        s.support.as_mut().unwrap().mines.as_mut().unwrap().charge = 0.;
        s.workshop = Some(workshop_damage_test_config(false));
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let base = both(s, &t, c);
        s.workshop = Some(workshop_damage_test_config(true));
        let upgraded = both(s, &t, c);
        let (a, b) = (base.support.unwrap(), upgraded.support.unwrap());
        assert_eq!(a.ilm_hits, 3);
        assert_eq!(a.ilm_hp, 20.);
        assert_eq!(b.ilm_hits, a.ilm_hits);
        assert!(
            (b.ilm_hp - 39.18).abs() < 1e-10,
            "ILM upgraded={}",
            b.ilm_hp
        );
        assert_eq!(upgraded.workshop.unwrap().paid_levels[workshop::DAMAGE], 1);
        assert!(upgraded.accounting.unwrap().valid(upgraded.killed));
    }
    #[test]
    fn workshop_damage_scales_new_death_wave_contribution_not_existing_bank() {
        let mut s = workshop_scenario();
        s.rules.projectile = 0.;
        let mut d = economy::fixture().death.unwrap();
        d.cd = 5;
        d.quantity = 1;
        d.gap = 1;
        d.pool = 10.;
        d.kill_wall_factor = 0.;
        d.wall_radius = 0.01;
        d.wall_speed = 0.01;
        s.economy.as_mut().unwrap().death = Some(d);
        let mut w = workshop_damage_test_config(false);
        w.free = [1., 0., 0.];
        w.rows[workshop::DAMAGE].as_mut().unwrap().free = true;
        s.workshop = Some(w);
        let t = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 5 {
            let next = b.next();
            b.step(next).unwrap();
        }
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        while b.tick < 9 {
            let next = b.next();
            b.step(next).unwrap();
        }
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        while b.tick < 10 {
            let next = b.next();
            b.step(next).unwrap();
        }
        assert_eq!(
            b.workshop.as_ref().unwrap().metrics.free_levels[workshop::DAMAGE],
            1
        );
        assert!(
            (b.economy.as_ref().unwrap().wall.unwrap().pool - 29.59).abs() < 1e-10,
            "DW pool={}",
            b.economy.as_ref().unwrap().wall.unwrap().pool
        );
        assert_eq!(b.s.economy.unwrap().death.unwrap().pool, 10.);
        let outcome = both(s, &t, c);
        assert_eq!(outcome.killed, 0);
        assert!(outcome.economy.unwrap().valid());
    }
    #[test]
    fn workshop_paid_damage_changes_actual_projectile_damage() {
        let mut s = workshop_scenario();
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let baseline = both(s, &t, c);
        let w = s.workshop.as_mut().unwrap();
        w.policy = workshop::Policy::Cheapest;
        w.rows[workshop::DAMAGE] = Some(upgrade_row(0, 1, false, true, 1. / 3.));
        let a = both(s, &t, c);
        let m = a.workshop.unwrap();
        assert_eq!(m.paid_levels[workshop::DAMAGE], 1);
        assert_eq!(m.spent, 10.);
        assert_eq!(m.balance, 70.);
        assert!((a.projectile_damage / baseline.projectile_damage - 1.959).abs() < 1e-10);
        assert_eq!(a.spawned, baseline.spawned);
    }
    #[test]
    fn workshop_free_upgrades_change_health_regen_and_els_at_boundary() {
        let mut s = workshop_scenario();
        s.hskip = 0.5;
        s.askip = 0.5;
        let w = s.workshop.as_mut().unwrap();
        w.free = [1., 2., 2.];
        w.rows[workshop::DAMAGE] = Some(upgrade_row(0, 1, true, false, 1. / 3.));
        w.rows[workshop::HEALTH] = Some(upgrade_row(0, 1, true, false, 0.2));
        w.rows[workshop::REGEN] = Some(upgrade_row(0, 1, true, false, 10.));
        w.rows[workshop::EHLS] = Some(upgrade_row(0, 1, true, false, 1000.));
        w.rows[workshop::EALS] = Some(upgrade_row(0, 1, true, false, 1000.));
        let t = vec![
            Stat {
                hp: 1e9,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 10 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!((b.wave, b.hl, b.al), (2, 1, 1));
        assert_eq!(b.survival.max_hp, 2. * s.health);
        assert!((b.upgrade_scale(workshop::REGEN) - 1.395).abs() < 1e-7);
        assert!((b.upgrade_scale(workshop::DAMAGE) - 1.959).abs() < 1e-10);
        let a = both(s, &t, c);
        let m = a.workshop.unwrap();
        assert_eq!(m.logical_rolls, 2);
        assert_eq!(m.free_hits, [2, 4, 4]);
        assert_eq!(m.free_lost, [1, 2, 2]);
        assert_eq!(m.free_levels.iter().sum::<u32>(), 5);
        assert_eq!(a.profile_levels, Some((1, 1)));
    }
    #[test]
    fn workshop_attack_speed_upgrades_change_firing_credit() {
        let mut s = firing_scenario();
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        let mut ec = economy::fixture();
        ec.death = None;
        ec.dw_bonus = 1.;
        ec.dw_cells = 1.;
        ec.golden = None;
        s.economy = Some(ec);
        s.boss_every = 0;
        s.workshop = Some(workshop::fixture());
        let t = vec![
            Stat {
                hp: 1e12,
                damage: 1.
            };
            2
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let w = s.workshop.as_mut().unwrap();
        w.free = [1., 0., 0.];
        w.rows[workshop::SPEED] = Some(upgrade_row(0, 1, true, false, 1000.));
        let b = both(s, &t, c);
        assert_eq!(b.workshop.unwrap().free_levels[workshop::SPEED], 1);
        assert!(b.firing_clock.unwrap().due_main_shots > a.firing_clock.unwrap().due_main_shots);
        assert!(b.projectile_frames.unwrap().main_shots > a.projectile_frames.unwrap().main_shots);
    }
    #[test]
    fn workshop_cash_combo_and_bhd_apply_to_actual_kill_ledger() {
        let mut s = workshop_scenario();
        s.rules.projectile = 10000.;
        let ec = s.economy.as_mut().unwrap();
        ec.golden = Some(economy::Golden {
            cd: 4,
            duration: 4,
            bonus: 5.,
            combo_rate: 0.001,
        });
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.workshop.unwrap();
        assert_eq!(a.killed, 1);
        assert_eq!(m.kill_cash, 5.);
        assert_eq!(m.combo_cash, 4. * economy::combo_multiplier(0.001, 1));
        assert_eq!(m.balance, m.initial + m.kill_cash + m.combo_cash);
        s.economy.as_mut().unwrap().golden = None;
        let w = s.workshop.as_mut().unwrap();
        w.free = [2., 0., 0.];
        w.digestor = 0.1;
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            2
        ];
        let b = both(s, &t, c);
        assert_eq!(b.killed, 2);
        assert_eq!(b.economy.unwrap().kill_coins, 22.);
        assert_eq!(b.workshop.unwrap().free_lost, [2, 0, 0]);
    }
    #[test]
    fn workshop_terminal_card_skip_compounds_cash_and_free_rolls() {
        let mut s = workshop_scenario();
        s.rules.projectile = 10000.;
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 1.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let w = s.workshop.as_mut().unwrap();
        w.free = [1., 0., 0.];
        w.rows[workshop::DAMAGE] = Some(upgrade_row(0, 4, true, false, 0.));
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            4
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.workshop.unwrap();
        assert_eq!(a.killed, 1);
        assert_eq!(m.logical_rolls, 3);
        assert_eq!(m.free_levels[workshop::DAMAGE], 3);
        assert_eq!(m.wave_cash, 30.);
        assert!((m.skip_cash - 3.3).abs() < 1e-10);
        assert!(m.interest_cash > 0.);
        assert_eq!(a.progression.unwrap().card_skips, 3);
    }
    fn wall_scenario() -> Scenario {
        let mut s = space_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.accounting = true;
        s.wall = Some(wall::fixture());
        s
    }
    #[test]
    fn wall_intercepts_melee_break_without_tower_life_savers() {
        let mut s = wall_scenario();
        s.wall.as_mut().unwrap().health = 0.05;
        s.rules.dd = 1.;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        let mut c = combat();
        c[10] = 0.;
        let t = [Stat {
            hp: 1000.,
            damage: 60.,
        }];
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 7 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.tick, 7);
        assert!(!b.wall.as_ref().unwrap().standing());
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp_removed, 50.);
        assert_eq!(b.survival.hp, 1000.);
        assert_eq!(b.survival.shield_meter, 100);
        assert_eq!(b.death_defies, 0);
        while b.tick < 9 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.shield_saves, 1);
        assert_eq!(b.survival.shield_meter, 0);
        assert_eq!(b.wall.as_ref().unwrap().metrics.hits, 1);
        let a = both(s, &t, c);
        assert!(a.wall.unwrap().rebuilds > 0);
        assert!(a.wall.unwrap().valid(a.tick, a.killed));
    }
    #[test]
    fn wall_thorns_sharp_increment_and_shared_defense() {
        let mut s = wall_scenario();
        s.wave_ticks = 20;
        s.spawn_gap = 20;
        s.health = 1e6;
        s.rules.thorns = 0.5;
        let mut c = combat();
        c[10] = 0.;
        c[30] = 50.;
        let t = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let a = both(s, &t, c);
        let w = a.wall.unwrap();
        assert_eq!((w.hits, w.thorn_hits), (5, 5));
        assert!((w.thorn_hp - 510.).abs() < 1e-10);
        assert_eq!(w.hp_removed, 25.);
        assert_eq!(a.incoming, 0.);
        assert_eq!(
            a.accounting
                .unwrap()
                .row(attribution::Source::Thorns)
                .hp_removed,
            w.thorn_hp
        );
    }
    #[test]
    fn wall_vampire_drain_bypasses_pool_while_wall_regenerates() {
        let mut s = elite_scenario();
        s.wave_ticks = 12;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.regen = 1.;
        let mut w = wall::fixture();
        w.regen = 1.;
        s.wall = Some(w);
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t0\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(
            s,
            &[Stat {
                hp: 1000.,
                damage: 1.,
            }],
            c,
            &p,
        );
        assert!(a.incoming > 0.);
        assert_eq!(a.wall.unwrap().hits, 0);
        assert_eq!(a.wall.unwrap().hp, 512.);
        assert_eq!(a.wall.unwrap().healed, 12.);
        assert!(a.roster.unwrap().vampire_pulses > 0);
    }
    #[test]
    fn wall_rebuild_wakes_with_no_enemies_and_waits_for_wave_gate() {
        let mut s = wall_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.wall.as_mut().unwrap().tournament = true;
        s.wall.as_mut().unwrap().rebuild = 3;
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1.
            };
            4
        ];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        b.wall
            .as_mut()
            .unwrap()
            .receive(s.wall.unwrap(), 0, 1, 1000., 0.)
            .unwrap();
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        b.next_motion = NEVER;
        assert_eq!(b.next(), 3);
        b.step(3).unwrap();
        assert!(!b.wall.as_ref().unwrap().standing());
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp, 495.);
        while b.tick < 20 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.wave, 3);
        assert!(b.wall.as_ref().unwrap().standing());
        assert_eq!(b.wall.as_ref().unwrap().metrics.rebuilds, 1);
    }
    #[test]
    fn wall_health_upgrades_and_wormhole_regen_compose() {
        let mut s = workshop_scenario();
        let mut w = wall::fixture();
        w.wormhole = 0.5;
        s.wall = Some(w);
        s.rules.max_recovery = 3.;
        s.regen = 10.;
        let cfg = s.workshop.as_mut().unwrap();
        cfg.free = [0., 1., 0.];
        cfg.rows[workshop::HEALTH] = Some(upgrade_row(0, 1, true, false, 0.2));
        let t = vec![
            Stat {
                hp: 1e9,
                damage: 1.
            };
            2
        ];
        let mut b = Battle::new(s, &t, combat()).unwrap();
        b.step(0).unwrap();
        while b.tick < 10 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.survival.max_hp, s.health * 2.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.max_hp, s.health);
        assert!(b.wall.as_ref().unwrap().metrics.hp > s.health);
        let mut tower = Survival::new(100., s.rules);
        tower
            .advance_with_cap(100, 10., s.rules, w.tower_regen_cap(100., 3.))
            .unwrap();
        assert_eq!(tower.hp, 200.);
    }
    #[test]
    fn wall_second_wind_rebuild_is_triggered_only_on_tower_hit() {
        let mut s = wall_scenario();
        s.health = 100.;
        s.wall.as_mut().unwrap().health = 0.1;
        s.wall.as_mut().unwrap().rebuild = 100;
        s.rules.second_wind_ticks = 5;
        let mut c = combat();
        c[10] = 0.;
        let t = [Stat {
            hp: 1000.,
            damage: 200.,
        }];
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 9 {
            let t = b.next();
            b.step(t).unwrap();
        }
        assert_eq!(b.second_winds, 1);
        assert_eq!(b.survival.hp, 50.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.second_wind_rebuilds, 1);
        assert!(b.wall.as_ref().unwrap().standing());
        assert!(b.wall.as_ref().unwrap().immune(9));
    }
    fn fleet_scenario() -> Scenario {
        let mut s = space_scenario();
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.accounting = true;
        s.health = 1e6;
        s.fleet = Some(fleet::fixture());
        s
    }
    fn fleet_plan(s: Scenario, waves: usize, rows: &str) -> roster::Plan {
        roster::Plan::parse(&format!("fleet-roster-v1\ntick\tkind\thp_multiplier\tattack_multiplier\tspeed_per_tick\tmass\tstop_radius\tfirst_attack_delay\tattack_interval\tshield_radius\tshield_damage_multiplier\tshield_thorns_multiplier\n{rows}\n"),s.spatial.unwrap(),s.wave_ticks*waves as u64).unwrap()
    }
    #[test]
    fn fleet_overcharge_bolts_use_wave_one_and_parting_uses_next_damage() {
        let mut s = fleet_scenario();
        s.wave_ticks = 20;
        let t = [
            Stat {
                hp: 1000.,
                damage: 100.,
            },
            Stat {
                hp: 1000.,
                damage: 900.,
            },
        ];
        let p = fleet_plan(s, 2, "20\tOvercharge\t20\t1\t2\t100\t6\t1\t3\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        while b.tick < 26 || b.wave == 0 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.enemy[&1].fleet.bolts, 2);
        assert!((b.incoming - 240.).abs() < 1e-10);
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert!(!b.flush_parting(b.tick, s.rules).unwrap());
        let m = b.fleet.as_ref().unwrap().metrics;
        assert_eq!(
            (m.overcharge_bolts, m.parting_bolts, m.parting_pending),
            (2, 1, 0)
        );
        assert!((m.bolt_raw - 436.).abs() < 1e-9);
        assert!((b.incoming - 436.).abs() < 1e-9);
        assert!(m.valid());
        let a = typed_both(s, &t, c, &p);
        assert_eq!(a.fleet.unwrap().overcharge_bolts, 6);
    }
    #[test]
    fn fleet_parting_before_contact_is_absent_and_after_contact_hits_wall() {
        let mut s = fleet_scenario();
        s.wall = Some(wall::fixture());
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t10\t3\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut a = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        a.step(0).unwrap();
        a.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert_eq!(a.fleet.as_ref().unwrap().metrics.parting_queued, 0);
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        b.step(1).unwrap();
        b.step(2).unwrap();
        assert!(b.enemy[&1].fleet.reached);
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert!(!b.flush_parting(2, s.rules).unwrap());
        assert_eq!(b.fleet.as_ref().unwrap().metrics.bolt_wall_hp, 100.);
        assert_eq!(b.incoming, 0.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.hits, 1);
    }
    #[test]
    fn fleet_saboteur_drains_cl_restores_on_death_and_wall_blocks() {
        let s = fleet_scenario();
        let p=fleet_plan(s,1,"0\tSaboteur\t20\t1\t2\t100\t1\t0\t2\t0\t1\t1\n0\tBasic\t10\t1\t0.01\t1\t1\t0\t20\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        while b.tick < 9 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.fleet_cl_factor(), 0.);
        assert_eq!(b.incoming, 0.);
        b.cast_chain(1, None, 100., 1.).unwrap();
        assert_eq!(b.cl_procs, 0);
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert_eq!(b.fleet_cl_factor(), 1.);
        let m = b.fleet.as_ref().unwrap().metrics;
        assert_eq!(
            (
                m.cl_levels_drained,
                m.cl_levels_restored,
                m.active_cl_drains,
                m.cl_disabled_casts
            ),
            (3, 3, 0, 1)
        );
        assert!(m.valid());
        let mut w = s;
        w.wall = Some(wall::fixture());
        let a = typed_both(w, &t, c, &p);
        let m = a.fleet.unwrap();
        assert!(m.saboteur_wall_hits > 0);
        assert_eq!(m.cl_levels_drained, 0);
        assert_eq!(a.incoming, 0.);
    }
    #[test]
    fn fleet_commander_buffs_only_ordinary_enemies_and_never_attacks() {
        let s = fleet_scenario();
        let p=fleet_plan(s,1,"0\tCommander\t20\t1\t2\t100\t6\t0\t2\t0\t1\t1\n0\tTank\t5\t1\t0.01\t5\t1\t0\t20\t0\t1\t1\n0\tBoss\t20\t1\t0.01\t100\t1\t0\t20\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 10.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        while b.tick < 4 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.enemy[&2].fleet.stacks, 2);
        assert_eq!(b.enemy[&2].target.hp, 6500.);
        assert_eq!(b.enemy[&2].motion(s.spatial.unwrap()).mass, 6.5);
        assert_eq!(b.enemy[&1].fleet.stacks, 0);
        assert_eq!(b.enemy[&3].target.hp, 20000.);
        assert_eq!(b.enemy_attacks, 0);
        assert_eq!(b.incoming, 0.);
        let a = typed_both(s, &t, c, &p);
        assert_eq!(a.fleet.unwrap().commander_pulses, 14);
    }
    #[test]
    fn fleet_thorns_use_current_hp_and_ignore_profile_resistance() {
        let mut s = fleet_scenario();
        s.rules.thorns = 1.;
        let p = fleet_plan(s, 1, "0\tSaboteur\t20\t1\t2\t100\t1\t0\t2\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        while b.tick < 7 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.enemy_attacks, 2);
        assert!((b.enemy[&1].target.hp - 20000. * 0.85 * 0.85).abs() < 1e-9);
        assert!((b.thorns_damage - 5550.).abs() < 1e-9);
    }
    #[test]
    fn fleet_opt_in_and_unresolved_progression_reject() {
        let mut s = fleet_scenario();
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t0\t2\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        s.fleet = None;
        assert!(Battle::new(s, &t, combat())
            .unwrap()
            .with_roster(Some(&p))
            .is_err());
        s.fleet = Some(fleet::fixture());
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 0.1,
            double: 0.,
            spawn_ticks: 20,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        assert!(Battle::new(s, &t, combat())
            .unwrap()
            .with_roster(Some(&p))
            .is_err());
    }
    #[test]
    fn fleet_lethal_parting_ends_run_after_actual_projectile_kill() {
        let mut s = fleet_scenario();
        s.health = 50.;
        s.rules.projectile = 1e6;
        s.shot_gap = 3;
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t10\t3\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &t, c, &p);
        assert_eq!((a.end, a.tick, a.killed), (End::Dead, 3, 1));
        let m = a.fleet.unwrap();
        assert_eq!(
            (
                m.overcharge_bolts,
                m.parting_queued,
                m.parting_bolts,
                m.parting_pending
            ),
            (0, 1, 1, 0)
        );
        assert_eq!(m.bolt_tower_hp, 50.);
        assert_eq!(a.hp, 0.);
    }
    #[test]
    fn fleet_overcharge_bolt_lethal_uses_first_wave_damage() {
        let mut s = fleet_scenario();
        s.health = 200.;
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t1\t3\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &t, c, &p);
        assert_eq!((a.end, a.tick, a.hp), (End::Dead, 6, 0.));
        assert_eq!(a.fleet.unwrap().overcharge_bolts, 2);
        assert_eq!(a.incoming, 200.);
    }
    #[test]
    fn fleet_immune_to_bh_and_orbs() {
        let mut s = fleet_scenario();
        let g = s.spatial.as_mut().unwrap();
        g.hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 1.,
        };
        g.rings[0] = spatial::Ring {
            count: 8,
            radius: 6.,
            radians_per_tick: 0.,
        };
        g.orb_collision_radius = 20.;
        let mut u = uw::fixture();
        u.bh_pulse = 1;
        u.bh_fraction = 0.5;
        s.uw = Some(u);
        let p = fleet_plan(s, 1, "0\tCommander\t20\t1\t2\t100\t6\t0\t20\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &t, c, &p);
        assert_eq!(a.killed, 0);
        assert_eq!(a.remaining, 1);
        assert_eq!(a.spatial.unwrap().orb_hits, 0);
        assert_eq!(a.uw.unwrap().bh_hits, 0);
        assert_eq!(a.uw.unwrap().bh_hp, 0.);
    }
    #[test]
    fn dome_skip_bonus_on_terminal_card_skip_and_not_sprint() {
        let mut s = clock_scenario();
        s.rules.dome_cd = 5;
        s.rules.dome_block = 0.5;
        s.rules.dome_amp = 0.1;
        s.rules.projectile = 0.;
        s.health = 1e9;
        s.dome_skip_bonus = true;
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 1.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1.
            };
            4
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        assert_eq!(a.progression.unwrap().card_skips, 3);
        assert_eq!(a.dome_skip_bonus.unwrap()[1], 3);
        let mut s = s;
        s.progression.as_mut().unwrap().skip = 0.;
        s.progression.as_mut().unwrap().sprint_until = 10;
        let a = both(s, &t, c);
        assert_eq!(a.progression.unwrap().sprint_skips, 3);
        assert_eq!(a.dome_skip_bonus.unwrap()[1], 0);
    }
    #[test]
    fn dome_skip_bonus_requires_explicit_supported_context() {
        let mut s = scenario();
        s.dome_skip_bonus = true;
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        assert!(Battle::new(s, &t, combat()).is_err());
        s.rules.dome_cd = 10;
        assert!(Battle::new(s, &t, combat()).is_err());
    }
    #[test]
    fn selected_strike_scales_frozen_projectile_and_missile_before_and_after_refresh() {
        let table = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        p.multi_chance = 0.;
        p.bounce_chance = 0.;
        p.crit_chance = 0.;
        p.super_chance = 0.;
        let mut c = combat();
        c[10] = 0.;
        let mut b = frame_fixture(p, &table, c, &[1., 2., 3.]);
        b.s.spatial.as_mut().unwrap().knockback_chance = 0.;
        let u = unique::Config {
            strike_ticks: 5,
            ..unique::Config::default()
        };
        b.s.unique = Some(u);
        b.unique = Some(unique::State::new(0, false));
        let mut cfg = ordnance::fixture();
        cfg.crit_chance = 0.;
        b.s.ordnance = Some(cfg);
        b.ordnance = Some(ordnance::State::new(cfg, b.s.seed));
        let sample = |b: &mut Battle<'_>, tick| {
            b.tick = tick;
            let start = b.enemy[&1].target.hp;
            b.resolve_projectile_frame(p, tick, 10. * b.tower_damage_scale(), 0.)
                .unwrap();
            let middle = b.enemy[&1].target.hp;
            b.ordnance_hit(1, 20., attribution::Source::SmartMissiles)
                .unwrap();
            (start - middle, middle - b.enemy[&1].target.hp)
        };
        let kill_boss = |b: &mut Battle<'_>, tick, id| {
            b.tick = tick;
            let victim = b.enemy.get_mut(&id).unwrap();
            victim.target.boss = true;
            victim.target.hp = 0.;
            b.kill_enemy(id, attribution::Source::SmartMissiles)
                .unwrap();
        };
        assert_eq!(sample(&mut b, 0), (10., 20.));
        kill_boss(&mut b, 1, 2);
        assert_eq!(sample(&mut b, 2), (50., 100.));
        kill_boss(&mut b, 4, 3);
        assert_eq!(sample(&mut b, 6), (50., 100.)); // Original expiry overridden.
        assert_eq!(sample(&mut b, 8), (50., 100.));
        assert_eq!(sample(&mut b, 9), (10., 20.)); // Exact refreshed boundary.
        let stats = b.unique.unwrap().metrics;
        assert_eq!((stats.strike_triggers, stats.strike_refreshes), (2, 1));
    }
    #[test]
    fn selected_strike_actual_boss_kill_boosts_subsequent_shots_only() {
        let mut s = space_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 10.;
        s.health = 1e9;
        s.rules.thorns = 0.;
        s.accounting = true;
        s.spatial.as_mut().unwrap().range = 10.;
        s.unique = Some(unique::Config {
            strike_ticks: 5,
            ..unique::Config::default()
        });
        let p=typed_plan(s,1,"0\tBoss\t0.05\t1\t0.01\t100\t1\t0\t20\t0\t1\t1\n1\tBasic\t1000\t1\t0.01\t1\t1\t0\t20\t0\t1\t1");
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        assert_eq!(b.killed, 1);
        assert_eq!(b.projectile_damage, 5.);
        assert_eq!(b.strike_factor(), 5.);
        while b.tick < 5 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.projectile_damage, 215.);
        assert_eq!(b.strike_factor(), 1.);
        let a = typed_both(s, &t, c, &p);
        let m = a.unique.unwrap();
        assert_eq!((m.strike_triggers, m.strike_active_ticks), (1, 5));
    }
    #[test]
    fn selected_collapse_extra_hole_and_damage_reduction_on_boss_and_wall() {
        let mut s = economy_scenario();
        s.economy = None;
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.health = 1e9;
        s.rules.melee_growth = false;
        let g = s.spatial.as_mut().unwrap();
        g.hole = spatial::Hole {
            count: 2,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 1.,
        };
        let u = s.uw.as_mut().unwrap();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        u.consume = 0.;
        let p = typed_plan(s, 1, "0\tBoss\t20\t1\t2\t100\t1\t0\t3\t0\t1\t1");
        let t = [Stat {
            hp: 10000.,
            damage: 100.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &t, c, &p);
        s.unique = Some(unique::Config {
            collapse: true,
            reduction: 0.9,
            ..unique::Config::default()
        });
        let b = typed_both(s, &t, c, &p);
        let m = b.unique.unwrap();
        assert_eq!(m.collapse_holes, 3);
        assert_eq!(a.enemy_attacks, b.enemy_attacks);
        assert!(a.incoming > 0.);
        assert!((a.incoming * 0.1 - b.incoming).abs() < 1e-9);
        s.wall = Some(wall::fixture());
        let w = typed_both(s, &t, c, &p);
        assert_eq!(w.incoming, 0.);
        assert!(w.wall.unwrap().hp_removed > 0.);
        assert_eq!(w.unique.unwrap().collapse_hits, w.wall.unwrap().hits);
        s.spatial.as_mut().unwrap().hole.count = 3;
        assert!(Battle::new(s, &t, c).is_err());
    }
    #[test]
    fn selected_penalty_actual_spawn_mark_ignores_projectile_armor_and_accounts() {
        let mut s = scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.shot_gap = 1;
        s.rules.projectile = 1.;
        s.rules.armor = 10;
        s.accounting = true;
        s.unique = Some(unique::Config {
            penalty_chance: 1.,
            ..unique::Config::default()
        });
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1.
            };
            3
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        let m = a.unique.unwrap();
        assert_eq!(
            (
                a.spawned,
                a.killed,
                m.penalty_marked,
                m.penalty_triggered,
                m.penalty_live
            ),
            (3, 3, 3, 3, 0)
        );
        assert_eq!(a.projectile_damage, 3000.);
        assert!(a.accounting.unwrap().valid(a.killed));
    }
    #[test]
    fn selected_penalty_death_wave_does_not_consume_pool() {
        let mut s = economy_scenario();
        s.rules.projectile = 0.;
        s.wave_ticks = 20;
        s.spawn_gap = 20;
        s.spatial.as_mut().unwrap().basic_speed = 0.001;
        let d = s.economy.as_mut().unwrap().death.as_mut().unwrap();
        d.cd = 4;
        d.quantity = 1;
        d.pool = 10.;
        d.wall_radius = 20.;
        d.wall_speed = 20.;
        s.unique = Some(unique::Config {
            penalty_chance: 1.,
            ..unique::Config::default()
        });
        let t = [Stat {
            hp: 10000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        while b.tick < 5 {
            let n = b.next();
            b.step(n).unwrap();
        }
        assert_eq!(b.killed, 1);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        assert_eq!(b.unique.unwrap().metrics.penalty_triggered, 1);
    }
    #[test]
    fn selected_funding_samples_real_workshop_balance_and_scales_combat() {
        let mut s = workshop_scenario();
        let w = s.workshop.as_mut().unwrap();
        w.initial = 999.;
        w.kill_cash = false;
        w.wave = 0.;
        w.interest = 0.;
        s.health = 1e9;
        let t = vec![
            Stat {
                hp: 1e12,
                damage: 1.
            };
            2
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        s.unique = Some(unique::Config {
            funding_ticks: 5,
            funding_rate: 0.5,
            funding_policy: Some(unique::FundingPolicy::AdditiveLog),
            ..unique::Config::default()
        });
        let b = both(s, &t, c);
        let m = b.unique.unwrap();
        assert_eq!(m.funding_samples, 4);
        assert!((m.funding_factor - 2.5).abs() < 1e-12);
        assert!((b.projectile_damage / a.projectile_damage - 2.5).abs() < 1e-12);
    }
    #[test]
    fn remaining_gilded_extends_only_coins_without_dw_growth_or_bot_bot() {
        let mut s = economy_scenario();
        s.rules.projectile = 0.;
        s.health = 1e9;
        s.rules.thorns = 0.;
        s.wave_ticks = 30;
        s.spawn_gap = 30;
        s.economy.as_mut().unwrap().golden = None;
        let g = s.spatial.as_mut().unwrap();
        g.hole = spatial::Hole {
            count: 1,
            cooldown: 10,
            duration: 10,
            center_radius: 6.,
            radius: 0.01,
            pull_per_tick: 1.,
        };
        let mut bots = support::fixture();
        bots.mines = None;
        bots.amplify = None;
        bots.golden.as_mut().unwrap().radius = 0.01;
        s.support = Some(bots);
        let cfg = extra::Config {
            gs: 0.4,
            gs_orb: true,
            ..extra::Config::default()
        };
        s.extra = Some(cfg);
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        // Find a deterministic seed with a proc, not a fitted game RNG.
        let mut chosen = None;
        for seed in 0..100 {
            let mut u = extra::State::new(cfg, seed);
            if u.gilded(cfg) {
                chosen = Some(seed);
                break;
            }
        }
        s.seed = chosen.unwrap();
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 2., y: 0. };
        b.enemy.get_mut(&1).unwrap().bh_tagged = false;
        b.enemy.get_mut(&1).unwrap().reward.cells = 5.;
        // First effect pulse is still pending in this explicit sampled state.
        let d = s.economy.unwrap().death.unwrap();
        assert!(b.economy.as_mut().unwrap().prepare_dw(d, 4).unwrap());
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        let m = b.extra.as_ref().unwrap().metrics;
        let e = b.economy.as_ref().unwrap().metrics;
        assert_eq!(m.gs_procs, 1);
        assert_eq!(m.gs_extended, 1);
        assert_eq!(e.kill_coins, 240.);
        assert!((m.gs_marginal - 230.).abs() < 1e-10);
        assert_eq!(e.kill_cells, 5.);
        assert_eq!(e.dw_health, 1.);
        assert_eq!(e.dw_tagged_kills, 0);
    }
    #[test]
    fn remaining_guardian_attack_uses_lost_hp_and_half_boss() {
        let mut s = space_scenario();
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.accounting = true;
        s.health = 1e9;
        s.extra = Some(extra::Config {
            attack: Some(extra::Attack {
                pulse: control::Pulse {
                    cd: 10,
                    first: 1,
                    orbit: 0.,
                    radius: 20.,
                    turn: 0.,
                    phase: 0.,
                },
                fraction: 0.2,
                targets: 2,
            }),
            ..extra::Config::default()
        });
        let t = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let p=typed_plan(s,1,"0\tBasic\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tBoss\t1\t1\t0.01\t100\t1\t0\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().target.hp = 500.;
        b.enemy.get_mut(&2).unwrap().target.hp = 500.;
        b.step(1).unwrap();
        assert_eq!(b.enemy[&1].target.hp, 400.);
        assert_eq!(b.enemy[&2].target.hp, 450.);
        let m = b.extra.as_ref().unwrap().metrics;
        assert_eq!((m.attack_hits, m.attack_hp), (2, 150.));
        assert_eq!(
            b.accounting
                .unwrap()
                .row(attribution::Source::GuardianAttack)
                .hp_removed,
            150.
        );
    }
    #[test]
    fn remaining_scout_increases_damage_distance_not_actual_range() {
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let mut p = projectiles::fixture();
        p.shots = 1;
        p.multi_chance = 0.;
        p.bounce_chance = 0.;
        p.crit_chance = 0.;
        let mut c = combat();
        c[10] = 0.;
        let mut a = frame_fixture(p, &t, c, &[2.]);
        a.s.spatial.as_mut().unwrap().damage_per_distance2 = 0.5;
        let mut b = frame_fixture(p, &t, c, &[2.]);
        b.s.spatial.as_mut().unwrap().damage_per_distance2 = 0.5;
        let cfg = extra::Config {
            scout: Some(extra::Window {
                cd: 10,
                duration: 10,
                first: 0,
                factor: 6.,
            }),
            ..extra::Config::default()
        };
        b.s.extra = Some(cfg);
        b.extra = Some(extra::State::new(cfg, 1));
        let old = b.s.spatial.unwrap().range;
        let point = b.enemy[&1].body.unwrap().point;
        a.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
        b.resolve_projectile_frame(p, 0, 10., 0.).unwrap();
        assert_eq!(a.projectile_damage, 30.);
        assert_eq!(b.projectile_damage, 130.);
        assert_eq!(b.s.spatial.unwrap().range, old);
        assert_eq!(b.enemy[&1].body.unwrap().point.x, point.x);
        assert_eq!(b.enemy[&1].body.unwrap().point.y, point.y);
    }
    #[test]
    fn remaining_summon_uses_bound_templates_and_cash_factor() {
        let mut s = workshop_scenario();
        s.wave_ticks = 20;
        s.spawn_gap = 20;
        s.rules.projectile = 1e6;
        s.health = 1e9;
        s.extra = Some(extra::Config {
            summon: Some(extra::Summon {
                window: extra::Window {
                    cd: 10,
                    duration: 4,
                    first: 0,
                    factor: 2.,
                },
                gap: 2,
            }),
            ..extra::Config::default()
        });
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let p=typed_plan(s,1,"0\tBasic\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tFast\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tTank\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tRanged\t1\t1\t0.01\t1\t6\t0\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        assert!(Battle::new(s, &t, c).unwrap().with_roster(None).is_err());
        let a = typed_both(s, &t, c, &p);
        let m = a.extra.unwrap();
        assert_eq!(
            (
                m.summon_attempts,
                m.summon_accepted,
                m.summon_dropped,
                m.summon_ticks
            ),
            (4, 4, 0, 8)
        );
        assert_eq!(a.spawned, 8);
        assert_eq!(a.killed, 8);
        assert!(a.workshop.unwrap().kill_cash >= 16.);
    }
    #[test]
    fn remaining_tactical_prefers_stack_and_retargets_surviving_flight() {
        let mut s = economy_scenario();
        s.economy = None;
        s.rules.projectile = 0.;
        s.health = 1e9;
        s.rules.thorns = 0.;
        let mut ord = ordnance::fixture();
        ord.swamp = None;
        let sm = ord.missiles.as_mut().unwrap();
        sm.cd = 100;
        sm.lifetime = 100;
        sm.speed = 2.;
        sm.blast = 0.;
        sm.damage = 1.;
        sm.amplifier = 3.;
        s.ordnance = Some(ord);
        s.extra = Some(extra::Config {
            tactical: Some(extra::Tactical {
                cd: 100,
                first: 1,
                radius_extra: 0.,
                amp_extra: 3.,
            }),
            ..extra::Config::default()
        });
        let t = [Stat {
            hp: 1e9,
            damage: 1.,
        }];
        let p=typed_plan(s,1,"0\tBasic\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tBasic\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 1., y: 0. };
        b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 5., y: 0. };
        b.enemy.get_mut(&2).unwrap().missile_hits = 3;
        b.resolve_extra(1, s.rules).unwrap();
        let cfg = b.s.ordnance.unwrap().missiles.unwrap();
        assert_eq!(cfg.amplifier, 6.);
        assert_eq!(b.extra.as_ref().unwrap().metrics.tactical_launched, 1);
        // Launch a slower regular missile ahead of the homing phase, with an
        // explicit non-intercepting path, so it remains available to redirect.
        let mut regular = ordnance::Missile::new(1, cfg, &mut Rng(1));
        regular.position = spatial::Point { x: 0., y: 10. };
        regular.lock(1);
        let o = b.ordnance.as_mut().unwrap();
        o.flight.push(regular);
        o.metrics.sm_scheduled += 1;
        o.metrics.sm_launched += 1;
        b.missile_effects(2, cfg).unwrap();
        let m = b.extra.as_ref().unwrap().metrics;
        assert_eq!(m.tactical_impacts, 1);
        assert_eq!(m.tactical_retargets, 1);
        assert_eq!(b.enemy[&2].missile_hits, 4);
        assert_eq!(b.enemy[&1].missile_hits, 0);
        assert!(b.ordnance.as_ref().unwrap().snapshot().valid());
    }
    #[test]
    fn clock_hypothetical_tournament_stop_on_first_second_wind() {
        let mut s = clock_scenario();
        s.health = 100.;
        s.capacity = 512;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.dd = 0.;
        s.rules.second_wind_ticks = 10000;
        s.spawn_gap = 100;
        s.contact_delay = 2;
        let p = s.progression.as_mut().unwrap();
        p.sprint_until = 4500;
        p.sprint_stop_on_save = true;
        let t = vec![
            Stat {
                hp: 1000.,
                damage: 1000.
            };
            26
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &t, c);
        assert_eq!(a.second_winds, 1);
        assert_eq!(a.clock_policy.unwrap().2, Some(1));
        let m = a.progression.unwrap();
        assert_eq!(m.sprint_played, 1);
        assert_eq!(m.played, 26);
        assert_eq!(m.sprint_skips, 0);
        assert_eq!(a.end, End::Horizon);
        s.progression.as_mut().unwrap().sprint_stop_on_save = false;
        let b = both(s, &t, c);
        assert_eq!(b.progression.unwrap().played, 3);
        assert_eq!(b.progression.unwrap().sprint_skips, 23);
        assert!(b.clock_policy.is_none());
    }
    #[test]
    fn source_rend_and_mine_workshop_levels_recalculate_after_batch() {
        let mut s = workshop_scenario();
        s.health = 1e9;
        s.rules.projectile = 1e6;
        s.els_source_f32_tier = 16;
        let mut fx = effects::fixture();
        fx.rend_chance = 0.;
        fx.rend_step = 0.;
        fx.rend_max = 8.;
        s.effects = Some(fx);
        s.projectile_frames = Some(projectiles::fixture());
        let w = s.workshop.as_mut().unwrap();
        w.free = [2., 1., 0.];
        w.rows[workshop::REND_CHANCE] = Some(upgrade_row(297, 299, true, false, 1.));
        w.rows[workshop::REND_INCREMENT] = Some(upgrade_row(297, 299, true, false, 1.));
        w.rows[workshop::LAND_MINE_DAMAGE] = Some(upgrade_row(198, 200, true, false, 1.));
        let mut pool = [[None; 20]; 3];
        pool[0][15] = Some(workshop::REND_CHANCE);
        pool[0][16] = Some(workshop::REND_INCREMENT);
        pool[1][13] = Some(workshop::LAND_MINE_DAMAGE);
        w.source_pool = Some(pool);
        let rt = early_stats::RendTerms {
            enhancement: 1.89,
            module_chance_pct: 0.,
            module_increment: 0.,
            vault_chance_fraction: 0.,
            vault_increment_fraction: 0.,
            relic_increment_multiplier: 1.,
            attack_disabled: false,
        };
        let mt = early_stats::MineTerms {
            research_add: 0.,
            module_add: 0.,
            enhancement: 1.,
            perk_multiplier: 1.,
            defense_disabled: false,
        };
        w.source_rend = Some(rt);
        w.source_mine = Some(mt);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }; 4];
        let mut c = combat();
        c[10] = 0.;
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for i in 1..=4 {
            text.push_str(&format!("{i}\t0.4\t0.5\t0\t0\t1\t10\t0\n"));
        }
        let p = profile::Profile::parse(&text, 4).unwrap();
        let mut b = Battle::with_profile(s, &t, c, Some(&p)).unwrap();
        b.logical_wave_batch(1, 1, false, true).unwrap();
        assert_eq!(
            b.workshop
                .as_ref()
                .unwrap()
                .source_stats()
                .unwrap()
                .unwrap()
                .rend,
            Some(rt.calculate(297, 297).unwrap())
        );
        b.logical_wave_batch(2, 4, true, true).unwrap();
        let st = b
            .workshop
            .as_ref()
            .unwrap()
            .source_stats()
            .unwrap()
            .unwrap();
        assert_eq!(st.rend, Some(rt.calculate(299, 299).unwrap()));
        assert_eq!(st.mine, Some(2100.));
        let mut bad = s;
        bad.workshop.as_mut().unwrap().rows[workshop::REND_CHANCE]
            .as_mut()
            .unwrap()
            .paid = true;
        assert!(bad.validate().is_err());
    }
    fn paired_els_scenario() -> (Scenario, profile::Profile, Vec<Stat>) {
        let mut s = workshop_scenario();
        s.hskip = 0.;
        s.askip = 0.;
        s.els_source_f32_tier = 16;
        let w = s.workshop.as_mut().unwrap();
        w.free = [0., 0., 1.];
        w.rows[workshop::EHLS] = Some(upgrade_row(0, 2, true, false, 0.));
        w.rows[workshop::EALS] = Some(upgrade_row(1, 1, true, false, 0.));
        let mut pool = [[None; 20]; 3];
        pool[2][11] = Some(workshop::EALS);
        pool[2][12] = Some(workshop::EHLS);
        w.source_pool = Some(pool);
        w.source_els = Some([
            els::SourceRate::terms("0,0,0,0,1000,0,1,0,false").unwrap(),
            els::SourceRate::terms("0,0,0,0,1000,0,1,0,true").unwrap(),
        ]);
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for i in 1..=12 {
            text.push_str(&format!("{i}\t0\t0\t0\t0\t1\t10\t0\n"));
        }
        (
            s,
            profile::Profile::parse(&text, 12).unwrap(),
            vec![
                Stat {
                    hp: 100.,
                    damage: 1.
                };
                12
            ],
        )
    }
    #[test]
    fn paired_workshop_els_uses_current_levels_only_at_next_landing() {
        let (s, p, t) = paired_els_scenario();
        let mut b = Battle::with_profile(s, &t, combat(), Some(&p)).unwrap();
        b.logical_wave_batch(1, 1, false, true).unwrap();
        assert_eq!((b.hl, b.al), (1, 1));
        b.logical_wave_batch(2, 3, true, true).unwrap();
        assert_eq!((b.hl, b.al), (2, 3));
        assert_eq!(
            b.workshop.as_ref().unwrap().metrics.levels[workshop::EHLS],
            2
        );
        b.logical_wave_batch(4, 6, true, true).unwrap();
        assert_eq!((b.hl, b.al), (2, 6));
        assert_eq!(b.workshop.as_ref().unwrap().metrics.logical_rolls, 5);
    }
    #[test]
    fn paired_workshop_els_rejects_multiple_owners_even_on_skipped_rows() {
        let (s, _, t) = paired_els_scenario();
        let mut bad = s;
        bad.askip = 0.1;
        assert!(bad.validate().is_err());
        let mut bad = s;
        bad.workshop.as_mut().unwrap().rows[workshop::EALS]
            .as_mut()
            .unwrap()
            .slope = 1.;
        assert!(bad.validate().is_err());
        let mut bad = s;
        bad.workshop.as_mut().unwrap().source_pool = None;
        assert!(bad.validate().is_err());
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for i in 1..=12 {
            let h = if i == 3 { 0.1 } else { 0. };
            text.push_str(&format!("{i}\t{h}\t0\t0\t0\t1\t10\t0\n"));
        }
        let p = profile::Profile::parse(&text, 12).unwrap();
        assert!(Battle::with_profile(s, &t, combat(), Some(&p))
            .err()
            .unwrap()
            .contains("nonzero profile"));
    }
    #[test]
    fn fixed_wave_projection_marks_skipped_endpoints_and_rejects_cash_or_saves() {
        let (mut s, p, t) = paired_els_scenario();
        s.progression = clock_scenario().progression;
        let mut job = PreparedBattle {
            scenario: s,
            table: t,
            combat: combat(),
            profile: Some(p),
            roster: None,
        };
        let skipped = workshop_probe::probe(&job, 17, 5).unwrap();
        assert!(skipped.contains("\"landed\":false") && skipped.contains("\"workshop\":null"));
        let landed = workshop_probe::probe(&job, 17, 10).unwrap();
        assert!(landed.contains("\"landed\":true") && landed.contains("\"logical_rolls\":9"));
        assert!(workshop_probe::probe(&job, 17, 13).is_err());
        job.scenario.workshop.as_mut().unwrap().policy = workshop::Policy::Els;
        assert!(workshop_probe::probe(&job, 17, 10).is_err());
        job.scenario.workshop.as_mut().unwrap().policy = workshop::Policy::None;
        job.scenario
            .progression
            .as_mut()
            .unwrap()
            .sprint_stop_on_save = true;
        assert!(workshop_probe::probe(&job, 17, 10).is_err());
    }
    #[test]
    fn source_batch_els_uses_pre_upgrade_rate_for_all_skipped_waves() {
        let mut s = workshop_scenario();
        s.health = 1e9;
        s.rules.projectile = 1e6;
        s.els_source_f32_tier = 16;
        let w = s.workshop.as_mut().unwrap();
        w.free = [0., 0., 1.];
        w.rows[workshop::EHLS] = Some(upgrade_row(0, 3, true, false, 100.));
        let mut pool = [[None; 20]; 3];
        pool[2][12] = Some(workshop::EHLS);
        w.source_pool = Some(pool);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }; 4];
        let mut c = combat();
        c[10] = 0.;
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for (i, rate) in [0.4, 0.4, 0.8, 0.8].into_iter().enumerate() {
            text.push_str(&format!("{}\t{rate}\t0.5\t0\t0\t1\t10\t0\n", i + 1));
        }
        let p = profile::Profile::parse(&text, 4).unwrap();
        let mut b = Battle::with_profile(s, &t, c, Some(&p)).unwrap();
        let initial = b.variable_h.remainder();
        b.logical_wave_batch(1, 1, false, true).unwrap();
        assert_eq!(b.variable_h.remainder(), initial);
        assert_eq!(b.hl, 1);
        b.logical_wave_batch(2, 4, true, true).unwrap();
        let mut carry = initial as f32;
        let mut bank = 0;
        for _ in 2..=4 {
            carry += 0.4_f32;
            if carry > 1. {
                carry -= 1.;
                bank += 1;
            }
        }
        assert_eq!(b.variable_h.remainder(), f64::from(carry));
        assert_eq!(b.hl, 4 - bank);
        assert_eq!(
            b.workshop.as_ref().unwrap().metrics.levels[workshop::EHLS],
            3
        );
        assert_eq!(b.workshop.as_ref().unwrap().metrics.logical_rolls, 3);
        assert_eq!(b.effective.unwrap().health_skip, 0.8);
        s.els_source_f32_tier = 0;
        assert!(s.validate().is_err());
    }
    #[test]
    fn source_els_precedes_same_wave_workshop_upgrade() {
        let mut s = workshop_scenario();
        s.health = 1e9;
        s.rules.projectile = 1e6;
        s.els_source_f32_tier = 16;
        let w = s.workshop.as_mut().unwrap();
        w.free = [0., 0., 1.];
        w.rows[workshop::EHLS] = Some(upgrade_row(0, 1, true, false, 100.));
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let p = profile::Profile::parse("wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n1\t0.4\t0.5\t0\t0\t1\t10\t0\n2\t0.4\t0.5\t0\t0\t1\t10\t0\n3\t0.4\t0.5\t0\t0\t1\t10\t0\n",3).unwrap();
        let mut b = Battle::with_profile(s, &t, c, Some(&p)).unwrap();
        b.step(0).unwrap();
        let before = b.variable_h.remainder() as f32;
        let old_delta = b.workshop.as_ref().unwrap().delta(workshop::EHLS);
        assert_eq!(old_delta, 0.);
        while b.wave < 2 {
            let tick = b.next();
            b.step(tick).unwrap();
        }
        assert_eq!(
            b.workshop.as_ref().unwrap().metrics.levels[workshop::EHLS],
            1
        );
        let new_delta = b.workshop.as_ref().unwrap().delta(workshop::EHLS);
        assert!(new_delta > old_delta);
        let reduce = |x: f32| if x > 1. { x - 1. } else { x };
        let expected = reduce(before + 0.4_f32);
        assert_eq!(b.variable_h.remainder(), f64::from(expected));
        assert_ne!(
            expected,
            reduce(before + (0.4_f64 + new_delta).min(1.) as f32)
        );
        let outcome = profiled_both(s, &t, c, &p);
        assert!(outcome.source_els.is_some());
        assert!(Battle::new(s, &t, c).is_err());
    }
    #[test]
    fn els_clock_uses_workshop_delta_only_at_logical_refresh_and_conserves_skips() {
        let mut s = workshop_scenario();
        s.health = 1e9;
        s.rules.projectile = 1e6;
        s.hskip = 0.4;
        s.askip = 0.5;
        s.els_clock = Some(els::Config {
            subtract: 12.,
            multiply: 0.,
            offset: 0,
            initial: [0.25, 0.75],
        });
        let w = s.workshop.as_mut().unwrap();
        w.free = [0., 0., 1.];
        w.rows[workshop::EHLS] = Some(upgrade_row(0, 1, true, false, 100.));
        let t = vec![
            Stat {
                hp: 100.,
                damage: 1.
            };
            40
        ];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &t, c).unwrap();
        b.step(0).unwrap();
        let initial = b.els_clock.unwrap().metrics.chance[0];
        assert!((initial - 0.34).abs() < 1e-12);
        while b.wave < 19 {
            let time = b.next();
            b.step(time).unwrap();
        }
        assert_eq!(
            b.workshop.as_ref().unwrap().metrics.levels[workshop::EHLS],
            1
        );
        assert_eq!(b.els_clock.unwrap().metrics.chance[0], initial);
        while b.wave < 20 {
            let time = b.next();
            b.step(time).unwrap();
        }
        assert!(b.els_clock.unwrap().metrics.chance[0] > initial);
        let a = both(s, &t, c);
        let m = a.els_clock.unwrap();
        assert_eq!((m.refreshes, m.last_refresh), (3, 40));
        assert_eq!(a.profile_levels, Some((40 - m.banked[0], 40 - m.banked[1])));
        s.progression = Some(progression::Config {
            sprint_until: 0,
            skip: 1.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let a = both(s, &t, c);
        assert_eq!(a.progression.unwrap().card_skips, 39);
        assert_eq!(a.els_clock.unwrap().last_refresh, 40);
        assert_eq!(a.els_clock.unwrap().refreshes, 3);
    }
    #[test]
    fn summon_cash_is_latched_at_birth_across_window_edges() {
        let mut s = workshop_scenario();
        s.health = 1e9;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        let cfg = extra::Config {
            summon: Some(extra::Summon {
                window: extra::Window {
                    cd: 10,
                    duration: 4,
                    first: 0,
                    factor: 3.,
                },
                gap: 2,
            }),
            ..extra::Config::default()
        };
        s.extra = Some(cfg);
        let t = [Stat {
            hp: 100.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let p=typed_plan(s,1,"0\tBasic\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tFast\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tTank\t1\t1\t0.01\t1\t1\t0\t20\t0\t1\t1\n0\tRanged\t1\t1\t0.01\t1\t6\t0\t20\t0\t1\t1");
        let mut b = Battle::new(s, &t, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        let born = b.enemy[&1].reward;
        assert_eq!(born.summon_cash_factor, Some(3.));
        let outside = b.reward_at_spawn(roster::Kind::Basic, 5);
        assert_eq!(outside.summon_cash_factor, None);
        b.tick = 5;
        let before = b.workshop.as_ref().unwrap().metrics.kill_cash;
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        let paid = b.workshop.as_ref().unwrap().metrics.kill_cash - before;
        // A second otherwise identical ordinary enemy born outside the window
        // must not receive the bonus merely because it dies inside the window.
        b.enemy.get_mut(&2).unwrap().reward = outside;
        b.enemy.get_mut(&2).unwrap().typed.as_mut().unwrap().kind = roster::Kind::Basic;
        b.tick = 10;
        let before = b.workshop.as_ref().unwrap().metrics.kill_cash;
        b.kill_enemy(2, attribution::Source::Projectile).unwrap();
        let normal = b.workshop.as_ref().unwrap().metrics.kill_cash - before;
        assert!(normal > 0.);
        assert!((paid - 3. * normal).abs() < 1e-12);
    }
    fn stat_scenario(mut s: Scenario) -> Scenario {
        let mut projectiles = projectiles::fixture();
        projectiles.shots = 1;
        s.projectile_frames = Some(projectiles);
        s.firing_clock = firing_scenario().firing_clock;
        s.shot_gap = 4;
        s
    }
    fn stat_rows_with_weapon_factors(
        rows: &[(f64, f64, f64)],
        projectile: f64,
        cl: f64,
    ) -> profile::Profile {
        let mut text = "wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier\n".to_string();
        for (i, &(health, regen, damage)) in rows.iter().enumerate() {
            text.push_str(&format!("{}\t0\t0\t0\t0\t1\t10\t0\t{projectile}\t{cl}\t1\t0\t0\t100\t1\t0\t{health}\t{regen}\t{damage}\n", i + 1));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    fn stat_rows(rows: &[(f64, f64, f64)]) -> profile::Profile {
        stat_rows_with_weapon_factors(rows, 1., 1.)
    }
    fn step_profile_until(b: &mut Battle<'_>, tick: u64) {
        while b.tick < tick {
            let next = b.next().min(tick);
            assert_eq!(b.step(next).unwrap(), None);
        }
    }
    #[test]
    fn stat_profile_neutral_preserves_v3_outcomes_and_rng() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let old = firing_rows(&[(100., 1, 0); 3]);
        let neutral = stat_rows(&[(1., 1., 1.); 3]);
        for seed in [1, 17, 813100, u64::MAX] {
            let mut s = stat_scenario(firing_scenario());
            s.seed = seed;
            let a = profiled_both(s, &table, combat(), &old);
            let b = profiled_both(s, &table, combat(), &neutral);
            assert_eq!(a, b, "seed={seed}");
        }
    }
    #[test]
    fn stat_profile_health_regen_and_packages_compose_with_dw_and_wall() {
        let mut s = stat_scenario(wall_scenario());
        s.wave_ticks = 10;
        s.spawn_gap = 100;
        s.health = 100.;
        s.regen = 1.;
        s.package = 10.;
        s.package_p = 0.;
        s.spatial.as_mut().unwrap().basic_speed = 0.001;
        s.spatial.as_mut().unwrap().step = 1;
        s.economy = Some(economy::fixture());
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        s.uw = Some(u);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let profile = stat_rows(&[(1., 1., 1.), (0.5, 3., 1.), (2., 0., 1.)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&profile)).unwrap();
        b.step(0).unwrap();
        // A unit fixture with an already-earned DW bonus; no observed end-of-run HP.
        b.economy.as_mut().unwrap().metrics.dw_health = 2.;
        b.apply_dw_health().unwrap();
        b.survival.hp = 80.;
        b.wall.as_mut().unwrap().metrics.hp = 40.;
        step_profile_until(&mut b, 10);
        assert_eq!(b.survival.max_hp, 100.);
        assert_eq!(b.survival.hp, 45.); // (80 + 10*1) * 0.5, not 80 + 10*3.
        let w = b.wall.as_ref().unwrap();
        assert_eq!((w.metrics.max_hp, w.metrics.hp), (50., 30.));
        step_profile_until(&mut b, 12);
        assert_eq!(b.survival.hp, 51.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp, 42.);
        b.pickup_recovery(12).unwrap();
        assert_eq!(b.survival.hp, 61.); // Package 10 * DW2 * profile0.5.
        step_profile_until(&mut b, 20);
        assert_eq!((b.survival.max_hp, b.survival.hp), (400., 340.));
        assert_eq!(
            (
                b.wall.as_ref().unwrap().metrics.max_hp,
                b.wall.as_ref().unwrap().metrics.hp
            ),
            (200., 360.)
        );
        step_profile_until(&mut b, 21);
        assert_eq!(b.survival.hp, 340.); // Explicit zero regen remains zero.
        assert_eq!((b.s.health, b.s.regen, b.s.package), (100., 1., 10.));
        profiled_both(s, &table, c, &profile);
    }
    #[test]
    fn stat_profile_vampire_blocks_tower_regen_but_wall_uses_new_rate() {
        let mut s = stat_scenario(elite_scenario());
        s.wave_ticks = 12;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.regen = 1.;
        let mut w = wall::fixture();
        w.regen = 1.;
        s.wall = Some(w);
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }; 2];
        let plan = typed_plan(s, 2, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
        let profile = stat_rows(&[(1., 1., 1.), (0.5, 3., 1.)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&profile))
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 10);
        assert_eq!(b.survival.hp, 994.);
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp, 510.);
        step_profile_until(&mut b, 12);
        assert_eq!((b.survival.max_hp, b.survival.hp), (500., 496.));
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp, 256.);
        step_profile_until(&mut b, 14);
        assert_eq!(b.survival.hp, 495.); // Drain is based on new max; no tower regeneration.
        assert_eq!(b.wall.as_ref().unwrap().metrics.hp, 262.); // Two ticks at the new rate 3.
        assert_eq!(b.wall.as_ref().unwrap().metrics.healed, 18.);
        let event = Battle::with_profile(s, &table, c, Some(&profile))
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap()
            .simulate("event")
            .unwrap();
        let tick = Battle::with_profile(s, &table, c, Some(&profile))
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap()
            .simulate("tick")
            .unwrap();
        assert_eq!(event, tick);
        assert_eq!(event.wall.unwrap().healed, 48.);
        assert_eq!(event.wall.unwrap().hits, 0);
    }
    #[test]
    fn stat_profile_skipped_transients_do_not_change_applied_stats() {
        let mut s = stat_scenario(workshop_scenario());
        s.health = 1e304;
        s.regen = 0.;
        s.rules.projectile = 0.;
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 10];
        let mut rows = [(1., 1., 1.); 10];
        rows[1] = (1e6, 1e6, 1e6); // Would overflow HP if played or applied during WS traversal.
        rows[9] = (0.5, 0., 2.);
        let profile = stat_rows(&rows);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&profile)).unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 10);
        assert_eq!(b.wave, 10);
        assert_eq!(b.survival.max_hp, 5e303);
        assert_eq!(
            b.profile_stats,
            profile::StatRow {
                health: 0.5,
                regen: 0.,
                damage: 2.
            }
        );
        let outcome = profiled_both(s, &table, c, &profile);
        assert_eq!(outcome.progression.unwrap().played, 2);
    }
    #[test]
    fn stat_profile_common_damage_keeps_weapon_factors_independent_and_smite_fixed() {
        let mut s = stat_scenario(space_scenario());
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.rules.projectile = 10.;
        s.rules.thorns = 0.;
        s.health = 1e12;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.001;
        g.range = g.spawn_radius;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        let mut c = combat();
        c[10] = 1.;
        c[15] = 100.;
        c[26] = 4.;
        let neutral = stat_rows(&[(1., 1., 1.); 2]);
        let scaled = stat_rows_with_weapon_factors(&[(1., 1., 2.); 2], 0.5, 3.);
        let a = profiled_both(s, &table, c, &neutral);
        let b = profiled_both(s, &table, c, &scaled);
        assert!(a.projectile_damage > 0. && a.cl_damage > 0. && a.smite_damage > 0.);
        assert_eq!(b.projectile_damage, a.projectile_damage);
        assert_eq!(b.cl_damage, 6. * a.cl_damage);
        assert_eq!(b.smite_damage, a.smite_damage);
        assert_eq!(b.cl_hits, a.cl_hits);
        assert_eq!((a.killed, b.killed), (0, 0));
    }
    #[test]
    fn stat_profile_damage_reaches_sm_ps_and_keeps_black_hole_fraction_fixed() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.rules.projectile = 0.;
        s.rules.armor = 0;
        s.ordnance = Some(ordnance::fixture());
        s.spatial.as_mut().unwrap().hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 0.01,
        };
        let u = s.uw.as_mut().unwrap();
        u.bh_pulse = 2;
        u.bh_fraction = 0.001;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = profiled_both(s, &table, c, &stat_rows(&[(1., 1., 1.)]));
        let b = profiled_both(s, &table, c, &stat_rows(&[(1., 1., 2.)]));
        let z = profiled_both(s, &table, c, &stat_rows(&[(1., 1., 0.)]));
        let (x, y, zero) = (
            a.ordnance.unwrap(),
            b.ordnance.unwrap(),
            z.ordnance.unwrap(),
        );
        assert!(x.sm_hp > 0. && x.ps_hp > 0.);
        assert_eq!((y.sm_hp, y.ps_hp), (2. * x.sm_hp, 2. * x.ps_hp));
        assert_eq!((zero.sm_hp, zero.ps_hp), (0., 0.));
        assert_eq!((x.sm_hits, x.ps_pulses), (y.sm_hits, y.ps_pulses));
        let source = attribution::Source::BlackHole;
        let hp = a.accounting.unwrap().row(source).hp_removed;
        assert!(hp > 0.);
        assert_eq!(b.accounting.unwrap().row(source).hp_removed, hp);
        assert_eq!(z.accounting.unwrap().row(source).hp_removed, hp);
    }
    #[test]
    fn stat_profile_damage_reaches_inner_mines_after_armor() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.rules.projectile = 0.;
        s.rules.armor = 1;
        s.support = Some(support::fixture());
        s.spatial.as_mut().unwrap().basic_speed = 1.;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = profiled_both(s, &table, c, &stat_rows(&[(1., 1., 1.)]));
        let b = profiled_both(s, &table, c, &stat_rows(&[(1., 1., 2.)]));
        let x = a.support.unwrap();
        let y = b.support.unwrap();
        assert!(x.ilm_hp > 0.);
        assert_eq!(y.ilm_hp, 2. * x.ilm_hp);
        assert_eq!(y.ilm_hits, x.ilm_hits);
    }
    #[test]
    fn stat_profile_damage_scales_new_dw_contribution_not_existing_bank() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.rules.projectile = 0.;
        let mut d = economy::fixture().death.unwrap();
        d.cd = 5;
        d.quantity = 1;
        d.gap = 1;
        d.pool = 10.;
        d.kill_wall_factor = 0.;
        d.wall_radius = 0.01;
        d.wall_speed = 0.01;
        s.economy.as_mut().unwrap().death = Some(d);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let profile = stat_rows(&[(1., 1., 1.), (1., 1., 2.), (1., 1., 0.)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&profile)).unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 5);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        step_profile_until(&mut b, 9);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        step_profile_until(&mut b, 10);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 30.);
        step_profile_until(&mut b, 15);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 50.);
        step_profile_until(&mut b, 20);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 50.);
        assert_eq!(b.s.economy.unwrap().death.unwrap().pool, 10.);
        let outcome = profiled_both(s, &table, c, &profile);
        assert_eq!(outcome.killed, 0);
        assert!(outcome.economy.unwrap().valid());
    }

    fn kill_bank_config(ticks: u64) -> berserker::Config {
        berserker::Config {
            kill_fraction: 0.001,
            viking_ticks: ticks,
        }
    }
    #[test]
    fn berserker_kill_charges_after_first_shot_from_unmixed_spawn_attack() {
        let mut s = space_scenario();
        s.rules.projectile = 100.;
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        s.spatial.as_mut().unwrap().basic_speed = 0.001;
        s.shot_gap = 10;
        s.contact_delay = 1000;
        let table = [
            Stat {
                hp: 1.,
                damage: 1000.,
            },
            Stat {
                hp: 1000.,
                damage: 1000.,
            },
        ];
        let profile = combat_rows(&[(1., 1., 0.01, 0, 0); 2]);
        let mut c = combat();
        c[10] = 0.;
        let off = profiled_both(s, &table, c, &profile);
        assert!(!off.json().contains("berserker"));
        s.berserker = Some(kill_bank_config(5));
        let on = profiled_both(s, &table, c, &profile);
        assert_eq!(off.killed, 1);
        assert_eq!(on.killed, 1);
        assert_eq!(off.projectile_damage, 101.); // 1HP first victim + 100 second shot.
        assert_eq!(on.projectile_damage, 102.); // Only the subsequent shot gets +1.
        let bank = on.berserker.unwrap();
        assert_eq!(
            (bank.kills, bank.bank, bank.reference_damage),
            (1, 1., 100.)
        );
        assert_eq!(bank.factor, 1.01); // The profile's0.01 mitigation is not applied to charge.
        assert_eq!(on.enemy_attacks, 0);
    }
    #[test]
    fn berserker_common_reference_excludes_unique_and_weapon_factors() {
        let mut s = stat_scenario(space_scenario());
        s.berserker = Some(kill_bank_config(5));
        s.rules.projectile = 100.;
        s.unique = Some(unique::Config {
            strike_ticks: 10,
            ..unique::Config::default()
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        let profile = stat_rows_with_weapon_factors(&[(1., 1., 2.), (1., 1., 0.)], 0.5, 3.);
        let mut b = Battle::with_profile(s, &table, combat(), Some(&profile)).unwrap();
        b.profile_stats.damage = 2.;
        // A unit-only earned bank. Full event wiring is exercised by the prior test.
        b.berserker
            .as_mut()
            .unwrap()
            .kill(s.berserker.unwrap(), 200_000.)
            .unwrap();
        b.unique
            .as_mut()
            .unwrap()
            .kill(s.unique.unwrap(), 0, true, None)
            .unwrap();
        assert_eq!(b.berserker_reference_damage(), 200.);
        assert_eq!(b.strike_factor(), 5.);
        assert_eq!(b.tower_damage_scale(), 20.); // profile2 * AS5 * bankfactor2, once each.
        b.profile_stats.damage = 0.;
        assert_eq!(b.berserker_reference_damage(), 0.);
        assert_eq!(b.berserker.unwrap().factor(0, 0.), 1.);
        assert_eq!(b.tower_damage_scale(), 0.);
    }
    #[test]
    fn berserker_dd_hooks_trigger_without_absorbed_charge_and_shield_sw_do_not() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.rules.dd = 1.;
        s.attack_gap = 100;
        s.berserker = Some(kill_bank_config(5));
        let table = [Stat {
            hp: 1e12,
            damage: 1000.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let observe = |s: Scenario| {
            let event = Battle::new(s, &table, c)
                .unwrap()
                .simulate_until("event", Some(3))
                .unwrap();
            let tick = Battle::new(s, &table, c)
                .unwrap()
                .simulate_until("tick", Some(3))
                .unwrap();
            assert_eq!(event, tick);
            event
        };
        let dd = observe(s);
        assert_eq!(dd.death_defies, 1);
        let bank = dd.berserker.unwrap();
        assert_eq!(
            (
                bank.bank,
                bank.viking_activations,
                bank.viking_until,
                bank.cap
            ),
            (0., 1, 7, 500.)
        );
        s.rules.dd = 0.;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        let shield = observe(s);
        assert_eq!(shield.shield_saves, 1);
        assert_eq!(shield.berserker.unwrap().viking_activations, 0);
        s.rules.shield_charges = 0;
        s.rules.shield_ticks = 0;
        s.rules.second_wind_ticks = 5;
        let sw = observe(s);
        assert_eq!(sw.second_winds, 1);
        assert_eq!(sw.berserker.unwrap().viking_activations, 0);

        // The second actual save site is a dead Overcharge's parting bolt.
        let mut f = fleet_scenario();
        f.health = 50.;
        f.rules.projectile = 1e6;
        f.shot_gap = 3;
        f.rules.dd = 1.;
        f.berserker = Some(kill_bank_config(5));
        let p = fleet_plan(f, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t10\t3\t0\t1\t1");
        let t = [Stat {
            hp: 1000.,
            damage: 100.,
        }];
        let result = typed_both(f, &t, c, &p);
        assert_eq!((result.killed, result.death_defies), (1, 1));
        let m = result.berserker.unwrap();
        assert_eq!(m.viking_activations, 1);
        assert_eq!(m.bank, 0.1); // Only its100 spawn attack, not the amplified parting payload.
    }
    #[test]
    fn berserker_wall_hits_do_not_charge_and_empty_bank_is_neutral() {
        let mut s = wall_scenario();
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let off = both(s, &table, c);
        s.berserker = Some(kill_bank_config(5));
        let mut on = both(s, &table, c);
        assert!(on.wall.unwrap().hits > 0);
        assert_eq!(on.berserker.unwrap().bank, 0.);
        on.berserker = None;
        assert_eq!(on, off);
        assert_eq!(on.json(), off.json());
        s.wall.as_mut().unwrap().tournament = true;
        assert!(s.validate().unwrap_err().contains("farm-only Berserker"));
    }
    #[test]
    fn berserker_bank_scales_sm_ps_but_not_black_hole_fraction() {
        let mut s = workshop_scenario();
        s.workshop = None;
        s.rules.projectile = 100.;
        s.rules.armor = 0;
        s.ordnance = Some(ordnance::fixture());
        s.spatial.as_mut().unwrap().hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 0.01,
        };
        let u = s.uw.as_mut().unwrap();
        u.bh_pulse = 2;
        u.bh_fraction = 0.001;
        let table = [
            Stat {
                hp: 1.,
                damage: 100_000.,
            },
            Stat {
                hp: 1e12,
                damage: 1.,
            },
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &table, c);
        s.berserker = Some(kill_bank_config(5));
        let b = both(s, &table, c);
        assert_eq!((a.killed, b.killed), (1, 1));
        let (x, y) = (a.ordnance.unwrap(), b.ordnance.unwrap());
        assert!(x.sm_hp > 0. && x.ps_hp > 0.);
        assert_eq!(y.sm_hp, 2. * x.sm_hp);
        // The first 1 HP victim is killed by PS before it earns the bank.
        let ps = attribution::Source::PoisonSwamp;
        assert_eq!(
            (
                a.accounting.unwrap().row(ps).kills,
                b.accounting.unwrap().row(ps).kills
            ),
            (1, 1)
        );
        assert_eq!(y.ps_hp - table[0].hp, 2. * (x.ps_hp - table[0].hp));
        let source = attribution::Source::BlackHole;
        assert!(a.accounting.unwrap().row(source).hp_removed > 0.);
        assert_eq!(
            a.accounting.unwrap().row(source),
            b.accounting.unwrap().row(source)
        );
    }
    #[test]
    fn berserker_bank_scales_new_dw_contributions_without_repricing_bank() {
        let mut s = workshop_scenario();
        s.workshop = None;
        s.rules.projectile = 100.;
        s.berserker = Some(kill_bank_config(5));
        let mut d = economy::fixture().death.unwrap();
        d.cd = 5;
        d.quantity = 1;
        d.gap = 1;
        d.pool = 10.;
        d.kill_wall_factor = 0.;
        d.wall_radius = 0.01;
        d.wall_speed = 0.01;
        s.economy.as_mut().unwrap().death = Some(d);
        let table = [
            Stat {
                hp: 1.,
                damage: 100_000.,
            },
            Stat {
                hp: 1e12,
                damage: 100_000.,
            },
        ];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.killed, 1);
        step_profile_until(&mut b, 5);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 20.);
        step_profile_until(&mut b, 11);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 40.);
        // Deliver a controlled kill after the second contribution, before the third.
        b.enemy.get_mut(&2).unwrap().target.hp = 0.;
        b.kill_enemy(2, attribution::Source::Projectile).unwrap();
        assert_eq!(b.berserker.unwrap().snapshot(11, 100.).bank, 200.);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 40.);
        step_profile_until(&mut b, 15);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 70.);
        assert_eq!(b.s.economy.unwrap().death.unwrap().pool, 10.);
    }

    #[test]
    fn berserker_bank_scales_projectile_and_cl_once_after_earned_kill() {
        let mut s = space_scenario();
        s.rules.projectile = 100.;
        s.rules.thorns = 0.;
        s.spatial.as_mut().unwrap().range = s.spatial.unwrap().spawn_radius;
        let table = [
            Stat {
                hp: 1.,
                damage: 100_000.,
            },
            Stat {
                hp: 1e12,
                damage: 1.,
            },
        ];
        let p = typed_plan(s, 2, "0\tBasic\t1\t1\t0.001\t1\t1\t1000\t100\t0\t1\t1\n10\tBasic\t1\t1\t0.001\t1\t1\t1000\t100\t0\t1\t1\n10\tTank\t1\t1\t0.001\t5\t1\t1000\t100\t0\t1\t1");
        let mut c = combat();
        c[10] = 1.;
        c[15] = 20.;
        let a = typed_both(s, &table, c, &p);
        s.berserker = Some(kill_bank_config(5));
        let b = typed_both(s, &table, c, &p);
        assert_eq!((a.killed, b.killed), (1, 1));
        assert!(a.cl_damage > 0.);
        assert_eq!(b.cl_damage, 2. * a.cl_damage);
        assert_eq!(b.projectile_damage - 1., 2. * (a.projectile_damage - 1.));
        assert_eq!((a.cl_hits, a.cl_procs), (b.cl_hits, b.cl_procs));
    }
    #[test]
    fn berserker_bank_scales_inner_mines_once_after_earned_kill() {
        let mut s = workshop_scenario();
        s.workshop = None;
        s.rules.projectile = 100.;
        let mut support = support::fixture();
        // Any spawn angle crosses the trigger at contact radius 1, while the
        // first victim at radius 10 dies to the projectile before reaching it.
        let mines = support.mines.as_mut().unwrap();
        mines.trigger = 3.;
        mines.blast = 3.;
        s.support = Some(support);
        s.spatial.as_mut().unwrap().basic_speed = 1.;
        let table = [
            Stat {
                hp: 1.,
                damage: 100_000.,
            },
            Stat {
                hp: 1e12,
                damage: 1.,
            },
        ];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &table, c);
        s.berserker = Some(kill_bank_config(5));
        let b = both(s, &table, c);
        assert_eq!((a.killed, b.killed), (1, 1));
        let (x, y) = (a.support.unwrap(), b.support.unwrap());
        assert!(x.ilm_hp > 0.);
        assert_eq!(y.ilm_hp, 2. * x.ilm_hp);
        assert_eq!(y.ilm_hits, x.ilm_hits);
    }

    fn uw_rows(rows: &[(u32, f64)]) -> profile::Profile {
        let mut text = "wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier\tdw_extra_effect_waves\tspotlight_bonus_multiplier\n".to_string();
        for (i, &(extra, bonus)) in rows.iter().enumerate() {
            text.push_str(&format!(
                "{}\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t{extra}\t{bonus}\n",
                i + 1
            ));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    fn uw_profile_scenario() -> Scenario {
        let mut s = stat_scenario(space_scenario());
        s.wave_ticks = 10;
        s.spawn_gap = 100;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.health = 1e12;
        let g = s.spatial.as_mut().unwrap();
        g.range = g.spawn_radius;
        g.basic_speed = 0.001;
        let mut u = uw::fixture();
        u.bh_pulse = 0;
        u.bh_fraction = 0.;
        u.sl_count = 1;
        u.sl_angle = 30.;
        u.sl_bonus = 4.;
        s.uw = Some(u);
        s
    }
    #[test]
    fn uw_profile_neutral_preserves_v4_full_outcomes_and_rng() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let old = stat_rows(&[(1., 1., 1.); 3]);
        let neutral = uw_rows(&[(0, 1.); 3]);
        for seed in [1, 17, 813100, u64::MAX] {
            let mut s = uw_profile_scenario();
            s.seed = seed;
            s.rules.projectile = 2.;
            s.spawn_gap = 5;
            s.uw.as_mut().unwrap().sl_turn = 0.05;
            s.economy = Some(economy::fixture());
            let a = profiled_both(s, &table, combat(), &old);
            let b = profiled_both(s, &table, combat(), &neutral);
            assert_eq!(a, b, "seed={seed}");
            assert!(a.economy.unwrap().dw_pulses > 0);
        }
    }
    #[test]
    fn uw_profile_spotlight_projectile_and_cl_use_source_lighting_once() {
        let s = uw_profile_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let plan = typed_plan(s, 1, "0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1");
        for source_lit in [false, true] {
            for receiver_lit in [false, true] {
                for bonus in [1., 1.5] {
                    let p = uw_rows(&[(0, bonus)]);
                    let mut c = combat();
                    c[10] = 0.;
                    let mut b = Battle::with_profile(s, &table, c, Some(&p))
                        .unwrap()
                        .with_roster(Some(&plan))
                        .unwrap();
                    b.step(0).unwrap();
                    for (id, lit) in [(1, source_lit), (2, receiver_lit)] {
                        b.enemy.get_mut(&id).unwrap().body.as_mut().unwrap().point =
                            spatial::Point {
                                x: if lit { 5. } else { -5. },
                                y: 0.,
                            };
                    }
                    let (origin, mult, others, _) =
                        b.projectile_contact(1, 1, 1., 2., 1.).unwrap().unwrap();
                    assert!(others);
                    let expected = if source_lit { 4. * bonus } else { 1. };
                    assert_eq!(mult, expected);
                    assert_eq!(b.projectile_damage, 2. * expected);
                    b.cast_chain(1, Some(origin), 10., mult).unwrap();
                    assert_eq!(b.cl_hits, 1);
                    assert_eq!(b.cl_damage, 10. * expected);
                    assert_eq!(b.enemy[&2].target.hp, 1e12 - 10. * expected);
                }
            }
        }
    }
    #[test]
    fn uw_profile_dw_changes_next_volley_without_retiming_active_or_scaling_pool() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.wave_ticks = 5;
        s.rules.projectile = 0.;
        let mut d = economy::fixture().death.unwrap();
        d.cd = 4;
        d.quantity = 2;
        d.gap = 3;
        d.pool = 10.;
        d.wall_radius = 0.01;
        d.wall_speed = 0.01;
        s.economy.as_mut().unwrap().death = Some(d);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 4];
        let p = uw_rows(&[(0, 1.), (1, 1.), (1, 1.), (1, 1.)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&p)).unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 4);
        assert_eq!(b.economy.as_ref().unwrap().metrics.dw_active_remaining, 1);
        step_profile_until(&mut b, 5);
        assert_eq!(b.profile_uw.dw_extra_effect_waves, 1);
        assert_eq!(b.economy.as_ref().unwrap().metrics.dw_active_remaining, 1);
        step_profile_until(&mut b, 7);
        assert_eq!(b.economy.as_ref().unwrap().wall.unwrap().pool, 10.);
        step_profile_until(&mut b, 8);
        assert_eq!(b.economy.as_ref().unwrap().metrics.dw_active_remaining, 2);
        step_profile_until(&mut b, 14);
        let e = b.economy.as_ref().unwrap();
        assert_eq!(e.metrics.dw_completed_volleys, 2);
        assert_eq!(e.metrics.dw_active_remaining, 3);
        assert_eq!(e.wall.unwrap().pool, 20.);
        assert_eq!(b.s.economy.unwrap().death.unwrap().quantity, 2);
        profiled_both(s, &table, c, &p);
    }
    #[test]
    fn uw_profile_skipped_rows_do_not_change_landed_effects() {
        let mut s = uw_profile_scenario();
        s.economy = Some(economy::fixture());
        s.economy.as_mut().unwrap().death.as_mut().unwrap().cd = 100;
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 10];
        let mut rows = [(0, 1.); 10];
        rows[9] = (1, 1.5);
        let direct = uw_rows(&rows);
        rows[1..9].fill((62, 100000.));
        let skipped = uw_rows(&rows);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&skipped)).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.profile_uw, profile::UwRow::default());
        step_profile_until(&mut b, 10);
        assert_eq!(b.wave, 10);
        assert_eq!(
            b.profile_uw,
            profile::UwRow {
                dw_extra_effect_waves: 1,
                spotlight_bonus_multiplier: 1.5
            }
        );
        assert_eq!(
            profiled_both(s, &table, c, &direct),
            profiled_both(s, &table, c, &skipped)
        );
    }
    #[test]
    fn uw_profile_preparation_checks_effective_bounds_and_inactive_uw_stays_off() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut s = uw_profile_scenario();
        s.economy = Some(economy::fixture());
        s.economy.as_mut().unwrap().death.as_mut().unwrap().quantity = 64;
        let neutral = uw_rows(&[(0, 1.)]);
        let extra = uw_rows(&[(1, 1.)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&neutral)).is_ok());
        assert!(Battle::with_profile(s, &table, combat(), Some(&extra)).is_err());
        s.economy.as_mut().unwrap().death = None;
        s.economy.as_mut().unwrap().dw_bonus = 1.;
        s.economy.as_mut().unwrap().dw_cells = 1.;
        s.uw.as_mut().unwrap().sl_bonus = 1e6;
        assert!(Battle::with_profile(s, &table, combat(), Some(&neutral)).is_ok());
        let large = uw_rows(&[(63, 1.5)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&large)).is_err());
        s.uw.as_mut().unwrap().sl_count = 0;
        let disabled = uw_rows(&[(63, 1e6)]);
        let a = profiled_both(s, &table, combat(), &neutral);
        let b = profiled_both(s, &table, combat(), &disabled);
        assert_eq!(a, b);
        assert_eq!(b.economy.unwrap().dw_pulses, 0);
    }

    #[test]
    fn uw_profile_spotlight_transition_applies_at_landed_wave_contact() {
        let s = uw_profile_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        let plan = typed_plan(s, 2, "0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1");
        let p = uw_rows(&[(0, 1.), (0, 1.5)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&p))
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 9);
        for (tick, expected) in [(9, 4.), (10, 6.)] {
            step_profile_until(&mut b, tick);
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: 5., y: 0. };
            b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: -5., y: 0. };
            let projectile_before = b.projectile_damage;
            let cl_before = b.cl_damage;
            let (origin, mult, _, _) = b.projectile_contact(1, 1, 1., 2., 1.).unwrap().unwrap();
            b.cast_chain(1, Some(origin), 10., mult).unwrap();
            assert_eq!(mult, expected);
            assert_eq!(b.projectile_damage - projectile_before, 2. * expected);
            assert_eq!(b.cl_damage - cl_before, 10. * expected);
        }
        assert_eq!(b.s.uw.unwrap().sl_bonus, 4.);
    }

    fn st_config() -> super_tower::Config {
        super_tower::Config {
            first: 0,
            active: 5,
            idle: 0,
            factors: super_tower::Factors {
                projectile: 3.,
                uw: 2.,
                spotlight: 4.,
                cl_extra: 5.,
            },
        }
    }
    #[test]
    fn super_tower_neutral_and_closest_priority_preserve_full_outcomes() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        for seed in [1, 17, 813100, u64::MAX] {
            let mut s = uw_profile_scenario();
            s.seed = seed;
            s.rules.projectile = 2.;
            s.spawn_gap = 5;
            s.uw.as_mut().unwrap().sl_turn = 0.05;
            s.economy = Some(economy::fixture());
            let a = both(s, &table, combat());
            let mut st = st_config();
            st.factors = super_tower::Factors::default();
            st.first = 7;
            st.idle = 13;
            s.super_tower = Some(st);
            s.targeting = Some(targeting::Config::parse_order("0,1,2,3,4,5,6,7,8,9").unwrap());
            let b = both(s, &table, combat());
            assert_eq!(a, b, "seed={seed}");
        }
    }
    #[test]
    fn super_tower_factors_are_weapon_specific_and_smite_is_unscaled() {
        let mut s = stat_scenario(space_scenario());
        s.wave_ticks = 10;
        s.spawn_gap = 10;
        s.rules.projectile = 10.;
        s.rules.thorns = 0.;
        s.health = 1e12;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.001;
        g.range = g.spawn_radius;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        let mut c = combat();
        c[10] = 1.;
        c[15] = 100.;
        c[26] = 4.;
        let a = both(s, &table, c);
        s.super_tower = Some(st_config());
        let b = both(s, &table, c);
        assert!(a.projectile_damage > 0. && a.cl_damage > 0. && a.smite_damage > 0.);
        assert_eq!(b.projectile_damage, 3. * a.projectile_damage);
        assert_eq!(b.cl_damage, 10. * a.cl_damage);
        assert_eq!(b.smite_damage, a.smite_damage);
        assert_eq!((a.killed, b.killed, a.cl_hits), (0, 0, b.cl_hits));
    }
    #[test]
    fn super_tower_frame_cl_carries_source_spotlight_once() {
        let mut s = uw_profile_scenario();
        s.super_tower = Some(st_config());
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let plan = typed_plan(s,1,"0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1");
        for source_lit in [false, true] {
            for receiver_lit in [false, true] {
                let mut c = combat();
                c[10] = 0.;
                let mut b = Battle::new(s, &table, c)
                    .unwrap()
                    .with_roster(Some(&plan))
                    .unwrap();
                b.step(0).unwrap();
                for (id, lit) in [(1, source_lit), (2, receiver_lit)] {
                    b.enemy.get_mut(&id).unwrap().body.as_mut().unwrap().point = spatial::Point {
                        x: if lit { 5. } else { -5. },
                        y: 0.,
                    };
                }
                let (origin, mult, _, _) = b.projectile_contact(1, 1, 1., 2., 1.).unwrap().unwrap();
                let expected = if source_lit { 16. } else { 1. };
                assert_eq!(mult, expected);
                assert_eq!(b.projectile_damage, 6. * expected);
                b.cast_chain(1, Some(origin), 10., mult).unwrap();
                assert_eq!(b.cl_damage, 100. * expected);
                assert_eq!(b.berserker_reference_damage(), 0.);
            }
        }
    }
    #[test]
    fn super_tower_phase_updates_on_existing_event_and_survives_wave_boundary() {
        let mut s = uw_profile_scenario();
        let mut cfg = st_config();
        cfg.first = 10;
        cfg.idle = 10;
        s.super_tower = Some(cfg);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        for (tick, expected) in [(9, 1.), (10, 3.), (14, 3.), (15, 1.), (25, 3.)] {
            step_profile_until(&mut b, tick);
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: -5., y: 0. };
            let before = b.projectile_damage;
            b.projectile_contact(1, 1, 1., 2., 1.).unwrap();
            assert_eq!(b.projectile_damage - before, 2. * expected, "tick={tick}");
        }
    }
    #[test]
    fn super_tower_scales_new_dw_contributions_without_rescaling_bank() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.rules.projectile = 0.;
        let mut st = st_config();
        st.first = 10;
        st.active = 5;
        st.idle = 100;
        s.super_tower = Some(st);
        let mut d = economy::fixture().death.unwrap();
        d.cd = 5;
        d.quantity = 1;
        d.gap = 1;
        d.pool = 10.;
        d.kill_wall_factor = 0.;
        d.wall_radius = 0.01;
        d.wall_speed = 0.01;
        s.economy.as_mut().unwrap().death = Some(d);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        for (tick, pool) in [
            (5, 10.),
            (9, 10.),
            (10, 30.),
            (14, 30.),
            (15, 40.),
            (20, 50.),
        ] {
            step_profile_until(&mut b, tick);
            assert_eq!(
                b.economy.as_ref().unwrap().wall.unwrap().pool,
                pool,
                "tick={tick}"
            );
        }
        assert_eq!(b.s.economy.unwrap().death.unwrap().pool, 10.);
    }
    #[test]
    fn super_tower_uw_scales_sm_ps_but_not_black_hole_percent_damage() {
        let mut s = stat_scenario(workshop_scenario());
        s.workshop = None;
        s.rules.projectile = 0.;
        s.rules.armor = 0;
        s.ordnance = Some(ordnance::fixture());
        s.spatial.as_mut().unwrap().hole = spatial::Hole {
            count: 1,
            cooldown: 4,
            duration: 4,
            center_radius: 6.,
            radius: 20.,
            pull_per_tick: 0.01,
        };
        let u = s.uw.as_mut().unwrap();
        u.bh_pulse = 2;
        u.bh_fraction = 0.001;
        u.sl_count = 0;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = both(s, &table, c);
        s.super_tower = Some(st_config());
        let b = both(s, &table, c);
        let (x, y) = (a.ordnance.unwrap(), b.ordnance.unwrap());
        assert!(x.sm_hp > 0. && x.ps_hp > 0.);
        assert_eq!((y.sm_hp, y.ps_hp), (2. * x.sm_hp, 2. * x.ps_hp));
        assert_eq!((x.sm_hits, x.ps_pulses), (y.sm_hits, y.ps_pulses));
        let src = attribution::Source::BlackHole;
        assert_eq!(
            a.accounting.unwrap().row(src).hp_removed,
            b.accounting.unwrap().row(src).hp_removed
        );
    }
    #[test]
    fn target_priority_main_keeps_range_eligibility_and_sentry_keeps_own_range() {
        let mut s = uw_profile_scenario();
        s.targeting = Some(targeting::Config::parse_order("2,0,1,3,4,5,6,7,8,9").unwrap());
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }];
        let plan=typed_plan(s,1,"0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1\n0\tFast\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1");
        let mut b = Battle::new(s, &table, combat())
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 2., y: 0. };
        b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 7., y: 0. };
        assert_eq!(b.select_target(), Some(2));
        b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point =
            spatial::Point { x: 100., y: 0. };
        assert_eq!(b.select_target(), Some(1));
        let mut g = spatial::fixture();
        g.rings[0] = spatial::Ring {
            count: 1,
            radius: 5.,
            radians_per_tick: 0.,
        };
        let orbs = g.orb_frame(0);
        let mut ex = spatial::OrbExtensions {
            sentry_nearest: false,
            enemy_radius_scale: 0.,
            sentry_flight: None,
            electron_ellipse: None,
            sentry_minis: 1,
            sentry_range: 6.,
            sentry_period: [1, 1],
            nmp_fraction: 0.,
            electron_rings: [spatial::Ring::default(); 4],
            electron_radius: 0.,
        };
        let targets = [
            (1, spatial::Point { x: 6., y: 0. }, 1),
            (2, spatial::Point { x: 10., y: 0. }, 0),
        ];
        assert_eq!(
            orbs.sentry_targets(0, ex, &targets),
            BTreeMap::from([(2, 1)])
        );
        ex.sentry_range = 4.;
        assert_eq!(
            orbs.sentry_targets(0, ex, &targets),
            BTreeMap::from([(1, 1)])
        );
    }
    fn rend_rows(rows: &[(f64, f64)]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier\tdw_extra_effect_waves\tspotlight_bonus_multiplier\trend_chance\trend_increment\n".to_string();
        for (i, (chance, increment)) in rows.iter().enumerate() {
            text.push_str(&format!("{}\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t0\t1\t{chance}\t{increment}\n",i+1));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    #[test]
    fn rend_profile_neutral_preserves_v5_and_validates_disabled_and_future_cap() {
        let mut s = uw_profile_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let v5 = uw_rows(&[(0, 1.); 3]);
        let neutral = rend_rows(&[(0., 0.); 3]);
        assert_eq!(
            profiled_both(s, &table, combat(), &v5),
            profiled_both(s, &table, combat(), &neutral)
        );
        let changing = rend_rows(&[(0., 0.), (1., 0.5), (0., 0.)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&changing)).is_err());
        s.effects = Some(effects::fixture());
        assert!(Battle::with_profile(s, &table, combat(), Some(&changing)).is_ok());
        let invalid = rend_rows(&[(0., 0.), (1., 4.), (0., 0.)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&invalid)).is_err());
        let invalid_pair = rend_rows(&[(1., 0.), (0., 0.5), (0., 0.)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&invalid_pair)).is_err());
    }
    #[test]
    fn rend_profile_changes_future_proc_step_without_resetting_existing_stack() {
        let mut s = uw_profile_scenario();
        s.effects = Some(effects::fixture());
        s.spatial.as_mut().unwrap().knockback_chance = 0.;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let p = rend_rows(&[(1., 0.25), (1., 0.5), (0., 0.)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&p)).unwrap();
        b.step(0).unwrap();
        for (tick, before, after) in [(0, 1., 1.25), (10, 1.25, 1.75), (20, 1.75, 1.75)] {
            step_profile_until(&mut b, tick);
            assert_eq!(b.enemy[&1].rend, before);
            b.frame_cl(
                1,
                spatial::Point { x: 5., y: 0. },
                1.,
                false,
                1,
                0.,
                tick,
                None,
            )
            .unwrap();
            assert_eq!(b.enemy[&1].rend, after);
        }
        assert_eq!(b.effects.as_ref().unwrap().metrics.rend_procs, 2);
    }

    fn active_card_config() -> active_cards::Config {
        active_cards::Config {
            demon: Some(active_cards::Demon {
                first_wave: 1,
                recharge_waves: 300,
                duration: 10000,
                projectile: 3.,
                revenge: 6.,
                revenge_waves: 300,
                protects_wall: true,
            }),
            nuke: None,
            slow_aura_interval: 1.,
            slow_aura_speed_reduction: 0.,
            second_wind_recharge: 0,
            second_wind_regen: 1.,
            second_wind_regen_waves: 1,
        }
    }
    #[test]
    fn active_cards_neutral_preserves_all_previous_outcome_fields_and_rng() {
        let s = uw_profile_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let a = both(s, &table, combat());
        let mut t = s;
        t.active_cards = Some(active_cards::Config {
            demon: None,
            nuke: None,
            slow_aura_interval: 1.,
            slow_aura_speed_reduction: 0.,
            second_wind_recharge: 0,
            second_wind_regen: 1.,
            second_wind_regen_waves: 1,
        });
        let mut b = both(t, &table, combat());
        assert_eq!(b.active_cards, Some(active_cards::Metrics::default()));
        b.active_cards = None;
        assert_eq!(a, b);
    }
    #[test]
    fn demon_revenge_reaches_cl_while_active_bonus_is_projectile_only() {
        let mut s = uw_profile_scenario();
        s.rules.projectile = 10.;
        s.spawn_gap = 5;
        let table = [Stat {
            hp: 1e18,
            damage: 1.,
        }; 2];
        let mut c = combat();
        c[10] = 1.;
        c[15] = 10.;
        let a = both(s, &table, c);
        s.active_cards = Some(active_card_config());
        let b = both(s, &table, c);
        assert!(a.projectile_damage > 0. && a.cl_damage > 0.);
        assert_eq!(b.projectile_damage, 18. * a.projectile_damage);
        assert_eq!(b.cl_damage, 6. * a.cl_damage);
        assert_eq!((a.cl_hits, a.spawned), (b.cl_hits, b.spawned));
        assert_eq!(b.active_cards.unwrap().demon_activations, 1);
    }
    #[test]
    fn es_repel_zero_preserves_full_legacy_outcome_and_rejects_unsupported_inputs() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1000.,
            damage: 200.,
        }];
        let a = both(s, &table, c);
        assert!(a.energy_shield_repel.is_none());
        assert_eq!(
            a.json(),
            r#"{"model":"experimental-event-v2","scope":"hypothetical-not-game-calibrated","end":"DEAD","wave":1,"tick":5,"health":0,"spawned":1,"killed":0,"remaining":1,"cl_hits":0,"cl_procs":0,"shock_hits":0,"smite_damage":0,"cl_damage":0,"incoming":100,"recoveries":0,"enemy_attacks":2,"event_ticks":3,"projectile_damage":0,"thorns_damage":0,"dome_blocked":0,"death_defies":0,"shield_saves":1,"second_winds":0,"dropped_spawns":0}"#
        );
        for fraction in [-0.1, 0.5001, f64::NAN, f64::INFINITY] {
            s.energy_shield_repel = fraction;
            assert!(s.validate().unwrap_err().contains("Repel fraction"));
        }
        s.energy_shield_repel = 0.5;
        assert!(s.validate().unwrap_err().contains("step-one spatial"));
        s.spatial = Some(spatial::fixture());
        s.spatial.as_mut().unwrap().step = 2;
        assert!(s.validate().unwrap_err().contains("step-one spatial"));
        s.spatial.as_mut().unwrap().step = 1;
        s.rules.shield_charges = 0;
        assert!(s.validate().unwrap_err().contains("requires Energy Shield"));
        s.rules.shield_charges = 1;
        assert!(s.validate().is_ok());
    }
    fn es_repel_scenario() -> Scenario {
        let mut s = elite_scenario();
        s.wave_ticks = 30;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        s.rules.melee_growth = false;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        s.accounting = true;
        s.energy_shield_repel = 0.5;
        s
    }
    #[test]
    fn es_repel_nonlethal_shield_uses_tower_range_and_invalidates_same_tick_heap() {
        let mut s = es_repel_scenario();
        s.spatial.as_mut().unwrap().field.radius = 100.; // Deliberately unlike tower range8.
        let p = typed_plan(
            s,
            1,
            "0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1",
        );
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=3 {
            assert_eq!(b.step(tick).unwrap(), None);
        }
        assert_eq!(
            (b.shield_saves, b.enemy_attacks, b.survival.hp),
            (1, 1, 1000.)
        );
        for e in b.enemy.values() {
            assert!((e.body.unwrap().point.norm2().sqrt() - 5.).abs() < 1e-12);
            assert_eq!(e.next_attack, NEVER);
        }
        assert!(b.attacks.is_empty());
        assert_eq!(b.next(), 4);
        assert_eq!(
            b.energy_shield_repel,
            Some(energy_shield_repel::Metrics {
                activations: 1,
                moved: 2,
                attack_cancellations: 2,
                ray_charge_resets: 0,
                drain_interruptions: 0,
                total_distance: 8.
            })
        );
        let tick = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap()
            .simulate_until("tick", Some(3))
            .unwrap();
        assert_eq!(b.finish(End::Observation).unwrap(), tick);
    }
    #[test]
    fn es_repel_cancels_ray_charge_and_recontact_requires_full_windup() {
        let s = es_repel_scenario();
        let p = typed_plan(
            s,
            1,
            "0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tRay\t2\t1\t2\t1\t6\t5\t2\t0\t1\t1",
        );
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=2 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.enemy[&2].next_attack, 7);
        b.step(3).unwrap();
        assert_eq!(b.enemy[&2].next_attack, NEVER);
        assert!((b.enemy[&2].body.unwrap().point.norm2().sqrt() - 10.).abs() < 1e-12);
        assert_eq!(b.energy_shield_repel.unwrap().ray_charge_resets, 1);
        for tick in 4..=9 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.enemy[&2].next_attack, 10); // Recontact5 + full first charge5.
        assert_eq!(b.roster_metrics.as_ref().unwrap().ray_attacks, 0);
        b.step(10).unwrap();
        assert_eq!(b.roster_metrics.as_ref().unwrap().ray_attacks, 1);
        b.step(11).unwrap();
        b.step(12).unwrap();
        assert_eq!(b.roster_metrics.as_ref().unwrap().ray_attacks, 2); // Normal interval2 afterwards.
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn es_repel_preserves_in_contact_non_ray_and_drain_clock_without_clamps_or_rng() {
        let s = es_repel_scenario();
        let p = typed_plan(s, 1, "0\tRanged\t1\t1\t1\t100\t6\t5\t20\t0\t1\t1\n0\tRay\t2\t1\t1\t1\t6\t5\t20\t0\t1\t1\n0\tBasic\t1\t1\t1\t100\t1\t100\t20\t0\t1\t1\n0\tVampire\t2\t1\t1\t100\t1\t100\t20\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        for (&id, e) in &mut b.enemy {
            e.body.as_mut().unwrap().point = spatial::Point {
                x: if id == 3 { 9. } else { 1. },
                y: 0.,
            };
            e.body.as_mut().unwrap().knockback_ready = 99;
        }
        for id in [1, 2] {
            b.enemy.get_mut(&id).unwrap().next_attack = 3;
            b.attacks.push(Reverse((3, id)));
        }
        b.enemy.get_mut(&4).unwrap().next_drain = 7;
        let rng = (b.knockback_rng.0, b.spawn_rng.0, b.dd_rng.0);
        b.shield_saves = 1; // Isolate the callback after an already-absorbed hit.
        b.apply_energy_shield_repel(0).unwrap();
        assert_eq!((b.knockback_rng.0, b.spawn_rng.0, b.dd_rng.0), rng);
        assert_eq!(b.enemy[&1].next_attack, 3);
        assert_eq!(b.enemy[&2].next_attack, NEVER);
        assert_eq!(b.enemy[&3].body.unwrap().point.x, 13.); // Beyond spawn radius10.
        assert_eq!(b.enemy[&4].next_drain, 7); // Still inside drain radius8.
        assert_eq!(b.enemy[&1].body.unwrap().point.x, 5.);
        assert_eq!(b.enemy[&2].body.unwrap().point.x, 5.); // Ray ordinary KB immunity ignored.
        assert!(b
            .enemy
            .values()
            .all(|e| e.body.unwrap().knockback_ready == 99));
        b.step(1).unwrap();
        assert_eq!(b.enemy[&2].next_attack, 6); // Next eligible contact1 + full windup5.
    }
    #[test]
    fn es_repel_interrupts_vampire_drain_until_a_fresh_reentry_interval() {
        let mut s = es_repel_scenario();
        s.vampire_drain_source_policy = true;
        let p = typed_plan(
            s,
            1,
            "0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tVampire\t2\t1\t1\t1\t1\t100\t20\t0\t1\t1",
        );
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=2 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.enemy[&2].next_drain, 4);
        b.step(3).unwrap();
        assert_eq!(b.enemy[&2].next_drain, NEVER);
        assert_eq!(b.energy_shield_repel.unwrap().drain_interruptions, 1);
        for tick in 4..=6 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.enemy[&2].next_drain, 8);
        b.step(7).unwrap();
        assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 0);
        b.step(8).unwrap();
        assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 1);
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn es_repel_does_not_trigger_on_wall_hits_or_vampire_drain() {
        let mut s = es_repel_scenario();
        s.vampire_drain_source_policy = true;
        s.wall = Some(wall::fixture());
        let p = typed_plan(
            s,
            1,
            "0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tVampire\t2\t1\t1\t1\t1\t100\t20\t0\t1\t1",
        );
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=4 {
            b.step(tick).unwrap();
        }
        assert_eq!(b.shield_saves, 0);
        assert_eq!(b.survival.shield_meter, 100);
        assert_eq!(
            b.energy_shield_repel,
            Some(energy_shield_repel::Metrics::default())
        );
        assert_eq!(b.roster_metrics.as_ref().unwrap().vampire_pulses, 1);
        assert!(b.wall.as_ref().unwrap().metrics.hp_removed > 0.);
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn es_repel_parting_keeps_committed_instant_bolts_and_moves_only_live_enemies() {
        let mut s = fleet_scenario();
        s.health = 1000.;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        s.energy_shield_repel = 0.5;
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t100\t10\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=2 {
            b.step(tick).unwrap();
        }
        let before = b.enemy[&3].body.unwrap().point.norm2().sqrt();
        for id in [1, 2] {
            b.enemy.get_mut(&id).unwrap().target.hp = 0.;
            b.accounting
                .as_mut()
                .unwrap()
                .hit(attribution::Source::Projectile, 20000.);
            b.kill_enemy(id, attribution::Source::Projectile).unwrap();
        }
        assert!(!b.flush_parting(2, s.rules).unwrap());
        assert_eq!(
            (b.shield_saves, b.enemy_attacks, b.survival.hp),
            (1, 2, 999.)
        );
        assert!((b.enemy[&3].body.unwrap().point.norm2().sqrt() - before - 4.).abs() < 1e-12);
        assert_eq!(
            (
                b.energy_shield_repel.unwrap().activations,
                b.energy_shield_repel.unwrap().moved
            ),
            (1, 1)
        );
        assert_eq!(b.fleet.as_ref().unwrap().metrics.parting_pending, 0);
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn es_repel_after_retaliation_keeps_pending_scatter_children_in_normal_phase() {
        let mut s = es_repel_scenario();
        s.rules.thorns = 1.;
        let p = typed_plan(s, 1, "0\tScatter\t2\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t100\t20\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=3 {
            b.step(tick).unwrap();
        }
        assert_eq!(
            (b.shield_saves, b.spawned, b.killed, b.enemy.len()),
            (1, 4, 1, 3)
        );
        assert_eq!(b.energy_shield_repel.unwrap().moved, 1);
        assert!(b.pending_children.is_empty());
        for e in b
            .enemy
            .values()
            .filter(|e| e.kind() == Some(roster::Kind::ScatterChild))
        {
            assert!((e.body.unwrap().point.norm2().sqrt() - 1.).abs() < 1e-12);
        }
        assert!(b.enemy[&2].body.unwrap().point.norm2().sqrt() > 10.);
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn sw_blast_off_preserves_exact_legacy_outcome_json() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.rules.second_wind_ticks = 20;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1000.,
            damage: 200.,
        }];
        let outcome = both(s, &table, c);
        assert!(outcome.second_wind_blast.is_none());
        assert_eq!(
            outcome.json(),
            r#"{"model":"experimental-event-v2","scope":"hypothetical-not-game-calibrated","end":"HORIZON","wave":1,"tick":10,"health":50,"spawned":1,"killed":0,"remaining":1,"cl_hits":0,"cl_procs":0,"shock_hits":0,"smite_damage":0,"cl_damage":0,"incoming":0,"recoveries":0,"enemy_attacks":3,"event_ticks":4,"projectile_damage":0,"thorns_damage":0,"dome_blocked":0,"death_defies":0,"shield_saves":0,"second_winds":1,"dropped_spawns":0}"#
        );
        s.second_wind_blast = true;
        s.rules.second_wind_ticks = 0;
        assert!(s
            .validate()
            .unwrap_err()
            .contains("requires enabled Second Wind"));
    }
    fn sw_blast_scenario() -> Scenario {
        let mut s = elite_scenario();
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        s.rules.thorns = 1.;
        s.rules.armor = 99;
        s.rules.second_wind_ticks = 20;
        s.accounting = true;
        s.second_wind_blast = true;
        s.active_cards = Some(vampire_source_cards());
        s
    }
    #[test]
    fn sw_blast_real_hit_clears_all_armor_and_same_tick_attacks_before_thorns() {
        let s = sw_blast_scenario();
        let p = typed_plan(
            s,
            1,
            "0\tBasic\t1\t1\t3\t1\t1\t0\t10\t0\t1\t1\n0\tBoss\t2\t1\t3\t1\t1\t0\t10\t0\t1\t1",
        );
        let table = [Stat {
            hp: 1000.,
            damage: 2000.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &table, c, &p);
        assert_eq!(
            (a.second_winds, a.enemy_attacks, a.killed, a.remaining),
            (1, 1, 2, 0)
        );
        assert_eq!(a.hp, 500.);
        assert_eq!(a.thorns_damage, 0.);
        assert_eq!(
            a.second_wind_blast,
            Some(second_wind_blast::Metrics {
                activations: 1,
                kills: 2,
                hp_removed: 3000.
            })
        );
        let ledger = a.accounting.unwrap();
        assert_eq!(
            ledger.row(attribution::Source::SecondWindBlast),
            attribution::Row {
                kills: 2,
                hp_removed: 3000.
            }
        );
        assert_eq!(
            ledger.row(attribution::Source::Thorns),
            attribution::Row::default()
        );
        assert_eq!(
            ledger.row(attribution::Source::Nuke),
            attribution::Row::default()
        );
        assert_eq!(
            (
                a.active_cards.unwrap().nuke_activations,
                a.active_cards.unwrap().nuke_kills
            ),
            (0, 0)
        );
        assert!(a.json().contains("\"second_wind_blast\""));
    }
    #[test]
    fn sw_blast_does_not_trigger_for_dd_or_energy_shield() {
        for dd in [false, true] {
            let mut s = sw_blast_scenario();
            s.rules.thorns = 0.;
            s.rules.dd = if dd { 1. } else { 0. };
            s.rules.shield_charges = if dd { 0 } else { 1 };
            s.rules.shield_ticks = 100;
            let p = typed_plan(s, 1, "0\tBasic\t1\t1\t3\t1\t1\t0\t10\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 2000.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let a = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap()
                .simulate_until("event", Some(3))
                .unwrap();
            assert_eq!((a.second_winds, a.remaining), (0, 1));
            assert_eq!(
                a.second_wind_blast,
                Some(second_wind_blast::Metrics::default())
            );
            assert_eq!(
                (a.death_defies, a.shield_saves),
                if dd { (1, 0) } else { (0, 1) }
            );
        }
    }
    #[test]
    fn sw_blast_vampire_source_clears_snapshot_before_garlic_or_second_vampire() {
        let mut s = sw_blast_scenario();
        s.vampire_drain_source_policy = true;
        let e = s.spatial.as_mut().unwrap().elite.as_mut().unwrap();
        e.drain_fraction = 1.;
        e.garlic_fraction = 1.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t1\t1\t1\t100\t10\t0\t1\t1\n0\tVampire\t2\t1\t1\t1\t1\t100\t10\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let a = typed_both(s, &table, c, &p);
        assert_eq!((a.second_winds, a.killed, a.hp), (1, 2, 500.));
        assert_eq!(a.roster.unwrap().vampire_pulses, 1);
        assert_eq!(a.roster.unwrap().garlic_damage, 0.);
        assert_eq!(
            a.accounting.unwrap().row(attribution::Source::GarlicThorns),
            attribution::Row::default()
        );
        assert_eq!(a.second_wind_blast.unwrap().hp_removed, 4000.);
    }
    #[test]
    fn sw_blast_scatter_children_join_only_after_the_current_snapshot() {
        let s = sw_blast_scenario();
        let p = typed_plan(s, 1, "0\tBasic\t1\t1\t3\t1\t1\t0\t10\t0\t1\t1\n0\tScatter\t2\t1\t0.001\t1\t1\t100\t10\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 2000.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=3 {
            assert_eq!(b.step(tick).unwrap(), None);
        }
        assert_eq!((b.spawned, b.killed, b.enemy.len()), (4, 2, 2));
        assert!(b.pending_children.is_empty());
        assert!(b
            .enemy
            .values()
            .all(|e| e.kind() == Some(roster::Kind::ScatterChild) && e.target.hp == 1000.));
        assert_eq!(b.second_wind_blast.unwrap().kills, 2);
        assert_eq!(b.second_wind_blast.unwrap().hp_removed, 3000.);
        assert!(b.next() >= b.tick);
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn sw_blast_preserves_a_same_phase_corpses_original_attribution() {
        let s = sw_blast_scenario();
        let p = typed_plan(s, 1, "0\tBasic\t1\t1\t0.001\t1\t1\t100\t10\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t100\t10\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().target.hp = 0.;
        b.accounting
            .as_mut()
            .unwrap()
            .hit(attribution::Source::Thorns, 1000.);
        b.second_winds = 1;
        b.apply_second_wind_blast().unwrap();
        assert!(b.enemy.contains_key(&1));
        b.kill_enemy(1, attribution::Source::Thorns).unwrap();
        assert_eq!(b.second_wind_blast.unwrap().kills, 1);
        assert_eq!(
            b.accounting
                .unwrap()
                .row(attribution::Source::SecondWindBlast),
            attribution::Row {
                kills: 1,
                hp_removed: 1000.
            }
        );
        assert_eq!(
            b.accounting.unwrap().row(attribution::Source::Thorns),
            attribution::Row {
                kills: 1,
                hp_removed: 1000.
            }
        );
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn sw_blast_parting_clear_drains_new_leader_bolts_under_tower_sw_immunity() {
        let mut s = fleet_scenario();
        s.health = 1000.;
        s.rules.second_wind_ticks = 20;
        s.second_wind_blast = true;
        let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tBasic\t1\t1\t0.001\t1\t1\t100\t10\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 2000.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        for tick in 0..=2 {
            b.step(tick).unwrap();
        }
        assert!(b.enemy[&1].fleet.reached && b.enemy[&2].fleet.reached);
        b.enemy.get_mut(&1).unwrap().target.hp = 0.;
        b.accounting
            .as_mut()
            .unwrap()
            .hit(attribution::Source::Projectile, 20000.);
        b.kill_enemy(1, attribution::Source::Projectile).unwrap();
        assert!(!b.flush_parting(2, s.rules).unwrap());
        let m = b.fleet.as_ref().unwrap().metrics;
        assert_eq!(
            (m.parting_queued, m.parting_bolts, m.parting_pending),
            (2, 2, 0)
        );
        assert_eq!(
            (b.second_winds, b.survival.hp, b.enemy_attacks),
            (1, 500., 2)
        );
        assert_eq!(
            b.second_wind_blast,
            Some(second_wind_blast::Metrics {
                activations: 1,
                kills: 2,
                hp_removed: 21000.
            })
        );
        assert!(b.fleet.as_ref().unwrap().pending.is_empty());
        assert!(b.finish(End::Observation).is_ok());
    }
    #[test]
    fn sw_blast_new_parting_bolt_preserves_existing_wall_invulnerability_policy() {
        for invincibility in [0, 5] {
            let mut s = fleet_scenario();
            s.health = 1000.;
            s.rules.second_wind_ticks = 20;
            s.second_wind_blast = true;
            let mut wall_config = wall::fixture();
            wall_config.invincibility = invincibility;
            s.wall = Some(wall_config);
            let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 2000.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            for tick in 0..=2 {
                b.step(tick).unwrap();
            }
            assert!(b.enemy[&1].fleet.reached && b.enemy[&2].fleet.reached);
            b.wall
                .as_mut()
                .unwrap()
                .receive(wall_config, 2, 1, 1e9, 0.)
                .unwrap();
            assert!(!b.wall.as_ref().unwrap().standing());
            b.enemy.get_mut(&1).unwrap().target.hp = 0.;
            b.accounting
                .as_mut()
                .unwrap()
                .hit(attribution::Source::Projectile, 20000.);
            b.kill_enemy(1, attribution::Source::Projectile).unwrap();
            assert!(!b.flush_parting(2, s.rules).unwrap());
            assert_eq!(
                (b.second_winds, b.survival.hp, b.survival.immune_until),
                (1, 500., 22)
            );
            assert_eq!(b.second_wind_blast.unwrap().kills, 1);
            let w = b.wall.as_ref().unwrap();
            assert_eq!(w.metrics.second_wind_rebuilds, 1);
            assert_eq!(w.standing(), invincibility > 0);
            assert_eq!(w.metrics.hp, if invincibility > 0 { 500. } else { 0. });
            let f = b.fleet.as_ref().unwrap();
            assert_eq!(
                (
                    f.metrics.parting_queued,
                    f.metrics.parting_bolts,
                    f.metrics.parting_pending
                ),
                (2, 2, 0)
            );
            assert_eq!(
                f.metrics.bolt_wall_hp,
                if invincibility > 0 { 0. } else { 500. }
            );
            assert_eq!(f.metrics.bolt_tower_hp, 0.);
            assert!(b.finish(End::Observation).is_ok());
        }
    }
    #[test]
    fn nuke_clears_current_basic_and_boss_ignoring_armor_with_exact_accounting() {
        let mut s = uw_profile_scenario();
        s.accounting = true;
        s.rules.projectile = 0.;
        s.rules.armor = 4;
        let mut c = combat();
        c[10] = 0.;
        s.active_cards = Some(active_cards::Config {
            demon: None,
            nuke: Some(active_cards::Nuke {
                first_wave: 2,
                recharge_waves: 300,
                radiation_interval: 2.,
                radiation_waves: 300,
                protection: 0,
                protects_wall: true,
            }),
            slow_aura_interval: 1.,
            slow_aura_speed_reduction: 0.,
            second_wind_recharge: 0,
            second_wind_regen: 1.,
            second_wind_regen_waves: 1,
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let plan=typed_plan(s,3,"0\tBasic\t1\t1\t0.001\t1\t1\t0\t20\t0\t1\t1\n0\tBoss\t2\t1\t0.001\t1\t1\t0\t20\t0\t1\t1");
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap();
        b.step(0).unwrap();
        assert_eq!(b.enemy.len(), 2);
        let hp = b.enemy.values().map(|e| e.target.hp).sum::<f64>();
        step_profile_until(&mut b, s.wave_ticks);
        assert_eq!(b.enemy.len(), 0);
        let m = b.active_cards.unwrap().metrics;
        assert_eq!((m.nuke_activations, m.nuke_hits, m.nuke_kills), (1, 2, 2));
        assert_eq!(m.nuke_hp_removed, hp);
        assert_eq!(
            b.accounting.unwrap().row(attribution::Source::Nuke),
            attribution::Row {
                kills: 2,
                hp_removed: hp
            }
        );
        assert!(b.accounting.unwrap().valid(b.killed));
    }
    #[test]
    fn active_card_recharge_uses_landed_waves_and_demon_does_not_charge_berserker_base() {
        let mut s = uw_profile_scenario();
        let mut cfg = active_card_config();
        cfg.demon.as_mut().unwrap().first_wave = 2;
        cfg.demon.as_mut().unwrap().recharge_waves = 3;
        s.active_cards = Some(cfg);
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 20];
        let mut b = Battle::new(s, &table, combat()).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.active_cards.unwrap().metrics.demon_activations, 0);
        step_profile_until(&mut b, s.wave_ticks);
        assert_eq!(b.wave, 10);
        assert_eq!(b.active_cards.unwrap().metrics.demon_activations, 1);
        assert_eq!(b.berserker_reference_damage(), s.rules.projectile);
        assert_eq!(b.tower_damage_scale(), 6.);
        assert!(b.survival.immune_until > b.tick);
    }

    #[test]
    fn slow_aura_and_radiation_slow_ray_charge_and_repeated_attack_without_movement_change() {
        let mut s = uw_profile_scenario();
        let cfg = active_cards::Config {
            demon: None,
            nuke: Some(active_cards::Nuke {
                first_wave: 1,
                recharge_waves: 300,
                radiation_interval: 2.,
                radiation_waves: 300,
                protection: 0,
                protects_wall: true,
            }),
            slow_aura_interval: 1.5,
            slow_aura_speed_reduction: 0.,
            second_wind_recharge: 0,
            second_wind_regen: 1.,
            second_wind_regen_waves: 1,
        };
        s.active_cards = Some(cfg);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 5];
        let plan = typed_plan(s, 5, "0\tRay\t1\t1\t0.001\t1\t2\t10\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&plan))
            .unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 2., y: 0. };
        step_profile_until(&mut b, 1);
        assert_eq!(b.enemy[&1].next_attack, 31);
        assert_eq!(b.enemy[&1].body.unwrap().point.norm2(), 4.);
        step_profile_until(&mut b, 31);
        assert_eq!(b.enemy[&1].next_attack, 91);
        assert_eq!(b.enemy_attacks, 1);
        assert_eq!(b.active_cards.unwrap().metrics.slowed_attack_schedules, 2);
    }

    fn ordnance_rows(rows: &[(u32, f64, u32)]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier\tdw_extra_effect_waves\tspotlight_bonus_multiplier\trend_chance\trend_increment\tsm_quantity_extra\tps_radius_multiplier\tilm_extra_count\n".to_string();
        for (i, (sm, ps, ilm)) in rows.iter().enumerate() {
            text.push_str(&format!("{}\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t0\t1\t0\t0\t{sm}\t{ps}\t{ilm}\n",i+1));
        }
        profile::Profile::parse(&text, rows.len()).unwrap()
    }
    #[test]
    fn ordnance_profile_neutral_keeps_full_v6_outcome_and_disabled_uw_off() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let old = rend_rows(&[(0., 0.); 3]);
        let neutral = ordnance_rows(&[(0, 1., 0); 3]);
        for seed in [1, 813100] {
            let mut s = uw_profile_scenario();
            s.seed = seed;
            s.ordnance = Some(ordnance::fixture());
            s.support = mines_scenario().support;
            assert_eq!(
                profiled_both(s, &table, combat(), &old),
                profiled_both(s, &table, combat(), &neutral)
            );
        }
        let s = uw_profile_scenario();
        let perks = ordnance_rows(&[(4, 1.5, 6); 3]);
        assert_eq!(
            profiled_both(s, &table, combat(), &neutral),
            profiled_both(s, &table, combat(), &perks)
        );
    }
    #[test]
    fn ordnance_profile_validates_effective_quantity_radius_and_extra_ring() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 1];
        let mut s = uw_profile_scenario();
        s.ordnance = Some(ordnance::fixture());
        let invalid_quantity = ordnance_rows(&[(63, 1., 0)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&invalid_quantity)).is_err());
        let invalid_radius = ordnance_rows(&[(0, 1e6, 0)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&invalid_radius)).is_err());
        s.ordnance = None;
        s.support = mines_scenario().support;
        s.support
            .as_mut()
            .unwrap()
            .mines
            .as_mut()
            .unwrap()
            .extra_ring = 0.;
        let ring = ordnance_rows(&[(0, 1., 6)]);
        assert!(Battle::with_profile(s, &table, combat(), Some(&ring)).is_err());
    }
    #[test]
    fn ordnance_perks_preserve_pending_volley_zone_and_armed_mine() {
        let mut s = uw_profile_scenario();
        let mut cfg = ordnance::fixture();
        let ps = cfg.swamp.as_mut().unwrap();
        ps.cd = 12;
        ps.duration = 14;
        ps.radius = 1.;
        ps.center = 0.;
        let sm = cfg.missiles.as_mut().unwrap();
        sm.cd = 6;
        sm.quantity = 2;
        sm.gap = 5;
        s.ordnance = Some(cfg);
        s.support = mines_scenario().support;
        let mines = s.support.as_mut().unwrap().mines.as_mut().unwrap();
        mines.cd = 12;
        mines.initial_armed = true;
        mines.trigger = 0.001;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let profile = ordnance_rows(&[(0, 1., 0), (4, 1.5, 6), (4, 1.5, 6)]);
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::with_profile(s, &table, c, Some(&profile)).unwrap();
        b.step(0).unwrap();
        assert_eq!(b.support.as_ref().unwrap().armed_at(0), Some(0));
        let p = spatial::Point { x: 1.25, y: 0. };
        step_profile_until(&mut b, 10);
        assert_eq!(b.profile_ordnance.sm_quantity_extra, 4);
        assert_eq!(b.ordnance.as_ref().unwrap().mask(p), 0); // Existing zone remains radius1.
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.sm_scheduled, 2);
        assert_eq!(b.support.as_ref().unwrap().metrics.ilm_armed, 1); // No early extra-ring fill.
        step_profile_until(&mut b, 11);
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.sm_launched, 2); // Old volley kept.
        step_profile_until(&mut b, 12);
        assert_ne!(b.ordnance.as_ref().unwrap().mask(p), 0);
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.sm_scheduled, 8); // New volley2+4.
        assert_eq!(b.support.as_ref().unwrap().metrics.ilm_armed, 7);
        assert_eq!(b.support.as_ref().unwrap().armed_at(0), Some(0)); // Charge age retained.
        assert_eq!(b.support.as_ref().unwrap().armed_at(1), Some(12));
        profiled_both(s, &table, c, &profile);
    }
    #[test]
    fn ordnance_skipped_transient_rows_do_not_activate_perks() {
        let mut s = uw_profile_scenario();
        s.ordnance = Some(ordnance::fixture());
        s.progression = Some(progression::Config {
            sprint_until: 10,
            skip: 0.,
            double: 0.,
            spawn_ticks: 5,
            policy: progression::SkipPolicy::Independent,
            sprint_stop_on_save: false,
        });
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 10];
        let mut rows = [(0, 1., 0); 10];
        rows[9] = (4, 1.5, 6);
        let direct = ordnance_rows(&rows);
        rows[1..9].fill((60, 1000., 0));
        let skipped = ordnance_rows(&rows);
        assert_eq!(
            profiled_both(s, &table, combat(), &direct),
            profiled_both(s, &table, combat(), &skipped)
        );
    }
    #[test]
    fn spotlight_missile_targets_lit_enemy_and_shares_sm_damage_path() {
        let mut s = uw_profile_scenario();
        s.accounting = true;
        let u = s.uw.as_mut().unwrap();
        u.sl_angle = 30.;
        u.sl_turn = 0.;
        let mut cfg = ordnance::fixture();
        cfg.swamp = None;
        cfg.spotlight_missiles = Some(ordnance::SpotlightMissiles {
            interval: 5,
            first: 1,
        });
        let sm = cfg.missiles.as_mut().unwrap();
        sm.cd = 100;
        sm.speed = 20.;
        sm.blast = 0.;
        s.ordnance = Some(cfg);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 5., y: 0. };
        let mut dark = b.enemy[&1].clone();
        dark.body.as_mut().unwrap().point = spatial::Point { x: -5., y: 0. };
        b.enemy.insert(2, dark);
        b.spawned = 2;
        step_profile_until(&mut b, 2);
        assert_eq!(b.enemy[&1].missile_hits, 1);
        assert_eq!(b.enemy[&2].missile_hits, 0);
        assert_eq!(
            b.ordnance
                .as_ref()
                .unwrap()
                .metrics
                .spotlight
                .unwrap()
                .launched,
            1
        );
        assert!(b.ordnance.as_ref().unwrap().snapshot().valid());
        s.uw.as_mut().unwrap().sl_count = 0;
        assert!(s.validate().is_err());
    }

    #[test]
    fn swamp_rend_scales_poison_only_and_uses_existing_enemy_stack() {
        let mut s = ordnance_scenario();
        s.uw.as_mut().unwrap().sl_count = 0;
        let cfg = s.ordnance.as_mut().unwrap();
        cfg.ps_rend_fraction = 0.9;
        cfg.ps_rend_additional_types = 11;
        cfg.swamp.as_mut().unwrap().radius = 0.01;
        cfg.missiles.as_mut().unwrap().cd = 100;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 1];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().rend = 5.;
        let before = b.ordnance.as_ref().unwrap().metrics.ps_hp;
        b.ordnance_hit(1, 10., attribution::Source::PoisonSwamp)
            .unwrap();
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.ps_hp - before, 46.);
        b.ordnance_hit(1, 10., attribution::Source::SmartMissiles)
            .unwrap();
        assert_eq!(b.ordnance.as_ref().unwrap().metrics.sm_hp, 10.);
        assert_eq!(b.enemy[&1].rend, 5.);
    }
    fn survival_trace_rng(b: &Battle<'_>) -> [u64; 20] {
        [
            b.penalty_rng.0,
            b.fleet_rng.0,
            b.mine_rng.0,
            b.reward_rng.0,
            b.ordnance_rng.0,
            b.rend_rng.0,
            b.rapid_rng.0,
            b.projectile_rng.0,
            b.crit_rng.0,
            b.ultimate_rng.0,
            b.wave_skip_rng.0,
            b.spawn_rng.0,
            b.knockback_rng.0,
            b.cl_rng.0,
            b.shock_rng.0,
            b.package_rng.0,
            b.smite_rng.0,
            b.dd_rng.0,
            b.dc_rng.0,
            b.boss_rng.0,
        ]
    }
    fn survival_trace_assert_parity(off: Outcome, mut on: Outcome) -> survival_trace::Trace {
        assert!(off.survival_trace.is_none());
        assert!(!off.json().contains("\"survival_trace\""));
        let trace = on.survival_trace.take().unwrap();
        assert_eq!(on, off);
        assert_eq!(on.json(), off.json());
        on.survival_trace = Some(trace);
        let mut expected = off.json();
        expected.pop();
        expected.push_str(&format!(",\"survival_trace\":{}}}", trace.json()));
        assert_eq!(on.json(), expected);
        trace
    }
    #[test]
    fn survival_trace_legacy_first_shield_fatal_and_full_json_parity() {
        let mut s = scenario();
        s.rules.projectile = 0.;
        s.rules.shield_charges = 1;
        s.rules.shield_ticks = 100;
        let mut c = combat();
        c[10] = 0.;
        let table = [Stat {
            hp: 1000.,
            damage: 200.,
        }];
        let off = both(s, &table, c);
        assert_eq!(off.end, End::Dead);
        assert_eq!(off.tick, 5);
        s.survival_trace = true;
        let trace = survival_trace_assert_parity(off, both(s, &table, c));
        let first = trace.first_shield.unwrap();
        assert_eq!((first.tick, first.wave, first.attacker_id), (2, 1, Some(1)));
        assert_eq!(first.attacker_kind, None); // Untyped is not silently called Basic.
        assert_eq!(first.phase, survival_trace::Phase::Attack);
        assert!(trace.first_death_defy.is_none() && trace.first_second_wind.is_none());
        let fatal = trace.fatal.unwrap();
        assert_eq!((fatal.site.tick, fatal.site.attacker_id), (5, Some(1)));
        assert_eq!(fatal.site.phase, survival_trace::Phase::Attack);
        assert_eq!(
            (
                fatal.before.health,
                fatal.before.raw_to_survival,
                fatal.hp_removed
            ),
            (100., 200., 100.)
        );
        assert!(!fatal.before.wall_standing);
    }
    #[test]
    fn survival_trace_typed_ray_fatal_records_kind_and_preserves_outcome() {
        let mut s = elite_scenario();
        s.wave_ticks = 30;
        s.rules.projectile = 0.;
        s.rules.thorns = 0.;
        let p = typed_plan(s, 1, "0\tRay\t1\t1\t2\t20\t6\t3\t100\t0\t1\t1");
        let table = [Stat {
            hp: 1000.,
            damage: 2000.,
        }];
        let mut c = combat();
        c[10] = 0.;
        let off = typed_both(s, &table, c, &p);
        assert_eq!(off.end, End::Dead);
        let tick = off.tick;
        s.survival_trace = true;
        let trace = survival_trace_assert_parity(off, typed_both(s, &table, c, &p));
        let fatal = trace.fatal.unwrap();
        assert_eq!(
            (
                fatal.site.tick,
                fatal.site.attacker_kind,
                fatal.site.attacker_id
            ),
            (tick, Some(roster::Kind::Ray), Some(1))
        );
        assert_eq!(fatal.site.phase, survival_trace::Phase::Attack);
        assert!(
            trace.first_shield.is_none()
                && trace.first_death_defy.is_none()
                && trace.first_second_wind.is_none()
        );
    }
    #[test]
    fn survival_trace_vampire_fatal_preserves_bypass_context_and_outcome() {
        let mut s = elite_scenario();
        s.vampire_drain_source_policy = true;
        s.wave_ticks = 20;
        s.rules.projectile = 0.;
        s.rules.shield_charges = 2;
        s.rules.shield_ticks = 100;
        s.rules.dome_block = 0.85;
        s.rules.dome_amp = 0.5;
        s.rules.dome_cd = 1;
        s.wall = Some(wall::fixture());
        s.spatial
            .as_mut()
            .unwrap()
            .elite
            .as_mut()
            .unwrap()
            .drain_fraction = 1.;
        let p = typed_plan(s, 1, "0\tVampire\t2\t1\t2\t20\t1\t100\t20\t0\t1\t1");
        let mut c = combat();
        c[10] = 0.;
        c[30] = 98.;
        c[31..35].fill(0.1);
        c[35] = 1e20;
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        let off = typed_both(s, &table, c, &p);
        assert_eq!(off.end, End::Dead);
        s.survival_trace = true;
        let trace = survival_trace_assert_parity(off, typed_both(s, &table, c, &p));
        let fatal = trace.fatal.unwrap();
        assert_eq!(
            (
                fatal.site.attacker_kind,
                fatal.site.attacker_id,
                fatal.site.phase
            ),
            (
                Some(roster::Kind::Vampire),
                Some(1),
                survival_trace::Phase::VampireDrain
            )
        );
        assert!(fatal.before.wall_standing);
        assert_eq!(fatal.before.shield_meter, 200);
        assert_eq!(
            (
                fatal.before.health,
                fatal.before.raw_to_survival,
                fatal.hp_removed
            ),
            (s.health, s.health, s.health)
        );
        assert!(trace.first_shield.is_none());
    }
    #[test]
    fn survival_trace_dd_then_sw_is_captured_before_blast_without_rng_changes() {
        let run = |enabled| {
            let mut s = elite_scenario();
            s.vampire_drain_source_policy = true;
            s.survival_trace = enabled;
            s.wave_ticks = 30;
            s.rules.projectile = 0.;
            s.rules.dd = 1.;
            s.rules.shield_charges = 2;
            s.rules.shield_ticks = 100;
            s.rules.second_wind_ticks = 12;
            s.second_wind_blast = true;
            s.accounting = true;
            let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t100\t20\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            b.step(0).unwrap();
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: 6., y: 0. };
            b.enemy.get_mut(&1).unwrap().next_drain = 1;
            b.survival.hp = 1.;
            b.tick = 1;
            assert!(!b.drain_vampires(1, s.rules).unwrap());
            assert_eq!((b.death_defies, b.second_winds), (1, 0));
            let mut failed_dd = s.rules;
            failed_dd.dd = 0.;
            b.tick = 3;
            assert!(!b.drain_vampires(3, failed_dd).unwrap());
            assert_eq!((b.death_defies, b.second_winds), (1, 1));
            assert!(b.enemy.is_empty());
            assert_eq!(b.survival.hp, 500.);
            (b.finish(End::Observation).unwrap(), survival_trace_rng(&b))
        };
        let (off, rng_off) = run(false);
        let (on, rng_on) = run(true);
        assert_eq!(rng_on, rng_off);
        let trace = survival_trace_assert_parity(off, on);
        let dd = trace.first_death_defy.unwrap();
        let sw = trace.first_second_wind.unwrap();
        assert_eq!((dd.tick, sw.tick), (1, 3));
        for site in [dd, sw] {
            assert_eq!(
                (site.attacker_kind, site.attacker_id, site.phase),
                (
                    Some(roster::Kind::Vampire),
                    Some(1),
                    survival_trace::Phase::VampireDrain
                )
            );
        }
        assert!(trace.first_shield.is_none() && trace.fatal.is_none());
    }
    #[test]
    fn survival_trace_fleet_parting_records_null_id_and_exact_rng_parity() {
        let run = |enabled| {
            let mut s = fleet_scenario();
            s.survival_trace = enabled;
            s.health = 1.;
            s.rules.shield_charges = 1;
            s.rules.shield_ticks = 100;
            s.energy_shield_repel = 0.5;
            let p = fleet_plan(s, 1, "0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1\n0\tOvercharge\t20\t1\t2\t100\t6\t100\t3\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            for tick in 0..=2 {
                b.step(tick).unwrap();
            }
            for id in [1, 2] {
                b.enemy.get_mut(&id).unwrap().target.hp = 0.;
                b.accounting
                    .as_mut()
                    .unwrap()
                    .hit(attribution::Source::Projectile, 20000.);
                b.kill_enemy(id, attribution::Source::Projectile).unwrap();
            }
            assert!(b.flush_parting(2, s.rules).unwrap());
            assert_eq!((b.shield_saves, b.enemy_attacks, b.survival.hp), (1, 2, 0.));
            (b.finish(End::Dead).unwrap(), survival_trace_rng(&b))
        };
        let (off, rng_off) = run(false);
        let (on, rng_on) = run(true);
        assert_eq!(rng_on, rng_off);
        let trace = survival_trace_assert_parity(off, on);
        for site in [trace.first_shield.unwrap(), trace.fatal.unwrap().site] {
            assert_eq!(
                (site.tick, site.attacker_kind, site.attacker_id, site.phase),
                (
                    2,
                    Some(roster::Kind::Overcharge),
                    None,
                    survival_trace::Phase::FleetParting
                )
            );
        }
    }
    #[test]
    fn survival_trace_nonlethal_es_repel_preserves_outcome_and_all_rng_streams() {
        let run = |enabled| {
            let mut s = es_repel_scenario();
            s.survival_trace = enabled;
            let p = typed_plan(s, 1, "0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1\n0\tBasic\t1\t1\t3\t1\t1\t0\t100\t0\t1\t1");
            let table = [Stat {
                hp: 1000.,
                damage: 1.,
            }];
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c)
                .unwrap()
                .with_roster(Some(&p))
                .unwrap();
            for tick in 0..=3 {
                assert_eq!(b.step(tick).unwrap(), None);
            }
            assert_eq!(
                (b.shield_saves, b.enemy_attacks, b.survival.hp),
                (1, 1, 1000.)
            );
            assert_eq!(b.energy_shield_repel.unwrap().moved, 2);
            (b.finish(End::Observation).unwrap(), survival_trace_rng(&b))
        };
        let (off, rng_off) = run(false);
        let (on, rng_on) = run(true);
        assert_eq!(rng_on, rng_off);
        let trace = survival_trace_assert_parity(off, on);
        let first = trace.first_shield.unwrap();
        assert_eq!(
            (first.tick, first.attacker_kind, first.phase),
            (3, Some(roster::Kind::Basic), survival_trace::Phase::Attack)
        );
        assert!(trace.fatal.is_none());
    }

    fn c14_rows(extra: &[u64]) -> profile::Profile {
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs\tattack_speed_stat\tmultishot_targets\tbounce_hops\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier\tdw_extra_effect_waves\tspotlight_bonus_multiplier\trend_chance\trend_increment\tsm_quantity_extra\tps_radius_multiplier\tilm_extra_count\tcf_duration_extra_ticks\n".to_string();
        for (i, x) in extra.iter().enumerate() {
            text.push_str(&format!("{}\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t0\t1\t0\t0\t0\t1\t0\t{x}\n",i+1));
        }
        profile::Profile::parse(&text, extra.len()).unwrap()
    }
    fn c14_scenario() -> Scenario {
        let mut s = uw_profile_scenario();
        s.spatial.as_mut().unwrap().field = spatial::Field {
            cooldown: 1,
            duration: 1,
            radius: 10.,
            slow: 0.,
        };
        s.chrono_loop = Some(chrono_loop::Config {
            radial: 0.95,
            radians_per_tick: 0.00025,
        });
        s
    }
    #[test]
    fn c14_disabled_and_neutral_profile_preserve_complete_outcome_and_json() {
        let old = ordnance_rows(&[(0, 1., 0); 4]);
        let neutral = c14_rows(&[0; 4]);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 4];
        for seed in [17, 813100] {
            let mut s = c14_scenario();
            s.chrono_loop = None;
            s.seed = seed;
            s.spawn_gap = 3;
            let a = profiled_both(s, &table, combat(), &old);
            let b = profiled_both(s, &table, combat(), &neutral);
            assert_eq!(a, b);
            assert_eq!(a.json(), b.json());
            assert!(a.chrono_loop.is_none());
            assert!(!a.json().contains("\"chrono_loop\""));
            assert!(s.chrono_loop.is_none());
        }
    }
    #[test]
    fn c14_profile_duration_is_adopted_at_landed_wave_and_recast_only() {
        let mut s = c14_scenario();
        s.chrono_loop = None;
        s.spatial.as_mut().unwrap().field.cooldown = 20;
        s.spatial.as_mut().unwrap().field.duration = 15;
        let p = c14_rows(&[0, 0, 0, 1500, 1500, 1500, 1500, 1500]);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 8];
        let mut b = Battle::with_profile(s, &table, combat(), Some(&p)).unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 30);
        assert_eq!(b.profile_cf_duration_extra, 1500);
        assert_eq!(b.effective_geometry().unwrap().field.duration, 1515);
        assert!(b.uw.as_ref().unwrap().view(34).cf);
        assert!(!b.uw.as_ref().unwrap().view(35).cf);
        step_profile_until(&mut b, 40);
        assert!(b.uw.as_ref().unwrap().view(1554).cf);
        assert!(!b.uw.as_ref().unwrap().view(1555).cf);
        let mut missing = s;
        missing.uw = None;
        assert!(Battle::with_profile(missing, &table, combat(), Some(&p)).is_err());
        let mut zero_duration = s;
        zero_duration.spatial.as_mut().unwrap().field.duration = 0;
        assert!(Battle::with_profile(zero_duration, &table, combat(), Some(&p)).is_err());
        let mut overflow = s;
        overflow.spatial.as_mut().unwrap().field.duration = 100_000_000;
        assert!(Battle::with_profile(overflow, &table, combat(), Some(&p)).is_err());
    }
    #[test]
    fn source_bh_perk_changes_future_activations_only() {
        let mut s = uw_profile_scenario();
        let g = s.spatial.as_mut().unwrap();
        g.hole.count = 1;
        g.hole.cooldown = 20;
        g.hole.duration = 15;
        g.hole.radius = 1.;
        g.hole.center_radius = (g.contact_radius + g.spawn_radius) / 2.;
        g.hole.pull_per_tick = 0.1;
        s.source_bh_perk_wave = 4;
        s.source_bh_perk_ticks = 12;
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 8];
        let mut b = Battle::new(s, &table, combat()).unwrap();
        b.step(0).unwrap();
        step_profile_until(&mut b, 30);
        assert_eq!(b.bh_perk_ticks(), 12);
        assert_eq!(b.effective_geometry().unwrap().hole.duration, 27);
        assert!(b.uw.as_ref().unwrap().view(34).bh.is_some());
        assert!(b.uw.as_ref().unwrap().view(35).bh.is_none());
        step_profile_until(&mut b, 40);
        assert!(b.uw.as_ref().unwrap().view(66).bh.is_some());
        assert!(b.uw.as_ref().unwrap().view(67).bh.is_none());
        let mut missing = s;
        missing.uw = None;
        assert!(Battle::new(missing, &table, combat()).is_err());
        let mut invalid = s;
        invalid.source_bh_perk_ticks = 0;
        assert!(Battle::new(invalid, &table, combat()).is_err());
        let mut overflow = s;
        overflow.source_bh_perk_ticks = u64::MAX;
        assert!(Battle::new(overflow, &table, combat()).is_err());
    }
    #[test]
    fn c14_chrono_protector_snapshot_and_poison_stun_suppress_both_motions() {
        let s = c14_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let p = typed_plan(
            s,
            3,
            "0\tBasic\t1\t1\t1\t1\t1\t0\t20\t0\t1\t1\n0\tProtector\t1\t1\t1\t1\t1\t0\t20\t3\t.5\t1",
        );
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        for e in b.enemy.values_mut() {
            e.body.as_mut().unwrap().point = spatial::Point { x: 8., y: 0. };
        }
        b.step(1).unwrap();
        assert_eq!(
            b.enemy[&1].body.unwrap().point,
            spatial::Point { x: 7., y: 0. }
        );
        assert_eq!(
            b.enemy[&2].body.unwrap().point,
            spatial::Point { x: 7., y: 0. }
        );
        // Move the Protector away; poison stun independently suppresses the loop.
        b.enemy.get_mut(&2).unwrap().body.as_mut().unwrap().point =
            spatial::Point { x: -8., y: 0. };
        b.enemy.get_mut(&1).unwrap().poison.stunned_until = 3;
        b.step(2).unwrap();
        b.step(3).unwrap();
        assert_eq!(
            b.enemy[&1].body.unwrap().point,
            spatial::Point { x: 7., y: 0. }
        );
        b.step(4).unwrap();
        let point = b.enemy[&1].body.unwrap().point;
        assert!(point.y > 0.);
        assert!((point.norm2().sqrt() - 6.05).abs() < 1e-12);
    }
    #[test]
    fn c14_chrono_moves_knockback_immune_boss_and_ray_without_resetting_ray_charge() {
        let s = c14_scenario();
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 3];
        let p = typed_plan(
            s,
            3,
            "0\tRay\t1\t1\t1\t1\t6\t5\t2\t0\t1\t1\n0\tBoss\t1\t1\t1\t1\t1\t0\t20\t0\t1\t1",
        );
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c)
            .unwrap()
            .with_roster(Some(&p))
            .unwrap();
        b.step(0).unwrap();
        for e in b.enemy.values_mut() {
            e.body.as_mut().unwrap().point = spatial::Point { x: 10., y: 0. };
        }
        for t in 1..=5 {
            b.step(t).unwrap();
        }
        let ray = b.enemy[&1].body.unwrap().point;
        assert!(ray.y > 0. && b.enemy[&2].body.unwrap().point.y > 0.);
        assert!((ray.norm2().sqrt() - 6.).abs() < 1e-12);
        assert_eq!(b.enemy[&1].next_attack, 10);
        for t in 6..=9 {
            b.step(t).unwrap();
        }
        // Base radial normalization may change the last bit of the direction.
        let stopped = b.enemy[&1].body.unwrap().point;
        assert!(stopped.dist2(ray) < 1e-24);
        assert_eq!(b.enemy[&1].next_attack, 10);
        b.step(10).unwrap();
        assert_eq!(b.enemy[&1].next_attack, 12);
        assert_eq!(b.roster_metrics.as_ref().unwrap().ray_attacks, 1);
        let outcome = b.finish(End::Observation).unwrap();
        let metric = outcome.chrono_loop.unwrap();
        assert!(metric.eligible_moves > 0 && metric.rotations > 0 && metric.valid());
        assert!(outcome
            .json()
            .contains("\"schema\":\"native-chrono-loop-v1\""));
    }

    #[test]
    fn c15_sparse_shots_observe_same_tick_card_and_super_tower_boundaries() {
        let mut s = space_scenario();
        s.wave_ticks = 10;
        s.spawn_gap = 100;
        s.shot_gap = 5;
        s.health = 1e12;
        s.rules.projectile = 2.;
        s.rules.thorns = 0.;
        let g = s.spatial.as_mut().unwrap();
        g.basic_speed = 0.001;
        for ring in &mut g.rings {
            ring.count = 0;
        }
        let mut cards = active_card_config();
        let d = cards.demon.as_mut().unwrap();
        d.first_wave = 2;
        d.duration = 5;
        d.projectile = 7.;
        d.revenge = 3.;
        d.revenge_waves = 2;
        s.active_cards = Some(cards);
        let mut st = st_config();
        st.first = 10;
        st.active = 5;
        st.idle = 5;
        s.super_tower = Some(st);
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 4];
        let mut c = combat();
        c[10] = 0.;
        let mut b = Battle::new(s, &table, c).unwrap();
        b.step(0).unwrap();
        b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point = spatial::Point { x: 5., y: 0. };
        for (tick, increment) in [
            (1, 0.),
            (5, 2.),
            (9, 0.),
            (10, 126.),
            (12, 0.),
            (15, 6.),
            (20, 18.),
            (25, 6.),
            (30, 6.),
            (35, 2.),
        ] {
            let before = b.projectile_damage;
            step_profile_until(&mut b, tick);
            assert_eq!(b.projectile_damage - before, increment, "tick={tick}");
        }
        assert_eq!(b.active_cards.unwrap().metrics.demon_activations, 1);
    }

    #[test]
    fn c15_drain_minimum_preserves_stale_stun_and_exact_expiry_semantics() {
        let table = [Stat {
            hp: 1e12,
            damage: 1.,
        }; 2];
        for policy in [false, true] {
            for stun_source in 0..3 {
                let mut s = elite_scenario();
                s.rules.projectile = 0.;
                s.vampire_drain_source_policy = policy;
                let mut c = combat();
                c[10] = 0.;
                let mut b = Battle::new(s, &table, c).unwrap();
                b.step(0).unwrap();
                let template = b.enemy[&1].clone();
                b.enemy.clear();
                for (id, due, until) in [
                    (1, 9, 0),
                    (2, 10, 11),
                    (3, 10, 10),
                    (4, 12, 0),
                    (5, NEVER, 0),
                ] {
                    let mut e = template.clone();
                    e.next_drain = due;
                    match stun_source {
                        0 => e.poison.stunned_until = until,
                        1 => e.mine_stunned_until = until,
                        _ => e.control.thunder_until = until,
                    }
                    b.enemy.insert(id, e);
                }
                b.tick = 10;
                assert_eq!(b.next_drain(), if policy { 10 } else { 9 });
                b.enemy.remove(&3); // Exact due==expiry was eligible only in the source path.
                assert_eq!(b.next_drain(), if policy { 12 } else { 9 });
                b.enemy.remove(&1);
                assert_eq!(b.next_drain(), if policy { 12 } else { 10 });
                b.tick = 11; // The formerly stunned deadline is now stale, not replayed.
                assert_eq!(b.next_drain(), if policy { 12 } else { 10 });
                b.enemy.remove(&2);
                b.tick = 12;
                assert_eq!(b.next_drain(), 12);
                b.enemy.remove(&4);
                assert_eq!(b.next_drain(), NEVER);
                b.enemy.clear();
                assert_eq!(b.next_drain(), NEVER);
            }
        }
        let plain = Battle::new(scenario(), &table, combat()).unwrap();
        assert_eq!(plain.next_drain(), NEVER);
        let without_elites = Battle::new(space_scenario(), &table, combat()).unwrap();
        assert_eq!(without_elites.next_drain(), NEVER);
    }

    #[test]
    fn c15_micro_outcomes_cover_legacy_neutral_and_enabled_damage_paths() {
        // These short, deterministic outcomes are emitted for an external exact
        // comparison against unmodified C14 production with this same test code.
        let table = [Stat {
            hp: 500.,
            damage: 1.,
        }; 4];
        for seed in [17, 813100] {
            for mode in 0..4 {
                let mut s = if mode == 3 {
                    c14_scenario()
                } else {
                    uw_profile_scenario()
                };
                s.seed = seed;
                s.spawn_gap = 3;
                s.capacity = 64;
                s.rules.projectile = 2.;
                let mut c = combat();
                c[10] = 0.5;
                c[15] = 10.;
                let profile = match mode {
                    1 => Some(ordnance_rows(&[(0, 1., 0); 4])),
                    2 => Some(stat_rows(&[
                        (1., 1., 1.),
                        (1., 1., 2.),
                        (1., 1., 0.5),
                        (1., 1., 3.),
                    ])),
                    3 => Some(c14_rows(&[0, 0, 3, 3])),
                    _ => None,
                };
                if mode != 0 {
                    let mut st = st_config();
                    st.first = 3;
                    st.active = 5;
                    st.idle = 7;
                    if mode == 1 {
                        st.factors = super_tower::Factors::default();
                    }
                    s.super_tower = Some(st);
                }
                if mode >= 2 {
                    let mut cards = active_card_config();
                    let demon = cards.demon.as_mut().unwrap();
                    demon.first_wave = 2;
                    demon.duration = 7;
                    demon.projectile = 300.;
                    demon.revenge_waves = 2;
                    s.active_cards = Some(cards);
                    s.berserker = Some(berserker::Config {
                        kill_fraction: 0.001,
                        viking_ticks: 5,
                    });
                }
                if mode == 3 {
                    s.ordnance = Some(ordnance::fixture());
                    s.support = mines_scenario().support;
                }
                let run = |scheduler| {
                    Battle::with_profile(s, &table, c, profile.as_ref())
                        .unwrap()
                        .simulate(scheduler)
                        .unwrap()
                };
                let a = run("event");
                assert_eq!(a, run("tick"), "mode={mode}, seed={seed}");
                assert_eq!(a.end, End::Horizon);
                assert!(a.projectile_damage > 0. && a.cl_damage > 0.);
                if mode == 3 {
                    assert!(a.chrono_loop.unwrap().eligible_moves > 0);
                }
                println!("C15_OUTCOME damage-{mode}-{seed} {}", a.json());
            }
        }
    }

    #[test]
    fn c15_micro_vampire_outcomes_keep_both_drain_policies_and_rng() {
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        for seed in [17, 813100] {
            let mut previous = None;
            for policy in [false, true] {
                let mut s = elite_scenario();
                s.seed = seed;
                s.wave_ticks = 12;
                s.rules.projectile = 0.;
                s.rules.dd = 1.;
                s.rules.shield_charges = 2;
                s.rules.shield_ticks = 100;
                s.regen = 3.;
                s.vampire_drain_source_policy = policy;
                let p = typed_plan(s, 1, "0\tVampire\t2\t1\t0.5\t20\t1\t0\t20\t0\t1\t1");
                let a = typed_both(s, &table, combat(), &p);
                assert_eq!(a.roster.unwrap().vampire_pulses, 3);
                assert_eq!((a.shield_saves, a.death_defies), (0, 0));
                if let Some(old) = previous {
                    assert_eq!(a, old);
                }
                println!("C15_OUTCOME drain-{policy}-{seed} {}", a.json());
                previous = Some(a);
            }
        }
    }

    fn c16_rngs(b: &Battle<'_>) -> [u64; 7] {
        [
            b.spawn_rng.0,
            b.cl_rng.0,
            b.dd_rng.0,
            b.projectile_rng.0,
            b.rapid_rng.0,
            b.mine_rng.0,
            b.reward_rng.0,
        ]
    }

    #[test]
    fn c16_lazy_wake_preserves_empty_cadence_and_clock_or_live_guards() {
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }; 2];
        for clock in [false, true] {
            for live in [false, true] {
                let mut s = if clock { firing_scenario() } else { scenario() };
                s.wave_ticks = 60;
                s.spawn_gap = 60;
                s.shot_gap = if clock { 4 } else { 7 };
                s.rules.projectile = 0.;
                let mut c = combat();
                c[10] = 0.;
                let mut b = Battle::new(s, &table, c).unwrap();
                b.step(0).unwrap();
                assert_eq!(b.next_shot, s.shot_gap);
                if !live {
                    b.enemy.clear();
                    b.next_motion = NEVER;
                }
                let before = c16_rngs(&b);
                let next = b.next();
                let expected = match (clock, live) {
                    (false, false) => (60, 63), // First original-cadence slot >= wake60.
                    (false, true) => (2, 7),    // The live enemy's attack wakes first.
                    (true, false) => (4, 4),    // A firing clock must retain empty samples.
                    (true, true) => (1, 4),     // Spatial motion wakes first.
                };
                assert_eq!((next, b.next_shot), expected, "clock={clock}, live={live}");
                assert_eq!(c16_rngs(&b), before);
            }
        }
    }

    #[test]
    fn c16_sentry_no_due_keeps_empty_mode_and_still_processes_electrons() {
        let table = [Stat {
            hp: 1000.,
            damage: 1.,
        }];
        for electrons in [false, true] {
            let mut s = space_scenario();
            s.wave_ticks = 12;
            s.spawn_gap = 12;
            s.rules.projectile = 0.;
            s.rules.thorns = 0.;
            let g = s.spatial.as_mut().unwrap();
            g.basic_speed = 0.001;
            g.rings[0] = spatial::Ring {
                count: 1,
                radius: 5.,
                radians_per_tick: 0.001,
            };
            g.rings[1] = spatial::Ring::default();
            g.orb_collision_radius = 0.1;
            g.orb_resistance = 0.;
            let mut electron_rings = [spatial::Ring::default(); 4];
            if electrons {
                electron_rings[0] = spatial::Ring {
                    count: 2,
                    radius: 5.,
                    radians_per_tick: 0.,
                };
            }
            g.orb_extensions = Some(spatial::OrbExtensions {
                sentry_nearest: false,
                enemy_radius_scale: 0.,
                sentry_flight: None,
                electron_ellipse: None,
                sentry_minis: 1,
                sentry_range: 30.,
                sentry_period: [3, 5],
                nmp_fraction: 0.,
                electron_rings,
                electron_radius: 0.1,
            });
            let mut c = combat();
            c[10] = 0.;
            let mut b = Battle::new(s, &table, c).unwrap();
            b.step(0).unwrap();
            b.enemy.get_mut(&1).unwrap().body.as_mut().unwrap().point =
                spatial::Point { x: 5.001, y: 0. };
            // Prove the no-due scene overlaps an ordinary orb before running it.
            // Sentry anchors have phase zero; the small positive rotation is also
            // within contact range if a future fixture uses moving ordinary orbs.
            let mut first_contact_probe = b.enemy[&1].body.unwrap();
            assert_eq!(
                s.spatial
                    .unwrap()
                    .orb_frame(1)
                    .hits(&mut first_contact_probe),
                1
            );
            let rng_before = c16_rngs(&b);
            b.step(1).unwrap();
            b.step(2).unwrap();
            // Returning None instead of Some(empty) would enable an ordinary
            // orb contact at tick1 and kill this enemy or change its orb mask.
            assert_eq!(b.killed, 0);
            assert_eq!(b.enemy[&1].target.hp, if electrons { 850. } else { 1000. });
            let mut contact_probe = b.enemy[&1].body.unwrap();
            assert_eq!(s.spatial.unwrap().orb_frame(2).hits(&mut contact_probe), 1);
            let metrics = b.spatial_metrics.unwrap();
            assert_eq!(metrics.orb_hits, 0);
            assert_eq!(metrics.extensions.unwrap().sentry_shots, 0);
            assert_eq!(
                metrics.extensions.unwrap().electron_hits,
                u64::from(electrons)
            );
            assert_eq!(c16_rngs(&b), rng_before);
            b.step(3).unwrap();
            assert_eq!(b.killed, 1);
            assert_eq!(
                b.spatial_metrics.unwrap().extensions.unwrap().sentry_shots,
                1
            );
            println!(
                "C16_OUTCOME sentry-electrons-{electrons} {}",
                b.finish(End::Observation).unwrap().json()
            );
        }
    }
}


#[cfg(test)]
mod source_knockback_lifecycle1330;

#[cfg(test)]
mod source_titan_shock1330;
