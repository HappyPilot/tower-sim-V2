//! Exact build-1330 converted-drop numerical kernel on supplied native contact.
//! Not scheduled by the simulator: exact arbitration plus supplied physics callbacks;
//! no inferred trajectory, collision ordering or dynamic oracle.
//! Source VAs: Enemy.OnTriggerEnter2D 0x2235136–0x22351f6 and
//! 0x2235222–0x2235298; Enemy.ApplyStun 0x2237451.
//! Converted chance comes from the installed native field RVA, not the catalog.
use crate::v30::Target;
mod geometry;

const ELF: &str = "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a";
const META: &str = "f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Drop1330 {
    NoDrop,
    NoFreeSlot,
    Ordinary,
    Converted,
}

/// Arbitration only: callbacks model native random API domains and pool
/// probe; this does not infer any Unity runtime callback or allocate a mine.
pub(crate) fn arbitrate_drop_1330(
    elf: &str,
    meta: &str,
    workshop_active: bool,
    drop_percent: f32,
    resolved_rarity: Option<u8>,
    module_marked_slots: usize,
    integer_roll: impl FnOnce() -> u8,
    unit_roll: impl FnOnce() -> f32,
    has_next_slot: impl FnOnce() -> bool,
) -> Result<Drop1330, String> {
    if elf != ELF
        || meta != META
        || !drop_percent.is_finite()
        || drop_percent < 0.0
        || module_marked_slots > 50
        || resolved_rarity.is_some_and(|n| !(4..=15).contains(&n))
    {
        return Err("unverified native Space Displacer arbitration inputs".into());
    }
    if !workshop_active {
        return Ok(Drop1330::NoDrop);
    }
    let roll = integer_roll();
    if roll >= 100 {
        return Err("ordinary mine roll outside Unity Range(0,100)".into());
    }
    if f32::from(roll) >= drop_percent {
        return Ok(Drop1330::NoDrop);
    }
    // ModuleManager.Initialize info19 -> metadata field ordinal2, token
    // 0x04003D9C. GetUniqueBenefit returns double for the effective rarity,
    // and Random.value arrives as single, promoted before comparison.
    let converted = if let Some(rarity) = resolved_rarity.filter(|_| module_marked_slots < 20) {
        let chance = match rarity {
            4..=5 => 0.15_f64,
            6..=7 => 0.20,
            8..=9 => 0.25,
            _ => 0.30,
        };
        let roll = unit_roll();
        if !(0.0..=1.0).contains(&roll) {
            return Err("Space Displacer roll outside Unity Random.value".into());
        }
        f64::from(roll) <= chance
    } else {
        false
    };
    Ok(if !has_next_slot() {
        Drop1330::NoFreeSlot
    } else if converted {
        Drop1330::Converted
    } else {
        Drop1330::Ordinary
    })
}

/// Workshop controller's shared 50 serialized slots, bounded to confirmed
/// callback inputs. Sprite enabled state is passed from the caller, not
/// inferred from coroutine/rotation or the persistent module mark.
pub(crate) struct WorkshopPool1330 {
    cursor: Option<usize>,
    active: [bool; 50],
    module_marked: [bool; 50],
}

impl WorkshopPool1330 {
    pub(crate) fn fresh_controller() -> Self {
        Self {
            cursor: Some(0),
            active: [false; 50],
            module_marked: [false; 50],
        }
    }

    pub(crate) fn observe_renderers(
        &mut self,
        slot: usize,
        ordinary: bool,
        module: bool,
    ) -> Option<()> {
        *self.active.get_mut(slot)? = ordinary || module;
        Some(())
    }

