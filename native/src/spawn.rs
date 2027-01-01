//! Candidate ordinary-spawn offer model, from published MyTower wave rules.
//! Not the game's RNG: explicit probabilities, one independent roll stream.
//! Offers are before live caps, type selection, and kill/drop accounting.
use crate::Rng;
use std::io::{self, Write};
const ROLLS: usize = 208;
#[derive(Clone, Copy, Debug)]
struct Config {
    rate: f64,
    balance: f64,
    more: f64,
    double: f64,
}
impl Config {
    fn validate(self) -> Result<Self, String> {
        if [self.rate, self.balance, self.more, self.double]
            .iter()
            .any(|p| !p.is_finite() || !(0.0..=1.0).contains(p))
        {
            return Err("spawn probabilities must be finite fractions in [0,1]".into());
        }
        Ok(self)
    }
    fn expected(self) -> f64 {
        ROLLS as f64 * self.rate * (1. + self.balance + self.more + self.double)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Base,
    EnemyBalance,
    MoreEnemies,
    SameTypeCopy,
}
impl Origin {
    fn index(self) -> usize {
        match self {
            Self::Base => 0,
            Self::EnemyBalance => 1,
            Self::MoreEnemies => 2,
            Self::SameTypeCopy => 3,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::EnemyBalance => "enemy_balance",
            Self::MoreEnemies => "more_enemies",
            Self::SameTypeCopy => "same_type_copy",
        }
    }
}
fn offers(cfg: Config, rng: &mut Rng, mut emit: impl FnMut(usize, Origin)) {
    for roll in 0..ROLLS {
        // Consume all four independent uniforms even on a failed base roll:
        // paired probability comparisons keep the same random inputs.
        let base = rng.chance(cfg.rate);
        let eb = rng.chance(cfg.balance);
        let more = rng.chance(cfg.more);
        let copy = rng.chance(cfg.double);
        if base {
            emit(roll, Origin::Base);
            if eb {
                emit(roll, Origin::EnemyBalance);
            }
            if more {
                emit(roll, Origin::MoreEnemies);
            }
            if copy {
                emit(roll, Origin::SameTypeCopy);
            }
        }
    }
}
fn counts(cfg: Config, seed: u64) -> [u32; 4] {
    let mut n = [0; 4];
    offers(cfg, &mut Rng(seed ^ 0x5af031b6d98d5e03), |_, origin| {
        n[origin.index()] += 1
    });
    n
}
pub(crate) fn run_cli(args: &[String]) -> Result<(), String> {
    let trace = args.get(1).is_some_and(|s| s == "spawn-offers");
    if args.len() != if trace { 7 } else { 8 } {
        return Err("usage: spawn-counts RATE EB MORE DOUBLE FIRST_SEED COUNT | spawn-offers RATE EB MORE DOUBLE SEED".into());
    }
    let p = |i: usize| {
        args[i]
            .parse::<f64>()
            .map_err(|_| "invalid spawn probability")
    };
    let cfg = Config {
        rate: p(2)?,
        balance: p(3)?,
        more: p(4)?,
        double: p(5)?,
    }
    .validate()?;
    let first = args[6].parse::<u64>().map_err(|_| "invalid seed")?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if trace {
        let mut rows = Vec::with_capacity(ROLLS * 4);
        offers(cfg, &mut Rng(first ^ 0x5af031b6d98d5e03), |roll, origin| {
            rows.push((roll, origin))
        });
        writeln!(out, "roll\torigin").map_err(|e| e.to_string())?;
        for (roll, origin) in rows {
            writeln!(out, "{}\t{}", roll, origin.label()).map_err(|e| e.to_string())?;
        }
    } else {
        let n = args[7].parse::<u64>().map_err(|_| "invalid sample count")?;
        if !(1..=4096).contains(&n) || first.checked_add(n - 1).is_none() {
            return Err("invalid sample range".into());
        }
        for i in 0..n {
            let seed = first + i;
            let c = counts(cfg, seed);
            writeln!(out,"{{\"seed\":\"{}\",\"base\":{},\"enemy_balance\":{},\"more_enemies\":{},\"same_type_copy\":{},\"total\":{},\"expected\":{},\"scope\":\"ordinary_spawn_offers_before_caps\"}}",seed,c[0],c[1],c[2],c[3],c.iter().sum::<u32>(),cfg.expected()).map_err(|e|e.to_string())?;
        }
    }
    out.flush().map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_cases() {
        let mut c = Config {
            rate: 0.,
            balance: 1.,
            more: 1.,
            double: 1.,
        };
        assert_eq!(counts(c, 1), [0; 4]);
        c.rate = 1.;
        assert_eq!(counts(c, 1), [208; 4]);
        c.balance = 0.;
        c.more = 0.;
        c.double = 0.;
        assert_eq!(counts(c, 1), [208, 0, 0, 0]);
        c.rate = f64::NAN;
        assert!(c.validate().is_err());
    }
    #[test]
    fn paired_extra_rolls_and_mean() {
        let c = Config {
            rate: 0.56,
            balance: 0.8,
            more: 0.,
            double: 0.25,
        };
        let mut sum = 0u64;
        for seed in 0..1024 {
            let a = counts(c, seed);
            let b = counts(Config { double: 0.5, ..c }, seed);
            assert_eq!(&a[..3], &b[..3]);
            assert!(b[3] >= a[3]);
            assert!(a[1..].iter().all(|x| *x <= a[0]));
            assert_eq!(a, counts(c, seed));
            sum += a.iter().sum::<u32>() as u64;
        }
        assert!((sum as f64 / 1024. - c.expected()).abs() < 2.);
    }
}

/// Source-bound build1330 ordinary T16 late-phase repeat, only for the verified
/// SDK Wave Accelerator M9 ?2 parameter and native gate. Does not create a
/// roster or imply Unity RNG-sequence/roster parity.
#[allow(dead_code)]
pub(crate) fn source_1330_t16_m9_repeat(
    logical_wave: u32,
    native_m9_multiplier: f32,
    first: Option<crate::roster::Kind>,
    roll_0_to_99: u8,
) -> Option<(u32, f32, Option<crate::roster::Kind>)> {
    if !(2500..=3249).contains(&logical_wave) || native_m9_multiplier != 2.0 || roll_0_to_99 > 99 {
        return None;
    }
    let effective = ((logical_wave as f32) * native_m9_multiplier).round_ties_even() as u32;
    let base = match effective {
        5000..=5499 => f32::from_bits(0x41633333),
        5500..=5999 => f32::from_bits(0x4169999a),
        6000..=6499 => f32::from_bits(0x41700000),
        _ => return None,
    };
    let threshold = base + 16.0_f32 / f32::from_bits(0x40366666);
    // Main only reaches this draw after base succeeds; a second Enemy Balance
    // target selection does not overwrite this originally returned type.
    let repeated = first.filter(|_| f32::from(roll_0_to_99) <= threshold);
    Some((effective, threshold, repeated))
}

#[test]
fn source_1330_repeats_first_type_on_integer_gate_without_a_new_type_roll() {
    use crate::roster::Kind::{Ranged, Tank};
    let check = |w, k, roll| source_1330_t16_m9_repeat(w, 2.0, k, roll).unwrap();
    assert_eq!(check(2500, Some(Tank), 19).2, Some(Tank));
    assert_eq!(check(2749, Some(Tank), 20).2, None);
    assert_eq!(check(2750, Some(Ranged), 20).2, Some(Ranged));
    assert_eq!(check(3000, Some(Tank), 21).2, None);
    assert_eq!(check(3200, None, 0).2, None);
    assert_eq!(check(3200, Some(Tank), 0).0, 6400);
    assert!(source_1330_t16_m9_repeat(2500, 1.0, Some(Tank), 0).is_none());
}

/// Build 1330 ordinary T16 Farm, post-sprint Wave Accelerator mastery 9.
/// FieldInfo 0x80000051 -> FieldRef 40 -> 0x04003dc2 (native 28-f32 array).
/// A base roll is strict (unlike repeat) and precedes extra draws, fleet,
/// roster state and contact. It does not make the scheduler replay-ready.
#[allow(dead_code)]
pub(crate) fn source_1330_t16_m9_base(
    logical_wave: u32,
    native_m9_multiplier: f32,
    roll_0_to_99: u8,
) -> Option<(u32, u8, bool)> {
    if !(1800..=4900).contains(&logical_wave) || native_m9_multiplier != 2.0 || roll_0_to_99 > 99 {
        return None;
    }
    let effective = ((logical_wave as f32) * native_m9_multiplier).round_ties_even() as u32;
    let percent = match effective {
        3500..=3999 => 45,
        4000..=4499 => 48,
        4500..=4999 => 49,
        5000..=5499 => 50,
        5500..=5999 => 52,
        6000..=6499 => 54,
        6500..=9800 => 56,
        _ => return None,
    };
    Some((effective, percent, roll_0_to_99 < percent))
}

#[test]
fn source_1330_base_matches_pinned_compiler_metadata_all_rolls() {
    // Existing independently hash-validated constructor bytes used by JS compiler.
    let js = include_str!("../../src/native-spawn-chance1330.mjs");
    let hex = js.split("const RAW_HEX='").nth(1).unwrap().split(char::from(39)).next().unwrap();
    let bytes: Vec<u8> = (0..hex.len()).step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
    assert_eq!(bytes.len(), 112);
    for w in 1800..=4900 {
        let index = (21 + (w * 2 - 3500) / 500).min(27) as usize;
        let percent = f32::from_le_bytes(bytes[index*4..index*4+4].try_into().unwrap());
        for roll in 0..100_u8 {
            assert_eq!(source_1330_t16_m9_base(w, 2.0, roll),
                Some((w * 2, percent as u8, f32::from(roll) < percent)), "wave {w}, roll {roll}");
        }
    }
}

#[test]
fn source_1330_base_spawn_native_w260_bands_and_strict_gates() {
    let bands = [
        (1800, 1999, 45),
        (2000, 2249, 48),
        (2250, 2499, 49),
        (2500, 2749, 50),
        (2750, 2999, 52),
        (3000, 3249, 54),
        (3250, 4900, 56),
    ];
    for (first, last, percent) in bands {
        for w in [first, last] {
            let sample = |roll| source_1330_t16_m9_base(w, 2.0, roll).unwrap();
            assert_eq!(sample(percent - 1), (w * 2, percent, true));
            assert_eq!(sample(percent), (w * 2, percent, false));
            assert_eq!(
                (0..100).filter(|roll| sample(*roll).2).count(),
                percent as usize
            );
        }
    }
    assert!(source_1330_t16_m9_base(1799, 2.0, 0).is_none());
    assert!(source_1330_t16_m9_base(4901, 2.0, 0).is_none());
    assert!(source_1330_t16_m9_base(1800, 2.0, 100).is_none());
    assert!(source_1330_t16_m9_base(1800, f32::from_bits(2.0_f32.to_bits() - 1), 0).is_none());
    assert!(source_1330_t16_m9_base(1800, f32::NAN, 0).is_none());
}

/// One build 1330 ordinary T16 Farm fleet offer on a *verified landed-wave*
/// transition after Intro Sprint. A skipped scheduled wave carries to the next
/// landed wave; no leader geometry, lifetime, or fleet completion is inferred.
#[allow(dead_code)]
pub(crate) fn source_1330_t16_ordinary_fleet(
    previous_landed: u32,
    landed: u32,
    spawn_fraction: f32,
    elapsed_game_seconds: f32,
    already_spawned: bool,
) -> Option<(Option<u32>, bool)> {
    if previous_landed < 1800
        || landed > 4900
        || !matches!(landed.checked_sub(previous_landed), Some(1..=3))
        || !(0.05_f32..=0.75_f32).contains(&spawn_fraction)
        || !elapsed_game_seconds.is_finite()
        || elapsed_game_seconds < 0.0
    {
        return None;
    }
    let due = (previous_landed + 1..=landed).find(|wave| (wave - 995) % 500 == 0);
    let ready =
        due.is_some() && !already_spawned && elapsed_game_seconds >= 26.0_f32 * spawn_fraction;
    Some((due, ready))
}

#[test]
fn source_1330_ordinary_fleet_carries_one_and_uses_fraction_of_wave() {
    let gate = |previous, landed, time, spawned| {
        source_1330_t16_ordinary_fleet(previous, landed, 0.5, time, spawned)
    };
    assert_eq!(gate(2994, 2996, 12.999, false), Some((Some(2995), false)));
    assert_eq!(gate(2994, 2996, 13.0, false), Some((Some(2995), true)));
    assert_eq!(gate(2994, 2995, 13.0, false), Some((Some(2995), true)));
    assert_eq!(gate(2996, 2997, 13.0, false), Some((None, false)));
    assert_eq!(gate(2496, 2497, 13.0, false), Some((None, false)));
    assert_eq!(gate(2497, 2498, 13.0, false), Some((None, false)));
    assert_eq!(gate(2994, 2999, 13.0, false), None);
    assert_eq!(gate(2994, 2994, 13.0, false), None);
    assert_eq!(gate(2994, 2996, f32::NAN, false), None);
    assert_eq!(
        source_1330_t16_ordinary_fleet(2994, 2996, f32::NAN, 13.0, false),
        None
    );
    let mut one_shot = false;
    let mut emissions = 0;
    // One phase-only check across successive Update samples on the landed wave.
    for frame in 0..=260 {
        let (_, ready) = gate(2994, 2996, frame as f32 / 10.0, one_shot).unwrap();
        assert_eq!(ready, frame == 130);
        emissions += u32::from(ready);
        one_shot |= ready;
    }
    assert_eq!(emissions, 1);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Source1330BirthLedger {
    pub offers: u8,
    pub births: u8,
}

/// Expand a source-bound fleet leader call *after* its earlier gating and
/// position selection. Positional context is passed unchanged to the actual
/// allocator callback. Wrapper returns an offer/birth ledger, not a roster.
#[allow(dead_code)]
pub(crate) fn source_1330_fleet_births<T: Copy>(
    leader: crate::roster::Kind,
    support_draw_10_to_15: u8,
    position: T,
    mut offer: impl FnMut(crate::roster::Kind, T, bool) -> bool,
) -> Option<Source1330BirthLedger> {
    use crate::roster::Kind::*;
    let support = match leader {
        Saboteur => Fast,
        Commander => Tank,
        Overcharge => Ranged,
        _ => return None,
    };
    if !(10..=15).contains(&support_draw_10_to_15) {
        return None;
    }
    let support_births = (0..support_draw_10_to_15)
        .map(|_| u8::from(offer(support, position, true)))
        .sum::<u8>();
    let births = support_births + u8::from(offer(leader, position, false));
    Some(Source1330BirthLedger {
        offers: support_draw_10_to_15 + 1,
        births,
    })
}

/// WaveUpdate repeat uses the chosen first type even when its allocator
/// declined the birth. This must not rerun target selection or share an
/// allocator result with an Enemy Balance/heat offer.
#[allow(dead_code)]
pub(crate) fn source_1330_repeat_selected_birth(
    logical_wave: u32,
    native_m9_multiplier: f32,
    first_selected: crate::roster::Kind,
    roll_0_to_99: u8,
    mut offer: impl FnMut(crate::roster::Kind) -> bool,
) -> Option<Source1330BirthLedger> {
    if !first_selected.normal() {
        return None;
    }
    let (_, _, repeat) = source_1330_t16_m9_repeat(
        logical_wave,
        native_m9_multiplier,
        Some(first_selected),
        roll_0_to_99,
    )?;
    Some(Source1330BirthLedger {
        offers: u8::from(repeat.is_some()),
        births: u8::from(repeat.is_some_and(&mut offer)),
    })
}

#[test]
fn source_1330_fleet_births_keep_native_order_and_separate_rejections() {
    use crate::roster::Kind::*;
    for (leader, support) in [(Saboteur, Fast), (Commander, Tank), (Overcharge, Ranged)] {
        for n in [10, 15] {
            let mut calls = Vec::new();
            let got = source_1330_fleet_births(leader, n, (3, 7), |k, anchor, support| {
                calls.push((k, anchor, support));
                support && calls.len() % 2 == 0
            });
            assert_eq!(
                calls[..usize::from(n)],
                vec![(support, (3, 7), true); usize::from(n)]
            );
            assert_eq!(calls[usize::from(n)], (leader, (3, 7), false));
            assert_eq!(
                got.unwrap(),
                Source1330BirthLedger {
                    offers: n + 1,
                    births: n / 2
                }
            );
        }
    }
    assert!(source_1330_fleet_births(Basic, 10, (), |_, _, _| panic!()).is_none());
    assert!(source_1330_fleet_births(Saboteur, 16, (), |_, _, _| panic!()).is_none());
}

#[test]
fn source_1330_repeat_is_an_offer_even_when_first_selected_failed_to_spawn() {
    use crate::roster::Kind::*;
    let first_selected = Fast;
    let first_born = false; // controlled, explicit pool rejection of the first offer
    let mut offers = vec![(first_selected, first_born)];
    let repeat = source_1330_repeat_selected_birth(2996, 2.0, first_selected, 20, |kind| {
        offers.push((kind, true));
        true
    });
    assert_eq!(offers, [(Fast, false), (Fast, true)]);
    assert_eq!(
        repeat.unwrap(),
        Source1330BirthLedger {
            offers: 1,
            births: 1
        }
    );
    let repeat = source_1330_repeat_selected_birth(2996, 2.0, first_selected, 20, |_| false);
    assert_eq!(
        repeat.unwrap(),
        Source1330BirthLedger {
            offers: 1,
            births: 0
        }
    );
    let repeat = source_1330_repeat_selected_birth(2996, 2.0, first_selected, 21, |_| panic!());
    assert_eq!(
        repeat.unwrap(),
        Source1330BirthLedger {
            offers: 0,
            births: 0
        }
    );
}

#[test]
fn source_1330_w260_parameter_phase_keeps_formation_offers_and_births_distinct() {
    use crate::roster::Kind::*;
    // Exact W260 static T16 cadence and fleet schedule, synthetic landed-wave,
    // random draws, shared coordinate, and allocator outcomes. Not gameplay.
    let mut spawned = false;
    let mut total = Source1330BirthLedger {
        offers: 0,
        births: 0,
    };
    for frame in 0..=260 {
        let (origin, due) =
            source_1330_t16_ordinary_fleet(2994, 2996, 0.5, frame as f32 / 10.0, spawned).unwrap();
        assert_eq!(origin, Some(2995));
        if due {
            let x = source_1330_fleet_births(Commander, 12, (3, 7), |kind, anchor, support| {
                assert_eq!(anchor, (3, 7));
                assert_eq!(kind, if support { Tank } else { Commander });
                support // controlled leader allocator exhaustion
            })
            .unwrap();
            total.offers += x.offers;
            total.births += x.births;
            spawned = true;
        }
    }
    assert_eq!(
        total,
        Source1330BirthLedger {
            offers: 13,
            births: 12
        }
    );
}

#[derive(Clone, Copy)]
pub(crate) struct Source1330WeightedState {
    pub tank_active: u32,
    pub protectors_active: u32,
    pub protectors_to_reload: u32,
    pub protector_wave_counter: u32,
    pub protector_last_wave: u32,
    pub protector_wait_waves: u32,
}

/// Main.SpawnRandomBasicEnemy after the opening-wave exceptions. Caller
/// supplies post-heat weights in native B/F/R/T/P selection order and exact
/// per-offer state. The optional fallback roll is only requested if the
/// Protector bucket rejects; success denotes a kind selected, NOT a birth.
#[allow(dead_code)]
pub(crate) fn source_1330_t16_weighted_kind(
    logical_wave: u32,
    weights_bfrtp: [u8; 5],
    roll_0_to_99: u8,
    state: Source1330WeightedState,
    fallback_0_to_2: impl FnOnce() -> Option<u8>,
) -> Option<crate::roster::Kind> {
    use crate::roster::Kind::*;
    if !(1800..=4900).contains(&logical_wave)
        || roll_0_to_99 > 99
        || weights_bfrtp.iter().map(|&w| u16::from(w)).sum::<u16>() != 100
        || state.protector_last_wave > logical_wave
    {
        return None;
    }
    let [b, f, r, t, _] = weights_bfrtp.map(u16::from);
    let roll = u16::from(roll_0_to_99);
    if roll <= b {
        return Some(Basic);
    }
    if roll <= b + f {
        return Some(Fast);
    }
    if roll <= b + f + r {
        return Some(Ranged);
    }
    if roll <= b + f + r + t {
        return Some(if state.tank_active < 61 { Tank } else { Basic });
    }
    let ready = state.protectors_to_reload > 0
        || state.protector_wave_counter == 0
            && logical_wave - state.protector_last_wave >= state.protector_wait_waves;
    if ready && state.protectors_active < 10 {
        return Some(Protector);
    }
    match fallback_0_to_2()? {
        0 => Some(Fast),
        1 => Some(Tank),
        2 => Some(Ranged),
        _ => None,
    }
}

#[test]
fn source_1330_weighted_kind_matches_inclusive_endpoints_and_source_caps() {
    use crate::roster::Kind::*;
    let weights = [24, 23, 19, 21, 13];
    let mut s = Source1330WeightedState {
        tank_active: 60,
        protectors_active: 9,
        protectors_to_reload: 0,
        protector_wave_counter: 0,
        protector_last_wave: 2989,
        protector_wait_waves: 7,
    };
    let pick = |r, s| {
        source_1330_t16_weighted_kind(2996, weights, r, s, || panic!("unneeded fallback RNG"))
    };
    for (r, k) in [
        (0, Basic),
        (24, Basic),
        (25, Fast),
        (47, Fast),
        (48, Ranged),
        (66, Ranged),
        (67, Tank),
        (87, Tank),
        (88, Protector),
        (99, Protector),
    ] {
        assert_eq!(pick(r, s), Some(k));
    }
    s.tank_active = 61;
    assert_eq!(pick(67, s), Some(Basic));
    s.protectors_active = 10;
    let fallback = |i, s| source_1330_t16_weighted_kind(2996, weights, 99, s, || Some(i));
    assert_eq!(fallback(1, s), Some(Tank)); // source fallback does not repeat regular Tank cap
    s.protectors_active = 9;
    s.protector_last_wave = 2990;
    assert_eq!(fallback(0, s), Some(Fast));
    s.protectors_to_reload = 1;
    s.protector_wave_counter = 1;
    assert_eq!(pick(99, s), Some(Protector));
    assert_eq!(
        source_1330_t16_weighted_kind(2996, [0; 5], 0, s, || panic!()),
        None
    );
}

#[test]
fn source_1330_w260_conditional_spawn_offer_calculation() {
    use crate::roster::Kind::*;
    // Verified W260 static T16 context applied to a chosen clean-run wave,
    // plus declared constant 100 Hz game-time updates and held pool states.
    // These are expected offers, not gameplay births, kills or damage.
    let (updates, frames) = crate::source_lifecycle::attempts(0, 0, 3, 7800).unwrap();
    let w = 2996;
    let base = f64::from(source_1330_t16_m9_base(w, 2.0, 0).unwrap().1) / 100.0;
    let repeat = (0..100)
        .filter(|r| {
            source_1330_t16_m9_repeat(w, 2.0, Some(Fast), *r)
                .unwrap()
                .2
                .is_some()
        })
        .count() as f64
        / 100.0;
    // Verified Enemy Balance 80/100, fixed ordinary T16 no More Enemies index 7.
    let offers = updates.len() as f64 * base * (1.0 + 0.8 + repeat);
    let mut state = Source1330WeightedState {
        tank_active: 60,
        protectors_active: 9,
        protectors_to_reload: 0,
        protector_wave_counter: 0,
        protector_last_wave: 2989,
        protector_wait_waves: 7,
    };
    let hist = |s| {
        let mut h = [0_u32; 5];
        // 3 equiprobable fallback draws; don't consume them in non-fallback paths.
        for main in 0..100 {
            for fallback in 0..3 {
                let k = source_1330_t16_weighted_kind(w, [24, 23, 19, 21, 13], main, s, || {
                    Some(fallback)
                })
                .unwrap();
                h[[Basic, Fast, Ranged, Tank, Protector]
                    .iter()
                    .position(|x| *x == k)
                    .unwrap()] += 1;
            }
        }
        h
    };
    assert_eq!(hist(state), [75, 69, 57, 63, 36]);
    state.tank_active = 61;
    state.protectors_active = 10;
    assert_eq!(hist(state), [138, 81, 69, 12, 0]);
    assert!((base - 0.52).abs() < 1e-12);
    assert!((repeat - 0.21).abs() < 1e-12);
    assert!((offers - updates.len() as f64 * 1.0452).abs() < 1e-8);
    println!("conditional W260 logical {}: {} updates, {} attempts, {:.4} expected offers, no births assumed",w,frames,updates.len(),offers);
}
