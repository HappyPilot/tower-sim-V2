//! Test-only ordered fixture receipts. No source trace ingestion or scheduler.
use crate::{
    attribution::{Ledger, Source},
    combat,
    v30::{Rules, Target},
};
use std::collections::{BTreeMap, BTreeSet};

const DAMAGE: f64 = 479246778368.;
const DEFENSE_PP: f64 = 85.49999904632568;
const ABSOLUTE: f64 = 162458173.3973189;
const TOWER_HP: f64 = 297719448993792.;
const ARMOR: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Life {
    slot: u32,
    generation: u32,
}
#[derive(Clone, Copy, Debug)]
enum Body {
    Birth {
        hp: f64,
    },
    Projectile {
        multiplier: Option<f64>,
    },
    Incoming {
        offered: f64,
        active_and_member: Option<(bool, bool)>,
    },
}
#[derive(Clone, Copy, Debug)]
struct Event {
    id: u64,
    sequence: u64,
    tick: u64,
    life: Life,
    body: Body,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum CreditedBy {
    Projectile,
    EnemyAttack,
}
#[derive(Debug, PartialEq)]
struct Row {
    id: u64,
    sequence: u64,
    tick: u64,
    life: Life,
    source: CreditedBy,
    offered: f64,
    postmodifier: f64,
    target_before: f64,
    target_after: f64,
    armor_before: u32,
    armor_after: u32,
    armor_absorbed: f64,
    credited: f64,
    clipped_excess: f64,
    lethal: Option<CreditedBy>,
}
struct Run {
    rows: Vec<Row>,
    ledger: Ledger,
    tower_hp: f64,
}
#[derive(Clone, Copy)]
enum Engine {
    Reference,
    Rust,
}
struct Enemy {
    hp: f64,
    armor: u32,
    rust: Target,
}
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.
}
fn run(events: &[Event], engine: Engine) -> Result<Run, &'static str> {
    if events.is_empty() || events.len() > 128 {
        return Err("invalid fixture size");
    }
    let mut ids = BTreeSet::new();
    let mut lives = BTreeMap::<Life, Enemy>::new();
    let mut slots = BTreeMap::<u32, Life>::new();
    let mut receipt = Run {
        rows: Vec::new(),
        ledger: Ledger::default(),
        tower_hp: TOWER_HP,
    };
    let mut previous_tick = 0;
    let mut kills = 0;
    for (i, e) in events.iter().enumerate() {
        if e.id == 0
            || !ids.insert(e.id)
            || e.sequence != i as u64 + 1
            || e.tick < previous_tick
            || e.life.generation == 0
        {
            return Err("missing, repeated, or conflicting event identity/order");
        }
        previous_tick = e.tick;
        if let Body::Birth { hp } = e.body {
            if !positive(hp)
                || lives.contains_key(&e.life)
                || slots.get(&e.life.slot).is_some_and(|old| {
                    old.generation.checked_add(1) != Some(e.life.generation) || lives[old].hp > 0.
                })
                || (!slots.contains_key(&e.life.slot) && e.life.generation != 1)
            {
                return Err("invalid birth or slot generation");
            }
            let r = Rules {
                armor: ARMOR,
                ..Rules::default()
            };
            lives.insert(
                e.life,
                Enemy {
                    hp,
                    armor: ARMOR,
                    rust: Target::new(hp, hp, false, r),
                },
            );
            slots.insert(e.life.slot, e.life);
            continue;
        }
        if receipt.tower_hp <= 0. || slots.get(&e.life.slot) != Some(&e.life) {
            return Err("stale life or terminal tower");
        }
        let t = lives.get_mut(&e.life).ok_or("missing life")?;
        if t.hp <= 0. {
            return Err("event after enemy death");
        }
        let row = match e.body {
            Body::Birth { .. } => unreachable!(),
            Body::Projectile { multiplier } => {
                let k = multiplier
                    .filter(|k| positive(*k))
                    .ok_or("missing projectile modifier context")?;
                let post = DAMAGE * k;
                if !positive(post) {
                    return Err("invalid projectile packet");
                }
                let hp = t.hp;
                let armor = t.armor;
                let absorbed = if armor > 0 { post } else { 0. };
                let done = match engine {
                    Engine::Rust => {
                        let d = t
                            .rust
                            .weapon_hit(post, true)
                            .map_err(|_| "Rust projectile failed")?;
                        t.hp = t.rust.hp;
                        t.armor = t.rust.armor;
                        d
                    }
                    Engine::Reference => {
                        if armor > 0 {
                            t.armor -= 1;
                            0.
                        } else {
                            let d = if post >= hp { hp } else { post };
                            t.hp = hp - d;
                            d
                        }
                    }
                };
                receipt.ledger.hit(Source::Projectile, done);
                let lethal = if t.hp == 0. {
                    receipt.ledger.kill(Source::Projectile);
                    kills += 1;
                    Some(CreditedBy::Projectile)
                } else {
                    None
                };
                (
                    CreditedBy::Projectile,
                    DAMAGE,
                    post,
                    hp,
                    t.hp,
                    armor,
                    t.armor,
                    absorbed,
                    done,
                    lethal,
                )
            }
            Body::Incoming {
                offered,
                active_and_member,
            } => {
                if !positive(offered) {
                    return Err("invalid incoming packet");
                }
                let (active, member) =
                    active_and_member.ok_or("missing Chrono callback context")?;
                let post = match engine {
                    Engine::Rust => {
                        let chrono = combat::source_1330_chrono_incoming_factor(
                            30, 0.25_f32, member, active,
                        )
                        .map_err(|_| "Rust Chrono failed")?;
                        combat::reduce_incoming(offered, DEFENSE_PP, &[chrono], ABSOLUTE)
                    }
                    Engine::Reference => {
                        let after_rel = offered * (100. - DEFENSE_PP) / 100.;
                        let after_chrono = if active && member {
                            after_rel * 0.75
                        } else {
                            after_rel
                        };
                        if after_chrono > ABSOLUTE {
                            after_chrono - ABSOLUTE
                        } else {
                            0.
                        }
                    }
                };
                if !post.is_finite() {
                    return Err("invalid modified packet");
                }
                let hp = receipt.tower_hp;
                let done = if post > hp { hp } else { post };
                receipt.tower_hp = hp - done;
                let lethal = (receipt.tower_hp == 0.).then_some(CreditedBy::EnemyAttack);
                (
                    CreditedBy::EnemyAttack,
                    offered,
                    post,
                    hp,
                    receipt.tower_hp,
                    t.armor,
                    t.armor,
                    0.,
                    done,
                    lethal,
                )
            }
        };
        let (
            source,
            offered,
            postmodifier,
            target_before,
            target_after,
            armor_before,
            armor_after,
            armor_absorbed,
            credited,
            lethal,
        ) = row;
        let clipped_excess = (postmodifier - armor_absorbed - credited).max(0.);
        receipt.rows.push(Row {
            id: e.id,
            sequence: e.sequence,
            tick: e.tick,
            life: e.life,
            source,
            offered,
            postmodifier,
            target_before,
            target_after,
            armor_before,
            armor_after,
            armor_absorbed,
            credited,
            clipped_excess,
            lethal,
        });
    }
    if !receipt.ledger.valid(kills) {
        return Err("invalid attribution ledger");
    }
    Ok(receipt)
}

