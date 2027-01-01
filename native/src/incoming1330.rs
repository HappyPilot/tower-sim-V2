//! Test-only dispatcher; no authentic event producer or constructor promotion.
use crate::combat::source_1330_chrono_incoming_factor;

pub(crate) const DEFENSE_PP: f64 = 85.49999904632568;
pub(crate) const ABSOLUTE: f64 = 162458173.3973189;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Contact {
    pub(crate) event: u64,
    pub(crate) tick: u64,
    pub(crate) slot: u32,
    pub(crate) generation: u32,
}
#[derive(Clone, Copy)]
pub(crate) enum Lane {
    Thunder(f32),
    Chrono {
        field_active: bool,
        member: bool,
    },
    Flame {
        ordinary: bool,
        boosted: bool,
        base: Option<f32>,
        exponent: Option<f32>,
    },
    MagicOrb(f32),
    Collapse {
        in_bh_collider: bool,
        effect: Option<f32>,
    },
}
#[derive(Clone, Copy)]
pub(crate) struct FixtureProvider {
    pub(crate) identity: Contact,
    pub(crate) lane: Lane,
}
#[derive(Debug, PartialEq)]
pub(crate) struct Breakdown {
    pub(crate) reductions: [f64; 6],
    pub(crate) effective_before_absolute: f64,
    pub(crate) hp_packet: f64,
}
fn checked(v: f32) -> Result<f64, &'static str> {
    if !v.is_finite() || !(0. ..=1.).contains(&v) {
        return Err("invalid provider reduction");
    }
    Ok(f64::from(v))
}
pub(crate) fn dispatch_fixture(
    id: Contact,
    raw: f64,
    providers: &[FixtureProvider],
) -> Result<Breakdown, &'static str> {
    if id.event == 0 || id.generation == 0 || !raw.is_finite() || raw < 0. || providers.len() != 5 {
        return Err("missing or invalid incoming contact context");
    }
    let mut v = [None; 5];
    for provider in providers {
        if provider.identity != id {
            return Err("conflicting per-life/event provider");
        }
        let (i, r) = match provider.lane {
            Lane::Thunder(n) => (0, checked(n)?),
            Lane::Chrono {
                field_active,
                member,
            } => (
                1,
                1. - source_1330_chrono_incoming_factor(30, 0.25, member, field_active)
                    .map_err(|_| "Chrono context")?,
            ),
            Lane::Flame {
                ordinary,
                boosted,
                base,
                exponent,
            } => {
                let r = match (ordinary, boosted, base, exponent) {
                    (false, false, None, None) => 0.,
                    (true, false, Some(base), None) => checked(base)?,
                    (_, true, Some(base), Some(exp)) if exp.is_finite() && exp > 0. => {
                        checked(base)?;
                        checked(1_f32 - (1_f32 - base).powf(exp))?
                    }
                    _ => return Err("unknown or conflicting Flame inputs"),
                };
                (2, r)
            }
            Lane::MagicOrb(n) => (3, checked(n)?),
            Lane::Collapse {
                in_bh_collider,
                effect,
            } => {
                let r = match (in_bh_collider, effect) {
                    (false, None) => 0.,
                    (true, Some(n)) => checked(n)?,
                    _ => return Err("unknown or conflicting Collapse inputs"),
                };
                (4, r)
            }
        };
        if v[i].replace(r).is_some() {
            return Err("duplicate provider lane");
        }
    }
    let [Some(thunder), Some(chrono), Some(flame), Some(magic), Some(collapse)] = v else {
        return Err("missing provider lane");
    };
    // Installed VA2222fcb widens the stored relative-defense percentage's
    // product and narrows the reduction to f32 before the product.
    let relative = f64::from((DEFENSE_PP * 0.01) as f32);
    let reductions = [thunder, chrono, flame, magic, collapse, relative];
    let remaining = reductions.into_iter().fold(1., |a, r| a * (1. - r));
    let effective_before_absolute = raw * remaining;
    let hp_packet = (effective_before_absolute - ABSOLUTE).max(0.);
    Ok(Breakdown {
        reductions,
        effective_before_absolute,
        hp_packet,
    })
}

#[test]
fn incoming_provider_dispatch_and_native_order_differ_from_legacy_scalar() {
    use crate::v30::{Rules, Survival};
    let id = Contact {
        event: 20,
        tick: 18,
        slot: 9,
        generation: 2,
    };
    let put = |lane| FixtureProvider { identity: id, lane };
    let no_other = [
        put(Lane::Thunder(0.)),
        put(Lane::Chrono {
            field_active: true,
            member: true,
        }),
        put(Lane::Flame {
            ordinary: false,
            boosted: false,
            base: None,
            exponent: None,
        }),
        put(Lane::MagicOrb(0.)),
        put(Lane::Collapse {
            in_bh_collider: false,
            effect: None,
        }),
    ];
    let a = dispatch_fixture(id, 1e12, &no_other).unwrap();
    let mut c = [0.; 36];
    c[30] = DEFENSE_PP;
    c[31..35].copy_from_slice(&[0.75, 1., 1., 1.]);
    c[35] = ABSOLUTE;
    let rules = Rules {
        dome_cd: 0,
        ..Rules::default()
    };
    let legacy = Survival::new(3e14, rules)
        .wall_hit(1e12, &c, rules)
        .unwrap()
        .0;
    assert!((legacy - a.hp_packet).abs() > 1000.);
    c[29] = 1e20;
    assert_eq!(
        Survival::new(3e14, rules)
            .wall_hit(1e12, &c, rules)
            .unwrap()
            .0,
        legacy
    );
    let mut combined = no_other;
    combined[0] = put(Lane::Thunder(0.125));
    combined[2] = put(Lane::Flame {
        ordinary: true,
        boosted: true,
        base: Some(0.25),
        exponent: Some(2.),
    });
    combined[3] = put(Lane::MagicOrb(0.125));
    combined[4] = put(Lane::Collapse {
        in_bh_collider: true,
        effect: Some(0.5),
    });
    let b = dispatch_fixture(id, 1e12, &combined).unwrap();
    assert_eq!(
        b.reductions,
        [0.125, 0.25, 0.4375, 0.125, 0.5, 0.855_f32 as f64]
    );
    let independent = (0.875 * 0.75 * 0.5625 * 0.875 * 0.5) * (1. - f64::from(0.855_f32));
    assert_eq!(b.hp_packet, (1e12 * independent) - ABSOLUTE);
    let mut expired = combined;
    expired[1] = put(Lane::Chrono {
        field_active: false,
        member: true,
    });
    assert!(dispatch_fixture(id, 1e12, &expired).unwrap().hp_packet > b.hp_packet);
    let mut bad = combined;
    bad[4].identity.generation = 1;
    assert!(dispatch_fixture(id, 1e12, &bad).is_err());
    bad = combined;
    bad[4] = bad[0];
    assert!(dispatch_fixture(id, 1e12, &bad).is_err());
    assert!(dispatch_fixture(id, 1e12, &combined[..4]).is_err());
    bad = combined;
    bad[2] = put(Lane::Flame {
        ordinary: true,
        boosted: true,
        base: Some(0.25),
        exponent: None,
    });
    assert!(dispatch_fixture(id, 1e12, &bad).is_err());
    bad = combined;
    bad[4] = put(Lane::Collapse {
        in_bh_collider: false,
        effect: Some(0.5),
    });
    assert!(dispatch_fixture(id, 1e12, &bad).is_err());
    println!(
        "FIXTURE_INJECTED: native gated {} HP; legacy scalar {} HP; all source lanes {} HP",
        a.hp_packet, legacy, b.hp_packet
    );
}
