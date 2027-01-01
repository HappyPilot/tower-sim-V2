//! Explicit kill rewards and stateful GT/DW timers. Experimental, not game calibration.
//! Sources: public MyTower economy/UW docs and MIT SDK 0.14.1 goldenComboMultiplier.
use crate::{roster::Kind, uw::Timer, Rng};
use std::collections::BTreeMap;
const NEVER: u64 = u64::MAX;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BhPolicy {
    EverTagged,
    AtDeath,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Golden {
    pub cd: u64,
    pub duration: u64,
    pub bonus: f64,
    pub combo_rate: f64,
}
/// Local geometry reference from the v30 serialized DW circle and its
/// FixedUpdate. The caller supplies a conditional renderer-extent binding.
/// Actual Unity physics phase and trigger ordering are NOT reproduced.
const fn dw_scales() -> [f32; 4097] {
    let mut x = [0_f32; 4097];
    let mut i = 1;
    while i < x.len() {
        x[i] = x[i - 1] + 0.015_f32;
        i += 1;
    }
    x
}
const DW_SCALES: [f32; 4097] = dw_scales();
pub(crate) fn dw_scene_radius(
    extent_native: f64,
    units: f64,
    physics_ticks: u64,
    elapsed: u64,
) -> Option<f64> {
    if !extent_native.is_finite()
        || extent_native <= 0.
        || !units.is_finite()
        || units <= 0.
        || physics_ticks == 0
    {
        return None;
    }
    // Conditional square sprite, zero Z extent, uniform parent scaling.
    let extent = (extent_native / units) as f32;
    let max_scale = 0.566_f32 * (extent * extent + extent * extent).sqrt();
    if !max_scale.is_finite() || max_scale <= 0. || max_scale > DW_SCALES[4096] {
        return None;
    }
    // Native increments while current localScale.x < limit, including the
    // last step crossing the limit. Do not clamp that last step.
    let cap = DW_SCALES.partition_point(|s| *s < max_scale);
    let step = (elapsed / physics_ticks).min(cap as u64) as usize;
    Some(f64::from(DW_SCALES[step] * 1.245_f32) * units)
}
/// Fixed-grid contact diagnostic. The first modeled physics tick is strictly
/// after wall activation; phase is absolute in model clock ticks. Return the
/// equivalent elapsed duration used by the existing iterative f32 scale.
/// Native trigger phase/ordering is not inferred by this helper.
pub(crate) fn dw_scene_contact_elapsed(
    started: u64,
    t: u64,
    period: u64,
    phase: u64,
) -> Option<u64> {
    if period == 0 || phase >= period || t <= started || t % period != phase {
        return None;
    }
    let elapsed = t - started;
    (elapsed / period + u64::from(elapsed % period != 0)).checked_mul(period)
}

/// Arithmetic-only reference of FireDeathWave. Inputs already effective;
/// no claim of actual module/vault/perk binding or full game parity.
#[cfg(test)]
fn dw_source_power(
    damage: f64,
    plus: f64,
    core: f32,
    benefit: f64,
    crit_mult: f32,
    crit_pct: f32,
    super_mult: f32,
    super_pct: f32,
) -> f64 {
    let cc = crit_pct * 0.01_f32;
    let a = 1_f32 + crit_mult * cc;
    let b = 1_f32 + (super_mult * cc) * (super_pct * 0.01_f32);
    damage * plus * f64::from(core) * benefit * f64::from(a) * f64::from(b)
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Death {
    pub cd: u64,
    pub quantity: u32,
    pub gap: u64,
    pub armor_strip: u32,
    pub amplifier: f64,
    pub pool: f64,
    pub wall_radius: f64,
    pub wall_speed: f64,
    pub kill_wall_factor: f64,
    pub health_cap: f64,
    pub health_step: f64,
    pub repeat_health: bool,
    pub repeat_sprint_health: bool,
    /// Opt-in: delayed, unscaled-time effect callback represented in game ticks.
    /// Some(0) measures unique tags while preserving immediate-effect semantics.
    pub effect_delay: Option<u64>,
    pub early_delay: Option<(usize, u64)>,
    pub source_overlap: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    // Raw economy inputs must exclude these cards when using this policy.
    pub coin_card: f64,
    pub cells_mastery: f64,
    pub cells_flat: f64,
    pub kill_scale: f64,
    pub wave_coins: f64,
    pub old_initial_wave_reward: bool,
    pub basic_coin: f64,
    pub crit_coin: f64,
    pub crit_double: f64,
    pub bh_policy: BhPolicy,
    pub bh_bonus: f64,
    pub sl_bonus: f64,
    pub dw_bonus: f64,
    pub dw_cells: f64,
    pub elite_cells: f64,
    pub child_cells: f64,
    pub orb_bonus: f64,
    pub golden: Option<Golden>,
    pub death: Option<Death>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        fn enabled(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<bool, String> {
            match m.remove(k) {
                None | Some("false") => Ok(false),
                Some("true") => Ok(true),
                _ => Err(format!("invalid {k}")),
            }
        }
        if !enabled(m, "economy_enabled")? {
            return Ok(None);
        }
        macro_rules! get {
            ($k:literal,$ty:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        let bh_policy = match m.remove("economy_bh_policy") {
            Some("ever_tagged") => BhPolicy::EverTagged,
            Some("at_death") => BhPolicy::AtDeath,
            _ => return Err("invalid economy_bh_policy".into()),
        };
        let golden = if enabled(m, "golden_tower_enabled")? {
            Some(Golden {
                cd: get!("gt_cooldown_ticks", u64),
                duration: get!("gt_duration_ticks", u64),
                bonus: get!("gt_coin_bonus", f64),
                combo_rate: get!("golden_combo_rate", f64),
            })
        } else {
            None
        };
        let death = if enabled(m, "death_wave_enabled")? {
            Some(Death {
                cd: get!("dw_cooldown_ticks", u64),
                quantity: get!("dw_quantity", u32),
                gap: get!("dw_effect_gap_ticks", u64),
                armor_strip: get!("dw_armor_strip", u32),
                amplifier: get!("dw_damage_amplifier", f64),
                pool: get!("dw_wall_pool", f64),
                wall_radius: get!("dw_wall_radius", f64),
                wall_speed: get!("dw_wall_speed_per_tick", f64),
                kill_wall_factor: get!("dw_kill_wall_factor", f64),
                health_cap: get!("dw_health_cap", f64),
                health_step: get!("dw_health_per_tagged_kill", f64),
                repeat_health: get!("dw_repeat_health_on_card_skip", bool),
                repeat_sprint_health: enabled(m, "dw_repeat_health_on_sprint_skip")?,
                effect_delay: m
                    .remove("dw_effect_delay_ticks")
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| "invalid dw_effect_delay_ticks")?,
                source_overlap: enabled(m, "dw_source_overlap_enabled")?,
                early_delay: match m.remove("dw_effect_delay_switch_wave") {
                    None => None,
                    Some(w) => Some((
                        w.parse::<usize>()
                            .map_err(|_| "invalid DW delay switch wave")?,
                        get!("dw_effect_delay_early_ticks", u64),
                    )),
                },
            })
        } else {
            None
        };
        let (coin_card, cells_mastery, cells_flat) = if enabled(m, "economy_reward_cards_enabled")?
        {
            (
                get!("coin_card_multiplier", f64),
                get!("cells_mastery_multiplier", f64),
                get!("cells_card_flat", f64),
            )
        } else {
            (1., 1., 0.)
        };
        let c = Self {
            coin_card,
            cells_mastery,
            cells_flat,
            kill_scale: get!("economy_kill_scale", f64),
            wave_coins: get!("economy_coins_per_wave", f64),
            old_initial_wave_reward: enabled(m, "economy_old_initial_wave_reward")?,
            basic_coin: get!("economy_basic_coin", f64),
            crit_coin: get!("critical_coin_fraction", f64),
            crit_double: get!("critical_coin_double_fraction", f64),
            bh_policy,
            bh_bonus: get!("bh_coin_bonus", f64),
            sl_bonus: get!("sl_coin_bonus", f64),
            dw_bonus: get!("dw_coin_bonus", f64),
            dw_cells: get!("dw_cells_bonus", f64),
            elite_cells: get!("elite_cells_base", f64),
            child_cells: get!("scatter_child_cells_base", f64),
            orb_bonus: get!("orb_coin_bonus", f64),
            golden,
            death,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        let between = |x: f64, lo: f64, hi: f64| x.is_finite() && (lo..=hi).contains(&x);
        let tick = |x: u64| (1..=100_000_000).contains(&x);
        if !between(self.coin_card, 1., 2.)
            || !between(self.cells_mastery, 1., 1.32)
            || !between(self.cells_flat, 0., 14.)
        {
            return Err("invalid reward card factors".into());
        }
        if ![
            self.kill_scale,
            self.wave_coins,
            self.basic_coin,
            self.elite_cells,
            self.child_cells,
        ]
        .into_iter()
        .all(|x| between(x, 0., 1e100))
            || ![
                self.bh_bonus,
                self.sl_bonus,
                self.dw_bonus,
                self.dw_cells,
                self.orb_bonus,
            ]
            .into_iter()
            .all(|x| between(x, 1., 1e6))
            || ![self.crit_coin, self.crit_double]
                .into_iter()
                .all(|x| between(x, 0., 1.))
            || self.crit_coin == 0. && self.crit_double != 0.
            || self.death.is_none() && (self.dw_bonus != 1. || self.dw_cells != 1.)
        {
            return Err("invalid economy effective inputs".into());
        }
        if let Some(g) = self.golden {
            if !tick(g.cd)
                || !tick(g.duration)
                || !between(g.bonus, 1., 1e6)
                || !between(g.combo_rate, 0., 0.0045)
            {
                return Err("invalid Golden Tower inputs".into());
            }
        }
        if let Some(d) = self.death {
            if !tick(d.cd)
                || !(1..=64).contains(&d.quantity)
                || !tick(d.gap)
                || d.armor_strip > 10000
                || !between(d.amplifier, 1., 1e6)
                || !between(d.pool, 0., 1e200)
                || !between(d.wall_radius, 0., 1e6)
                || !between(d.wall_speed, 0., 1e6)
                || d.pool > 0. && (d.wall_radius == 0. || d.wall_speed == 0.)
                || !between(d.kill_wall_factor, 0., 1e6)
                || !between(d.health_cap, 1., 100.)
                || !between(d.health_step, 0., 1.)
                || d.effect_delay
                    .is_some_and(|n| n >= d.gap || d.kill_wall_factor != 0.)
                || d.source_overlap && d.kill_wall_factor != 0.
                || d.early_delay.is_some_and(|(w, n)| {
                    w == 0 || w > 10000 || n >= d.gap || d.effect_delay.is_none()
                })
            {
                return Err("invalid Death Wave inputs".into());
            }
        }
        Ok(())
    }
    pub fn spawn_coin(self, kind: Kind, rng: &mut Rng) -> f64 {
        match kind {
            Kind::Basic => {
                self.basic_coin
                    + if self.crit_coin > 0. && rng.chance(self.crit_coin) {
                        if self.crit_double > 0. && rng.chance(self.crit_double) {
                            2.
                        } else {
                            1.
                        }
                    } else {
                        0.
                    }
            }
            Kind::Fast | Kind::Ranged => 2.,
            Kind::Protector => 3.,
            Kind::Boss => 5.,
            _ => 4.,
        }
    }
    pub fn cells(self, kind: Kind) -> f64 {
        match kind {
            Kind::Ray | Kind::Vampire | Kind::Scatter => self.elite_cells,
            Kind::ScatterChild => self.child_cells,
            _ => 0.,
        }
    }
}
/// SDK rounds the benefit base, combo exponent and power result to float32.
/// Keep the power input in f64 but round intermediate results as specified.
pub(crate) fn combo_multiplier(rate: f64, combo: u64) -> f64 {
    let base = (1. + rate) as f32;
    let power = (base as f64).powf((combo as f32) as f64) as f32;
    (power - 1.) as f64
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Reward {
    pub base: f64,
    pub cells: f64,
    pub gt_epoch: Option<u64>,
    pub born_wave: usize,
    pub summon_cash_factor: Option<f64>,
    pub dw_tags: u64,
    pub born_tick: u64,
    pub cl_seen: bool,
    pub exposure: crate::contact_audit::Exposure,
    pub projectile_seen: bool,
    pub death_ray_seen: bool,
    pub orb_seen: bool,
    pub bh_seen: bool,
    pub bh_damage_seen: bool,
    pub bh_deadline: u64,
    // Independent from the DW mark: final-wave contact marks a target without
    // increasing the Effect Wave damage amplifier.
    pub dw_effect_amp: f32,
    pub dw_coin_override: bool,
    pub wall_epoch: u64,
}
impl Reward {
    pub fn effect_wave_amp(&mut self, benefit: f32, repeats: u32) {
        for _ in 0..repeats {
            self.dw_effect_amp = if self.dw_effect_amp > 1. {
                self.dw_effect_amp + benefit
            } else {
                benefit
            };
        }
    }
    pub fn source_dw_amp(&self) -> f64 {
        if self.dw_effect_amp == 0. {
            1.
        } else {
            f64::from(self.dw_effect_amp)
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct KillEffect {
    pub growth: f64,
    pub bot_marginal: f64,
    pub bot_cells_marginal: f64,
    pub bounty_marginal: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub kill_coins: f64,
    pub wave_coins: f64,
    pub skip_coins: f64,
    pub combo_coins: f64,
    pub kill_cells: f64,
    pub skip_cells: f64,
    pub gt_marginal: f64,
    pub bh_marginal: f64,
    pub sl_marginal: f64,
    pub dw_marginal: f64,
    pub orb_marginal: f64,
    pub late_kills: u64,
    pub gt_fires: u64,
    pub gt_starts: u64,
    pub gt_pending: u64,
    pub gt_active_ticks: u64,
    pub combo_paid: u64,
    pub combo_max: u64,
    pub dw_fires: u64,
    pub dw_completed_volleys: u64,
    pub dw_active_remaining: u32,
    pub dw_volleys_active: u64,
    pub dw_source_overlap: bool,
    pub dw_pulses: u64,
    pub dw_pending_volleys: u64,
    pub dw_tags: u64,
    pub dw_unique_enemies: Option<u64>,
    pub dw_tagged_kills: u64,
    pub dw_walls: u64,
    pub dw_wall_hits: u64,
    pub dw_hp: f64,
    pub dw_health: f64,
}
impl Metrics {
    pub fn coins(self) -> f64 {
        self.kill_coins + self.wave_coins + self.skip_coins + self.combo_coins
    }
    pub fn cells(self) -> f64 {
        self.kill_cells + self.skip_cells
    }
    pub fn valid(self) -> bool {
        [
            self.coins(),
            self.cells(),
            self.gt_marginal,
            self.bh_marginal,
            self.sl_marginal,
            self.dw_marginal,
            self.orb_marginal,
            self.dw_hp,
            self.dw_health,
        ]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.)
            && self.gt_fires == self.gt_starts + self.gt_pending
            && self.dw_health >= 1.
            && self.dw_fires
                == self.dw_completed_volleys + self.dw_pending_volleys + self.dw_volleys_active
            && if self.dw_source_overlap {
                self.dw_pending_volleys == 0
                    && self.dw_volleys_active <= u64::from(self.dw_active_remaining)
            } else {
                self.dw_volleys_active == u64::from(self.dw_active_remaining > 0)
            }
    }
    pub fn json(self) -> String {
        let mut json=format!("{{\"coins\":{},\"cells\":{},\"kill_coins\":{},\"wave_coins\":{},\"skip_coins\":{},\"combo_coins\":{},\"kill_cells\":{},\"skip_cells\":{},\"gt_marginal_kill_coins\":{},\"bh_marginal_kill_coins\":{},\"sl_marginal_kill_coins\":{},\"dw_marginal_kill_coins\":{},\"orb_marginal_kill_coins\":{},\"late_kills\":{},\"gt_fires\":{},\"gt_starts\":{},\"gt_pending\":{},\"gt_active_ticks\":{},\"combo_paid\":{},\"combo_max\":{},\"dw_fires\":{},\"dw_completed_volleys\":{},\"dw_active_remaining\":{},\"dw_volleys_active\":{},\"dw_pulses\":{},\"dw_pending_volleys\":{},\"dw_tags\":{},\"dw_tagged_kills\":{},\"dw_walls\":{},\"dw_wall_hits\":{},\"dw_hp_removed\":{},\"dw_health_multiplier\":{}}}",self.coins(),self.cells(),self.kill_coins,self.wave_coins,self.skip_coins,self.combo_coins,self.kill_cells,self.skip_cells,self.gt_marginal,self.bh_marginal,self.sl_marginal,self.dw_marginal,self.orb_marginal,self.late_kills,self.gt_fires,self.gt_starts,self.gt_pending,self.gt_active_ticks,self.combo_paid,self.combo_max,self.dw_fires,self.dw_completed_volleys,self.dw_active_remaining,self.dw_volleys_active,self.dw_pulses,self.dw_pending_volleys,self.dw_tags,self.dw_tagged_kills,self.dw_walls,self.dw_wall_hits,self.dw_hp,self.dw_health);
        if self.dw_source_overlap {
            json.pop();
            json.push_str(",\"dw_source_overlap\":true}");
        }
        if let Some(n) = self.dw_unique_enemies {
            json.pop();
            json.push_str(&format!(",\"dw_unique_enemies\":{n}"));
            json.push('}');
        }
        json
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wall {
    pub epoch: u64,
    pub started: u64,
    pub pool: f64,
}
#[derive(Clone, Debug)]
pub(crate) struct State {
    gt: Timer,
    gt_end: u64,
    gt_epoch: u64,
    gt_pending: u64,
    combo: u64,
    gt_extra: f64,
    dw: Timer,
    dw_queued: u64,
    dw_left: u32,
    dw_next: u64,
    dw_callback: Option<u64>,
    dw_volley_tags: u64,
    dw_countdowns: Vec<u32>,
    dw_overlap_ready: u64,
    pub wall: Option<Wall>,
    wall_epoch: u64,
    wave_earn: f64,
    wave_cells: f64,
    wave_health_gain: f64,
    pub sprint: bool,
    pub metrics: Metrics,
}
impl State {
    pub fn new(c: Config) -> Self {
        Self {
            gt: Timer::new(
                c.golden.map_or(0, |g| g.cd),
                c.golden.map_or(0, |g| g.duration),
            ),
            gt_end: 0,
            gt_epoch: 0,
            gt_pending: 0,
            combo: 0,
            gt_extra: 0.,
            dw: Timer::new(c.death.map_or(0, |d| d.cd), 0),
            dw_queued: 0,
            dw_left: 0,
            dw_next: NEVER,
            dw_callback: None,
            dw_volley_tags: 0,
            dw_countdowns: Vec::new(),
            dw_overlap_ready: 0,
            wall: None,
            wall_epoch: 0,
            wave_earn: 0.,
            wave_cells: 0.,
            wave_health_gain: 0.,
            sprint: false,
            metrics: Metrics {
                dw_health: 1.,
                dw_source_overlap: c.death.is_some_and(|d| d.source_overlap),
                dw_unique_enemies: c.death.and_then(|d| d.effect_delay.map(|_| 0)),
                ..Metrics::default()
            },
        }
    }
    pub fn next(&self) -> u64 {
        self.gt
            .due()
            .min(if self.gt_end == 0 { NEVER } else { self.gt_end })
            .min(self.dw.due())
            .min(self.dw_next)
            .min(self.dw_callback.unwrap_or(NEVER))
    }
    pub fn schedule_dw_effect(&mut self, t: u64, delay: u64) -> Result<(), String> {
        if delay == 0 || self.dw_callback.is_some() {
            return Err("invalid pending DW callback".into());
        }
        self.dw_callback = Some(t.checked_add(delay).ok_or("DW callback overflow")?);
        Ok(())
    }
    pub fn take_dw_effect(&mut self, t: u64) -> bool {
        if self.dw_callback == Some(t) {
            self.dw_callback = None;
            true
        } else {
            false
        }
    }
    pub fn record_dw_unique(&mut self, n: u64) {
        if let Some(x) = self.metrics.dw_unique_enemies.as_mut() {
            *x += n;
        }
    }
    pub fn pickup(&mut self, cut: u64) {
        self.gt.cut(cut);
        self.dw.cut(cut);
    }
    pub fn account(&mut self, from: u64, to: u64) {
        self.metrics.gt_active_ticks += to.min(self.gt_end).saturating_sub(from);
    }
    pub fn dw_effect_active(&self) -> bool {
        self.dw_left > 0
    }
    pub fn gt_active(&self, t: u64) -> bool {
        self.gt_end > t
    }
    pub fn reward(&self, c: Config, kind: Kind, wave: usize, t: u64, rng: &mut Rng) -> Reward {
        Reward {
            base: c.spawn_coin(kind, rng),
            cells: c.cells(kind),
            gt_epoch: self.gt_active(t).then_some(self.gt_epoch),
            born_wave: wave,
            ..Reward::default()
        }
    }
    pub fn update_gt(&mut self, c: Config, t: u64) -> Result<Option<f64>, String> {
        let Some(g) = c.golden else { return Ok(None) };
        let mut closed = None;
        if self.gt_end != 0 && t == self.gt_end {
            let multiplier = if self.combo > 0 && g.combo_rate > 0. {
                combo_multiplier(g.combo_rate, self.combo)
            } else {
                0.
            };
            closed = Some(multiplier);
            self.metrics.combo_max = self.metrics.combo_max.max(self.combo);
            if !self.sprint && self.combo > 0 && g.combo_rate > 0. && self.gt_extra > 0. {
                let pay = self.gt_extra * multiplier;
                if !pay.is_finite() {
                    return Err("Golden Combo overflow".into());
                }
                self.metrics.combo_coins += pay;
                self.wave_earn += pay;
                self.metrics.combo_paid += 1;
            }
            self.gt_end = 0;
            self.combo = 0;
            self.gt_extra = 0.;
        }
        let n = self.gt.mature(t, g.cd);
        self.gt_pending += n;
        self.metrics.gt_fires += n;
        if self.gt_end == 0 && self.gt_pending > 0 {
            self.gt_pending -= 1;
            self.gt_epoch += 1;
            self.metrics.gt_starts += 1;
            self.gt_end = t + g.duration;
        }
        self.metrics.gt_pending = self.gt_pending;
        Ok(closed)
    }
    pub fn kill(
        &mut self,
        c: Config,
        r: Reward,
        wave: usize,
        t: u64,
        bh: bool,
        sl: bool,
        orb: bool,
        bot_coins: f64,
        bot_cells: f64,
        bounty: f64,
        digestor: f64,
    ) -> Result<KillEffect, String> {
        if !digestor.is_finite() || digestor < 1. {
            return Err("invalid BHD multiplier".into());
        }
        if !bounty.is_finite() || bounty < 1. {
            return Err("invalid bounty multiplier".into());
        }
        if !bot_coins.is_finite() || bot_coins < 1. || !bot_cells.is_finite() || bot_cells < 1. {
            return Err("invalid bot reward multiplier".into());
        }
        let tagged = r.dw_tags > 0;
        let dw_gain = if tagged {
            self.metrics.dw_tagged_kills += 1;
            c.death.map_or(0., |d| d.health_step)
        } else {
            0.
        };
        let gt = self.gt_active(t);
        let g = if gt {
            c.golden.map_or(1., |v| v.bonus)
        } else {
            1.
        };
        let b = if bh { c.bh_bonus } else { 1. };
        let s = if sl { c.sl_bonus } else { 1. };
        let d = if tagged || r.dw_coin_override {
            c.dw_bonus
        } else {
            1.
        };
        let o = if orb { c.orb_bonus } else { 1. };
        let late = wave.saturating_sub(r.born_wave) > 2;
        if late {
            self.metrics.late_kills += 1;
        }
        let coins = if self.sprint {
            0.
        } else {
            r.base
                * c.kill_scale
                * c.coin_card
                * g
                * b
                * s
                * d
                * o
                * bot_coins
                * bounty
                * digestor
                * if late { 0.5 } else { 1. }
        };
        let variable_cells = r.cells
            * if tagged { c.dw_cells } else { 1. }
            * if self.sprint { 0.2 } else { 1. }
            * bot_cells
            * c.cells_mastery;
        // Only an eligible reward with positive pre-card cells receives the
        // flat bonus. A bot or DW must never multiply that flat component.
        let cells = variable_cells + if r.cells > 0. { c.cells_flat } else { 0. };
        if !coins.is_finite() || !cells.is_finite() {
            return Err("economy reward overflow".into());
        }
        self.metrics.kill_coins += coins;
        self.wave_earn += coins;
        self.metrics.kill_cells += cells;
        self.wave_cells += cells;
        let marginal = |m: f64| coins * (1. - 1. / m);
        self.metrics.gt_marginal += marginal(g);
        self.metrics.bh_marginal += marginal(b);
        self.metrics.sl_marginal += marginal(s);
        self.metrics.dw_marginal += marginal(d);
        self.metrics.orb_marginal += marginal(o);
        if gt {
            self.gt_extra += marginal(g);
            if r.gt_epoch == Some(self.gt_epoch) {
                self.combo += 1;
            }
        }
        let gain = self.grow(c, dw_gain);
        self.wave_health_gain += gain;
        Ok(KillEffect {
            growth: gain,
            bot_marginal: marginal(bot_coins),
            bot_cells_marginal: variable_cells * (1. - 1. / bot_cells),
            bounty_marginal: marginal(bounty),
        })
    }
    fn grow(&mut self, c: Config, gain: f64) -> f64 {
        let before = self.metrics.dw_health;
        let cap = c.death.map_or(1., |d| d.health_cap);
        self.metrics.dw_health = (before + gain).min(cap);
        self.metrics.dw_health - before
    }
    /// Close prior played wave, repeat its recorded earnings for card skips only.
    /// Coins/wave paid for every new non-sprint logical wave after wave 1.
    pub fn boundary(
        &mut self,
        c: Config,
        first: bool,
        landed: bool,
        sprint: bool,
        card_skips: usize,
        sprint_skips: usize,
    ) -> Result<f64, String> {
        let copies = card_skips as f64;
        self.metrics.skip_coins += 1.1 * self.wave_earn * copies;
        self.metrics.skip_cells += 1.1 * self.wave_cells * copies;
        if !sprint && !first {
            self.metrics.wave_coins +=
                c.wave_coins * c.coin_card * (copies + (u8::from(landed) as f64));
        } else if first && c.old_initial_wave_reward && landed && !sprint && card_skips == 0 && sprint_skips == 0 {
            // Old MyTower neutral control: first normal entered wave pays once.
            // Independent retained old W1/2 horizons and W2/3/4 death receipts.
            self.metrics.wave_coins += c.wave_coins * c.coin_card;
        } else if card_skips > 0 {
            self.metrics.wave_coins += c.wave_coins * c.coin_card * copies;
        }
        // The source loop repeats the previous wave's stored DW health gain
        // for each skipped logical wave, including eligible Intro Sprint skips.
        // Keep the existing reward and floating-point model otherwise unchanged.
        let health_copies=c.death.map_or(0,|d|
            if d.repeat_health {card_skips}else{0}
            + if d.repeat_sprint_health{sprint_skips}else{0});
        let repeat = self.wave_health_gain * health_copies as f64;
        let gain = self.grow(c, repeat);
        self.wave_earn = 0.;
        self.wave_cells = 0.;
        self.wave_health_gain = 0.;
        self.sprint = sprint;
        if !self.metrics.valid() {
            return Err("economy boundary overflow".into());
        }
        Ok(gain)
    }
    pub fn prepare_dw(&mut self, c: Death, t: u64) -> Result<bool, String> {
        let n = self.dw.mature(t, c.cd);
        if c.source_overlap {
            let count = usize::try_from(n).map_err(|_| "DW overlap activation overflow")?;
            if count > 100000 || self.dw_countdowns.len() + count > 100000 {
                return Err("DW overlap queue limit".into());
            }
            let added = u32::try_from(
                n.checked_mul(u64::from(c.quantity))
                    .ok_or("DW effect budget overflow")?,
            )
            .map_err(|_| "DW effect budget overflow")?;
            self.dw_left = self
                .dw_left
                .checked_add(added)
                .ok_or("DW effect budget overflow")?;
            if self.dw_left > 6_400_000 {
                return Err("DW effect budget limit".into());
            }
            self.dw_countdowns
                .extend(std::iter::repeat_n(c.quantity, count));
            self.metrics.dw_fires += n;
            if n > 0 && self.dw_next == NEVER {
                self.dw_next = t.max(self.dw_overlap_ready);
            }
            self.metrics.dw_active_remaining = self.dw_left;
            self.metrics.dw_volleys_active = self.dw_countdowns.len() as u64;
            return Ok(self.dw_next == t);
        }
        self.dw_queued += n;
        self.metrics.dw_fires += n;
        if self.dw_queued > 100_000 {
            return Err("Death Wave queue limit".into());
        }
        if self.dw_left == 0 && self.dw_queued > 0 && self.dw_next == NEVER {
            self.dw_queued -= 1;
            self.dw_left = c.quantity;
            self.dw_next = t;
            self.dw_volley_tags = 0;
        }
        self.metrics.dw_pending_volleys = self.dw_queued;
        self.metrics.dw_active_remaining = self.dw_left;
        self.metrics.dw_volleys_active = u64::from(self.dw_left > 0);
        Ok(self.dw_next == t)
    }
    pub fn tag_done(&mut self, c: Death, t: u64, tags: u64) -> Result<(), String> {
        if c.source_overlap {
            if self.dw_left == 0 || self.dw_next != t {
                return Err("invalid DW overlap pulse".into());
            }
            self.metrics.dw_pulses += 1;
            self.metrics.dw_tags += tags;
            self.dw_left -= 1;
            for x in &mut self.dw_countdowns {
                *x -= 1;
            }
            let before = self.dw_countdowns.len();
            self.dw_countdowns.retain(|&x| x > 0);
            let completed = before - self.dw_countdowns.len();
            self.metrics.dw_completed_volleys += completed as u64;
            for _ in 0..completed {
                if c.pool > 0. {
                    self.metrics.dw_walls += 1;
                    if let Some(w) = self.wall.as_mut() {
                        w.pool += c.pool;
                    } else {
                        self.wall_epoch += 1;
                        self.wall = Some(Wall {
                            epoch: self.wall_epoch,
                            started: t,
                            pool: c.pool,
                        });
                    }
                    if !self.wall.unwrap().pool.is_finite() {
                        return Err("Death Wave wall overflow".into());
                    }
                }
            }
            self.dw_overlap_ready = t.checked_add(c.gap).ok_or("DW overlap clock overflow")?;
            self.dw_next = if self.dw_left > 0 {
                self.dw_overlap_ready
            } else {
                NEVER
            };
            self.metrics.dw_active_remaining = self.dw_left;
            self.metrics.dw_volleys_active = self.dw_countdowns.len() as u64;
            return Ok(());
        }
        self.metrics.dw_pulses += 1;
        self.metrics.dw_tags += tags;
        self.dw_volley_tags += tags;
        self.dw_left -= 1;
        self.metrics.dw_active_remaining = self.dw_left;
        if self.dw_left > 0 {
            self.dw_next = t + c.gap;
            return Ok(());
        }
        self.metrics.dw_completed_volleys += 1;
        if c.pool > 0. {
            let pool = c.pool
                * if c.kill_wall_factor > 0. && self.dw_volley_tags > 0 {
                    c.kill_wall_factor * self.dw_volley_tags as f64
                } else {
                    1.
                };
            self.metrics.dw_walls += 1;
            if let Some(w) = self.wall.as_mut() {
                w.pool += pool;
            } else {
                self.wall_epoch += 1;
                self.wall = Some(Wall {
                    epoch: self.wall_epoch,
                    started: t,
                    pool,
                });
            }
            if !self.wall.unwrap().pool.is_finite() {
                return Err("Death Wave wall overflow".into());
            }
        }
        if self.dw_queued > 0 {
            self.dw_queued -= 1;
            self.dw_left = c.quantity;
            self.dw_volley_tags = 0;
            self.dw_next = t + c.gap;
        } else {
            self.dw_next = NEVER;
        }
        self.metrics.dw_pending_volleys = self.dw_queued;
        self.metrics.dw_active_remaining = self.dw_left;
        self.metrics.dw_volleys_active = u64::from(self.dw_left > 0);
        Ok(())
    }
}
pub(crate) fn combo_cli(args: &[String]) -> Result<(), String> {
    if args.len() < 3 || args.len() > 4098 {
        return Err("usage: golden-combo RATE:COUNT...".into());
    }
    for arg in &args[2..] {
        let (r, n) = arg.split_once(':').ok_or("invalid combo argument")?;
        let rate = r.parse::<f64>().map_err(|_| "invalid combo rate")?;
        let n = n.parse::<u64>().map_err(|_| "invalid combo count")?;
        if !rate.is_finite() || !(0.0..=0.0045).contains(&rate) || n > 100000 {
            return Err("invalid combo input".into());
        }
        let m = combo_multiplier(rate, n);
        if !m.is_finite() {
            return Err("combo overflow".into());
        }
        println!("{{\"rate\":{rate},\"count\":{n},\"multiplier\":{m}}}");
    }
    Ok(())
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        coin_card: 1.,
        cells_mastery: 1.,
        cells_flat: 0.,
        kill_scale: 10.,
        wave_coins: 3.,
        old_initial_wave_reward: false,
        basic_coin: 1.,
        crit_coin: 0.,
        crit_double: 0.,
        bh_policy: BhPolicy::EverTagged,
        bh_bonus: 2.,
        sl_bonus: 3.,
        dw_bonus: 2.,
        dw_cells: 2.,
        elite_cells: 5.,
        child_cells: 0.,
        orb_bonus: 2.,
        golden: Some(Golden {
            cd: 4,
            duration: 4,
            bonus: 5.,
            combo_rate: 0.001,
        }),
        death: Some(Death {
            cd: 4,
            quantity: 2,
            gap: 1,
            armor_strip: 1,
            amplifier: 5.,
            pool: 0.,
            wall_radius: 0.,
            wall_speed: 0.,
            kill_wall_factor: 0.,
            health_cap: 2.,
            health_step: 0.1,
            repeat_health: true,
            repeat_sprint_health: false,
            effect_delay: None,
            early_delay: None,
            source_overlap: false,
        }),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // Synthetic contract matrix; validates our modeled reward composition,
    // not proprietary game formulas or actual matched run accuracy.
    #[test]
    fn joint_reward_contract_matrix_v2() {
        for mask in 0u32..2048 {
            let on = |bit: u32| mask & (1u32 << bit) != 0;
            let (gt,bh,sl,dw,bot,bounty,orb,late,sprint,elite,born) =
                (on(0),on(1),on(2),on(3),on(4),on(5),on(6),on(7),on(8),on(9),on(10));
            let mut c = fixture();
            c.coin_card = 2.;
            c.cells_mastery = 1.25;
            c.cells_flat = 7.;
            if !gt { c.golden = None; }
            c.validate().unwrap();
            let mut s = State::new(c);
            s.update_gt(c,0).unwrap();
            s.sprint = sprint;
            let r = Reward {
                base: 4., cells: if elite {5.} else {0.},
                gt_epoch: if gt && born {Some(s.gt_epoch)} else {None},
                dw_tags: u64::from(dw), born_wave: 1, ..Reward::default()
            };
            let bcoin = if bot {6.} else {1.};
            let bcell = if bot {3.} else {1.};
            let guardian = if bounty {1.5} else {1.};
            let a = s.kill(c,r,if late {4} else {1},1,bh,sl,orb,bcoin,bcell,guardian,1.).unwrap();
            // Independent factor oracle using exact integral coefficients.
            let coin = if sprint {0.} else {
                let mut v = 80.;
                for (enabled,factor) in [(gt,5.),(bh,2.),(sl,3.),(dw,2.),(orb,2.),(bot,6.),(bounty,1.5),(late,0.5)] {
                    if enabled {v *= factor;}
                }
                v
            };
            let variable = if elite {6.25 * if dw {2.} else {1.}
                * if bot {3.} else {1.} * if sprint {0.2} else {1.}} else {0.};
            let cell = variable + if elite {7.} else {0.};
            assert!((s.metrics.kill_coins-coin).abs()<1e-9,"coins mask {mask}");
            assert!((s.metrics.kill_cells-cell).abs()<1e-9,"cells mask {mask}");
            assert!((a.bot_cells_marginal-if bot {variable*2./3.} else {0.}).abs()<1e-9,"bot cells mask {mask}");
            assert_eq!(s.metrics.dw_tagged_kills,u64::from(dw),"DW mark mask {mask}");
            assert_eq!(s.metrics.late_kills,u64::from(late),"late mask {mask}");
            assert!((a.bot_marginal-if bot {coin*5./6.} else {0.}).abs()<1e-9,"bot marginal mask {mask}");
            assert!((a.bounty_marginal-if bounty {coin/3.} else {0.}).abs()<1e-9,"guardian mask {mask}");
            s.update_gt(c,4).unwrap();
            // One eligible birth: GT marginal is 4/5 of the joint kill reward.
            let expected_combo=if gt && born && !sprint {coin*0.8*f64::from(1.001_f32-1.)} else {0.};
            assert!((s.metrics.combo_coins-expected_combo).abs()<1e-9,"combo mask {mask}");
            assert!(s.metrics.valid(),"valid mask {mask}");
        }
    }

    #[test]
    fn source_dw_overlapping_countdowns_and_remaining_effect_budget() {
        let mut cfg = fixture();
        let d = cfg.death.as_mut().unwrap();
        d.source_overlap = true;
        d.quantity = 3;
        d.gap = 4;
        d.cd = 5;
        d.pool = 10.;
        d.wall_radius = 5.;
        d.wall_speed = 1.;
        let d = *d;
        let mut s = State::new(cfg);
        for t in 0..=26 {
            if s.prepare_dw(d, t).unwrap() {
                s.tag_done(d, t, 0).unwrap();
            }
            assert!(s.metrics.valid(), "tick {t}: {:?}", s.metrics);
        }
        assert!(s.metrics.dw_fires >= 5);
        assert!(s.metrics.dw_volleys_active > 0);
        assert!(s.metrics.dw_completed_volleys > 0);
        assert_eq!(s.metrics.dw_pending_volleys, 0);
    }
    #[test]
    fn overlapping_multipliers_and_combo_birth_identity() {
        let c = fixture();
        let mut s = State::new(c);
        s.update_gt(c, 0).unwrap();
        let mut rng = Rng(1);
        let mut new = s.reward(c, Kind::Basic, 1, 0, &mut rng);
        new.dw_tags = 1;
        let old = Reward {
            gt_epoch: None,
            ..new
        };
        s.kill(c, new, 1, 1, true, true, true, 1., 1., 1., 1.)
            .unwrap();
        s.kill(c, old, 1, 2, true, true, true, 1., 1., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_coins, 2400.);
        assert_eq!(s.combo, 1);
        assert_eq!(s.gt_extra, 1920.);
        s.update_gt(c, 4).unwrap();
        assert!((s.metrics.combo_coins - 1920. * combo_multiplier(0.001, 1)).abs() < 1e-10);
        assert_eq!(s.metrics.combo_max, 1);
        assert_eq!(s.metrics.gt_starts, 2);
        assert_eq!(s.metrics.gt_pending, 0);
        assert!(s.metrics.valid());
    }
    #[test]
    fn reward_cards_apply_once_before_skip_and_flat_cells_last() {
        let mut c = fixture();
        c.coin_card = 1.45 * 1.3;
        c.cells_mastery = 1.32;
        c.cells_flat = 14.;
        c.validate().unwrap();
        let mut s = State::new(c);
        let mut rng = Rng(1);
        let mut r = s.reward(c, Kind::Ray, 1, 0, &mut rng);
        r.dw_tags = 1;
        let e = s
            .kill(c, r, 1, 1, false, false, false, 1., 2., 1., 1.)
            .unwrap();
        assert!((s.metrics.kill_cells - (5. * 2. * 2. * 1.32 + 14.)).abs() < 1e-12);
        assert!((e.bot_cells_marginal - 13.2).abs() < 1e-12);
        assert!((s.metrics.kill_coins - 80. * 1.885).abs() < 1e-10);
        s.boundary(c, false, true, false, 2, 0).unwrap();
        assert!((s.metrics.wave_coins - 9. * 1.885).abs() < 1e-10);
        assert!((s.metrics.skip_coins - 2.2 * s.metrics.kill_coins).abs() < 1e-10);
        assert!((s.metrics.skip_cells - 2.2 * s.metrics.kill_cells).abs() < 1e-10);
        let previous = s.metrics.kill_cells;
        let basic = s.reward(c, Kind::Basic, 2, 0, &mut rng);
        s.kill(c, basic, 2, 1, false, false, false, 1., 1., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_cells, previous);
        c.cells_mastery = f64::NAN;
        assert!(c.validate().is_err());
    }
    #[test]
    fn sprint_skip_and_late_kill_accounting() {
        let c = fixture();
        let mut s = State::new(c);
        let mut rng = Rng(1);
        s.sprint = true;
        let mut r = s.reward(c, Kind::Ray, 1, 0, &mut rng);
        r.dw_tags = 1;
        s.kill(c, r, 1, 0, false, false, false, 1., 1., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_coins, 0.);
        assert_eq!(s.metrics.kill_cells, 2.);
        s.boundary(c, false, true, false, 0, 0).unwrap();
        s.kill(c, r, 4, 1, false, false, false, 1., 1., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_coins, 40.);
        assert_eq!(s.metrics.late_kills, 1);
        let gain = s.boundary(c, false, true, false, 2, 0).unwrap();
        assert!((gain - 0.2).abs() < 1e-10);
        assert!((s.metrics.skip_coins - 88.).abs() < 1e-10);
        assert!((s.metrics.skip_cells - 22.).abs() < 1e-10);
        assert_eq!(s.metrics.wave_coins, 12.);
        assert_eq!(s.metrics.kill_cells, 12.);
    }
    #[test]
    fn dw_queue_volley_and_pool_addition() {
        let mut c = fixture();
        let d = c.death.as_mut().unwrap();
        d.pool = 10.;
        d.kill_wall_factor = 2.;
        let d = *d;
        let mut s = State::new(c);
        s.pickup(12);
        assert!(s.prepare_dw(d, 0).unwrap());
        s.tag_done(d, 0, 2).unwrap();
        assert!(s.prepare_dw(d, 1).unwrap());
        s.tag_done(d, 1, 3).unwrap();
        assert_eq!(s.wall.unwrap().pool, 100.);
        assert!(s.prepare_dw(d, 2).unwrap());
        s.tag_done(d, 2, 1).unwrap();
        assert!(s.prepare_dw(d, 3).unwrap());
        s.tag_done(d, 3, 1).unwrap();
        assert_eq!(s.wall.unwrap().pool, 140.);
        assert_eq!(s.metrics.dw_walls, 2);
        assert_eq!(s.wall.unwrap().epoch, 1);
    }
    #[test]
    fn golden_bot_cells_overlap_dw_and_sprint() {
        let c = fixture();
        let mut s = State::new(c);
        let mut r = s.reward(c, Kind::Ray, 1, 0, &mut Rng(1));
        r.dw_tags = 1;
        let effect = s
            .kill(c, r, 1, 0, false, false, false, 6., 3., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_cells, 30.);
        assert!((effect.bot_cells_marginal - 20.).abs() < 1e-12);
        s.sprint = true;
        let effect = s
            .kill(c, r, 1, 1, false, false, false, 6., 3., 1., 1.)
            .unwrap();
        assert_eq!(s.metrics.kill_cells, 36.);
        assert_eq!(effect.bot_marginal, 0.);
        assert!((effect.bot_cells_marginal - 4.).abs() < 1e-12);
    }

    #[test]
    fn uw_profile_dw_quantity_is_latched_when_volley_is_dequeued() {
        let mut c = fixture();
        c.golden = None;
        let d = c.death.as_mut().unwrap();
        d.cd = 4;
        d.quantity = 2;
        d.gap = 3;
        d.pool = 10.;
        let mut d = *d;
        let mut s = State::new(c);
        assert!(s.prepare_dw(d, 4).unwrap());
        s.tag_done(d, 4, 0).unwrap();
        assert_eq!((s.dw_left, s.dw_next), (1, 7));
        d.quantity = 3;
        assert!(!s.prepare_dw(d, 5).unwrap());
        assert_eq!((s.dw_left, s.dw_next), (1, 7));
        assert!(s.prepare_dw(d, 7).unwrap());
        s.tag_done(d, 7, 0).unwrap();
        assert_eq!(s.wall.unwrap().pool, 10.);
        assert!(s.prepare_dw(d, 8).unwrap());
        s.tag_done(d, 8, 0).unwrap();
        assert_eq!((s.dw_left, s.dw_next), (2, 11));
        assert!(s.prepare_dw(d, 11).unwrap());
        s.tag_done(d, 11, 0).unwrap();
        assert!(!s.prepare_dw(d, 12).unwrap());
        assert_eq!(s.dw_queued, 1);
        assert!(s.prepare_dw(d, 14).unwrap());
        s.tag_done(d, 14, 0).unwrap();
        // The queued volley is allocated now, although its first pulse is later.
        assert_eq!((s.dw_left, s.dw_next, s.dw_queued), (3, 17, 0));
        assert_eq!(s.wall.unwrap().pool, 20.);
        d.quantity = 4;
        assert!(!s.prepare_dw(d, 15).unwrap());
        assert!(!s.prepare_dw(d, 16).unwrap());
        assert_eq!((s.dw_left, s.dw_next, s.dw_queued), (3, 17, 1));
        assert!(s.prepare_dw(d, 17).unwrap());
        s.tag_done(d, 17, 0).unwrap();
        assert_eq!((s.dw_left, s.dw_next), (2, 20));
        assert_eq!(s.metrics.dw_completed_volleys, 2);
        assert_eq!(s.metrics.dw_pulses, 6);
    }
}

#[cfg(test)]
mod delayed_dw_tests {
    use super::*;
    #[test]
    fn callback_is_an_event_and_consumed_once() {
        let mut c = fixture();
        c.golden = None;
        c.death.as_mut().unwrap().cd = 100;
        c.death.as_mut().unwrap().gap = 10;
        c.death.as_mut().unwrap().effect_delay = Some(3);
        assert!(c.validate().is_ok());
        let mut state = State::new(c);
        state.schedule_dw_effect(10, 3).unwrap();
        assert_eq!(state.next(), 13);
        assert!(!state.take_dw_effect(12));
        assert!(state.take_dw_effect(13));
        assert!(!state.take_dw_effect(13));
        assert_eq!(state.next(), 100);
        state.record_dw_unique(2);
        assert_eq!(state.metrics.dw_unique_enemies, Some(2));
        assert!(state.metrics.json().ends_with(",\"dw_unique_enemies\":2}"));
    }
    #[test]
    fn reject_overlap_and_unsupported_plus() {
        let mut c = fixture();
        c.death.as_mut().unwrap().effect_delay = Some(1);
        assert!(c.validate().is_err());
        c.death.as_mut().unwrap().gap = 10;
        assert!(c.validate().is_ok());
        c.death.as_mut().unwrap().kill_wall_factor = 1.;
        assert!(c.validate().is_err());
    }
}

#[cfg(test)]
mod sprint_dw_tests {
    use super::*;
    #[test]
    fn repeats_health_but_not_coin_rewards_for_sprint() {
        let mut c = fixture();
        c.death.as_mut().unwrap().repeat_sprint_health = true;
        c.death.as_mut().unwrap().health_cap = 12.5;
        let mut s = State::new(c);
        s.wave_health_gain = 0.1;
        s.wave_earn = 100.;
        let gain = s.boundary(c, false, true, true, 0, 8).unwrap();
        assert!((gain - 0.8).abs() < 1e-12);
        assert_eq!(s.metrics.skip_coins, 0.);
        assert_eq!(s.wave_health_gain, 0.);
        let gain = s.boundary(c, false, true, true, 0, 8).unwrap();
        assert_eq!(gain, 0.);
    }
    #[test]
    fn repeat_clamps_at_cap_and_default_stays_disabled() {
        let mut c = fixture();
        let mut s = State::new(c);
        s.wave_health_gain = 0.5;
        assert_eq!(s.boundary(c, false, true, true, 0, 8).unwrap(), 0.);
        c.death.as_mut().unwrap().repeat_sprint_health = true;
        s.wave_health_gain = 0.5;
        assert_eq!(s.boundary(c, false, true, true, 0, 8).unwrap(), 1.);
        assert_eq!(s.metrics.dw_health, 2.);
    }
}

#[cfg(test)]
mod c32_amp_tests {
    use super::*;
    #[test]
    fn marking_by_final_wave_is_not_an_effect_wave() {
        let mut r = Reward::default();
        assert_eq!(r.source_dw_amp(), 1.);
        r.dw_tags = 1;
        assert_eq!(r.source_dw_amp(), 1.);
        r.effect_wave_amp(50., 1);
        assert_eq!(r.source_dw_amp(), 50.);
        r.effect_wave_amp(50., 2);
        assert_eq!(r.source_dw_amp(), 150.);
    }
    #[test]
    fn source_amplifier_f32_update_and_threshold() {
        let mut r = Reward::default();
        r.effect_wave_amp(1., 3);
        assert_eq!(r.source_dw_amp(), 1.);
        r.effect_wave_amp(1.3, 3);
        let expected = (1.3_f32 + 1.3) + 1.3;
        assert_eq!(r.source_dw_amp(), f64::from(expected));
    }
}

#[cfg(test)]
mod c33_dw_tests {
    use super::*;
    #[test]
    fn fixed_contact_grid_phase_off_grid_and_activation_order() {
        assert_eq!(dw_scene_contact_elapsed(2, 2, 6, 2), None);
        assert_eq!(dw_scene_contact_elapsed(2, 3, 6, 2), None);
        assert_eq!(dw_scene_contact_elapsed(2, 8, 6, 2), Some(6));
        assert_eq!(dw_scene_contact_elapsed(2, 14, 6, 2), Some(12));
        assert_eq!(dw_scene_contact_elapsed(3, 8, 6, 2), Some(6));
        assert_eq!(dw_scene_contact_elapsed(3, 14, 6, 2), Some(12));
        assert_eq!(dw_scene_contact_elapsed(8, 2, 6, 2), None);
        assert_eq!(dw_scene_contact_elapsed(0, 9, 0, 0), None);
        assert_eq!(dw_scene_contact_elapsed(0, 9, 6, 6), None);
        assert_eq!(dw_scene_contact_elapsed(0, 0, 6, 0), None);
        assert_eq!(dw_scene_contact_elapsed(0, 6, 6, 0), Some(6));
        assert_eq!(
            dw_scene_contact_elapsed(1, u64::MAX, 2, 1),
            Some(u64::MAX - 1)
        );
        assert_eq!(dw_scene_contact_elapsed(0, u64::MAX, 2, 1), None);
    }
    #[test]
    fn fixed_contact_grid_matches_independent_count_and_scale() {
        let units = 35.32325821451197;
        for period in 1..=12u64 {
            for phase in 0..period {
                for started in 0..=32u64 {
                    for t in started..=96u64 {
                        let expected = if t > started && t % period == phase {
                            Some(
                                ((started + 1)..=t)
                                    .filter(|tick| tick % period == phase)
                                    .count() as u64
                                    * period,
                            )
                        } else {
                            None
                        };
                        let actual = dw_scene_contact_elapsed(started, t, period, phase);
                        assert_eq!(actual, expected);
                        if let Some(elapsed) = actual {
                            assert_eq!(elapsed % period, 0);
                            assert_eq!(
                                dw_scene_radius(117.53, units, period, elapsed),
                                dw_scene_radius(117.53, units, period, expected.unwrap())
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn source_scale_steps_and_cap_match_iterative_f32() {
        let units = 35.32325821451197;
        let extent = (117.53 / units) as f32;
        let max = 0.566_f32 * (extent * extent + extent * extent).sqrt();
        let mut scale = 0_f32;
        for i in 0..500u64 {
            assert_eq!(
                dw_scene_radius(117.53, units, 6, i * 6).unwrap(),
                f64::from(scale * 1.245_f32) * units
            );
            if scale < max {
                scale += 0.015_f32;
            }
        }
        assert!(dw_scene_radius(117.53, units, 0, 0).is_none());
        assert!(dw_scene_radius(1e12, units, 6, 0).is_none());
    }
    #[test]
    fn source_power_respects_order_and_f32_crit() {
        assert_eq!(dw_source_power(100., 1., 2., 3., 4., 50., 10., 20.), 3600.0);
        let crit = 386.0404145861605_f32;
        let sc = 75.6742131586287_f32;
        let p = dw_source_power(
            2509728828965.542,
            1.,
            426.3104482559999_f32,
            148.,
            crit,
            119.,
            sc,
            52.1,
        );
        assert!((p / 3.4932567712824044e21 - 1.).abs() < 1e-6);
    }
}