fn fixture() -> Vec<Event> {
    let mut out = vec![];
    let life = Life {
        slot: 9,
        generation: 1,
    };
    let next = Life {
        slot: 9,
        generation: 2,
    };
    let mut push = |life, tick, body| {
        let sequence = out.len() as u64 + 1;
        out.push(Event {
            id: 0x133000 + sequence,
            sequence,
            tick,
            life,
            body,
        });
    };
    push(
        life,
        1,
        Body::Birth {
            hp: 600_000_000_000.,
        },
    );
    for j in 2..18 {
        push(
            life,
            j,
            Body::Projectile {
                multiplier: Some(1.),
            },
        );
    }
    for (active, member) in [(true, true), (false, true), (true, false)] {
        push(
            life,
            18,
            Body::Incoming {
                offered: 1e12,
                active_and_member: Some((active, member)),
            },
        );
    }
    push(
        life,
        18,
        Body::Projectile {
            multiplier: Some(1.5),
        },
    );
    push(next, 19, Body::Birth { hp: 50. });
    push(
        next,
        20,
        Body::Projectile {
            multiplier: Some(1.),
        },
    );
    out
}

#[test]
fn event_fed_dac_fixture_only() {
    let input = fixture();
    let expected = run(&input, Engine::Reference).unwrap();
    let actual = run(&input, Engine::Rust).unwrap();
    assert_eq!(actual.rows.len(), expected.rows.len());
    let mut max_packet_delta = 0_f64;
    for (a, b) in actual.rows.iter().zip(&expected.rows) {
        if a.source == CreditedBy::Projectile {
            assert_eq!(a, b);
            continue;
        }
        assert_eq!(
            (a.id, a.sequence, a.tick, a.life, a.source, a.lethal),
            (b.id, b.sequence, b.tick, b.life, b.source, b.lethal)
        );
        assert_eq!(
            (
                a.armor_before,
                a.armor_after,
                a.armor_absorbed,
                a.offered,
                a.clipped_excess
            ),
            (
                b.armor_before,
                b.armor_after,
                b.armor_absorbed,
                b.offered,
                b.clipped_excess
            )
        );
        // Different algebraic reference for percentage subtraction causes
        // floating-point re-association only, never tolerate changed identity,
        // multiplicative branch, clipping or attribution.
        for (x, y) in [(a.postmodifier, b.postmodifier), (a.credited, b.credited)] {
            max_packet_delta = max_packet_delta.max((x - y).abs());
            assert!(
                (x - y).abs() <= 4. * f64::EPSILON * x.abs().max(y.abs()),
                "incoming packet {} mismatch {x} != {y}",
                a.id
            );
        }
        for (x, y) in [
            (a.target_before, b.target_before),
            (a.target_after, b.target_after),
        ] {
            assert!((x - y).abs() <= 4. * f64::EPSILON * x.abs().max(y.abs()));
        }
    }
    assert_eq!(actual.ledger, expected.ledger);
    assert!((actual.tower_hp - expected.tower_hp).abs() <= 4. * f64::EPSILON * actual.tower_hp);
    println!("max incoming packet reference reassociation delta: {max_packet_delta} HP");
    assert_eq!(actual.rows.len(), 21);
    assert_eq!(actual.ledger.row(Source::Projectile).kills, 1);
    assert_eq!(
        actual.ledger.row(Source::Projectile).hp_removed,
        600_000_000_000.
    );
    assert_eq!(actual.rows[0].armor_absorbed, DAMAGE);
    assert_eq!(actual.rows[15].armor_after, 0);
    assert!(actual.rows[16].credited < actual.rows[17].credited);
    assert_eq!(actual.rows[17].credited, actual.rows[18].credited);
    assert_eq!(actual.rows[19].clipped_excess, 118_870_167_552.);
    assert_eq!(actual.rows[19].lethal, Some(CreditedBy::Projectile));
    assert_eq!(actual.rows[20].armor_before, 16);
    println!("FIXTURE_INJECTED only: {} ordered rows; projectile kill={} HP={}, tower HP={}; no authority to run a simulation",
        actual.rows.len(),actual.ledger.row(Source::Projectile).kills,actual.ledger.row(Source::Projectile).hp_removed,actual.tower_hp);
}

#[test]
fn event_receipt_rejects_bad_links_before_reporting() {
    for perturbation in 0..10 {
        let mut x = fixture();
        match perturbation {
            0 => x[0].id = 0,
            1 => x[1].id = x[0].id,
            2 => x[1].sequence = 9,
            3 => x[2].tick = 0,
            4 => x[1].life.slot = 100,
            5 => x[1].life.generation = 0,
            6 => x[1].body = Body::Projectile { multiplier: None },
            7 => {
                x[17].body = Body::Incoming {
                    offered: 1e12,
                    active_and_member: None,
                }
            }
            8 => x[21].life.generation = 3,
            9 => {
                x[21].body = Body::Projectile {
                    multiplier: Some(1.),
                }
            }
            _ => unreachable!(),
        }
        for engine in [Engine::Reference, Engine::Rust] {
            assert!(run(&x, engine).is_err(), "perturbation {perturbation}");
        }
    }
}
