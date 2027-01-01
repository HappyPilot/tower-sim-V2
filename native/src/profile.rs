//! Explicit effective wave profiles for the experimental engine.
//! No inference of game heat levels, recalculation timing or account stats.
use std::fs;
const HEADER: &str = "wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn";
const COMBAT_SUFFIX: &str =
    "\tprojectile_multiplier\tcl_multiplier\tenemy_attack_multiplier\tworkshop_orbs\textra_orbs";
const FIRING_SUFFIX: &str = "\tattack_speed_stat\tmultishot_targets\tbounce_hops";
const STAT_SUFFIX: &str = "\thealth_multiplier\tregen_multiplier\ttower_damage_multiplier";
const UW_SUFFIX: &str = "\tdw_extra_effect_waves\tspotlight_bonus_multiplier";
const REND_SUFFIX: &str = "\trend_chance\trend_increment";
const ORDNANCE_SUFFIX: &str = "\tsm_quantity_extra\tps_radius_multiplier\tilm_extra_count";
const CF_DURATION_SUFFIX: &str = "\tcf_duration_extra_ticks";
/// Additional perks, sampled only at a played wave. Existing volleys/zones/mines
/// retain their scheduled or armed state; new activations use the latest row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OrdnanceRow {
    pub sm_quantity_extra: u32,
    pub ps_radius_multiplier: f64,
    pub ilm_extra_count: u32,
}
impl Default for OrdnanceRow {
    fn default() -> Self {
        Self {
            sm_quantity_extra: 0,
            ps_radius_multiplier: 1.,
            ilm_extra_count: 0,
        }
    }
}
impl OrdnanceRow {
    fn validate(self) -> Result<Self, String> {
        if self.sm_quantity_extra > 63
            || !self.ps_radius_multiplier.is_finite()
            || !(1.0..=1e6).contains(&self.ps_radius_multiplier)
            || !matches!(self.ilm_extra_count, 0 | 6)
        {
            return Err("invalid effective ordnance profile".into());
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RendRow {
    pub chance: f64,
    pub increment: f64,
}
impl RendRow {
    fn validate(self) -> Result<Self, String> {
        if !self.chance.is_finite()
            || !(0.0..=1.).contains(&self.chance)
            || !self.increment.is_finite()
            || !(0.0..=1e6).contains(&self.increment)
        {
            return Err("invalid effective Rend profile".into());
        }
        Ok(self)
    }
}
/// Additional UW effects relative to the immutable starting UW configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UwRow {
    pub dw_extra_effect_waves: u32,
    pub spotlight_bonus_multiplier: f64,
}
impl Default for UwRow {
    fn default() -> Self {
        Self {
            dw_extra_effect_waves: 0,
            spotlight_bonus_multiplier: 1.,
        }
    }
}
impl UwRow {
    fn validate(self) -> Result<Self, String> {
        if self.dw_extra_effect_waves > 63
            || !self.spotlight_bonus_multiplier.is_finite()
            || !(1.0..=1e6).contains(&self.spotlight_bonus_multiplier)
        {
            return Err("invalid effective UW profile".into());
        }
        Ok(self)
    }
}
/// Independent factors relative to the immutable supplied starting build.
/// Weapon-specific projectile/CL factors remain additional multipliers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StatRow {
    pub health: f64,
    pub regen: f64,
    pub damage: f64,
}
impl Default for StatRow {
    fn default() -> Self {
        Self {
            health: 1.,
            regen: 1.,
            damage: 1.,
        }
    }
}
impl StatRow {
    fn validate(self) -> Result<Self, String> {
        if !self.health.is_finite()
            || !(0.0..=1e6).contains(&self.health)
            || self.health == 0.
            || [self.regen, self.damage]
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1e6).contains(v))
        {
            return Err("invalid effective stat profile".into());
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FiringRow {
    pub attack_speed: f64,
    pub multi_targets: u32,
    pub bounce_hops: u32,
}
impl FiringRow {
    fn validate(self) -> Result<Self, String> {
        if !crate::firing::valid_speed(self.attack_speed)
            || !(1..=64).contains(&self.multi_targets)
            || self.bounce_hops > 64
        {
            return Err("invalid effective firing profile".into());
        }
        Ok(self)
    }
}
/// Explicit effective multipliers relative to the supplied neutral scenario/combat.
/// Not an inference of perk values or in-game timing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CombatRow {
    pub projectile: f64,
    pub cl: f64,
    pub enemy_attack: f64,
    pub orbs: [u32; 2],
}
impl CombatRow {
    fn validate(self) -> Result<Self, String> {
        if [self.projectile, self.cl, self.enemy_attack]
            .iter()
            .any(|x| !x.is_finite() || !(0.0..=1e6).contains(x))
            || self.orbs.iter().any(|n| *n > 16)
        {
            return Err("invalid effective combat profile".into());
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub health_skip: f64,
    pub attack_skip: f64,
    pub armor: u32,
    pub death_defy: f64,
    pub thorns_multiplier: f64,
    pub attack_interval: u64,
    pub boss_spawn: bool,
    pub combat: Option<CombatRow>,
    pub firing: Option<FiringRow>,
    pub stats: Option<StatRow>,
    pub uw: Option<UwRow>,
    pub rend: Option<RendRow>,
    pub ordnance: Option<OrdnanceRow>,
    /// Applied only when a new CF activation starts; existing windows are retained.
    pub cf_duration_extra_ticks: u64,
}
impl Row {
    fn validate(self) -> Result<Self, String> {
        if [
            self.health_skip,
            self.attack_skip,
            self.death_defy,
            self.thorns_multiplier,
        ]
        .iter()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            || self.cf_duration_extra_ticks > 1_000_000
            || self.armor > 10000
            || !(1..=1000000).contains(&self.attack_interval)
        {
            return Err("invalid effective wave rule".into());
        }
        Ok(self)
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Profile(
    Vec<Row>,
    Option<[u32; 2]>,
    Option<u32>,
    Option<UwRow>,
    Option<RendRow>,
    Option<OrdnanceRow>,
    u64,
);
impl Profile {
    pub fn load(path: &str, waves: usize) -> Result<Self, String> {
        Self::parse(&fs::read_to_string(path).map_err(|e| e.to_string())?, waves)
    }
    pub fn parse(text: &str, waves: usize) -> Result<Self, String> {
        if !(1..=10000).contains(&waves) {
            return Err("invalid profile horizon".into());
        }
        let mut lines = text.lines();
        let extended = format!("{HEADER}{COMBAT_SUFFIX}");
        let firing_header = format!("{extended}{FIRING_SUFFIX}");
        let stat_header = format!("{firing_header}{STAT_SUFFIX}");
        let uw_header = format!("{stat_header}{UW_SUFFIX}");
        let rend_header = format!("{uw_header}{REND_SUFFIX}");
        let ordnance_header = format!("{rend_header}{ORDNANCE_SUFFIX}");
        let cf_duration_header = format!("{ordnance_header}{CF_DURATION_SUFFIX}");
        let version = match lines.next() {
            Some(h) if h == HEADER => 1,
            Some(h) if h == extended => 2,
            Some(h) if h == firing_header => 3,
            Some(h) if h == stat_header => 4,
            Some(h) if h == uw_header => 5,
            Some(h) if h == rend_header => 6,
            Some(h) if h == ordnance_header => 7,
            Some(h) if h == cf_duration_header => 8,
            _ => return Err("wave profile header mismatch".into()),
        };
        let combat = version >= 2;
        let firing = version >= 3;
        let mut max_hops = 0;
        let mut max_uw = UwRow::default();
        let mut max_rend = RendRow {
            chance: 0.,
            increment: 0.,
        };
        let mut max_ordnance = OrdnanceRow::default();
        let mut max_cf_duration_extra = 0;
        let mut previous_ilm_extra = 0;
        let mut max_orbs = [0; 2];
        let mut rows = Vec::with_capacity(waves);
        for (i, line) in lines.enumerate() {
            if i >= waves {
                return Err("wave profile exceeds horizon".into());
            }
            let f: Vec<_> = line.split('\t').collect();
            if f.len()
                != match version {
                    1 => 8,
                    2 => 13,
                    3 => 16,
                    4 => 19,
                    5 => 21,
                    6 => 23,
                    7 => 26,
                    _ => 27,
                }
                || f[0].parse::<usize>().ok() != Some(i + 1)
            {
                return Err(format!("invalid wave profile row {}", i + 1));
            }
            let parse_err = || format!("invalid wave profile value at wave {}", i + 1);
            let number = |j: usize| f[j].parse::<f64>().map_err(|_| parse_err());
            let row = Row {
                health_skip: number(1)?,
                attack_skip: number(2)?,
                armor: f[3].parse().map_err(|_| parse_err())?,
                death_defy: number(4)?,
                thorns_multiplier: number(5)?,
                attack_interval: f[6].parse().map_err(|_| parse_err())?,
                combat: if combat {
                    let x = CombatRow {
                        projectile: number(8)?,
                        cl: number(9)?,
                        enemy_attack: number(10)?,
                        orbs: [
                            f[11].parse().map_err(|_| parse_err())?,
                            f[12].parse().map_err(|_| parse_err())?,
                        ],
                    }
                    .validate()?;
                    for i in 0..2 {
                        max_orbs[i] = max_orbs[i].max(x.orbs[i]);
                    }
                    Some(x)
                } else {
                    None
                },
                firing: if firing {
                    let row = FiringRow {
                        attack_speed: number(13)?,
                        multi_targets: f[14].parse().map_err(|_| parse_err())?,
                        bounce_hops: f[15].parse().map_err(|_| parse_err())?,
                    }
                    .validate()?;
                    max_hops = max_hops.max(row.bounce_hops);
                    Some(row)
                } else {
                    None
                },
                stats: if version >= 4 {
                    Some(
                        StatRow {
                            health: number(16)?,
                            regen: number(17)?,
                            damage: number(18)?,
                        }
                        .validate()?,
                    )
                } else {
                    None
                },
                uw: if version >= 5 {
                    let row = UwRow {
                        dw_extra_effect_waves: f[19].parse().map_err(|_| parse_err())?,
                        spotlight_bonus_multiplier: number(20)?,
                    }
                    .validate()?;
                    max_uw.dw_extra_effect_waves =
                        max_uw.dw_extra_effect_waves.max(row.dw_extra_effect_waves);
                    max_uw.spotlight_bonus_multiplier = max_uw
                        .spotlight_bonus_multiplier
                        .max(row.spotlight_bonus_multiplier);
                    Some(row)
                } else {
                    None
                },
                rend: if version >= 6 {
                    let row = RendRow {
                        chance: number(21)?,
                        increment: number(22)?,
                    }
                    .validate()?;
                    max_rend.chance = max_rend.chance.max(row.chance);
                    max_rend.increment = max_rend.increment.max(row.increment);
                    Some(row)
                } else {
                    None
                },
                ordnance: if version >= 7 {
                    let row = OrdnanceRow {
                        sm_quantity_extra: f[23].parse().map_err(|_| parse_err())?,
                        ps_radius_multiplier: number(24)?,
                        ilm_extra_count: f[25].parse().map_err(|_| parse_err())?,
                    }
                    .validate()?;
                    if row.ilm_extra_count < previous_ilm_extra {
                        return Err("ILM perk cannot remove an existing extra ring".into());
                    }
                    previous_ilm_extra = row.ilm_extra_count;
                    max_ordnance.sm_quantity_extra =
                        max_ordnance.sm_quantity_extra.max(row.sm_quantity_extra);
                    max_ordnance.ps_radius_multiplier = max_ordnance
                        .ps_radius_multiplier
                        .max(row.ps_radius_multiplier);
                    max_ordnance.ilm_extra_count =
                        max_ordnance.ilm_extra_count.max(row.ilm_extra_count);
                    Some(row)
                } else {
                    None
                },
                cf_duration_extra_ticks: if version >= 8 {
                    f[26].parse().map_err(|_| parse_err())?
                } else {
                    0
                },
                boss_spawn: match f[7] {
                    "0" => false,
                    "1" => true,
                    _ => return Err(parse_err()),
                },
            }
            .validate()?;
            max_cf_duration_extra = max_cf_duration_extra.max(row.cf_duration_extra_ticks);
            rows.push(row);
        }
        if rows.len() != waves {
            return Err("wave profile must cover every wave".into());
        }
        Ok(Self(
            rows,
            combat.then_some(max_orbs),
            firing.then_some(max_hops),
            (version >= 5).then_some(max_uw),
            (version >= 6).then_some(max_rend),
            (version >= 7).then_some(max_ordnance),
            max_cf_duration_extra,
        ))
    }
    pub fn combat_orb_max(&self) -> Option<[u32; 2]> {
        self.1
    }
    pub fn firing_max_hops(&self) -> Option<u32> {
        self.2
    }
    pub fn uw_max(&self) -> Option<UwRow> {
        self.3
    }
    pub fn rend_max(&self) -> Option<RendRow> {
        self.4
    }
    pub fn ordnance_max(&self) -> Option<OrdnanceRow> {
        self.5
    }
    pub fn cf_duration_extra_max(&self) -> u64 {
        self.6
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn at(&self, wave: usize) -> Row {
        self.0[wave - 1]
    }
}
/// Separate from the legacy constant-chance SDK path. Banked skips and fractional
/// remainder persist when effective chance changes, including exact zero and one.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counter {
    banked: usize,
    remainder: f64,
    source_f32: bool,
}
impl Counter {
    pub(crate) fn anchored(banked: usize, remainder: f64) -> Self {
        debug_assert!(remainder.is_finite() && (0.0..=1.).contains(&remainder));
        Self {
            banked,
            remainder,
            source_f32: false,
        }
    }
    pub(crate) fn source_f32(remainder: f32) -> Self {
        Self {
            banked: 0,
            remainder: f64::from(remainder),
            source_f32: true,
        }
    }
    #[cfg(test)]
    pub(crate) fn source_f32_resume(banked: usize, remainder: f32) -> Result<Self, String> {
        if !remainder.is_finite() || !(0.0..=1.0).contains(&remainder) {
            return Err("invalid explicit persisted ELS carry".into());
        }
        Ok(Self {
            banked,
            remainder: f64::from(remainder),
            source_f32: true,
        })
    }
    pub(crate) fn banked(self) -> usize {
        self.banked
    }
    pub(crate) fn remainder(self) -> f64 {
        self.remainder
    }
    pub fn advance(&mut self, wave: usize, p: f64) -> usize {
        debug_assert!(p.is_finite() && (0.0..=1.0).contains(&p));
        if self.source_f32 {
            let mut carry = self.remainder as f32 + p as f32;
            if carry > 1.0 {
                carry -= 1.0;
                self.banked += 1;
            }
            self.remainder = f64::from(carry);
        } else {
            self.remainder += p;
            if self.remainder > 1.0 {
                self.remainder -= 1.0;
                self.banked += 1;
            }
        }
        wave.saturating_sub(self.banked).max(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_t1_and_t16_els_fresh_carry_diagnostic() {
        for (tier, until, h, a) in [(1, 40, 0.0005_f64, 0.0005_f64),
                                   (1, 40, 0.35_f64, 0.0005_f64),
                                   (16, 1801, 0.025_f64, 0.025_f64),
                                   (16, 2996, 0.025_f64, 0.025_f64),
                                   (16, 4900, 0.025_f64, 0.025_f64)] {
            let [ac,hc]=crate::native_rng::els_carries(None,tier);
            let mut health=Counter::source_f32(hc);
            let mut attack=Counter::source_f32(ac);
            let mut hs=vec![0]; let mut as_=vec![0];
            for w in 2..=until {
                health.advance(w,h);attack.advance(w,a);
                if tier==1 {hs.push(health.banked());as_.push(attack.banked());}
            }
            println!("tier={tier} until={until} carries={hc}/{ac} banked={}/{} health_path={hs:?} attack_path={as_:?}",health.banked(),attack.banked());
            // Exact reference graph only in the explicit fresh T1 static fixture.
            if tier == 1 {
                let expected = if h < 0.01 { vec![0; 40] } else {
                    vec![0,0,0,1,1,1,2,2,2,3,3,4,4,4,5,5,5,6,6,6,7,7,7,8,8,8,9,9,9,10,10,11,11,11,12,12,12,13,13,13]
                };
                assert_eq!(hs, expected);
                assert_eq!(as_, vec![0; 40]);
            } else {
                let expected = match until {1801 => (45,45), 2996 => (74,75), 4900 => (122,123), _ => unreachable!()};
                assert_eq!((health.banked(),attack.banked()), expected);
            }
        }
    }
    #[test]
    fn source_f32_els_matches_independent_arithmetic() {
        for initial in [0.0_f32, 0.5, 0.012451973743736744, 0.640657901763916] {
            let mut counter = Counter::source_f32(initial);
            let mut carry = initial;
            let mut banked = 0;
            for wave in 1..=8000 {
                let chance = [0.442920008509_f64, 0.500069991872, 0.547060030226][(wave / 601) % 3];
                carry += chance as f32;
                if carry > 1. {
                    carry -= 1.;
                    banked += 1;
                }
                assert_eq!(
                    counter.advance(wave, chance),
                    wave.saturating_sub(banked).max(1)
                );
                assert_eq!((counter.remainder() as f32).to_bits(), carry.to_bits());
            }
        }
    }
    #[test]
    fn transitions_keep_skips_and_remainder() {
        let mut c = Counter::default();
        let got = [0.5, 0.5, 0.75, 0., 1., 1., 0., 0.25, 0.25]
            .into_iter()
            .enumerate()
            .map(|(i, p)| c.advance(i + 1, p))
            .collect::<Vec<_>>();
        assert_eq!(got, [1, 2, 2, 3, 3, 3, 4, 5, 5]);
        assert_eq!(c.banked, 4);
        assert_eq!(c.remainder, 0.25);
    }
    #[test]
    fn constant_levels_agree_with_legacy() {
        for p in [0., 0.1, 0.3333333333333333, 0.5, 0.95, 1.] {
            let mut a = Counter::default();
            let mut b = crate::wave::Skip::new(p).unwrap();
            for w in 1..=6500 {
                assert_eq!(a.advance(w, p), b.next(w), "p={p} w={w}");
            }
        }
    }
    #[test]
    fn strict_input() {
        let a = format!("{HEADER}\n1\t0.5\t0.2\t3\t0.3\t0.8\t20\t1\n");
        let p = Profile::parse(&a, 1).unwrap();
        assert_eq!(p.at(1).armor, 3);
        assert!(p.at(1).boss_spawn);
        assert!(Profile::parse(&a, 2).is_err());
        for bad in [
            a.replace("0.5", "NaN"),
            a.replace("0.2", "1.2"),
            a.replace("\t20\t", "\t0\t"),
            a.replace("\t1\n", "\ttrue\n"),
            a.replace("\n1\t", "\n2\t"),
            format!("{a}2\t0\t0\t0\t0\t1\t1\t0\n"),
        ] {
            assert!(Profile::parse(&bad, 1).is_err(), "{bad}");
        }
    }
    #[test]
    fn exact_integer_oracle_each_wave_for_two_variable_tracks() {
        // Dyadic chances use exactly representable binary fractions. The oracle is a
        // closed-form integer prefix sum, independent of the floating accumulator.
        for seed in 0..16usize {
            let mut h = Counter::default();
            let mut a = Counter::default();
            let mut hs = 0usize;
            let mut ats = 0usize;
            for wave in 1..=6500 {
                let hn = (wave * 13 + seed * 7) % 9;
                let an = (wave * 5 + seed * 3 + 1) % 9;
                hs += hn;
                ats += an;
                let reference = |sum: usize| wave.saturating_sub(sum.saturating_sub(1) / 8).max(1);
                assert_eq!(h.advance(wave, hn as f64 / 8.), reference(hs));
                assert_eq!(a.advance(wave, an as f64 / 8.), reference(ats));
            }
        }
    }
    #[test]
    fn extended_schema_is_strict() {
        let text = format!("{HEADER}{COMBAT_SUFFIX}\n1\t0\t0\t0\t0\t1\t10\t0\t1\t0.5\t0.5\t3\t2\n");
        let p = Profile::parse(&text, 1).unwrap();
        assert_eq!(p.combat_orb_max(), Some([3, 2]));
        assert_eq!(p.at(1).combat.unwrap().cl, 0.5);
        for bad in [
            text.replace("0.5", "NaN"),
            text.replace("0.5", "-1"),
            text.replace("\t3\t2\n", "\t17\t2\n"),
            text.replace("\t3\t2\n", "\t3\n"),
        ] {
            assert!(Profile::parse(&bad, 1).is_err());
        }
    }
    #[test]
    fn stat_profile_schema_preserves_legacy_and_rejects_invalid_factors() {
        let text = format!("{HEADER}{COMBAT_SUFFIX}{FIRING_SUFFIX}{STAT_SUFFIX}\n1\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t0.5\t0\t2\n");
        let p = Profile::parse(&text, 1).unwrap();
        assert_eq!(
            p.at(1).stats.unwrap(),
            StatRow {
                health: 0.5,
                regen: 0.,
                damage: 2.
            }
        );
        assert_eq!(p.at(1).firing.unwrap().attack_speed, 100.);
        let neutral = format!("{HEADER}\n1\t0\t0\t0\t0\t1\t10\t0\n");
        assert!(Profile::parse(&neutral, 1).unwrap().at(1).stats.is_none());
        for tail in [
            "0\t0\t2",
            "-1\t0\t2",
            "NaN\t0\t2",
            "1000001\t0\t2",
            "1\t-1\t2",
            "1\t1\t-1",
            "1\t1\tinf",
            "1\t1",
            "1\t1\t1\t1",
        ] {
            let bad = text.replace("0.5\t0\t2\n", &format!("{tail}\n"));
            assert!(Profile::parse(&bad, 1).is_err(), "{tail}");
        }
        let zero_damage = text.replace("0.5\t0\t2\n", "1\t0\t0\n");
        assert_eq!(
            Profile::parse(&zero_damage, 1)
                .unwrap()
                .at(1)
                .stats
                .unwrap()
                .damage,
            0.
        );
    }

    #[test]
    fn uw_profile_v5_strict_bounds_and_legacy_defaults() {
        let header = format!("{HEADER}{COMBAT_SUFFIX}{FIRING_SUFFIX}{STAT_SUFFIX}");
        let row = "1\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1";
        let legacy = Profile::parse(&format!("{header}\n{row}\n"), 1).unwrap();
        assert!(legacy.uw_max().is_none());
        assert!(legacy.at(1).uw.is_none());
        for (extra, bonus) in [(0, 1.), (1, 1.5), (63, 1e6)] {
            let p = Profile::parse(
                &format!("{header}{UW_SUFFIX}\n{row}\t{extra}\t{bonus}\n"),
                1,
            )
            .unwrap();
            assert_eq!(p.at(1).stats, Some(StatRow::default()));
            assert_eq!(p.uw_max(), p.at(1).uw);
            assert_eq!(
                p.at(1).uw.unwrap(),
                UwRow {
                    dw_extra_effect_waves: extra,
                    spotlight_bonus_multiplier: bonus
                }
            );
        }
        for tail in [
            "64\t1",
            "4294967296\t1",
            "-1\t1",
            "1.5\t1",
            "0\t0",
            "0\t0.999",
            "0\tNaN",
            "0\tinf",
            "0\t1000001",
            "0",
            "0\t1\t1",
        ] {
            assert!(
                Profile::parse(&format!("{header}{UW_SUFFIX}\n{row}\t{tail}\n"), 1).is_err(),
                "{tail}"
            );
        }
        let second = row.replacen("1\t", "2\t", 1);
        let p = Profile::parse(
            &format!("{header}{UW_SUFFIX}\n{row}\t2\t1\n{second}\t0\t1.5\n"),
            2,
        )
        .unwrap();
        assert_eq!(
            p.uw_max(),
            Some(UwRow {
                dw_extra_effect_waves: 2,
                spotlight_bonus_multiplier: 1.5
            })
        );
    }

    #[test]
    fn ordnance_v7_strict_bounds_and_ring_monotonicity() {
        let h = format!("{HEADER}{COMBAT_SUFFIX}{FIRING_SUFFIX}{STAT_SUFFIX}{UW_SUFFIX}{REND_SUFFIX}{ORDNANCE_SUFFIX}");
        let row = "1\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t0\t1\t0\t0";
        for (sm, ps, ilm) in [(0, 1., 0), (4, 1.5, 6), (63, 1e6, 6)] {
            let p = Profile::parse(&format!("{h}\n{row}\t{sm}\t{ps}\t{ilm}\n"), 1).unwrap();
            assert_eq!(
                p.at(1).ordnance,
                Some(OrdnanceRow {
                    sm_quantity_extra: sm,
                    ps_radius_multiplier: ps,
                    ilm_extra_count: ilm
                })
            );
            assert_eq!(p.ordnance_max(), p.at(1).ordnance);
            assert_eq!(
                p.at(1).rend,
                Some(RendRow {
                    chance: 0.,
                    increment: 0.
                })
            );
        }
        for tail in [
            "64\t1\t0",
            "-1\t1\t0",
            "1.5\t1\t0",
            "0\t0\t0",
            "0\tNaN\t0",
            "0\tinf\t0",
            "0\t1000001\t0",
            "0\t1\t1",
            "0\t1\t12",
            "0\t1",
            "0\t1\t0\t0",
        ] {
            assert!(
                Profile::parse(&format!("{h}\n{row}\t{tail}\n"), 1).is_err(),
                "{tail}"
            );
        }
        let row2 = row.replacen("1\t", "2\t", 1);
        assert!(Profile::parse(&format!("{h}\n{row}\t0\t1\t6\n{row2}\t0\t1\t0\n"), 2).is_err());
    }

    #[test]
    fn c14_profile_v8_appends_cf_duration_without_changing_prior_columns() {
        let h = format!("{HEADER}{COMBAT_SUFFIX}{FIRING_SUFFIX}{STAT_SUFFIX}{UW_SUFFIX}{REND_SUFFIX}{ORDNANCE_SUFFIX}");
        let row = "1\t0\t0\t0\t0\t1\t10\t0\t1\t1\t1\t0\t0\t100\t1\t0\t1\t1\t1\t0\t1\t0\t0\t0\t1\t0";
        let old = Profile::parse(&format!("{h}\n{row}\n"), 1).unwrap();
        let zero = Profile::parse(&format!("{h}{CF_DURATION_SUFFIX}\n{row}\t0\n"), 1).unwrap();
        assert_eq!(old.at(1), zero.at(1));
        assert_eq!(
            (old.cf_duration_extra_max(), zero.cf_duration_extra_max()),
            (0, 0)
        );
        let row2 = row.replacen("1\t", "2\t", 1);
        let p = Profile::parse(
            &format!("{h}{CF_DURATION_SUFFIX}\n{row}\t0\n{row2}\t1500\n"),
            2,
        )
        .unwrap();
        assert_eq!(p.at(1), old.at(1));
        assert_eq!(p.at(2).cf_duration_extra_ticks, 1500);
        assert_eq!(p.cf_duration_extra_max(), 1500);
        for tail in [
            "-1",
            "1.5",
            "NaN",
            "1000001",
            "18446744073709551616",
            "0\t0",
            "",
        ] {
            assert!(
                Profile::parse(&format!("{h}{CF_DURATION_SUFFIX}\n{row}\t{tail}\n"), 1).is_err(),
                "{tail}"
            );
        }
        assert!(Profile::parse(&format!("{h}\n{row}\t0\n"), 1).is_err());
        assert!(Profile::parse(&format!("{h}{CF_DURATION_SUFFIX}\n{row}\n"), 1).is_err());
        assert_eq!(
            Profile::parse(&format!("{h}{CF_DURATION_SUFFIX}\n{row}\t1000000\n"), 1)
                .unwrap()
                .cf_duration_extra_max(),
            1_000_000
        );
    }
}
