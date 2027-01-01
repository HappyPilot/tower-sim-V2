//! Selected v30 rules documented in https://mytower.app/help/ultimate-weapons.md
//! and https://mytower.app/help/tower-stats.md. Not a complete game implementation.
use crate::combat;
/// Source-local Smite health basis. Recorded wave-boundary activation is a
/// replay policy; the game's actual acquisition frame is not known.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SmitePerks {
    pub wave40: usize,
    pub wave42: usize,
    pub wave48: usize,
    pub tradeoff_bonus: f32,
}
impl SmitePerks {
    pub fn validate(self) -> Result<(), String> {
        if !self.tradeoff_bonus.is_finite()
            || !(0.0..=0.1).contains(&self.tradeoff_bonus)
            || [self.wave40, self.wave42, self.wave48]
                .iter()
                .any(|&w| w > 1_000_000)
        {
            return Err("invalid Smite perk schedule".into());
        }
        Ok(())
    }
    pub fn basis(self, base: f64, boss: bool, wave: usize) -> f64 {
        let active = |w| w != 0 && wave >= w;
        let mut h = base;
        if active(self.wave42) {
            h *= 1. - 0.5 * f64::from(1_f32 + self.tradeoff_bonus);
        }
        if boss {
            if active(self.wave40) {
                h *= 8.;
            }
            if active(self.wave48) {
                h *= 1. - f64::from(0.7_f32) * f64::from(1_f32 + 0.5_f32 * self.tradeoff_bonus);
            }
        }
        h
    }
}

