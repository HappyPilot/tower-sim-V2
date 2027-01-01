//! Explicit, sampled projectile-contact frame model. No ballistic travel or
//! inference of firing cadence, Unity frame timing, or account effective stats.
use crate::{Rng, spatial::Point};
use std::collections::{BTreeMap, BTreeSet};
/// Explicit replay policies. The cyclic scan samples an unknown pool head,
/// not an independent roll per projectile. Only ReachTrial changes geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ContactPolicy {
    #[default]
    Legacy,
    FirstSurface,
    FirstSurfaceCyclic,
    ReachTrial,
}
impl ContactPolicy {
    fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("legacy") => Ok(Self::Legacy),
            Some("first_surface") => Ok(Self::FirstSurface),
            Some("first_surface_cyclic") => Ok(Self::FirstSurfaceCyclic),
            Some("reach_trial") => Ok(Self::ReachTrial),
            _ => Err("invalid source_lss_contact_policy".into()),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::FirstSurface => "first_surface",
            Self::FirstSurfaceCyclic => "first_surface_cyclic",
            Self::ReachTrial => "reach_trial",
        }
    }
    pub fn cyclic(self) -> bool {
        matches!(self, Self::FirstSurfaceCyclic | Self::ReachTrial)
    }
}

/// Isolate pool-order uncertainty from the firing/crit/hop RNG streams.
/// One cursor per frame. A single head is shared for every hop of a chain.
pub(crate) struct PoolCursor {
    rng: Rng,
    offset: usize,
}
impl PoolCursor {
    pub fn new(seed: u64, tick: u64) -> Self {
        Self {
            rng: Rng(0x912a_fab4 ^ seed ^ tick.wrapping_mul(0x9_135e_3571)),
            offset: 0,
        }
    }
    pub fn advance(&mut self, len: usize) -> usize {
        self.offset = if len > 1 {
            (self.offset + (self.rng.unit() * len as f64) as usize) % len
        } else {
            0
        };
        self.offset
    }
}

// This identifies the verified Android x86-64 source pair, not a runtime
// attestation. Only a caller with an independently matched active build can
// submit the module binding; the generic importer must not emit this key.
const ANNIHILATOR_1330_ELF: &str =
    "d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a";
const ANNIHILATOR_1330_METADATA: &str =
    "f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0";