    pub(crate) fn offer(
        &mut self,
        elf: &str,
        meta: &str,
        workshop_active: bool,
        drop_percent: f32,
        effective_module_rarity: Option<u8>,
        drop_roll: impl FnOnce() -> u8,
        conversion_roll: impl FnOnce() -> f32,
    ) -> Result<(Drop1330, Option<usize>), String> {
        let mut next_slot = None;
        let count = self.module_marked.iter().filter(|&&b| b).count();
        let result = arbitrate_drop_1330(
            elf,
            meta,
            workshop_active,
            drop_percent,
            effective_module_rarity,
            count,
            drop_roll,
            conversion_roll,
            || {
                let start = self.cursor.unwrap_or(0);
                next_slot = (0..50).map(|i| (start + i) % 50).find(|&i| !self.active[i]);
                next_slot.is_some()
            },
        )?;
        match result {
            Drop1330::NoFreeSlot => self.cursor = None,
            Drop1330::Ordinary | Drop1330::Converted => {
                let i = next_slot.ok_or("missing free workshop mine slot")?;
                self.cursor = Some(i);
                self.module_marked[i] = result == Drop1330::Converted;
            }
            Drop1330::NoDrop => (),
        }
        Ok((result, next_slot))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct NativeContact {
    pub tower_damage: f64,
    pub core: f32,
    pub hit_multiplier: f64,
    pub ilm_benefit: f64,
    pub critical_chance_pct: f32,
    pub critical_multiplier: f32,
    pub super_chance_pct: f32,
    pub super_multiplier: f32,
    pub stun_research: i32,
    pub fleet: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct VerifiedContact1330(NativeContact);

impl VerifiedContact1330 {
    pub(crate) fn bind(elf: &str, meta: &str, contact: NativeContact) -> Result<Self, String> {
        if elf != ELF || meta != META {
            return Err("unsupported module-mine native build".into());
        }
        let x = contact;
        if [
            x.tower_damage,
            f64::from(x.core),
            x.hit_multiplier,
            x.ilm_benefit,
            f64::from(x.critical_chance_pct),
            f64::from(x.critical_multiplier),
            f64::from(x.super_chance_pct),
            f64::from(x.super_multiplier),
        ]
        .iter()
        .any(|v| !v.is_finite() || *v < 0.0)
            || x.stun_research < 0
        {
            return Err("invalid converted mine native inputs".into());
        }
        Ok(Self(x))
    }

    /// Diagnostic route only: an explicitly identified ordinary player
    /// physics callback, not a synthesized overlap or per-tick timer.
    pub(crate) fn on_converted_burst_enter(
        self,
        stage: geometry::MinePhase,
        collider_tag: u16,
        target: &mut Target,
        timer: &mut f32,
        effectiveness: &mut f32,
    ) -> Result<Option<f64>, String> {
        if !stage.colliders().1 || collider_tag != 20016 {
            return Ok(None);
        }
        self.apply_unmodified_first_hit(target, timer, effectiveness)
            .map(Some)
    }

    /// First-contact branch only. Reject armor/penalty until composed with native
    /// ApplyILMDamage rules; caller attests no suppression, charge, or previous hit.
    pub(crate) fn apply_unmodified_first_hit(
        self,
        target: &mut Target,
        stun_remaining: &mut f32,
        stun_effectiveness: &mut f32,
    ) -> Result<f64, String> {
        if target.armor != 0
            || target.penalty_marked
            || target.hp <= 0.0
            || !stun_remaining.is_finite()
            || *stun_remaining < 0.0
            || !stun_effectiveness.is_finite()
            || !(0.0..=1.0).contains(stun_effectiveness)
        {
            return Err("unsupported converted mine target state".into());
        }
        let x = self.0;
        let c = x.critical_chance_pct * 0.01_f32;
        let crit = 1.0_f32 + x.critical_multiplier * c;
        let supercrit = 1.0_f32 + (x.super_chance_pct * 0.01_f32) * (c * x.super_multiplier);
        let base = ((x.tower_damage * f64::from(x.core)) * x.hit_multiplier) * x.ilm_benefit;
        let dealt = target.weapon_hit((base * f64::from(crit)) * f64::from(supercrit), false)?;
        if x.stun_research > 0 {
            let duration = if x.fleet { 1.2_f32 } else { 2.4_f32 } * *stun_effectiveness;
            *stun_effectiveness *= 0.995_f32.powf(duration);
            if duration > *stun_remaining {
                *stun_remaining = duration;
            }
        }
        Ok(dealt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v30::Rules;

    fn exact_contact() -> NativeContact {
        NativeContact {
            tower_damage: 10.0,
            core: 2.0,
            hit_multiplier: 0.5,
            ilm_benefit: 30.0,
            critical_chance_pct: 50.0,
            critical_multiplier: 4.0,
            super_chance_pct: 25.0,
            super_multiplier: 8.0,
            stun_research: 1,
            fleet: false,
        }
    }

    #[test]
    fn converted_contact_uses_native_deterministic_damage_and_stun() {
        let bound = VerifiedContact1330::bind(ELF, META, exact_contact()).unwrap();
        let mut e = Target::new(3030.0, 3030.0, false, Rules::default());
        let (mut timer, mut eff) = (0.0, 1.0);
        assert_eq!(
            bound
                .apply_unmodified_first_hit(&mut e, &mut timer, &mut eff)
                .unwrap(),
            1800.0
        );
        assert_eq!(e.hp, 1230.0);
        assert_eq!(timer.to_bits(), 0x4019999a);
        assert!((0.988..0.989).contains(&eff));
        let fleet = VerifiedContact1330::bind(
            ELF,
            META,
            NativeContact {
                fleet: true,
                ..exact_contact()
            },
        )
        .unwrap();
        timer = 1.5;
        let before = eff;
        assert_eq!(
            fleet
                .apply_unmodified_first_hit(&mut e, &mut timer, &mut eff)
                .unwrap(),
            1230.0
        );
        assert_eq!(timer, 1.5);
        assert!(eff < before);
    }

    #[test]
    fn converted_ammo_burst_applies_hp_only_on_verified_aoe_event() {
        let mut pool = WorkshopPool1330::fresh_controller();
        let result = pool
            .offer(
                ELF,
                META,
                true,
                45.,
                Some(6),
                || 44,
                || f32::from_bits(0.2_f32.to_bits() - 1),
            )
            .unwrap();
        assert_eq!(result, (Drop1330::Converted, Some(0)));
        pool.observe_renderers(0, false, true).unwrap();
        let mut e = Target::new(4000.0, 4000.0, false, Rules::default());
        let (mut timer, mut eff) = (0., 1.);
        let bound = VerifiedContact1330::bind(ELF, META, exact_contact()).unwrap();
        let armed = geometry::MinePhase::Armed;
        let wait = armed.next().unwrap();
        let burst = wait.next().unwrap();
        let off = burst.next().unwrap();
        for (stage, tag) in [(armed, 20011), (wait, 20016), (burst, 20012), (off, 20016)] {
            assert_eq!(
                bound
                    .on_converted_burst_enter(stage, tag, &mut e, &mut timer, &mut eff)
                    .unwrap(),
                None
            );
            assert_eq!(e.hp, 4000.0);
        }
        assert_eq!(
            bound
                .on_converted_burst_enter(burst, 20016, &mut e, &mut timer, &mut eff)
                .unwrap(),
            Some(1800.)
        );
        assert_eq!(e.hp, 2200.);
    }

    #[test]
    fn wrong_version_and_unresolved_armor_do_not_change_target() {
        assert!(VerifiedContact1330::bind("other", META, exact_contact()).is_err());
        let bound = VerifiedContact1330::bind(ELF, META, exact_contact()).unwrap();
        let mut e = Target::new(
            3000.0,
            3000.0,
            false,
            Rules {
                armor: 1,
                ..Rules::default()
            },
        );
        let (mut timer, mut eff) = (0.0, 1.0);
        assert!(bound
            .apply_unmodified_first_hit(&mut e, &mut timer, &mut eff)
            .is_err());
        assert_eq!((e.hp, e.armor, timer, eff), (3000.0, 1, 0.0, 1.0));
    }
}

#[test]
fn native_1330_drop_arbitration_preserves_pool_and_rng_order() {
    use std::cell::RefCell;
    let events = RefCell::new(Vec::new());
    let run = |enabled, rarity, count, a, b, free| {
        events.borrow_mut().clear();
        let out = arbitrate_drop_1330(
            ELF,
            META,
            enabled,
            45.,
            rarity,
            count,
            || {
                events.borrow_mut().push("drop");
                a
            },
            || {
                events.borrow_mut().push("unique");
                b
            },
            || {
                events.borrow_mut().push("pool");
                free
            },
        )
        .unwrap();
        (out, events.borrow().clone())
    };
    let below_20 = f32::from_bits(0.2_f32.to_bits() - 1);
    assert_eq!(
        run(false, Some(6), 0, 44, below_20, true),
        (Drop1330::NoDrop, vec![])
    );
    assert_eq!(
        run(true, Some(6), 0, 45, below_20, true),
        (Drop1330::NoDrop, vec!["drop"])
    );
    assert_eq!(
        run(true, Some(6), 19, 44, below_20, true),
        (Drop1330::Converted, vec!["drop", "unique", "pool"])
    );
    assert_eq!(
        run(true, Some(6), 19, 44, 0.2_f32, true),
        (Drop1330::Ordinary, vec!["drop", "unique", "pool"])
    );
    assert_eq!(
        run(true, Some(8), 19, 44, 0.25, true),
        (Drop1330::Converted, vec!["drop", "unique", "pool"])
    );
    assert_eq!(
        run(true, Some(6), 20, 44, below_20, true),
        (Drop1330::Ordinary, vec!["drop", "pool"])
    );
    assert_eq!(
        run(true, Some(6), 19, 44, below_20, false),
        (Drop1330::NoFreeSlot, vec!["drop", "unique", "pool"])
    );
}

#[test]
fn source_controller_does_not_count_only_active_converted_renderers() {
    let mut pool = WorkshopPool1330::fresh_controller();
    for i in 0..20 {
        assert_eq!(
            pool.offer(ELF, META, true, 45., Some(6), || 44, || 0.)
                .unwrap(),
            (Drop1330::Converted, Some(i))
        );
        pool.observe_renderers(i, false, true).unwrap();
    }
    pool.observe_renderers(19, false, false).unwrap(); // Deactivate leaves mark.
    assert_eq!(
        pool.offer(
            ELF,
            META,
            true,
            45.,
            Some(6),
            || 44,
            || panic!("flag cap must precede the draw")
        )
        .unwrap(),
        (Drop1330::Ordinary, Some(19))
    );
    // Normal reactivation overwrites the flag. The freed index was the
    // cached cursor, not a random slot or always the start of the array.
    pool.observe_renderers(19, true, false).unwrap();
    assert_eq!(
        pool.offer(ELF, META, true, 45., Some(6), || 44, || 0.)
            .unwrap(),
        (Drop1330::Converted, Some(20))
    );
}