/// Recorded perk waves. Zero unlock means owned at start. The new cooldown
/// applies on renewal, without changing a deadline already in progress.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DomeSchedule {
    pub unlock: usize,
    pub change: usize,
    pub cooldown: u64,
}
impl DomeSchedule {
    pub fn validate(self, r: Rules) -> Result<(), String> {
        if self.unlock > 10000
            || self.change > 10000
            || (self.change == 0) != (self.cooldown == 0)
            || (self.unlock != 0 && r.dome_cd == 0)
            || (self.change != 0 && (self.change < self.unlock || self.cooldown >= r.dome_cd))
        {
            return Err("invalid Dome perk schedule".into());
        }
        Ok(())
    }
    pub fn at(self, wave: usize, mut r: Rules) -> Rules {
        if wave < self.unlock {
            r.dome_cd = 0;
            r.dome_amp = 0.;
            r.dome_block = 0.;
            r.preservation = 0;
        } else if self.change != 0 && wave >= self.change {
            r.dome_cd = self.cooldown;
        }
        r
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub armor: u32,
    pub chain_thunder: u32,
    pub projectile: f64,
    pub dimension_core_p: f64,
    pub melee_growth: bool,
    pub thorns: f64,
    pub boss_thorns_factor: f64,
    pub max_recovery: f64,
    pub dome_block: f64,
    pub dome_amp: f64,
    pub dome_cd: u64,
    /// Official v30 intended reset on health damage, not a counterfactual hit.
    pub dome_health_damage_reset: bool,
    pub preservation: u32,
    pub dd: f64,
    pub shield_charges: u32,
    pub shield_ticks: u64,
    pub shield_lethal_only: bool,
    pub shield_lock_ticks: u64,
    pub second_wind_ticks: u64,
}
impl Default for Rules {
    fn default() -> Self {
        Self {
            armor: 0,
            chain_thunder: 0,
            projectile: 0.,
            dimension_core_p: 0.,
            melee_growth: false,
            thorns: 0.,
            boss_thorns_factor: 0.5,
            max_recovery: 1.,
            dome_block: 0.,
            dome_amp: 0.,
            dome_cd: 0,
            dome_health_damage_reset: false,
            preservation: 0,
            dd: 0.,
            shield_charges: 0,
            shield_ticks: 0,
            shield_lethal_only: false,
            shield_lock_ticks: 0,
            second_wind_ticks: 0,
        }
    }
}
impl Rules {
    pub fn validate(self) -> Result<(), String> {
        if [
            self.projectile,
            self.thorns,
            self.max_recovery,
            self.dome_block,
            self.dome_amp,
            self.dd,
            self.dimension_core_p,
            self.boss_thorns_factor,
        ]
        .iter()
        .any(|x| !x.is_finite() || *x < 0.)
            || self.dome_block > 0.85
            || self.dome_amp > 1.
            || self.dd > 1.
            || self.dimension_core_p > 1.
            || self.boss_thorns_factor > 1.
            || self.max_recovery < 1.
            || self.chain_thunder > 30
            || self.preservation > 11
            || self.shield_charges > 16
            || self.armor > 10000
            || [
                self.dome_cd,
                self.shield_ticks,
                self.shield_lock_ticks,
                self.second_wind_ticks,
            ]
            .iter()
            .any(|x| *x > 100_000_000)
            || self.shield_charges > 0 && self.shield_ticks == 0
            || self.dome_cd == 0
                && (self.dome_block > 0. || self.dome_amp > 0. || self.preservation > 0)
        {
            return Err("invalid v30 rule inputs".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct Target {
    pub hp: f64,
    pub max_hp: f64,
    pub basic_hp: f64,
    pub stacks: u32,
    pub armor: u32,
    pub smite_hits: u32,
    scatter_cl_hits: u32,
    pub thunder_damage: f64,
    source_thunder_cached: Option<f32>,
    pub attacks: u32,
    pub dd_saves: u32,
    pub boss: bool,
    pub penalty_marked: bool,
    pub penalty_triggered: bool,
    pub penalty_thorns: bool,
}
impl Target {
    pub fn new(hp: f64, basic_hp: f64, boss: bool, r: Rules) -> Self {
        Self {
            hp,
            max_hp: hp,
            basic_hp,
            stacks: 0,
            armor: r.armor,
            smite_hits: 0,
            scatter_cl_hits: 0,
            thunder_damage: 0.,
            source_thunder_cached: None,
            attacks: 0,
            dd_saves: 0,
            boss,
            penalty_marked: false,
            penalty_triggered: false,
            penalty_thorns: false,
        }
    }
    pub fn hit(&mut self, amount: f64) -> Result<f64, String> {
        if !amount.is_finite() || amount < 0. {
            return Err("invalid hit".into());
        }
        if self.hp <= 0. || amount == 0. {
            return Ok(0.);
        }
        if self.armor > 0 {
            self.armor -= 1;
            return Ok(0.);
        }
        let d = amount.min(self.hp);
        self.hp -= d;
        Ok(d)
    }
    /// Death Penalty is a spawn mark, not a new per-hit roll.
    /// Only marked projectiles bypass armor. Ordinary weapon damage retains
    /// the existing armor behavior. Unarmored paths already bypass armor.
    pub fn weapon_hit(&mut self, amount: f64, projectile: bool) -> Result<f64, String> {
        if !amount.is_finite() || amount < 0. {
            return Err("invalid hit".into());
        }
        if self.penalty_marked && amount > 0. && self.hp > 0. && (projectile || self.armor == 0) {
            return Ok(self.trigger_penalty().unwrap());
        }
        self.hit(amount)
    }
    /// Direct-damage portion of v30 TotalLightshotDamage. Armor consumes
    /// one point per effective hit (including the last fractional hit).
    /// The original routine may leave a negative residual on a fractional
    /// group; its direct damage branch is skipped for nonpositive residual.
    /// This method does not model the separate Chain Lightning callback.
    pub fn consume_lss_armor(&mut self, count: f32) -> Result<f32, String> {
        if !count.is_finite() || count <= 0. || count > 16_777_216. {
            return Err("invalid LSS effective hit count".into());
        }
        if self.hp <= 0. || self.penalty_marked || self.armor == 0 {
            return Ok(count);
        }
        let consumed = self.armor.min(count.ceil() as u32);
        self.armor -= consumed;
        Ok((count - consumed as f32).max(0.))
    }
    pub fn trigger_penalty(&mut self) -> Option<f64> {
        if self.penalty_marked && self.hp > 0. {
            let hp = self.hp;
            self.hp = 0.;
            self.penalty_triggered = true;
            Some(hp)
        } else {
            None
        }
    }
    pub fn thorn_damage(&mut self, amount: f64) -> Result<f64, String> {
        if self.penalty_thorns {
            self.weapon_hit(amount, false)
        } else {
            self.hit(amount)
        }
    }
    pub fn bolt(&mut self, amount: f64) -> Result<f64, String> {
        let d = self.weapon_hit(amount, false)?;
        self.thunder_damage += d;
        Ok(d)
    }
    /// v30 normal CL damage path for ScatterMain/ScatterChild.
    /// Apply the additive benefit using previous hits, then increment before
    /// armor handling. Caller binds the effective lab benefit explicitly.
    pub fn scatter_bolt(&mut self, amount: f64, benefit: f32) -> Result<f64, String> {
        if !amount.is_finite() || amount < 0. || !benefit.is_finite() || benefit <= 0. {
            return Err("invalid Scatter CL amplification".into());
        }
        let mult = 1_f32 + benefit * self.scatter_cl_hits as f32;
        let scaled = amount * f64::from(mult);
        if !scaled.is_finite() {
            return Err("Scatter CL amplification overflow".into());
        }
        self.scatter_cl_hits = self
            .scatter_cl_hits
            .checked_add(1)
            .ok_or("Scatter CL hit overflow")?;
        self.bolt(scaled)
    }
    pub fn smite(&mut self, level: f64, success: bool) -> Result<f64, String> {
        if level < 0. || !success || self.smite_hits >= 100 || self.hp <= 0. {
            return Ok(0.);
        }
        self.smite_hits += 1;
        let d = self.weapon_hit(combat::smite_hit(level, self.basic_hp, 1.), false)?;
        self.thunder_damage += d;
        Ok(d)
    }
    /// Source-local Smite hit budget, using the existing base-HP and UW+
    /// fraction bindings. Boss/current-perk basis remains approximate.
    pub fn smite_group(&mut self, level: f64, success: bool, hits: f32) -> Result<f64, String> {
        self.smite_group_basis(level, success, hits, self.basic_hp)
    }
    pub fn smite_group_basis(
        &mut self,
        level: f64,
        success: bool,
        hits: f32,
        basis: f64,
    ) -> Result<f64, String> {
        if !hits.is_finite() || hits < 0. || !basis.is_finite() || basis <= 0. {
            return Err("invalid Smite group".into());
        }
        if level < 0. || !success || self.smite_hits >= 100 || self.hp <= 0. || hits == 0. {
            return Ok(0.);
        }
        let attempts = (hits.ceil() as u32).min(100 - self.smite_hits);
        self.smite_hits += attempts;
        let absorbed = self.armor.min(attempts);
        self.armor -= absorbed;
        let remaining = attempts - absorbed;
        if remaining == 0 {
            return Ok(0.);
        }
        let d = self.weapon_hit(combat::smite_hit(level, basis, remaining as f64), false)?;
        self.thunder_damage += d;
        Ok(d)
    }
    /// Zero-power lightning is still a contact in the inspected native path:
    /// ordinary CL consumes one armor point, or triggers a marked unarmored
    /// target. Scatter amplification counters are updated by the caller.
    pub fn zero_bolt_contact(&mut self) -> f64 {
        if self.hp <= 0. {
            return 0.;
        }
        if self.armor > 0 {
            self.armor -= 1;
            0.
        } else {
            self.trigger_penalty().unwrap_or(0.)
        }
    }
    /// Ordinary CL native ordering: Scatter scaling and count before armor;
    /// zero-power callbacks still consume one armor point. No destination
    /// HitMultiplier is applied. Prepared power is distinct from clipped HP.
    pub fn source_bolt(
        &mut self,
        amount: f64,
        scatter: Option<f32>,
    ) -> Result<(f64, f64, bool), String> {
        if !amount.is_finite() || amount < 0. {
            return Err("invalid source CL power".into());
        }
        let raw = if let Some(v) = scatter {
            if !v.is_finite() || v <= 0. {
                return Err("invalid source Scatter factor".into());
            }
            let m = 1_f32 + v * self.scatter_cl_hits as f32;
            self.scatter_cl_hits = self
                .scatter_cl_hits
                .checked_add(1)
                .ok_or("Scatter CL hit overflow")?;
            amount * f64::from(m)
        } else {
            amount
        };
        if !raw.is_finite() {
            return Err("source CL power overflow".into());
        }
        if self.armor > 0 {
            self.armor -= 1;
            return Ok((0., raw, true));
        }
        let d = if self.penalty_marked {
            self.trigger_penalty().unwrap_or(0.)
        } else {
            self.hit(raw)?
        };
        Ok((d, raw, false))
    }
    pub fn source_thunder(&mut self, raw: f64, cap: f32) -> Result<(), String> {
        if self.hp > 0. && cap > 0. {
            self.thunder_damage += raw;
            self.source_thunder_cached = Some(crate::source_cl::thunder(
                self.thunder_damage,
                self.max_hp,
                cap,
            )?);
        }
        Ok(())
    }
    pub fn thunder_cut(&self, level: u32) -> f64 {
        self.source_thunder_cached.map_or_else(
            || ((5. / 3.) * (self.thunder_damage / self.max_hp)).min(0.03 * level as f64),
            f64::from,
        )
    }
    pub fn attack_raw(&mut self, base: f64, r: Rules) -> Result<f64, String> {
        let growth = if r.melee_growth {
            1.04_f64.powf(self.attacks as f64)
        } else {
            1.
        };
        self.attacks = self.attacks.checked_add(1).ok_or("attack count overflow")?;
        let d = base * growth * (1. - self.thunder_cut(r.chain_thunder));
        if !d.is_finite() || d < 0. {
            return Err("invalid enemy attack".into());
        }
        Ok(d)
    }
    /// Installed v1330 isolated ordinary Basic/Boss callback witness.
    /// Caller supplies the native heat result and contact multiplier. Do not
    /// dispatch special enemies, DP, or wall contacts through this boundary.
    #[cfg(test)]
    pub fn source_1330_thorn_hit(
        &mut self,
        thorns_pct: f32,
        contact: f32,
        resistance: f32,
    ) -> Result<f64, String> {
        if !thorns_pct.is_finite()
            || thorns_pct < 0.
            || !contact.is_finite()
            || contact <= 0.
            || !resistance.is_finite()
            || !(0. ..=1.).contains(&resistance)
        {
            return Err("invalid native thorn callback inputs".into());
        }
        if self.hp <= 0. {
            return Ok(0.);
        }
        let offered = self.max_hp
            * f64::from(thorns_pct * 0.01_f32)
            * f64::from(contact)
            * f64::from(resistance);
        if !offered.is_finite() {
            return Err("native thorn damage overflow".into());
        }
        // Native armor consumes the packet before the type-specific rule.
        if self.armor > 0 {
            self.armor -= 1;
            return Ok(0.);
        }
        self.hit(offered * if self.boss { 0.5 } else { 1. })
    }
    pub fn thorn_hit(&mut self, r: Rules) -> Result<f64, String> {
        self.thorn_damage(
            self.max_hp * r.thorns * if self.boss { r.boss_thorns_factor } else { 1. },
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saver {
    None,
    DeathDefy,
    Shield,
    SecondWind,
    Immune,
    Dead,
}
#[derive(Clone, Copy, Debug)]
pub struct HitResult {
    pub saver: Saver,
    pub damage: f64,
    pub dome_blocked: f64,
}
#[derive(Clone, Debug)]
pub struct Survival {
    pub hp: f64,
    pub max_hp: f64,
    pub dome_stacks: u64,
    pub dome_next: u64,
    pub dome_clock_activations: u64,
    pub dome_skip_activations: u64,
    dome_wave_anchor: u64,
    pub shield_meter: u64,
    pub shield_locked_until: u64,
    pub immune_until: u64,
    pub second_wind_used: bool,
    pub last_tick: u64,
}
impl Survival {
    pub fn new(max_hp: f64, r: Rules) -> Self {
        Self {
            hp: max_hp,
            max_hp,
            dome_stacks: 0,
            dome_next: r.dome_cd,
            dome_clock_activations: 0,
            dome_skip_activations: 0,
            dome_wave_anchor: 0,
            shield_meter: r.shield_charges as u64 * r.shield_ticks,
            shield_locked_until: 0,
            immune_until: 0,
            second_wind_used: false,
            last_tick: 0,
        }
    }
    pub fn advance(&mut self, t: u64, regen: f64, r: Rules) -> Result<(), String> {
        self.advance_with_cap(t, regen, r, self.max_hp)
    }
    pub fn advance_with_cap(
        &mut self,
        t: u64,
        regen: f64,
        r: Rules,
        cap: f64,
    ) -> Result<(), String> {
        if !cap.is_finite() || cap < self.max_hp {
            return Err("invalid tower regen cap".into());
        }
        if t < self.last_tick {
            return Err("time reversal".into());
        }
        let elapsed = t - self.last_tick;
        if self.hp < cap {
            self.hp = (self.hp + regen * elapsed as f64).min(cap)
        }
        if r.dome_cd > 0 && t >= self.dome_next {
            let add = (t - self.dome_next) / r.dome_cd + 1;
            self.dome_stacks = self.dome_stacks.checked_add(add).ok_or("Dome overflow")?;
            self.dome_clock_activations = self
                .dome_clock_activations
                .checked_add(add)
                .ok_or("Dome activation overflow")?;
            self.dome_next = self
                .dome_next
                .checked_add(add.checked_mul(r.dome_cd).ok_or("Dome time overflow")?)
                .ok_or("Dome time overflow")?;
        }
        let refill = t.saturating_sub(self.last_tick.max(self.shield_locked_until));
        self.shield_meter = self
            .shield_meter
            .saturating_add(refill)
            .min(r.shield_charges as u64 * r.shield_ticks);
        self.last_tick = t;
        Ok(())
    }
    /// Only an off-to-on transition starts a full cooldown. Earlier elapsed
    /// time, skipped waves and package cuts cannot yield retroactive charges.
    pub(crate) fn start_dome(&mut self, t: u64, old: Rules, now: Rules) -> Result<(), String> {
        if old.dome_cd == 0 && now.dome_cd != 0 {
            self.dome_next = t.checked_add(now.dome_cd).ok_or("Dome unlock overflow")?;
        }
        Ok(())
    }
    /// Apply cooldown cut after advance(t). Carry excess into future cycles.
    pub fn cut_dome(&mut self, t: u64, cut: u64, r: Rules) -> Result<u64, String> {
        if r.dome_cd == 0 || cut == 0 {
            return Ok(0);
        }
        let left = self
            .dome_next
            .checked_sub(t)
            .ok_or("Dome timer before pickup")?;
        if left == 0 {
            return Err("Dome due not processed".into());
        }
        if cut < left {
            self.dome_next -= cut;
            return Ok(0);
        }
        let extra = cut - left;
        let n = 1 + extra / r.dome_cd;
        self.dome_stacks = self.dome_stacks.checked_add(n).ok_or("Dome overflow")?;
        self.dome_clock_activations = self
            .dome_clock_activations
            .checked_add(n)
            .ok_or("Dome activation overflow")?;
        self.dome_next = t + r.dome_cd - extra % r.dome_cd;
        Ok(n)
    }
    /// Official v30: each card-skipped wave repeats one Dome activation if
    /// the preceding played wave had an activation. A reset of stacks does
    /// not erase activation history. Bonus activations do not recur or shift
    /// the natural deadline. The caller closes a played wave once.
    pub fn close_dome_wave(&mut self, card_skips: usize) -> Result<(), String> {
        let activated = self.dome_clock_activations > self.dome_wave_anchor;
        self.dome_wave_anchor = self.dome_clock_activations;
        if activated {
            let n = card_skips as u64;
            self.dome_stacks = self
                .dome_stacks
                .checked_add(n)
                .ok_or("Dome skip stack overflow")?;
            self.dome_skip_activations = self
                .dome_skip_activations
                .checked_add(n)
                .ok_or("Dome skip count overflow")?;
        }
        Ok(())
    }
    pub fn recovery(&mut self, amount: f64, r: Rules) {
        self.hp = (self.hp + amount).min(self.max_hp * r.max_recovery)
    }
    fn shield(&mut self, t: u64, r: Rules) -> bool {
        if r.shield_charges == 0 || self.shield_meter < r.shield_ticks {
            return false;
        }
        self.shield_meter -= r.shield_ticks;
        self.shield_locked_until = t.saturating_add(r.shield_lock_ticks);
        true
    }
    /// Common defensive pipeline; does not consult or mutate life savers.
    fn mitigation(
        &self,
        raw: f64,
        defense: &[f64; 36],
        r: Rules,
    ) -> Result<(f64, f64, f64), String> {
        let pass = if r.dome_cd == 0 {
            1.
        } else {
            ((1. - r.dome_block) * (1. - r.dome_amp).powf(self.dome_stacks as f64)).max(0.0001)
        };
        let dome = raw * (1. - pass);
        let pre = raw * pass;
        let after = combat::reduce_incoming(pre, defense[30], &defense[31..35], defense[35]);
        let without = combat::reduce_incoming(raw, defense[30], &defense[31..35], defense[35]);
        if [dome, after, without]
            .iter()
            .any(|x| !x.is_finite() || *x < 0.)
        {
            return Err("invalid incoming damage".into());
        }
        Ok((after, without, dome))
    }
    pub fn wall_hit(
        &mut self,
        raw: f64,
        defense: &[f64; 36],
        r: Rules,
    ) -> Result<(f64, f64), String> {
        let (after, without, dome) = self.mitigation(raw, defense, r)?;
        if (if r.dome_health_damage_reset {
            after
        } else {
            without
        }) > 0.
        {
            self.dome_stacks = self.dome_stacks.min(r.preservation as u64);
        }
        Ok((after, dome))
    }
    pub fn hit(
        &mut self,
        raw: f64,
        defense: &[f64; 36],
        enemy: &mut Target,
        dd_roll: f64,
        t: u64,
        r: Rules,
    ) -> Result<HitResult, String> {
        self.hit_with_dd_law(raw, defense, enemy, dd_roll, t, r, DeathDefyLaw::Legacy)
    }

    // Opt-in only for an explicitly matched native lethal-hit input. The
    // diagnostic parser and ordinary hit path do not select this law.
    pub(crate) fn hit_with_dd_law(
        &mut self,
        raw: f64,
        defense: &[f64; 36],
        enemy: &mut Target,
        dd_roll: f64,
        t: u64,
        r: Rules,
        law: DeathDefyLaw,
    ) -> Result<HitResult, String> {
        let (after, without, dome) = self.mitigation(raw, defense, r)?;
        let mut result = HitResult {
            saver: Saver::None,
            damage: 0.,
            dome_blocked: dome,
        };
        if t < self.immune_until {
            result.saver = Saver::Immune;
            return Ok(result);
        }
        if after <= 0. {
            if !r.dome_health_damage_reset && without > 0. {
                self.dome_stacks = self.dome_stacks.min(r.preservation as u64)
            }
            return Ok(result);
        }
        if after >= self.hp {
            if law.saves(r.dd, enemy.dd_saves as u64, dd_roll) {
                enemy.dd_saves += 1;
                result.saver = Saver::DeathDefy;
                return Ok(result);
            }
            if self.shield(t, r) {
                result.saver = Saver::Shield;
                return Ok(result);
            }
            if r.second_wind_ticks > 0 && !self.second_wind_used {
                self.second_wind_used = true;
                self.hp = 0.5 * self.max_hp;
                self.immune_until = t.saturating_add(r.second_wind_ticks);
                result.saver = Saver::SecondWind;
                return Ok(result);
            }
            result.saver = Saver::Dead;
        } else if !r.shield_lethal_only && self.shield(t, r) {
            result.saver = Saver::Shield;
            return Ok(result);
        }
        result.damage = after.min(self.hp);
        self.hp -= result.damage;
        self.dome_stacks = self.dome_stacks.min(r.preservation as u64);
        Ok(result)
    }
}
#[derive(Clone, Copy)]
pub(crate) enum DeathDefyLaw {
    Legacy,
    #[allow(dead_code)] // Selection requires source-bound lethal runtime events.
    V1330,
}

impl DeathDefyLaw {
    fn saves(self, chance: f64, saves: u64, roll: f64) -> bool {
        match self {
            Self::Legacy => roll < chance * 0.9_f64.powf(saves as f64),
            Self::V1330 => {
                // Main.HasDeathDefied VA1eadc9d converts a double RNG value
                // to float before multiplying by 100. Effectiveness starts
                // at 1f and each successful save writes old_effect * .9f.
                let mut effectiveness = 1_f32;
                for _ in 0..saves {
                    let next = effectiveness * 0.9_f32;
                    if next == effectiveness {
                        break;
                    }
                    effectiveness = next;
                }
                effectiveness * (chance * 100.) as f32 >= (roll as f32) * 100_f32
            }
        }
    }
}
// v1330 Enemy.ApplyRayShotHit VA221e3fb..443b. The caller must supply
// the actual per-life count before this landed beam, not a launch count.
#[allow(dead_code)] // No authenticated callback producer yet.
pub(crate) fn ray_pre_mitigation1330(spawn_damage: f64, prior_count: i32) -> Option<f64> {
    if prior_count < 0 || !spawn_damage.is_finite() || spawn_damage < 0. {
        return None;
    }
    let raw = spawn_damage * f64::from(f32::from_bits(0x3f851eb8).powf(prior_count as f32));
    raw.is_finite().then_some(raw)
}

// Component-only v1330 ordinary (no tournament wave charge lock).
// Accepts real scaled Main.Update deltas, not arbitrary Rust ticks. No
// Scenario parser/runtime selection until the producer provides those events.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub(crate) struct OrdinaryShield1330 {
    meter: f32,
    per_charge: f32,
    capacity: u32,
    lethal_only: bool,
}

#[allow(dead_code)]
impl OrdinaryShield1330 {
    pub(crate) fn update(&mut self, scaled_delta: f32, active: bool, game_over: bool) {
        let cap = self.per_charge * self.capacity as f32;
        if active && !game_over && self.meter < cap {
            self.meter = (self.meter + scaled_delta).min(cap);
        }
    }

    pub(crate) fn absorb(
        &mut self,
        mitigated_damage: f64,
        health: f64,
        shield_available_in_call: bool,
    ) -> bool {
        if !shield_available_in_call
            || mitigated_damage <= 0.
            || self.meter < self.per_charge
            || (self.lethal_only && mitigated_damage < health)
        {
            return false;
        }
        self.meter = (self.meter - self.per_charge).max(0.);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn defense() -> [f64; 36] {
        let mut x = [0.; 36];
        x[31..35].fill(1.);
        x
    }
    fn enemy(r: Rules) -> Target {
        Target::new(1000., 1000., false, r)
    }
    #[test]
    fn source_neutral_health_w2_terminal_conditional_four_packets() {
        // Exact source wave2 base incoming packet and level-zero neutral
        // tower HP; old reference aggregate 4 hits / 5.54 raw damage.
        // Condition on observed equal packets, do not infer encounter times.
        let rules=Rules::default();
        let mut target=enemy(rules);
        let mut s=Survival::new(5.,rules);
        let packet=1.3859440561427867;
        let mut credited=0.;
        for i in 1..=4 {
            let r=s.hit(packet,&defense(),&mut target,1.,i,rules).unwrap();
            assert_eq!(r.saver,if i==4 {Saver::Dead} else {Saver::None});
            credited+=r.damage;
            if i<4 {assert!(s.hp>0.);}
        }
        assert_eq!(s.hp,0.);
        assert!((credited-5.).abs()<1e-12);
        assert!((4.*packet-5.54).abs()<0.005);
        println!("neutral level0 conditional W2 packets=4 raw={} capped_credit={} death_hit=4",4.*packet,credited);
    }
    #[test]
    fn v1330_ordinary_shield_update_pause_exact_charge_and_contact_policy() {
        let mut native = OrdinaryShield1330 {
            meter: 484.75,
            per_charge: 485.,
            capacity: 3,
            lethal_only: false,
        };
        native.update(0., true, false); // Engine pause has zero scaled delta.
        assert!(!native.absorb(1., 100., true));
        native.update(0.25, true, true); // Game over returns before refill.
        assert!(!native.absorb(1., 100., true));
        native.update(0.25, true, false);
        assert!(!native.absorb(0., 100., true));
        assert!(!native.absorb(1., 100., false));
        assert!(native.absorb(1., 100., true)); // Exact threshold; ordinary toggle off.
        assert!(!native.absorb(100., 100., true));
        native.update(3000., true, false);
        assert_eq!(native.meter, 1455.);
        native.lethal_only = true;
        assert!(!native.absorb(99., 100., true));
        assert!(native.absorb(100., 100., true));
        assert!(native.absorb(120., 100., true));
        assert!(native.absorb(100., 100., true));
        assert!(!native.absorb(100., 100., true));

        // Legacy elapsed-tick API has no pause/event discriminator. Feeding
        // elapsed unscaled time to it would refill on this paused case.
        let r = Rules {
            shield_charges: 3,
            shield_ticks: 1940,
            ..Rules::default()
        };
        let mut legacy = Survival::new(100., r);
        legacy.shield_meter = 1939;
        legacy.advance(1, 0., r).unwrap();
        assert!(legacy.shield(1, r));
    }

    #[test]
    fn v1330_death_defy_exact_threshold_uses_f32_and_preempts_shield() {
        let r = Rules {
            dd: 0.35,
            shield_charges: 1,
            shield_ticks: 100,
            second_wind_ticks: 10,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        let mut enemy = Target::new(100., 100., false, r);
        let hit = s
            .hit_with_dd_law(
                100.,
                &defense(),
                &mut enemy,
                0.35,
                3,
                r,
                DeathDefyLaw::V1330,
            )
            .unwrap();
        assert_eq!(hit.saver, Saver::DeathDefy);
        assert_eq!(enemy.dd_saves, 1);
        assert_eq!(s.hp, 100.);
        assert_eq!(s.shield_meter, 100);
        let hit = s
            .hit_with_dd_law(
                100.,
                &defense(),
                &mut enemy,
                0.35,
                4,
                r,
                DeathDefyLaw::V1330,
            )
            .unwrap();
        assert_eq!(hit.saver, Saver::Shield);
        assert_eq!(enemy.dd_saves, 1);
        let hit = s
            .hit_with_dd_law(
                100.,
                &defense(),
                &mut enemy,
                0.35,
                5,
                r,
                DeathDefyLaw::V1330,
            )
            .unwrap();
        assert_eq!(hit.saver, Saver::SecondWind);
        assert_eq!(enemy.dd_saves, 1);
        let mut legacy = Survival::new(100., r);
        let mut fresh = Target::new(100., 100., false, r);
        assert_eq!(
            legacy
                .hit(100., &defense(), &mut fresh, 0.35, 3, r)
                .unwrap()
                .saver,
            Saver::Shield
        );
        assert_eq!(fresh.dd_saves, 0);
    }

    #[test]
    fn smite_cap_includes_armor_and_independent_roll() {
        let r = Rules {
            armor: 2,
            ..Rules::default()
        };
        let mut e = enemy(r);
        assert_eq!(e.smite(11., false).unwrap(), 0.);
        assert_eq!(e.smite_hits, 0);
        for _ in 0..100 {
            e.smite(11., true).unwrap();
        }
        assert_eq!(e.smite_hits, 100);
        assert_eq!(e.armor, 0);
        assert_eq!(e.hp, 412.);
        assert_eq!(e.smite(11., true).unwrap(), 0.);
    }
    #[test]
    fn chain_thunder_and_melee_growth() {
        let r = Rules {
            chain_thunder: 30,
            melee_growth: true,
            ..Rules::default()
        };
        let mut e = enemy(r);
        e.bolt(540.).unwrap();
        assert!((e.thunder_cut(30) - 0.9).abs() < 1e-12);
        assert!((e.attack_raw(100., r).unwrap() - 10.).abs() < 1e-12);
        assert!((e.attack_raw(100., r).unwrap() - 10.4).abs() < 1e-12);
    }
    #[test]
    fn dome_stacks_cap_reset_preservation() {
        let r = Rules {
            dome_block: 0.5,
            dome_amp: 0.1,
            dome_cd: 10,
            preservation: 2,
            ..Rules::default()
        };
        let mut s = Survival::new(1e6, r);
        let mut e = enemy(r);
        s.advance(50, 0., r).unwrap();
        assert_eq!(s.dome_stacks, 5);
        let z = s.hit(100., &defense(), &mut e, 1., 50, r).unwrap();
        assert!((z.damage - 100. * 0.5 * 0.9_f64.powi(5)).abs() < 1e-12);
        assert_eq!(s.dome_stacks, 2);
        s.advance(100000, 0., r).unwrap();
        let z = s.hit(100., &defense(), &mut e, 1., 100000, r).unwrap();
        assert!((z.damage - 0.01).abs() < 1e-10);
    }
    #[test]
    fn lethal_order_and_dome_preservation() {
        let r = Rules {
            dd: 0.5,
            shield_charges: 1,
            shield_ticks: 100,
            second_wind_ticks: 10,
            dome_block: 0.5,
            dome_cd: 5,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        let mut e = enemy(r);
        s.advance(10, 0., r).unwrap();
        assert_eq!(
            s.hit(1000., &defense(), &mut e, 0.1, 10, r).unwrap().saver,
            Saver::DeathDefy
        );
        assert_eq!(s.dome_stacks, 2);
        assert_eq!(
            s.hit(1000., &defense(), &mut e, 0.47, 10, r).unwrap().saver,
            Saver::Shield
        );
        assert_eq!(
            s.hit(1000., &defense(), &mut e, 0.9, 10, r).unwrap().saver,
            Saver::SecondWind
        );
        assert_eq!(s.hp, 50.);
        assert_eq!(
            s.hit(1000., &defense(), &mut e, 0.9, 11, r).unwrap().saver,
            Saver::Immune
        );
        s.advance(20, 0., r).unwrap();
        assert_eq!(
            s.hit(1000., &defense(), &mut e, 0.9, 20, r).unwrap().saver,
            Saver::Dead
        );
    }
    #[test]
    fn shield_recharge_and_recovery_overheal() {
        let r = Rules {
            shield_charges: 1,
            shield_ticks: 10,
            shield_lock_ticks: 5,
            max_recovery: 3.,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        let mut e = enemy(r);
        assert_eq!(
            s.hit(10., &defense(), &mut e, 1., 0, r).unwrap().saver,
            Saver::Shield
        );
        s.advance(14, 0., r).unwrap();
        assert_eq!(s.shield_meter, 9);
        s.advance(15, 0., r).unwrap();
        assert_eq!(s.shield_meter, 10);
        s.recovery(300., r);
        assert_eq!(s.hp, 300.);
        s.advance(30, 1., r).unwrap();
        assert_eq!(s.hp, 300.);
    }
    #[test]
    fn dome_schedule_crosses_skipped_unlock_and_preserves_running_deadline() {
        let r = Rules {
            dome_block: 0.4,
            dome_amp: 0.01,
            dome_cd: 300,
            ..Rules::default()
        };
        let d = DomeSchedule {
            unlock: 7,
            change: 13,
            cooldown: 240,
        };
        assert!(d.validate(r).is_ok());
        assert!(DomeSchedule { change: 6, ..d }.validate(r).is_err());
        assert!(DomeSchedule { cooldown: 0, ..d }.validate(r).is_err());
        assert!(DomeSchedule { cooldown: 300, ..d }.validate(r).is_err());
        assert!(d.validate(Rules::default()).is_err());
        let off = d.at(1, r);
        let on = d.at(10, r);
        let fast = d.at(13, r);
        let mut s = Survival::new(100., off);
        s.advance(1000, 0., off).unwrap();
        assert_eq!(s.cut_dome(1000, 1500, off).unwrap(), 0);
        s.close_dome_wave(3).unwrap();
        assert_eq!(s.wall_hit(400., &defense(), off).unwrap(), (400., 0.));
        assert_eq!(s.dome_stacks, 0);
        s.start_dome(1000, off, on).unwrap();
        assert_eq!(s.dome_next, 1300);
        assert_eq!(s.wall_hit(400., &defense(), on).unwrap(), (240., 160.));
        s.advance(1100, 0., on).unwrap();
        s.start_dome(1100, on, fast).unwrap();
        s.advance(1299, 0., fast).unwrap();
        assert_eq!(s.dome_stacks, 0);
        s.advance(1300, 0., fast).unwrap();
        assert_eq!((s.dome_stacks, s.dome_next), (1, 1540));
        s.advance(1540, 0., fast).unwrap();
        assert_eq!(s.dome_stacks, 2);
    }
    #[test]
    fn wall_mitigation_consumes_dome_not_shield_or_tower_hp() {
        let r = Rules {
            dome_block: 0.5,
            dome_amp: 0.5,
            dome_cd: 10,
            shield_charges: 1,
            shield_ticks: 100,
            dd: 1.,
            second_wind_ticks: 10,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        s.advance(10, 0., r).unwrap();
        let (damage, dome) = s.wall_hit(400., &defense(), r).unwrap();
        assert_eq!((damage, dome), (100., 300.));
        assert_eq!(s.dome_stacks, 0);
        assert_eq!(s.shield_meter, 100);
        assert_eq!(s.hp, 100.);
        assert!(!s.second_wind_used);
    }
    #[test]
    fn dome_skip_repeats_one_per_skipped_wave_even_after_reset() {
        let r = Rules {
            dome_cd: 5,
            dome_block: 0.5,
            dome_amp: 0.1,
            ..Rules::default()
        };
        let mut s = Survival::new(1000., r);
        s.advance(10, 0., r).unwrap();
        assert_eq!(s.dome_clock_activations, 2);
        s.wall_hit(100., &defense(), r).unwrap();
        assert_eq!(s.dome_stacks, 0);
        s.close_dome_wave(3).unwrap();
        assert_eq!(
            (s.dome_stacks, s.dome_skip_activations, s.dome_next),
            (3, 3, 15)
        );
        s.close_dome_wave(5).unwrap();
        assert_eq!(s.dome_skip_activations, 3);
        s.advance(15, 0., r).unwrap();
        s.close_dome_wave(0).unwrap();
        s.close_dome_wave(4).unwrap();
        assert_eq!(s.dome_skip_activations, 3);
    }
    #[test]
    fn dome_skip_gcomp_activation_qualifies() {
        let r = Rules {
            dome_cd: 20,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        s.advance(5, 0., r).unwrap();
        assert_eq!(s.cut_dome(5, 20, r).unwrap(), 1);
        let deadline = s.dome_next;
        s.close_dome_wave(2).unwrap();
        assert_eq!(s.dome_stacks, 3);
        assert_eq!(s.dome_skip_activations, 2);
        assert_eq!(s.dome_next, deadline);
    }
    #[test]
    fn penalty_marks_armor_and_thorn_policy() {
        let mut e = Target::new(
            1000.,
            100.,
            true,
            Rules {
                armor: 2,
                ..Rules::default()
            },
        );
        e.penalty_marked = true;
        assert_eq!(e.weapon_hit(1., false).unwrap(), 0.);
        assert_eq!(e.armor, 1);
        assert_eq!(e.weapon_hit(0., true).unwrap(), 0.);
        assert_eq!(e.weapon_hit(1., true).unwrap(), 1000.);
        assert!(e.penalty_triggered);
        let mut e = Target::new(1000., 100., true, Rules::default());
        e.penalty_marked = true;
        assert_eq!(e.thorn_damage(1.).unwrap(), 1.);
        assert!(!e.penalty_triggered);
        e.penalty_thorns = true;
        assert_eq!(e.thorn_damage(1.).unwrap(), 999.);
        assert!(e.penalty_triggered);
    }
    #[test]
    fn official_dome_preserves_stacks_when_actual_health_damage_is_zero() {
        let r = Rules {
            dome_cd: 10,
            dome_block: 0.5,
            dome_amp: 0.5,
            preservation: 1,
            dome_health_damage_reset: true,
            ..Rules::default()
        };
        let mut d = defense();
        d[35] = 20.;
        let mut s = Survival::new(1000., r);
        let mut e = enemy(r);
        s.advance(20, 0., r).unwrap();
        assert_eq!(s.dome_stacks, 2);
        let z = s.hit(100., &d, &mut e, 1., 20, r).unwrap();
        assert_eq!(z.damage, 0.);
        assert_eq!(s.dome_stacks, 2);
        let (wall, _) = s.wall_hit(100., &d, r).unwrap();
        assert_eq!(wall, 0.);
        assert_eq!(s.dome_stacks, 2);
        let (wall, _) = s.wall_hit(1000., &d, r).unwrap();
        assert_eq!(wall, 105.);
        assert_eq!(s.dome_stacks, 1);
        s.advance(30, 0., r).unwrap();
        let z = s.hit(1000., &d, &mut e, 1., 30, r).unwrap();
        assert_eq!(z.damage, 105.);
        assert_eq!(s.dome_stacks, 1);
        let mut legacy = r;
        legacy.dome_health_damage_reset = false;
        let mut s = Survival::new(1000., legacy);
        s.advance(20, 0., legacy).unwrap();
        assert_eq!(s.hit(100., &d, &mut e, 1., 20, legacy).unwrap().damage, 0.);
        assert_eq!(s.dome_stacks, 1);
    }
    #[test]
    fn official_dome_preserves_stacks_across_life_savers() {
        let r = Rules {
            dome_cd: 10,
            dome_block: 0.5,
            dome_amp: 0.1,
            dome_health_damage_reset: true,
            dd: 0.5,
            shield_charges: 1,
            shield_ticks: 100,
            second_wind_ticks: 10,
            ..Rules::default()
        };
        let mut s = Survival::new(100., r);
        let mut e = enemy(r);
        s.advance(20, 0., r).unwrap();
        for (roll, saver) in [
            (0.1, Saver::DeathDefy),
            (0.9, Saver::Shield),
            (0.9, Saver::SecondWind),
            (0.9, Saver::Immune),
        ] {
            assert_eq!(
                s.hit(1000., &defense(), &mut e, roll, 20, r).unwrap().saver,
                saver
            );
            assert_eq!(s.dome_stacks, 2);
        }
    }
}

#[cfg(test)]
mod scatter_reference_tests {
    use super::*;
    #[test]
    fn source_additive_previous_hits_and_armor() {
        let mut e = Target::new(
            100000.,
            100000.,
            false,
            Rules {
                armor: 1,
                ..Rules::default()
            },
        );
        assert_eq!(e.scatter_bolt(100., 37.5).unwrap(), 0.);
        assert_eq!(e.scatter_bolt(100., 37.5).unwrap(), 3850.);
        assert_eq!(e.scatter_bolt(100., 37.5).unwrap(), 7600.);
        assert_eq!(e.thunder_damage, 11450.);
        assert_eq!(e.scatter_cl_hits, 3);
    }
    #[test]
    fn fresh_instance_starts_unamplified() {
        let mut a = Target::new(100000., 100000., false, Rules::default());
        a.scatter_bolt(100., 37.5).unwrap();
        let mut b = Target::new(100000., 100000., false, Rules::default());
        assert_eq!(b.scatter_bolt(100., 37.5).unwrap(), 100.);
        assert_eq!(b.scatter_bolt(100., 37.5).unwrap(), 3850.);
        assert_eq!(a.scatter_cl_hits, 1);
    }
    #[test]
    fn invalid_amplification_does_not_consume_hit() {
        let mut e = Target::new(1000., 1000., false, Rules::default());
        assert!(e.scatter_bolt(f64::INFINITY, 37.5).is_err());
        assert!(e.scatter_bolt(100., f32::NAN).is_err());
        assert_eq!(e.scatter_cl_hits, 0);
        assert_eq!(e.hp, 1000.);
    }
}

#[cfg(test)]
mod c27_lss_armor_tests {
    use super::*;
    fn target(armor: u32) -> Target {
        Target::new(
            1000.,
            1000.,
            false,
            Rules {
                armor,
                ..Rules::default()
            },
        )
    }
    #[test]
    fn source_integer_group_fraction_and_remaining_armor() {
        let mut e = target(2);
        assert_eq!(e.consume_lss_armor(3.).unwrap(), 1.);
        assert_eq!(e.armor, 0);
        let mut e = target(5);
        assert_eq!(e.consume_lss_armor(3.).unwrap(), 0.);
        assert_eq!(e.armor, 2);
    }
    #[test]
    fn source_fractional_groups() {
        let mut e = target(2);
        assert_eq!(e.consume_lss_armor(2.5).unwrap(), 0.5);
        assert_eq!(e.armor, 0);
        let mut e = target(4);
        assert_eq!(e.consume_lss_armor(2.5).unwrap(), 0.);
        assert_eq!(e.armor, 1);
    }
    #[test]
    fn penalty_and_invalid_count_do_not_spend_armor() {
        let mut e = target(5);
        e.penalty_marked = true;
        assert_eq!(e.consume_lss_armor(3.).unwrap(), 3.);
        assert_eq!(e.armor, 5);
        assert!(e.consume_lss_armor(0.).is_err());
        assert!(e.consume_lss_armor(f32::NAN).is_err());
        assert_eq!(e.armor, 5);
    }
    #[test]
    fn fast_arithmetic_matches_reference_loop() {
        // Independently express one-hit-at-a-time source loop. Include
        // fractional Echo counts, exact boundaries, zero armor.
        for armor in 0..=100 {
            for eighths in 1..=800 {
                let count = eighths as f32 / 8.;
                let (mut left, mut a) = (count, armor);
                while left > 0. && a > 0 {
                    left -= 1.;
                    a -= 1;
                }
                let mut e = target(armor);
                assert_eq!(e.consume_lss_armor(count).unwrap(), left.max(0.));
                assert_eq!(e.armor, a);
            }
        }
    }
}

#[cfg(test)]
mod c28_tests {
    use super::*;
    #[test]
    fn smite_counts_before_armor_and_caps_at_100() {
        let mut e = Target::new(
            100000.,
            100000.,
            false,
            Rules {
                armor: 2,
                ..Rules::default()
            },
        );
        assert_eq!(e.smite_group(4., true, 3.).unwrap(), 250.);
        assert_eq!(e.smite_hits, 3);
        assert_eq!(e.armor, 0);
        e.smite_hits = 98;
        assert_eq!(e.smite_group(4., true, 5.).unwrap(), 500.);
        assert_eq!(e.smite_hits, 100);
        assert_eq!(e.smite_group(4., true, 5.).unwrap(), 0.);
    }
    #[test]
    fn fractional_smite_and_full_absorption() {
        let mut e = Target::new(
            100000.,
            100000.,
            false,
            Rules {
                armor: 4,
                ..Rules::default()
            },
        );
        assert_eq!(e.smite_group(4., true, 2.5).unwrap(), 0.);
        assert_eq!((e.smite_hits, e.armor), (3, 1));
        assert_eq!(e.smite_group(4., true, 1.5).unwrap(), 250.);
        assert_eq!((e.smite_hits, e.armor), (5, 0));
        assert_eq!(e.smite_group(4., true, 0.).unwrap(), 0.);
        assert_eq!(e.smite_group(4., false, 5.).unwrap(), 0.);
        assert_eq!(e.smite_hits, 5);
    }
    #[test]
    fn zero_bolt_contact_is_not_noop_on_armor() {
        let mut e = Target::new(
            1000.,
            1000.,
            false,
            Rules {
                armor: 1,
                ..Rules::default()
            },
        );
        e.penalty_marked = true;
        assert_eq!(e.zero_bolt_contact(), 0.);
        assert_eq!((e.armor, e.hp), (0, 1000.));
        assert_eq!(e.zero_bolt_contact(), 1000.);
        assert_eq!(e.hp, 0.);
    }
    #[test]
    fn smite_group_matches_integer_per_hit_reference() {
        for armor in 0..=20 {
            for spent in [0, 1, 50, 95, 99, 100] {
                for n in 0..=32 {
                    let r = Rules {
                        armor,
                        ..Rules::default()
                    };
                    let mut a = Target::new(100000., 100000., false, r);
                    let mut b = a.clone();
                    a.smite_hits = spent;
                    b.smite_hits = spent;
                    let d = a.smite_group(4., true, n as f32).unwrap();
                    let d0 = (0..n).map(|_| b.smite(4., true).unwrap()).sum::<f64>();
                    assert_eq!(
                        (d, a.smite_hits, a.armor, a.hp),
                        (d0, b.smite_hits, b.armor, b.hp)
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod c29_perk_tests {
    use super::*;
    #[test]
    fn boss_perk_order_and_boundaries() {
        let p = SmitePerks {
            wave40: 2587,
            wave42: 0,
            wave48: 2812,
            tradeoff_bonus: 0.1,
        };
        assert!(p.validate().is_ok());
        assert_eq!(p.basis(100., true, 2586), 100.);
        assert_eq!(p.basis(100., true, 2587), 800.);
        let expected = 800. * (1. - f64::from(0.7_f32) * f64::from(1.05_f32));
        assert_eq!(p.basis(100., true, 2812), expected);
        assert_eq!(p.basis(100., false, 3720), 100.);
    }
    #[test]
    fn enemy_health_perk_affects_both_bases() {
        let p = SmitePerks {
            wave40: 2,
            wave42: 3,
            wave48: 4,
            tradeoff_bonus: 0.1,
        };
        let r = 1. - 0.5 * f64::from(1.1_f32);
        assert_eq!(p.basis(100., false, 2), 100.);
        assert_eq!(p.basis(100., false, 3), 100. * r);
        assert_eq!(p.basis(100., true, 3), 100. * r * 8.);
    }
    #[test]
    fn smite_override_does_not_mutate_spawn_hp() {
        let mut e = Target::new(1e7, 100000., true, Rules::default());
        assert_eq!(e.smite_group_basis(4., true, 3., 800000.).unwrap(), 6000.);
        assert_eq!(e.basic_hp, 100000.);
        assert_eq!(e.max_hp, 1e7);
        assert_eq!(e.smite_hits, 3);
        assert!(e.smite_group_basis(4., true, 1., f64::NAN).is_err());
        assert_eq!(e.smite_hits, 3);
    }
}

#[cfg(test)]
mod c40_source_tests {
    use super::*;
    #[test]
    fn scatter_count_precedes_armor_and_source_thunder_is_cached() {
        let mut t = Target::new(10000., 10000., false, Rules::default());
        t.armor = 2;
        assert_eq!(t.source_bolt(0., Some(2.)).unwrap(), (0., 0., true));
        assert_eq!(t.source_bolt(100., Some(2.)).unwrap(), (0., 300., true));
        assert_eq!(t.source_bolt(100., Some(2.)).unwrap(), (500., 500., false));
        t.source_thunder(500., 0.9).unwrap();
        let cut = t.thunder_cut(30);
        t.max_hp = 20000.;
        assert_eq!(t.thunder_cut(30), cut);
        t.source_thunder(0., 0.9).unwrap();
        assert_eq!(
            t.thunder_cut(30),
            f64::from(crate::source_cl::thunder(500., 20000., 0.9).unwrap())
        );
    }
    #[test]
    fn marked_zero_power_still_requires_armor_to_be_removed() {
        let mut t = Target::new(100., 100., false, Rules::default());
        t.penalty_marked = true;
        t.armor = 1;
        assert_eq!(t.source_bolt(0., None).unwrap(), (0., 0., true));
        assert_eq!(t.source_bolt(0., None).unwrap(), (100., 0., false));
        assert!(t.penalty_triggered);
    }
}

#[cfg(test)]
#[test]
fn source_1330_thorns_resistance_boundary() {
    let r = Rules::default();
    let factor = 1_f32 + (-0.01_f32 * 40_f32) * (1_f32 - 0.2_f32);
    let expected = 1000. * f64::from(113.84999_f32 * 0.01_f32) * f64::from(factor);
    let mut base = Target::new(1000., 1000., false, r);
    let mut boss = Target::new(1000., 1000., true, r);
    let mut armor = Target::new(1000., 1000., true, r);
    armor.armor = 1;
    let mut clipped = Target::new(1000., 1000., false, r);
    clipped.hp = 10.;
    assert_eq!(
        base.source_1330_thorn_hit(113.84999, 1., factor).unwrap(),
        expected
    );
    assert_eq!(
        boss.source_1330_thorn_hit(113.84999, 1., factor).unwrap(),
        expected * 0.5
    );
    assert_eq!(
        armor.source_1330_thorn_hit(113.84999, 1., factor).unwrap(),
        0.
    );
    assert_eq!(armor.armor, 0);
    assert_eq!(
        clipped
            .source_1330_thorn_hit(113.84999, 1., factor)
            .unwrap(),
        10.
    );
    assert!(armor.source_1330_thorn_hit(100., 1., f32::NAN).is_err());
}