fn verified_1330_annihilator(value: Option<&str>) -> Result<bool, String> {
    let Some(value) = value else { return Ok(false) };
    let mut parts = value.split(',');
    match (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (
            Some(ANNIHILATOR_1330_ELF),
            Some(ANNIHILATOR_1330_METADATA),
            Some("primary" | "unlocked-assist"),
            Some("9"),
            Some("active"),
            None,
        ) => Ok(true),
        _ => Err("unverified build 1330 Being Annihilator source or active module".into()),
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub lss: bool,
    pub shots: u32,
    pub multi_chance: f64,
    pub multi_targets: u32,
    pub bounce_chance: f64,
    pub bounce_hops: u32,
    pub bounce_radius: f64,
    pub bounce_bonus: f64,
    pub crit_chance: f64,
    pub crit_factor: f64,
    pub super_chance: f64,
    pub super_factor: f64,
    pub ultimate_chance: f64,
    pub ultimate_factor: f64,
    pub source_grouped: bool,
    pub source_neutral_ordinary_crit: bool,
    pub source_1320_being_annihilator: bool,
    source_1330_being_annihilator: bool,
    pub policy: ContactPolicy,
    pub source_raycast_units: f64,
    pub source_bounce_stat: Option<(f32, f64)>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("projectile_frames_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid projectile_frames_enabled".into()),
        }
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        Ok(Some(Self {
            lss: get!("light_speed_shots", bool),
            shots: get!("shots_per_frame", u32),
            multi_chance: get!("multishot_chance", f64),
            multi_targets: get!("multishot_targets", u32),
            bounce_chance: get!("bounce_chance", f64),
            bounce_hops: get!("bounce_hops", u32),
            bounce_radius: get!("bounce_radius", f64),
            bounce_bonus: get!("astral_bounce_bonus", f64),
            crit_chance: get!("projectile_crit_chance", f64),
            crit_factor: get!("projectile_crit_factor", f64),
            super_chance: get!("projectile_super_crit_chance", f64),
            super_factor: get!("projectile_super_crit_factor", f64),
            ultimate_chance: get!("ultimate_crit_chance", f64),
            ultimate_factor: get!("ultimate_crit_factor", f64),
            policy: ContactPolicy::parse(m.remove("source_lss_contact_policy"))?,
            source_neutral_ordinary_crit: m.remove("source_neutral_ordinary_crit").unwrap_or("false").parse().map_err(|_| "invalid source neutral ordinary crit")?,
            source_grouped: m
                .remove("source_lss_plan")
                .unwrap_or("false")
                .parse()
                .map_err(|_| "invalid source LSS plan")?,
            source_1320_being_annihilator: m
                .remove("source_1320_being_annihilator")
                .unwrap_or("false")
                .parse()
                .map_err(|_| "invalid build 1320 Being Annihilator")?,
            source_1330_being_annihilator: verified_1330_annihilator(
                m.remove("source_1330_being_annihilator"),
            )?,
            source_raycast_units: m
                .remove("source_lss_raycast_units")
                .unwrap_or("0")
                .parse()
                .map_err(|_| "invalid source LSS raycast units")?,
            source_bounce_stat: match m.remove("source_lss_bounce_range_stat") {
                None => None,
                Some(v) => Some((
                    v.parse().map_err(|_| "invalid source bounce range stat")?,
                    get!("source_lss_bounce_range_units", f64),
                )),
            },
        }))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.source_neutral_ordinary_crit && (self.lss || self.source_grouped || self.shots!=1 || self.multi_chance!=0. || self.bounce_chance!=0. || self.bounce_hops!=0 || self.super_chance!=0. || self.ultimate_chance!=0. || self.crit_chance!=0.01 || self.crit_factor!=f64::from(1.2_f32)) {
            return Err("source neutral ordinary crit requires locked-super neutral non-LSS single shot".into());
        }

        if !self.source_raycast_units.is_finite()
            || !(0. ..=1e6).contains(&self.source_raycast_units)
            || self.source_raycast_units > 0. && !self.source_grouped
            || self.source_grouped && !self.lss
            || (self.source_1320_being_annihilator || self.source_1330_being_annihilator)
                && !self.source_grouped
            || self.source_1320_being_annihilator && self.source_1330_being_annihilator
            || self.policy != ContactPolicy::Legacy && self.source_raycast_units <= 0.
            || self.policy.cyclic() && self.source_bounce_stat.is_none()
            || self.source_bounce_stat.is_some_and(|(stat, units)| {
                !self.source_grouped
                    || !stat.is_finite()
                    || !(0. ..=1e6).contains(&stat)
                    || !units.is_finite()
                    || !(0.0001..=1e6).contains(&units)
            })
        {
            return Err("invalid source LSS plan geometry".into());
        }
        if !(1..=1000).contains(&self.shots)
            || !self.lss && self.shots != 1
            || !(1..=64).contains(&self.multi_targets)
            || self.bounce_hops > 64
            || [
                self.multi_chance,
                self.bounce_chance,
                self.super_chance,
                self.ultimate_chance,
            ]
            .iter()
            .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
            || !self.crit_chance.is_finite()
            || !(0.0..=100.).contains(&self.crit_chance)
            || [self.crit_factor, self.super_factor, self.ultimate_factor]
                .iter()
                .any(|x| !x.is_finite() || !(1.0..=1e6).contains(x))
            || !self.bounce_radius.is_finite()
            || !(0.0..=1e6).contains(&self.bounce_radius)
            || self.bounce_hops > 0 && self.bounce_radius == 0.
            || !self.bounce_bonus.is_finite()
            || !(0.0..=10.).contains(&self.bounce_bonus)
        {
            return Err("invalid projectile-frame parameters".into());
        }
        Ok(())
    }
    pub fn crit(self, rng: &mut Rng) -> f64 {
        if self.source_neutral_ordinary_crit {
            // Source f32 inclusive threshold; Super Crit is locked in this opt-in neutral profile.
            return if (rng.unit()*100.) as f32 <= 1.0_f32 {f64::from(1.2_f32)}else{1.};
        }

        if rng.chance(self.crit_chance.min(1.)) {
            self.crit_factor
                * if rng.chance(self.super_chance) {
                    self.super_factor
                } else {
                    1.
                }
        } else {
            1.
        }
    }
    pub fn source_crit(self, rng: &mut Rng, guaranteed: &mut u8) -> f64 {
        // Build 1320/1330 Main.GetLightspeedDamageOnTarget consumes one charge
        // before the natural rolls and applies one multiplier to the hit group.
        let annihilator = self.source_1320_being_annihilator || self.source_1330_being_annihilator;
        if annihilator && *guaranteed != 0 {
            *guaranteed -= 1;
            return f64::from(self.crit_factor as f32 * self.super_factor as f32);
        }
        if (rng.unit() * 100.) as f32 <= (self.crit_chance * 100.) as f32 {
            if (rng.unit() * 100.) as f32 <= (self.super_chance * 100.) as f32 {
                if annihilator {
                    *guaranteed = 5;
                }
                f64::from(self.crit_factor as f32 * self.super_factor as f32)
            } else {
                f64::from(self.crit_factor as f32)
            }
        } else {
            1.
        }
    }
    pub fn ultimate_crit(self, rng: &mut Rng) -> Option<f64> {
        rng.chance(self.ultimate_chance)
            .then_some(self.ultimate_factor)
    }
}
/// Stable numeric IDs correspond to insertion/scan order, not random priority.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    pub id: u64,
    pub point: Point,
}
pub(crate) fn closest(candidates: &[Candidate], origin: Point) -> Option<u64> {
    candidates
        .iter()
        .min_by(|a, b| {
            a.point
                .dist2(origin)
                .total_cmp(&b.point.dist2(origin))
                .then(a.id.cmp(&b.id))
        })
        .map(|c| c.id)
}
pub(crate) fn additional(candidates: &[Candidate], range: f64, limit: usize) -> Vec<u64> {
    let excluded = closest(candidates, Point::default());
    candidates
        .iter()
        .filter(|c| Some(c.id) != excluded && c.point.norm2() <= range * range * (1. + 1e-12))
        .take(limit)
        .map(|c| c.id)
        .collect()
}
pub(crate) fn bounce(
    candidates: &[Candidate],
    origin: Point,
    seen: &BTreeSet<u64>,
    radius: f64,
) -> Option<Candidate> {
    candidates
        .iter()
        .filter(|c| !seen.contains(&c.id) && c.point.dist2(origin) < radius * radius)
        .min_by(|a, b| {
            a.point
                .dist2(origin)
                .total_cmp(&b.point.dist2(origin))
                .then(a.id.cmp(&b.id))
        })
        .copied()
}
/// Source bounce loop samples an initial integer draw, then another draw per
/// counted bounce, including the draw after the last permitted hop.
pub(crate) fn source_hops(p: f64, max: u32, mut draw: impl FnMut() -> u32) -> u32 {
    let chance = (p * 100.) as f32;
    let mut d = draw();
    let mut n = 0;
    while chance > d as f32 && n < max {
        d = draw();
        n += 1;
    }
    n
}
/// Source FindNextBounceTarget overwrites the result on each eligible entry.
/// Stable insertion IDs are only a proxy for native pooled-array scan order.
pub(crate) fn source_bounce(
    candidates: &[Candidate],
    origin: Point,
    seen: &BTreeSet<u64>,
    radius: f64,
) -> Option<Candidate> {
    candidates
        .iter()
        .filter(|c| !seen.contains(&c.id) && c.point.dist2(origin) < radius * radius)
        .last()
        .copied()
}
/// Last eligible in cyclic scan order. Search in reverse without copying
/// the pool. Offset zero is the original fixed scan.
pub(crate) fn source_bounce_bound(
    candidates: &[Candidate],
    origin: Point,
    seen: &BTreeSet<u64>,
    cached_stat: f32,
    units: f64,
    offset: usize,
) -> Option<Candidate> {
    let ox = (origin.x / units) as f32;
    let oy = (origin.y / units) as f32;
    let (left, right) = candidates.split_at(offset);
    right
        .iter()
        .chain(left)
        .rev()
        .find(|c| {
            let x = (c.point.x / units) as f32 - ox;
            let y = (c.point.y / units) as f32 - oy;
            !seen.contains(&c.id) && x * x + y * y < cached_stat * 0.5_f32
        })
        .copied()
}
/// Preserve first dictionary insertion order.
pub(crate) fn source_groups(contacts: Vec<Contact>) -> Vec<(u64, Group)> {
    let mut indices = BTreeMap::new();
    let mut out: Vec<(u64, Group)> = Vec::new();
    for c in contacts {
        let i = *indices.entry(c.id).or_insert_with(|| {
            let i = out.len();
            out.push((c.id, Group::default()));
            i
        });
        out[i].1.count += c.count;
        out[i].1.weight += c.weight;
    }
    out
}
/// Compatibility with historical farthest-entry replays, including ID tie-break.
pub(crate) fn legacy_raycast_target(
    intended: u64,
    end: Point,
    candidates: &[(Candidate, f64)],
) -> u64 {
    let length = end.norm2().sqrt();
    if length == 0. {
        return intended;
    }
    let ux = end.x / length;
    let uy = end.y / length;
    candidates
        .iter()
        .filter_map(|(c, r)| {
            let along = c.point.x * ux + c.point.y * uy;
            let perpendicular = (c.point.norm2() - along * along).max(0.);
            if perpendicular > r * r {
                return None;
            }
            let half = (r * r - perpendicular).sqrt();
            let enter = along - half;
            let exit = along + half;
            if exit < 0. || enter > length {
                return None;
            }
            Some((enter.max(0.), c.id))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map_or(intended, |h| h.1)
}
/// First contact on the finite segment from the tower to the intended
/// center. Compare entry distances, not enemy centers. On equal entries
/// preserve candidate scan order (pool order when enabled). Overlap with
/// the origin is an immediate hit. This is a circular collider model.
pub(crate) fn raycast_target(intended: u64, end: Point, candidates: &[(Candidate, f64)]) -> u64 {
    let length = end.norm2().sqrt();
    if length == 0. {
        return intended;
    }
    let ux = end.x / length;
    let uy = end.y / length;
    let mut nearest = f64::INFINITY;
    let mut target = intended;
    for (c, r) in candidates {
        let along = c.point.x * ux + c.point.y * uy;
        let across = c.point.x * uy - c.point.y * ux;
        let half_squared = r * r - across * across;
        if half_squared < 0. {
            continue;
        }
        let half = half_squared.sqrt();
        let enter = (along - half).max(0.);
        if along + half >= 0. && enter <= length && enter < nearest {
            nearest = enter;
            target = c.id;
        }
    }
    target
}
/// Independent hit opportunities within a group; game RNG correlation unverified.
pub(crate) fn grouped_chance(p: f64, n: u32) -> f64 {
    if n == 0 || p == 0. {
        0.
    } else if p == 1. {
        1.
    } else {
        -((n as f64) * (-p).ln_1p()).exp_m1()
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    pub id: u64,
    pub count: u32,
    pub weight: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Group {
    pub count: u32,
    pub weight: f64,
}
pub(crate) fn groups(contacts: Vec<Contact>) -> BTreeMap<u64, Group> {
    let mut out = BTreeMap::<u64, Group>::new();
    for c in contacts {
        let g = out.entry(c.id).or_default();
        g.count += c.count;
        g.weight += c.weight;
    }
    out
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub frames: u64,
    pub main_shots: u64,
    pub multishot_shots: u64,
    pub bounce_hits: u64,
    pub contact_groups: u64,
    pub landed_hits: u64,
    pub cl_rolls: u64,
    pub ultimate_crits: u64,
    pub source_plan: bool,
    pub policy: ContactPolicy,
    pub unique_projectile_enemies: u64,
    pub raycast_redirects: u64,
}
impl Metrics {
    pub fn json(self) -> String {
        let mut s = format!(
            "{{\"frames\":{},\"main_shots\":{},\"multishot_shots\":{},\"bounce_hits\":{},\"contact_groups\":{},\"landed_hits\":{},\"cl_rolls\":{},\"ultimate_crits\":{}}}",
            self.frames,
            self.main_shots,
            self.multishot_shots,
            self.bounce_hits,
            self.contact_groups,
            self.landed_hits,
            self.cl_rolls,
            self.ultimate_crits
        );
        if self.source_plan {
            s.pop();
            s.push_str(&format!(",\"source_plan\":true,\"unique_projectile_enemies\":{},\"raycast_redirects\":{},\"source_projectiles_fired\":{}}}",self.unique_projectile_enemies,self.raycast_redirects,self.main_shots+self.multishot_shots));
            if self.policy != ContactPolicy::Legacy {
                s.pop();
                s.push_str(&format!(
                    ",\"source_lss_contact_policy\":\"{}\"}}",
                    self.policy.name()
                ));
            }
        }
        s
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        lss: true,
        shots: 3,
        multi_chance: 0.,
        multi_targets: 1,
        bounce_chance: 0.,
        bounce_hops: 0,
        bounce_radius: 0.,
        bounce_bonus: 0.,
        crit_chance: 0.,
        crit_factor: 2.,
        super_chance: 0.,
        super_factor: 3.,
        ultimate_chance: 0.,
        ultimate_factor: 4.,
        policy: ContactPolicy::Legacy,
        source_grouped: false,
        source_neutral_ordinary_crit: false,
        source_1320_being_annihilator: false,
        source_1330_being_annihilator: false,
        source_raycast_units: 0.,
        source_bounce_stat: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_bounce_roll_count_and_insertion_order() {
        let mut a = [0, 10, 99, 0].into_iter();
        assert_eq!(source_hops(0.85, 2, || a.next().unwrap()), 2);
        assert_eq!(a.next(), Some(0));
        assert_eq!(source_hops(0.85, 12, || 85), 0);
        assert_eq!(source_hops(0.8532, 12, || 85), 12);
        let a = [
            Candidate {
                id: 2,
                point: Point { x: 1., y: 0. },
            },
            Candidate {
                id: 3,
                point: Point { x: 3., y: 0. },
            },
            Candidate {
                id: 4,
                point: Point { x: 5., y: 0. },
            },
        ];
        assert_eq!(
            source_bounce(&a, Point::default(), &BTreeSet::new(), 5.)
                .unwrap()
                .id,
            3
        );
        let groups = source_groups(vec![
            Contact {
                id: 3,
                count: 4,
                weight: 4.,
            },
            Contact {
                id: 1,
                count: 4,
                weight: 4.,
            },
            Contact {
                id: 3,
                count: 4,
                weight: 8.,
            },
        ]);
        assert_eq!(
            groups
                .iter()
                .map(|(id, g)| (*id, g.count, g.weight))
                .collect::<Vec<_>>(),
            vec![(3, 8, 12.), (1, 4, 4.)]
        );
    }
    #[test]
    fn source_bounce_compares_squared_world_distance_to_half_stat() {
        let c = [
            Candidate {
                id: 1,
                point: Point { x: 35., y: 0. },
            },
            Candidate {
                id: 2,
                point: Point { x: 69., y: 0. },
            },
            Candidate {
                id: 3,
                point: Point { x: 70., y: 0. },
            },
            Candidate {
                id: 4,
                point: Point { x: 100., y: 0. },
            },
        ];
        assert_eq!(
            source_bounce_bound(&c, Point::default(), &BTreeSet::new(), 8., 35., 0)
                .unwrap()
                .id,
            2
        );
        assert_eq!(
            source_bounce_bound(&c, Point::default(), &BTreeSet::from([2]), 8., 35., 0)
                .unwrap()
                .id,
            1
        );
    }
    #[test]
    fn source_raycast_sampled_circular_intersections() {
        let a = [
            (
                Candidate {
                    id: 1,
                    point: Point { x: 4., y: 0. },
                },
                1.,
            ),
            (
                Candidate {
                    id: 2,
                    point: Point { x: 3., y: 0. },
                },
                0.5,
            ),
            (
                Candidate {
                    id: 3,
                    point: Point { x: 4.5, y: 0. },
                },
                0.6,
            ),
        ];
        assert_eq!(legacy_raycast_target(1, a[0].0.point, &a), 3);
        assert_eq!(raycast_target(1, a[0].0.point, &a), 2);
        assert_eq!(raycast_target(1, a[0].0.point, &a[..2]), 2);
    }
    #[test]
    fn first_surface_obeys_segment_and_handles_ties() {
        let circle = |id, x, y, r| {
            (
                Candidate {
                    id,
                    point: Point { x, y },
                },
                r,
            )
        };
        let shoot =
            |targets: &[(Candidate, f64)]| raycast_target(90, Point { x: 10., y: 0. }, targets);
        let misses = [
            circle(1, -4., 0., 1.),
            circle(2, 12., 0., 1.),
            circle(3, 3., 1.01, 1.),
        ];
        assert_eq!(shoot(&misses), 90);
        assert_eq!(shoot(&[circle(1, 11., 0., 1.)]), 1); // touches endpoint
        assert_eq!(shoot(&[circle(1, 5., 1., 1.)]), 1); // tangent
        let small = circle(10, 4., 0., 0.1);
        let large = circle(11, 5., 0., 2.);
        for pair in [[small, large], [large, small]] {
            assert_eq!(shoot(&pair), 11); // entry before nearer center
        }
        assert_eq!(shoot(&[small, circle(12, -0.5, 0., 1.)]), 12);
        assert_eq!(shoot(&[circle(5, 4., 0., 1.), circle(2, 5., 0., 2.)]), 5);
        assert_eq!(raycast_target(90, Point::default(), &[large]), 90);
        assert_eq!(
            raycast_target(90, Point { x: -6., y: 8. }, &[circle(7, -3., 4., 0.2)]),
            7
        );
    }
    #[test]
    fn cyclic_bound_matches_materialized_rotation_and_never_revisits() {
        let pool: Vec<_> = (0..9)
            .map(|id| Candidate {
                id,
                point: Point {
                    x: id as f64 / 4.,
                    y: 0.,
                },
            })
            .collect();
        let seen = BTreeSet::from([2, 4, 7]);
        let mut cursor = PoolCursor::new(123, 4);
        let mut repeated = PoolCursor::new(123, 4);
        let mut heads = BTreeSet::new();
        assert_eq!(cursor.advance(0), 0);
        assert_eq!(cursor.advance(1), 0);
        for _ in 0..80 {
            let k = cursor.advance(pool.len());
            assert_eq!(k, repeated.advance(pool.len()));
            heads.insert(k);
            let mut copy = pool.clone();
            copy.rotate_left(k);
            let expected = copy
                .iter()
                .rev()
                .find(|c| !seen.contains(&c.id) && c.id < 8)
                .unwrap()
                .id;
            let pick = source_bounce_bound(&pool, Point::default(), &seen, 8., 1., k);
            assert_eq!(pick.unwrap().id, expected);
        }
        assert_eq!(heads.len(), pool.len());
        assert!(
            source_bounce_bound(&pool, Point::default(), &(0..8).collect(), 8., 1., 3).is_none()
        );
    }
    #[test]
    fn contact_policy_is_explicit_and_validated() {
        assert_eq!(ContactPolicy::parse(None).unwrap(), ContactPolicy::Legacy);
        assert!(ContactPolicy::parse(Some("unknown")).is_err());
        let mut p = fixture();
        p.policy = ContactPolicy::parse(Some("first_surface")).unwrap();
        assert!(p.validate().is_err());
        p.source_grouped = true;
        p.source_raycast_units = 1.;
        p.validate().unwrap();
        p.policy = ContactPolicy::parse(Some("first_surface_cyclic")).unwrap();
        assert!(p.validate().is_err());
        p.source_bounce_stat = Some((8., 1.));
        p.validate().unwrap();
        assert!(ContactPolicy::parse(Some("reach_trial")).unwrap().cyclic());
    }
    #[test]
    fn probability_and_groups() {
        assert!((grouped_chance(0.2, 3) - 0.488).abs() < 1e-12);
        assert_eq!(grouped_chance(1., 1), 1.);
        assert_eq!(grouped_chance(1., 0), 0.);
        let g = groups(vec![
            Contact {
                id: 2,
                count: 2,
                weight: 2.,
            },
            Contact {
                id: 2,
                count: 3,
                weight: 6.,
            },
        ]);
        assert_eq!(g[&2].count, 5);
        assert_eq!(g[&2].weight, 8.);
    }
    #[test]
    fn selection_scan_order_excludes_closest_and_bounce_never_repeats() {
        let a = [
            Candidate {
                id: 1,
                point: Point { x: 4., y: 0. },
            },
            Candidate {
                id: 2,
                point: Point { x: 1., y: 0. },
            },
            Candidate {
                id: 3,
                point: Point { x: 2., y: 0. },
            },
        ];
        assert_eq!(additional(&a, 5., 2), vec![1, 3]);
        assert_eq!(
            bounce(&a, a[0].point, &BTreeSet::from([1]), 3.).unwrap().id,
            3
        );
        assert!(bounce(&a, a[0].point, &BTreeSet::from([1, 3]), 3.).is_none());
    }
    #[test]
    fn projectile_1330_annihilator_requires_exact_pair_and_active_unlocked_role() {
        let binding =
            |elf, metadata, role, id, state| format!("{elf},{metadata},{role},{id},{state}");
        let resolve = |role, id, state| {
            verified_1330_annihilator(Some(&binding(
                ANNIHILATOR_1330_ELF,
                ANNIHILATOR_1330_METADATA,
                role,
                id,
                state,
            )))
        };
        assert!(!verified_1330_annihilator(None).unwrap());
        assert!(resolve("primary", 9, "active").unwrap());
        assert!(resolve("unlocked-assist", 9, "active").unwrap());
        assert!(resolve("locked-assist", 9, "active").is_err());
        assert!(resolve("unlocked-assist", 45, "active").is_err());
        assert!(resolve("unlocked-assist", 9, "saved-only").is_err());
        assert!(
            verified_1330_annihilator(Some(&binding(
                "wrong",
                ANNIHILATOR_1330_METADATA,
                "primary",
                9,
                "active",
            )))
            .is_err()
        );
        assert!(
            verified_1330_annihilator(Some(&binding(
                ANNIHILATOR_1330_ELF,
                "wrong",
                "primary",
                9,
                "active",
            )))
            .is_err()
        );
        let mut p = fixture();
        p.source_grouped = true;
        p.source_1330_being_annihilator = resolve("unlocked-assist", 9, "active").unwrap();
        assert!(p.validate().is_ok());
        p.source_1320_being_annihilator = true;
        assert!(p.validate().is_err());
        p.source_1320_being_annihilator = false;
        p.crit_chance = 1.;
        p.super_chance = 1.;
        let mut rng = Rng(0x123456789);
        let mut charges = 0;
        assert_eq!(p.source_crit(&mut rng, &mut charges), 6.);
        assert_eq!(charges, 5);
        let state = rng.0;
        for exp in (0..5).rev() {
            assert_eq!(p.source_crit(&mut rng, &mut charges), 6.);
            assert_eq!((charges, rng.0), (exp, state));
        }
        p.source_1330_being_annihilator = false;
        let mut unchanged = Rng(0x123456789);
        assert_eq!(p.source_crit(&mut unchanged, &mut charges), 6.);
        assert_eq!((charges, unchanged.0), (0, state));
    }
    #[test]
    fn source_1320_annihilator_skips_five_rolls_without_rearming() {
        let mut p = fixture();
        p.source_grouped = true;
        p.source_1320_being_annihilator = true;
        p.crit_chance = 1.;
        p.super_chance = 1.;
        p.validate().unwrap();
        let mut rng = Rng(0x123456789);
        let mut remaining = 0;
        assert_eq!(p.source_crit(&mut rng, &mut remaining), 6.);
        assert_eq!(remaining, 5);
        let after_natural = rng.0;
        p.crit_chance = 0.;
        p.super_chance = 0.;
        for expected in (0..5).rev() {
            assert_eq!(p.source_crit(&mut rng, &mut remaining), 6.);
            assert_eq!(remaining, expected);
            assert_eq!(rng.0, after_natural);
        }
        assert_eq!(p.source_crit(&mut rng, &mut remaining), 1.);
        assert_ne!(rng.0, after_natural);
        p.source_1320_being_annihilator = false;
        p.crit_chance = 1.;
        p.super_chance = 1.;
        let mut control = Rng(0x123456789);
        assert_eq!(p.source_crit(&mut control, &mut remaining), 6.);
        assert_eq!(remaining, 0);
        assert_eq!(control.0, after_natural);
        p.source_1320_being_annihilator = true;
        p.source_grouped = false;
        assert!(p.validate().is_err());
    }
    #[test]
    fn conditional_supercrit_and_validation() {
        let mut c = fixture();
        let mut r = Rng(1);
        c.super_chance = 1.;
        assert_eq!(c.crit(&mut r), 1.);
        c.crit_chance = 1.;
        assert_eq!(c.crit(&mut r), 6.);
        c.ultimate_chance = 1.;
        assert_eq!(c.ultimate_crit(&mut r), Some(4.));
        c.lss = false;
        assert!(c.validate().is_err());
        c.shots = 1;
        assert!(c.validate().is_ok());
    }
    #[test]
    fn projectile_crit_overflow_saturates_roll_only() {
        let mut p = fixture();
        p.crit_chance = 1.07;
        p.crit_factor = 5.;
        p.super_chance = 0.;
        p.validate().unwrap();
        let mut a = Rng(17);
        let mut b = a;
        let mut q = p;
        q.crit_chance = 1.;
        for _ in 0..100 {
            assert_eq!(p.crit(&mut a), 5.);
            assert_eq!(q.crit(&mut b), 5.);
        }
        assert_eq!(a.0, b.0);
        p.crit_chance = 100.01;
        assert!(p.validate().is_err());
    }
}

#[test]
fn source_neutral_ordinary_crit_one_draw_on_success(){
    let mut c=fixture();
    c.lss=false;c.shots=1;c.crit_chance=0.01;c.crit_factor=f64::from(1.2_f32);
    c.source_neutral_ordinary_crit=true;
    c.validate().unwrap();
    let mut bad=c;bad.super_chance=0.001;assert!(bad.validate().is_err());
    let seed=(0..1000).find(|&s|{let mut r=Rng(s);(r.unit()*100.) as f32<=1.0}).unwrap();
    let mut expected=Rng(seed);expected.unit();
    let mut actual=Rng(seed);
    assert_eq!(c.crit(&mut actual),f64::from(1.2_f32));
    println!("one-roll witness: expected state {}, actual {}",expected.0,actual.0);
    assert_eq!(actual.0,expected.0);
}
