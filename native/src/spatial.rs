//! Opt-in sampled 2D model for Basic/Boss enemies. All distances, rates and timing
//! are explicit synthetic inputs; there is no unverified metre-to-field conversion.
//! Public rule references: mytower.app/help/tower-stats and ultimate-weapons.
use std::{collections::BTreeMap, f64::consts::TAU};
/// Documented Scout scaling; Light Range and trim remain unresolved.
pub(crate) fn scout_damage_multiplier(dpm: f64, distance_squared: f64, scout: f64) -> f64 {
    1. + dpm * distance_squared * scout
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub fn polar(radius: f64, angle: f64) -> Self {
        Self {
            x: radius * angle.cos(),
            y: radius * angle.sin(),
        }
    }
    // Round each world coordinate before squaring, as in the source distance cache.
    pub fn world_norm2(self, units: f64) -> f32 {
        let x = (self.x / units) as f32;
        let y = (self.y / units) as f32;
        x * x + y * y
    }
    pub fn norm2(self) -> f64 {
        self.x * self.x + self.y * self.y
    }
    pub fn dist2(self, other: Self) -> f64 {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
        .norm2()
    }
    fn toward(self, other: Self, amount: f64) -> Self {
        let distance = self.dist2(other).sqrt();
        if distance <= amount || distance == 0. {
            other
        } else {
            let f = amount / distance;
            Self {
                x: self.x + (other.x - self.x) * f,
                y: self.y + (other.y - self.y) * f,
            }
        }
    }
    pub(crate) fn radial(self, radius: f64) -> Self {
        let r = self.norm2().sqrt();
        if r == 0. {
            Self { x: radius, y: 0. }
        } else {
            Self {
                x: self.x * radius / r,
                y: self.y * radius / r,
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ring {
    pub count: u32,
    pub radius: f64,
    pub radians_per_tick: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Field {
    pub cooldown: u64,
    pub duration: u64,
    pub radius: f64,
    pub slow: f64,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hole {
    pub count: u32,
    pub cooldown: u64,
    pub duration: u64,
    pub center_radius: f64,
    pub radius: f64,
    pub pull_per_tick: f64,
}
/// Explicit per-sample elite effects; lethal drain policy is unresolved.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EliteRules {
    pub drain_radius: f64,
    pub drain_interval: u64,
    pub drain_fraction: f64,
    pub garlic_fraction: f64,
    pub child_health_factor: f64,
    pub child_armor: u32,
    /// Conditional split geometry. No scale means the original point spawn.
    pub child_spawn_units: Option<f64>,
}
impl EliteRules {
    /// Model the documented outward split with two tangent child circles.
    /// The spacing is a hypothesis. There is no crowd physics or extra RNG.
    pub fn split_points(self, parent: Point, generation: u8, limit: f64) -> [Point; 2] {
        let Some(units) = self.child_spawn_units else {
            return [parent; 2];
        };
        use crate::roster::Kind::{Scatter, ScatterChild};
        let predecessor = if generation == 0 {
            Scatter
        } else {
            ScatterChild
        };
        let a = enemy_collider_radius(predecessor, generation, units);
        let b = enemy_collider_radius(ScatterChild, generation + 1, units);
        let r = parent.norm2().sqrt();
        let ray = parent.radial(1.);
        // Put both children behind the parent. At the outer ring prefer
        // bounding the centres over preserving their clearance from a dead body.
        let cap = limit.max(r);
        let along = (r + (a * (a + 2. * b)).sqrt()).min(((cap - b) * (cap + b)).max(0.).sqrt());
        [-b, b].map(|side| Point {
            x: along * ray.x - side * ray.y,
            y: along * ray.y + side * ray.x,
        })
    }

    fn validate(self, g: Config) -> Result<(), String> {
        if !self.drain_radius.is_finite()
            || self.drain_radius < g.contact_radius
            || self.drain_radius > g.spawn_radius
            || !(1..=1000000).contains(&self.drain_interval)
            || [self.drain_fraction, self.garlic_fraction]
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            || self.drain_fraction == 0.
            || !self.child_health_factor.is_finite()
            || self.child_health_factor <= 0.
            || self.child_health_factor > 100.
            || self.child_armor > 10000
            || self
                .child_spawn_units
                .is_some_and(|v| !v.is_finite() || v <= 0. || v > g.spawn_radius)
        {
            return Err("invalid elite parameters".into());
        }
        Ok(())
    }
}
/// Source-qualified geometry; units are supplied explicitly by the experiment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ElectronEllipse {
    pub pairs: usize,
    pub major: f64,
    pub minor: f64,
    pub offset: f64,
    pub radians_per_tick: f64,
}
impl ElectronEllipse {
    fn validate(self, step: u64) -> bool {
        (1..=4).contains(&self.pairs)
            && [self.major, self.minor]
                .iter()
                .all(|v| v.is_finite() && *v > 0. && *v <= 1e6)
            && self.major >= self.minor
            && self.offset.is_finite()
            && self.offset.abs() <= 1e6
            && self.radians_per_tick.is_finite()
            && self.radians_per_tick.abs() * step as f64 <= 0.5
    }
    fn frame(self, t: u64, radius: f64) -> OrbFrame {
        let mut frame = OrbFrame {
            points: [Point::default(); 32],
            active: 0,
            radius2: radius * radius,
        };
        let (s, c) = (self.radians_per_tick * t as f64).rem_euclid(TAU).sin_cos();
        let h = 3f64.sqrt() * 0.5;
        let bearings: &[(f64, f64)] = match self.pairs {
            1 => &[(1., 0.)],
            2 => &[(1., 0.), (-1., 0.)],
            3 => &[(1., 0.), (-0.5, h), (-0.5, -h)],
            4 => &[(1., 0.), (0., 1.), (-1., 0.), (0., -1.)],
            _ => unreachable!("validated ellipse pair count"),
        };
        for (r, &(bc, bs)) in bearings.iter().enumerate() {
            for (i, sign) in [1., -1.].into_iter().enumerate() {
                let x = self.offset + sign * self.major * c;
                let y = sign * self.minor * s;
                let k = r * 2 + i;
                frame.points[k] = Point {
                    x: x * bc - y * bs,
                    y: x * bs + y * bc,
                };
                frame.active |= 1 << k;
            }
        }
        frame
    }
}
/// OA damages current health. The exact binary constants are widened f32.
pub(crate) fn electron_fraction_v30(boss_or_fleet: bool) -> f64 {
    if boss_or_fleet {
        0.0375_f32 as f64
    } else {
        0.15_f32 as f64
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct OrbExtensions {
    pub sentry_minis: u32,
    pub sentry_nearest: bool,
    pub enemy_radius_scale: f64,
    pub sentry_flight: Option<SentryFlightConfig>,
    pub sentry_range: f64,
    pub sentry_period: [u64; 2],
    pub nmp_fraction: f64,
    pub electron_rings: [Ring; 4],
    pub electron_ellipse: Option<ElectronEllipse>,
    pub electron_radius: f64,
}
impl OrbExtensions {
    fn validate(self, g: Config) -> Result<(), String> {
        if self.sentry_minis > 4
            || !self.sentry_range.is_finite()
            || self.sentry_range < 0.
            || self.sentry_range > 1e6
            || !self.nmp_fraction.is_finite()
            || !(0.0..=0.025).contains(&self.nmp_fraction)
            || !self.electron_radius.is_finite()
            || self.electron_radius < 0.
            || self.electron_radius > 1e6
        {
            return Err("invalid orb module inputs".into());
        }
        if self.sentry_minis > 0
            && (self.sentry_range == 0.
                || self
                    .sentry_period
                    .iter()
                    .any(|p| *p == 0 || *p > 1000000 || *p % g.step != 0))
        {
            return Err("invalid sentry cadence".into());
        }
        if !self.enemy_radius_scale.is_finite() || !(0.0..=1e6).contains(&self.enemy_radius_scale) {
            return Err("invalid enemy collider scale".into());
        }
        if let Some(c) = self.sentry_flight {
            if !self.sentry_nearest
                || self.sentry_minis == 0
                || self.enemy_radius_scale <= 0.
                || !(1..=1000000).contains(&c.frame_ticks)
                || !(1..=1000000).contains(&c.ticks_per_second)
                || c.frame_ticks % g.step != 0
                || c.physics_ticks == 0
                || c.physics_ticks % g.step != 0
                || c.physics_ticks > c.ticks_per_second
                || c.frame_ticks > c.ticks_per_second
            {
                return Err("invalid sampled Sentry flight".into());
            }
        }
        if let Some(ellipse) = self.electron_ellipse {
            if !ellipse.validate(g.step)
                || self.electron_radius <= 0.
                || self.electron_rings.iter().any(|r| r.count > 0)
            {
                return Err("invalid OA ellipse or mixed geometry".into());
            }
        }
        for r in self.electron_rings {
            if !matches!(r.count, 0 | 2)
                || !r.radius.is_finite()
                || r.radius < 0.
                || r.radius > 1e6
                || !r.radians_per_tick.is_finite()
                || r.radians_per_tick.abs() * g.step as f64 > 0.5
                || r.count > 0 && (r.radius == 0. || self.electron_radius == 0.)
            {
                return Err("invalid electron ring".into());
            }
        }
        Ok(())
    }
}
// Opt-in source-scene coordinate experiment. Sampled SplitMix draws are not
// Unity Random state parity. The caller supplies the conditional unit mapping.
const SPAWN_MARKERS: [(f32, f32); 21] = [
    (0_f32, -0.49700000882148743_f32),
    (0.15199999511241913_f32, -0.47299998998641968_f32),
    (0.28700000047683716_f32, -0.40999999642372131_f32),
    (0.40400001406669617_f32, -0.3059999942779541_f32),
    (0.46900001168251038_f32, -0.18899999558925629_f32),
    (0.50599998235702515_f32, 0.010999999940395355_f32),
    (0.47299998998641968_f32, 0.17000000178813934_f32),
    (0.3970000147819519_f32, 0.31299999356269836_f32),
    (0.29899999499320984_f32, 0.40599998831748962_f32),
    (0.15999999642372131_f32, 0.47600001096725464_f32),
    (-0.0010000000474974513_f32, 0.49599999189376831_f32),
    (-0.19900000095367432_f32, 0.45899999141693115_f32),
    (-0.34700000286102295_f32, 0.36599999666213989_f32),
    (-0.43599998950958252_f32, 0.25900000333786011_f32),
    (-0.47900000214576721_f32, 0.14399999380111694_f32),
    (-0.50700002908706665_f32, 0_f32),
    (-0.4830000102519989_f32, -0.13699999451637268_f32),
    (-0.43999999761581421_f32, -0.25200000405311584_f32),
    (-0.36399999260902405_f32, -0.35199999809265137_f32),
    (-0.25099998712539673_f32, -0.44299998879432678_f32),
    (-0.13099999725818634_f32, -0.48399999737739563_f32),
];
/// Verified source-only range coefficient chain, before other selected effects.
/// Battle range level must come from a clean-start chosen workshop projection,
/// not an observed mutable run value. Existing cloud markers are unchanged.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct Source1330RangeGeometry {
    pub max_distance: f32,
    pub chrono_distance: f32,
    pub spawn_parent_scale: f32,
    pub tower_world_edge: f32,
}
#[allow(dead_code)]
pub(crate) fn source_1330_ordinary_range_geometry(
    start_battle_range_level: u32,
    selected_range_lab: u32,
    chrono_range_lab: u32,
    proven_native_module_range: f32,
) -> Option<Source1330RangeGeometry> {
    if start_battle_range_level > 79
        || selected_range_lab > 80
        || chrono_range_lab > 20
        || !proven_native_module_range.is_finite()
        || proven_native_module_range < 0.0
    {
        return None;
    }
    let p = (3_f32 + start_battle_range_level as f32 * 0.05)
        * (1_f32 + selected_range_lab as f32 * 0.02)
        + proven_native_module_range;
    let compression = if p < 8.0 {
        1.0
    } else {
        1.0 + ((p.min(22.0) - 8.0) / -14.0) * 0.16
    };
    let max_distance = p * compression;
    let chrono_distance = max_distance + chrono_range_lab as f32 * 0.3;
    let spawn_parent_scale = if chrono_distance < 4.3 {
        9.0
    } else {
        ((chrono_distance - 4.3) * 0.5) * 1.6 + 8.14
    };
    let radius_parent_scale = (max_distance - 3.0) / (max_distance * 0.05 + 2.0) + 3.3;
    let tower_world_edge = radius_parent_scale * 0.49790000915527344_f32;
    Some(Source1330RangeGeometry {
        max_distance,
        chrono_distance,
        spawn_parent_scale,
        tower_world_edge,
    })
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpawnCloud {
    pub parent_scale: f64,
    pub units_per_world: f64,
}
impl SpawnCloud {
    pub(crate) fn point(self, index: usize, jx: i32, jy: i32) -> Point {
        let (x, y) = SPAWN_MARKERS[index];
        let xy = |v: f32, j: i32| {
            f64::from(v * self.parent_scale as f32 + j as f32 * 0.01_f32) * self.units_per_world
        };
        Point {
            x: xy(x, jx),
            y: xy(y, jy),
        }
    }
    fn validate(self, g: Config) -> bool {
        if ![self.parent_scale, self.units_per_world]
            .iter()
            .all(|v| v.is_finite() && *v > 0. && *v <= 1e6)
        {
            return false;
        }
        // Exact corner bound; radial maximum on each rectangle occurs at a corner.
        (0..21).all(|i| {
            [-60, 59].into_iter().all(|x| {
                [-60, 59]
                    .into_iter()
                    .all(|y| self.point(i, x, y).norm2() <= g.spawn_radius * g.spawn_radius)
            })
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub step: u64,
    pub spawn_radius: f64,
    pub spawn_cloud: Option<SpawnCloud>,
    pub motion_unit_scale: f64,
    /// Explicit conditional mapping for native BH movement. Zero preserves legacy.
    pub source_bh_motion_units: f64,
    /// Static inner-collider approximation; true only when explicitly bound.
    pub source_bh_plus_active: bool,
    pub contact_radius: f64,
    pub range: f64,
    pub basic_speed: f64,
    pub boss_speed: f64,
    pub basic_mass: f64,
    pub boss_first: bool,
    pub damage_per_distance2: f64,
    /// Runtime card effect; parsed separately by active_cards.
    pub aura_slow: f64,
    pub knockback_chance: f64,
    pub knockback_force: f64,
    pub knockback_resistance: f64,
    pub knockback_lock: u64,
    pub rings: [Ring; 2],
    pub orb_collision_radius: f64,
    pub orb_resistance: f64,
    pub orb_boss_hit: f64,
    pub field: Field,
    pub hole: Hole,
    pub elite: Option<EliteRules>,
    pub orb_extensions: Option<OrbExtensions>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("spatial_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("spatial_enabled must be true or false".into()),
        }
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or_else(|| format!("missing {}", $key))?
                    .parse::<$ty>()
                    .map_err(|_| format!("invalid {}", $key))?
            };
        }
        let elite = match m.remove("elite_enabled") {
            None | Some("false") => None,
            Some("true") => Some(EliteRules {
                drain_radius: get!("vampire_drain_radius", f64),
                drain_interval: get!("vampire_drain_interval", u64),
                drain_fraction: get!("vampire_drain_fraction", f64),
                garlic_fraction: get!("garlic_thorns_fraction_per_pulse", f64),
                child_health_factor: get!("scatter_child_health_factor", f64),
                child_armor: get!("scatter_child_armor", u32),
                child_spawn_units: m
                    .remove("scatter_child_spawn_units")
                    .map(|raw| {
                        raw.parse::<f64>()
                            .map_err(|_| "invalid scatter_child_spawn_units")
                    })
                    .transpose()?,
            }),
            _ => return Err("invalid elite_enabled".into()),
        };
        let orb_extensions = match m.remove("orb_extensions_enabled") {
            None | Some("false") => None,
            Some("true") => {
                let mut electron_rings = [Ring::default(); 4];
                let count = get!("oa_ring_count", usize);
                if count > 4 {
                    return Err("invalid OA ring count".into());
                }
                for i in 0..count {
                    let radius = m
                        .remove(format!("oa_radius_{}", i + 1).as_str())
                        .ok_or("missing OA radius")?
                        .parse()
                        .map_err(|_| "invalid OA radius")?;
                    let radians_per_tick = m
                        .remove(format!("oa_radians_per_tick_{}", i + 1).as_str())
                        .ok_or("missing OA speed")?
                        .parse()
                        .map_err(|_| "invalid OA speed")?;
                    electron_rings[i] = Ring {
                        count: 2,
                        radius,
                        radians_per_tick,
                    };
                }
                let electron_ellipse = if let Some(pairs) = m.remove("oa_ellipse_pairs") {
                    Some(ElectronEllipse {
                        pairs: pairs.parse().map_err(|_| "invalid OA ellipse pairs")?,
                        major: get!("oa_ellipse_major", f64),
                        minor: get!("oa_ellipse_minor", f64),
                        offset: get!("oa_ellipse_offset", f64),
                        radians_per_tick: get!("oa_ellipse_radians_per_tick", f64),
                    })
                } else {
                    None
                };
                let sentry_nearest = match m.remove("sentry_nearest") {
                    None | Some("false") => false,
                    Some("true") => true,
                    _ => return Err("invalid sentry_nearest".into()),
                };
                let enemy_radius_scale = m
                    .remove("orb_enemy_radius_scale")
                    .unwrap_or("0")
                    .parse::<f64>()
                    .map_err(|_| "invalid orb_enemy_radius_scale")?;
                let sentry_flight = match m.remove("sentry_flight_enabled") {
                    None | Some("false") => None,
                    Some("true") => {
                        let frame_ticks = get!("sentry_flight_frame_ticks", u64);
                        let physics_ticks = m
                            .remove("sentry_flight_physics_ticks")
                            .map(str::parse::<u64>)
                            .transpose()
                            .map_err(|_| "invalid sentry physics ticks")?
                            .unwrap_or(frame_ticks);
                        Some(SentryFlightConfig {
                            frame_ticks,
                            physics_ticks,
                            ticks_per_second: get!("sentry_flight_ticks_per_second", u64),
                        })
                    }
                    _ => return Err("invalid sentry_flight_enabled".into()),
                };
                Some(OrbExtensions {
                    sentry_nearest,
                    enemy_radius_scale,
                    sentry_flight,
                    electron_ellipse,
                    sentry_minis: get!("sentry_minis", u32),
                    sentry_range: get!("sentry_range", f64),
                    sentry_period: [
                        get!("sentry_workshop_period", u64),
                        get!("sentry_extra_period", u64),
                    ],
                    nmp_fraction: get!("nmp_per_touch", f64),
                    electron_rings,
                    electron_radius: get!("oa_collision_radius", f64),
                })
            }
            _ => return Err("invalid orb_extensions_enabled".into()),
        };
        let spawn_cloud = match m.remove("spawn_cloud_enabled") {
            None | Some("false") => None,
            Some("true") => Some(SpawnCloud {
                parent_scale: get!("spawn_cloud_parent_scale", f64),
                units_per_world: get!("spawn_cloud_units_per_world", f64),
            }),
            _ => return Err("invalid spawn_cloud_enabled".into()),
        };
        let motion_unit_scale = m
            .remove("motion_unit_scale")
            .unwrap_or("1")
            .parse::<f64>()
            .map_err(|_| "invalid motion_unit_scale")?;
        let source_bh_motion_units = m
            .remove("source_bh_motion_units")
            .unwrap_or("0")
            .parse::<f64>()
            .map_err(|_| "invalid source BH units")?;
        let source_bh_plus_active = m
            .remove("source_bh_plus_active")
            .unwrap_or("false")
            .parse::<bool>()
            .map_err(|_| "invalid source BH+ toggle")?;
        let s = Self {
            spawn_cloud,
            motion_unit_scale,
            source_bh_motion_units,
            source_bh_plus_active,
            elite,
            orb_extensions,
            step: get!("motion_step_ticks", u64),
            spawn_radius: get!("spawn_radius", f64),
            contact_radius: get!("contact_radius", f64),
            range: get!("tower_range", f64),
            basic_speed: get!("basic_speed_per_tick", f64),
            boss_speed: get!("boss_speed_per_tick", f64),
            basic_mass: get!("basic_mass", f64),
            boss_first: get!("target_boss_first", bool),
            damage_per_distance2: get!("damage_per_distance2", f64),
            aura_slow: 0.,
            knockback_chance: get!("knockback_chance", f64),
            knockback_force: get!("knockback_force", f64),
            knockback_resistance: get!("knockback_resistance", f64),
            knockback_lock: get!("knockback_lock_ticks", u64),
            rings: [
                Ring {
                    count: get!("orb_count", u32),
                    radius: get!("orb_radius", f64),
                    radians_per_tick: get!("orb_radians_per_tick", f64),
                },
                Ring {
                    count: get!("extra_orb_count", u32),
                    radius: get!("extra_orb_radius", f64),
                    radians_per_tick: get!("extra_orb_radians_per_tick", f64),
                },
            ],
            orb_collision_radius: get!("orb_collision_radius", f64),
            orb_resistance: get!("orb_resistance", f64),
            orb_boss_hit: get!("orb_boss_hit_fraction", f64),
            field: Field {
                cooldown: get!("cf_cooldown_ticks", u64),
                duration: get!("cf_duration_ticks", u64),
                radius: get!("cf_radius", f64),
                slow: get!("cf_slow_fraction", f64),
            },
            hole: Hole {
                count: get!("bh_count", u32),
                cooldown: get!("bh_cooldown_ticks", u64),
                duration: get!("bh_duration_ticks", u64),
                center_radius: get!("bh_center_radius", f64),
                radius: get!("bh_radius", f64),
                pull_per_tick: get!("bh_pull_per_tick", f64),
            },
        };
        s.validate()?;
        Ok(Some(s))
    }
    pub fn validate(self) -> Result<(), String> {
        if !self.aura_slow.is_finite() || !(0. ..1.).contains(&self.aura_slow) {
            return Err("invalid Slow Aura movement fraction".into());
        }
        if self.step == 0 {
            return Err("invalid motion step".into());
        }
        if let Some(e) = self.orb_extensions {
            e.validate(self)?;
        }
        if let Some(e) = self.elite {
            e.validate(self)?;
        }
        if !self.motion_unit_scale.is_finite()
            || self.motion_unit_scale <= 0.
            || self.motion_unit_scale > 1000.
            || !self.source_bh_motion_units.is_finite()
            || !(0. ..=1e6).contains(&self.source_bh_motion_units)
            || self.source_bh_plus_active && self.source_bh_motion_units == 0.
            || self.source_bh_motion_units > 0. && (self.step != 1 || self.hole.count == 0)
            || self.spawn_cloud.is_some_and(|c| !c.validate(self))
        {
            return Err("invalid source motion experiment".into());
        }
        let positive = [
            self.spawn_radius,
            self.contact_radius,
            self.range,
            self.basic_speed,
            self.boss_speed,
            self.basic_mass,
        ];
        let nonnegative = [
            self.damage_per_distance2,
            self.knockback_force,
            self.orb_collision_radius,
            self.field.radius,
            self.hole.center_radius,
            self.hole.radius,
            self.hole.pull_per_tick,
        ];
        if positive
            .iter()
            .any(|v| !v.is_finite() || *v <= 0. || *v > 1e6)
            || nonnegative
                .iter()
                .any(|v| !v.is_finite() || *v < 0. || *v > 1e6)
            || self.basic_mass < 1e-6
            || self.contact_radius >= self.range
            || self.range > self.spawn_radius
            || !(1..=1000000).contains(&self.step)
            || self.knockback_lock > 100000000
        {
            return Err("invalid spatial geometry or rate".into());
        }
        if [
            self.knockback_chance,
            self.knockback_resistance,
            self.orb_resistance,
            self.orb_boss_hit,
            self.field.slow,
        ]
        .iter()
        .any(|v| !v.is_finite() || !(0.0..=1.).contains(v))
            || self.field.slow > 0.9
        {
            return Err("invalid spatial fraction".into());
        }
        let window =
            |cd: u64, dur: u64| cd <= 100000000 && dur <= 100000000 && ((cd == 0) == (dur == 0));
        if !window(self.field.cooldown, self.field.duration)
            || !window(self.hole.cooldown, self.hole.duration)
            || self.field.cooldown > 0 && self.field.radius < self.contact_radius
            || self.hole.count > 3
            || (self.hole.count == 0) != (self.hole.cooldown == 0)
            || self.hole.count > 0
                && (self.hole.radius <= 0.
                    || self.hole.center_radius <= self.contact_radius
                    || self.hole.center_radius > self.spawn_radius
                    || self.hole.pull_per_tick <= 0.)
        {
            return Err("invalid UW spatial window".into());
        }
        for (cd, dur) in [
            (self.field.cooldown, self.field.duration),
            (self.hole.cooldown, self.hole.duration),
        ] {
            if cd > 0 && self.step > cd.min(dur) {
                return Err("motion step exceeds UW window resolution".into());
            }
        }
        for ring in self.rings {
            if ring.count > 16
                || !ring.radius.is_finite()
                || ring.radius < 0.
                || ring.radius > 1e6
                || !ring.radians_per_tick.is_finite()
                || ring.radians_per_tick.abs() * self.step as f64 > 0.5
                || ring.count > 0 && (ring.radius <= 0. || self.orb_collision_radius <= 0.)
            {
                return Err("invalid orb ring or angular resolution".into());
            }
        }
        Ok(())
    }
    pub fn spawn(self, angle: f64, t: u64) -> Body {
        Body {
            point: Point::polar(self.spawn_radius, angle),
            last_tick: t,
            knockback_ready: t,
            orb_mask: 0,
            electron_mask: 0,
            electron_seen: false,
            held: false,
        }
    }
    pub fn spawn_sampled(self, rng: &mut crate::Rng, t: u64) -> Body {
        if let Some(c) = self.spawn_cloud {
            let jx = (rng.unit() * 120.) as i32 - 60;
            let jy = (rng.unit() * 120.) as i32 - 60;
            let i = (rng.unit() * 21.) as usize;
            let mut body = self.spawn(0., t);
            body.point = c.point(i, jx, jy);
            body
        } else {
            self.spawn(rng.unit() * TAU, t)
        }
    }
    pub fn in_range(self, p: Point) -> bool {
        p.norm2() <= self.range * self.range * (1. + 1e-12)
    }
    #[allow(dead_code)]
    pub fn at_contact(self, p: Point) -> bool {
        p.norm2() <= self.contact_radius * self.contact_radius * (1. + 1e-12)
    }
    pub fn projectile_multiplier_with_scout(self, p: Point, scout: f64) -> f64 {
        scout_damage_multiplier(self.damage_per_distance2, p.norm2(), scout)
    }
    pub fn capture(self, p: Point, boss: bool, t: u64, seed: u64) -> Option<Point> {
        if boss || self.hole.count == 0 {
            return None;
        }
        let epoch = phase(t, self.hole.cooldown, self.hole.duration, true)?;
        self.capture_epoch(p, false, Some(epoch), seed)
    }
    pub fn capture_epoch(
        self,
        p: Point,
        immune: bool,
        epoch: Option<u64>,
        seed: u64,
    ) -> Option<Point> {
        if immune {
            return None;
        }
        self.hole_frame(epoch, seed).center(p)
    }
    pub fn hole_frame(self, epoch: Option<u64>, seed: u64) -> HoleFrame {
        let mut f = HoleFrame {
            centers: [Point::default(); 3],
            count: 0,
            radius2: self.hole.radius * self.hole.radius,
        };
        let Some(epoch) = epoch else { return f };
        if self.hole.count == 0 {
            return f;
        }
        let mut rng =
            crate::Rng(seed ^ 0x8dc82d437d2b51e9 ^ epoch.wrapping_mul(0x9e3779b97f4a7c15));
        let offset = rng.unit() * TAU;
        f.count = self.hole.count as usize;
        for i in 0..f.count {
            f.centers[i] = Point::polar(
                self.hole.center_radius,
                offset + TAU * i as f64 / self.hole.count as f64,
            );
        }
        f
    }
    pub fn legacy_motion(self, boss: bool) -> Kinematics {
        Kinematics {
            speed: if boss {
                self.boss_speed
            } else {
                self.basic_speed
            },
            stop: self.contact_radius,
            mass: self.basic_mass,
            bh_immune: boss,
            kb_immune: boss,
            allow_held_attack: false,
        }
    }
    #[cfg(test)]
    pub fn advance(self, b: &mut Body, boss: bool, t: u64, seed: u64) -> Movement {
        self.advance_typed(b, self.legacy_motion(boss), t, seed)
    }
    /// Piecewise radial integration through at most two concentric slow fields.
    /// Retain the old arithmetic exactly when Slow Aura is disabled.
    fn aura_travel(self, r: f64, speed: f64, dt: f64, cf: bool) -> (f64, bool) {
        let mut left = dt;
        let mut radius = r;
        let mut slowed = false;
        for _ in 0..3 {
            let cf_inside = cf && radius <= self.field.radius;
            let aura_inside = radius <= self.range;
            let velocity = speed
                * (if cf_inside { 1. - self.field.slow } else { 1. })
                * (if aura_inside { 1. - self.aura_slow } else { 1. });
            if velocity <= 0. || left <= 0. {
                break;
            }
            let boundary = (if cf && radius > self.field.radius {
                self.field.radius
            } else {
                0.
            })
            .max(if radius > self.range { self.range } else { 0. });
            let time = (radius - boundary) / velocity;
            let used = left.min(time);
            slowed |= cf_inside && self.field.slow > 0. && used > 0.;
            if left <= time {
                radius = (radius - velocity * left).max(0.);
                break;
            }
            left -= time;
            radius = boundary;
            if radius == 0. {
                break;
            }
        }
        (r - radius, slowed)
    }
    /// EnemyUpdate assigns calculatedSpeed=0.41f in BH, 1f for BH+.
    /// Scene: outer radius .5, plus radius 1 * child .2 * parent .82.
    /// Use center-distance proxy for collider state; no claim of exact Unity
    /// trigger phase or persistent flag. Tick scale is explicitly 300 Hz.
    fn bh_travel(self, p: Point, center: Point, dt: f64) -> f64 {
        if self.source_bh_motion_units == 0. {
            return self.hole.pull_per_tick * dt;
        }
        let inner = self.hole.radius * f64::from((0.2_f32 * 0.82_f32) / 0.5_f32);
        let speed = if self.source_bh_plus_active && p.dist2(center) <= inner * inner {
            1_f32
        } else {
            0.41_f32
        };
        f64::from(speed) * self.source_bh_motion_units * dt / 300.
    }
    pub fn advance_typed(self, b: &mut Body, k: Kinematics, t: u64, seed: u64) -> Movement {
        let speed = k.speed;
        let mut slowed = false;
        let mut start = b.last_tick;
        // Split exactly at configured UW activation/release boundaries; geometric
        // capture/overlap remains sampled within each resulting movement segment.
        while start < t {
            let end = t
                .min(next_boundary(
                    start,
                    self.field.cooldown,
                    self.field.duration,
                    false,
                ))
                .min(next_boundary(
                    start,
                    self.hole.cooldown,
                    self.hole.duration,
                    true,
                ));
            let dt = (end - start) as f64;
            if let Some(center) = self.capture(b.point, k.bh_immune, start, seed) {
                b.point = b.point.toward(center, self.bh_travel(b.point, center, dt));
            } else {
                let r = b.point.norm2().sqrt();
                let mut travel = speed * dt;
                let cf = phase(start, self.field.cooldown, self.field.duration, false).is_some();
                if self.aura_slow > 0. {
                    let (distance, was_slowed) = self.aura_travel(r, speed, dt, cf);
                    travel = distance;
                    slowed |= was_slowed;
                } else if cf {
                    let before = (r - self.field.radius).max(0.).min(travel);
                    let after = travel - before;
                    slowed |= after > 0. && self.field.slow > 0.;
                    travel = before + after * (1. - self.field.slow);
                }
                b.point = b.point.radial((r - travel).max(k.stop));
            }
            start = end;
        }
        let held = self.capture(b.point, k.bh_immune, t, seed).is_some();
        let captured = held && !b.held;
        b.held = held;
        b.last_tick = t;
        Movement {
            slowed,
            captured,
            held,
            contact: k.at_stop(b.point) && (!held || k.allow_held_attack),
            loop_applied: false,
            loop_rotated: false,
        }
    }
    /// Dynamic timer path requires step=1; integrate the prior interval then
    /// evaluate contact/holding under the newly applied timer state.
    pub fn advance_timed(
        self,
        b: &mut Body,
        k: Kinematics,
        t: u64,
        prev_cf: bool,
        previous: &HoleFrame,
        current: &HoleFrame,
    ) -> Movement {
        self.advance_timed_with_loop(b, k, t, prev_cf, previous, current, None)
    }
    /// The new effect is sampled at the prior point of a step-one interval.
    /// This preserves the existing center-boundary convention and does not
    /// claim an original sub-tick collider crossing rule.
    pub fn advance_timed_with_loop(
        self,
        b: &mut Body,
        k: Kinematics,
        t: u64,
        prev_cf: bool,
        previous: &HoleFrame,
        current: &HoleFrame,
        loop_frame: Option<crate::chrono_loop::Frame>,
    ) -> Movement {
        let dt = (t - b.last_tick) as f64;
        debug_assert!(loop_frame.is_none() || dt <= 1.);
        let mut slowed = false;
        let mut loop_applied = false;
        let mut loop_rotated = false;
        if dt > 0. {
            if let Some(center) = if k.bh_immune {
                None
            } else {
                previous.center(b.point)
            } {
                b.point = b.point.toward(center, self.bh_travel(b.point, center, dt));
            } else {
                let r = b.point.norm2().sqrt();
                let loop_frame = loop_frame.filter(|_| {
                    prev_cf
                        && b.point.norm2() <= self.field.radius * self.field.radius
                        && k.speed > 0.
                        && !k.at_stop(b.point)
                });
                loop_applied = loop_frame.is_some();
                let speed = loop_frame.map_or(k.speed, |f| k.speed * f.radial);
                let mut travel = speed * dt;
                if self.aura_slow > 0. {
                    (travel, slowed) = self.aura_travel(r, speed, dt, prev_cf);
                } else if prev_cf {
                    let before = (r - self.field.radius).max(0.).min(travel);
                    let after = travel - before;
                    slowed = after > 0. && self.field.slow > 0.;
                    travel = before + after * (1. - self.field.slow);
                }
                b.point = b.point.radial((r - travel).max(k.stop));
                if let Some(frame) = loop_frame {
                    // A radial step or newly opened BH may already capture it.
                    // Never rotate an already captured point out of that hole.
                    if k.bh_immune || current.center(b.point).is_none() {
                        b.point = frame.rotate(b.point);
                        loop_rotated = frame.rotates();
                    }
                }
            }
        }
        let held = !k.bh_immune && current.center(b.point).is_some();
        let captured = held && !b.held;
        b.held = held;
        b.last_tick = t;
        Movement {
            slowed,
            captured,
            held,
            contact: k.at_stop(b.point) && (!held || k.allow_held_attack),
            loop_applied,
            loop_rotated,
        }
    }
    #[cfg(test)]
    pub fn knockback(self, b: &mut Body, boss: bool, t: u64, seed: u64) -> bool {
        self.knockback_typed(b, self.legacy_motion(boss), t, seed)
    }
    pub fn knockback_typed(self, b: &mut Body, k: Kinematics, t: u64, seed: u64) -> bool {
        if k.kb_immune || t < b.knockback_ready {
            return false;
        }
        let held = self.capture(b.point, k.bh_immune, t, seed).is_some();
        self.knockback_if(b, k, t, held)
    }
    pub fn knockback_if(self, b: &mut Body, k: Kinematics, t: u64, held: bool) -> bool {
        if k.kb_immune || t < b.knockback_ready || held {
            return false;
        }
        let r = b.point.norm2().sqrt();
        let d = self.knockback_force * (1. - self.knockback_resistance) / k.mass;
        let next = (r + d).min(self.spawn_radius);
        if next <= r {
            return false;
        }
        b.point = b.point.radial(next);
        b.knockback_ready = t + self.knockback_lock;
        true
    }
    /// Sampled touch entry (not continuous collision). Latch each orb to avoid repeated hits
    /// while the same orb and enemy remain overlapping on adjacent motion samples.
    pub fn orb_frame(self, t: u64) -> OrbFrame {
        let mut frame = OrbFrame {
            points: [Point::default(); 32],
            active: 0,
            radius2: self.orb_collision_radius * self.orb_collision_radius,
        };
        for (r, ring) in self.rings.iter().enumerate() {
            for i in 0..ring.count {
                let k = r * 16 + i as usize;
                let phase = if self.orb_extensions.is_some_and(|e| e.sentry_minis > 0) {
                    0.
                } else {
                    (ring.radians_per_tick * t as f64).rem_euclid(TAU)
                };
                let angle = phase + TAU * i as f64 / ring.count as f64;
                frame.points[k] = Point::polar(ring.radius, angle);
                frame.active |= 1u32 << k;
            }
        }
        frame
    }
    pub fn electron_frame(self, t: u64) -> Option<OrbFrame> {
        let e = self.orb_extensions?;
        if let Some(ellipse) = e.electron_ellipse {
            return Some(ellipse.frame(t, e.electron_radius));
        }
        let mut frame = OrbFrame {
            points: [Point::default(); 32],
            active: 0,
            radius2: e.electron_radius * e.electron_radius,
        };
        for (r, ring) in e.electron_rings.iter().enumerate() {
            for i in 0..ring.count {
                let k = r * 2 + i as usize;
                let a = (ring.radians_per_tick * t as f64).rem_euclid(TAU)
                    + TAU * i as f64 / ring.count as f64;
                frame.points[k] = Point::polar(ring.radius, a);
                frame.active |= 1u32 << k;
            }
        }
        Some(frame)
    }
    #[cfg(test)]
    fn orb_hits(self, b: &mut Body, t: u64) -> u32 {
        self.orb_frame(t).hits(b)
    }
}
/// Fixed-size BH geometry, computed once per epoch/sample, not per enemy.
pub(crate) struct HoleFrame {
    centers: [Point; 3],
    count: usize,
    radius2: f64,
}
impl HoleFrame {
    pub fn center(&self, p: Point) -> Option<Point> {
        self.centers[..self.count]
            .iter()
            .copied()
            .filter(|c| p.dist2(*c) <= self.radius2)
            .min_by(|a, b| p.dist2(*a).total_cmp(&p.dist2(*b)))
    }
}
pub(crate) struct OrbFrame {
    points: [Point; 32],
    active: u32,
    radius2: f64,
}
impl OrbFrame {
    fn touches(&self, p: Point, previous: &mut u32, radius2: f64) -> u32 {
        let mut mask = 0;
        let mut active = self.active;
        while active != 0 {
            let k = active.trailing_zeros();
            let bit = 1u32 << k;
            active &= !bit;
            if p.dist2(self.points[k as usize]) <= radius2 {
                mask |= bit;
            }
        }
        let hits = (mask & !*previous).count_ones();
        *previous = mask;
        hits
    }
    pub fn hits(&self, b: &mut Body) -> u32 {
        self.touches(b.point, &mut b.orb_mask, self.radius2)
    }
    pub fn electron_hits(&self, b: &mut Body, enemy_radius: f64) -> u32 {
        let radius2 = if enemy_radius > 0. {
            (self.radius2.sqrt() + enemy_radius).powi(2)
        } else {
            self.radius2
        };
        self.touches(b.point, &mut b.electron_mask, radius2)
    }
    /// Same active-ring/period predicate as sentry_targets; no target data needed.
    pub fn sentry_due(&self, t: u64, e: OrbExtensions) -> bool {
        (self.active & 0x0000ffff != 0 && t % e.sentry_period[0] == 0)
            || (self.active & 0xffff0000 != 0 && t % e.sentry_period[1] == 0)
    }
    pub fn sentry_targets(
        &self,
        t: u64,
        e: OrbExtensions,
        targets: &[(u64, Point, u8)],
    ) -> BTreeMap<u64, u32> {
        let mut out = BTreeMap::new();
        let mut active = self.active;
        while active != 0 {
            let k = active.trailing_zeros();
            active &= !(1u32 << k);
            if t % e.sentry_period[k as usize / 16] != 0 {
                continue;
            }
            let p = self.points[k as usize];
            let mut candidates: Vec<_> = targets
                .iter()
                .filter_map(|(id, x, rank)| {
                    let dist = p.dist2(*x);
                    (dist <= e.sentry_range * e.sentry_range).then_some((*id, *rank, dist))
                })
                .collect();
            if e.sentry_nearest {
                candidates.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
            } else {
                candidates
                    .sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)).then(a.0.cmp(&b.0)));
            }
            for (id, _, _) in candidates.into_iter().take(e.sentry_minis as usize) {
                *out.entry(id).or_default() += 1;
            }
        }
        out
    }
}
/// Base circle radii from v30 Enemy.Activate and the serialized collider.
/// Spawn tween, ultimate/commander overrides and Unity physics ordering remain
/// out of scope. The scatter size is a generation-based approximation.
pub(crate) fn enemy_collider_radius(kind: crate::roster::Kind, generation: u8, scale: f64) -> f64 {
    use crate::roster::Kind::*;
    let local = match kind {
        Basic | Fast | Ranged | Protector => 0.222_f32,
        Tank => 0.4_f32,
        Boss => 0.76_f32,
        ScatterChild => (0.55_f32 - 0.05_f32 * generation as f32).clamp(0.1, 0.55),
        Vampire | Scatter | Ray | Saboteur | Commander | Overcharge => 0.55_f32,
    };
    (0.5_f32 * 0.8_f32 * local) as f64 * scale
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct SentryFlightConfig {
    pub frame_ticks: u64,
    pub physics_ticks: u64,
    pub ticks_per_second: u64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct OrbCandidate {
    pub id: u64,
    pub point: Point,
    pub radius: f64,
}
#[derive(Clone, Copy, Debug)]
struct OrbShot {
    target: u64,
    point: Point,
    expires: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FlightMetrics {
    pub launched: u64,
    pub contacts: u64,
    pub lost_target: u64,
    pub expired: u64,
    pub pool_blocked: u64,
}
#[derive(Clone, Debug)]
pub(crate) struct SentryFlight {
    shots: Vec<OrbShot>,
    last_fire: [Option<u64>; 32],
    pub metrics: FlightMetrics,
}
impl Default for SentryFlight {
    fn default() -> Self {
        Self {
            shots: Vec::with_capacity(100),
            last_fire: [None; 32],
            metrics: FlightMetrics::default(),
        }
    }
}
impl SentryFlight {
    pub fn has_active(&self) -> bool {
        !self.shots.is_empty()
    }
    // Original launch runs in Update; projectile movement uses FixedUpdate.
    // Sampled circle contact and deterministic ID order are approximations,
    // not a Unity physics port.
    pub fn advance(
        &mut self,
        t: u64,
        frame: &OrbFrame,
        ext: OrbExtensions,
        attack_speed: f64,
        targets: &[OrbCandidate],
    ) -> BTreeMap<u64, u32> {
        let cfg = ext.sentry_flight.expect("flight configuration");
        self.advance_phased(
            t,
            frame,
            ext,
            attack_speed,
            targets,
            t % cfg.physics_ticks == 0,
            t % cfg.frame_ticks == 0,
        )
    }
    pub fn advance_phased(
        &mut self,
        t: u64,
        frame: &OrbFrame,
        ext: OrbExtensions,
        attack_speed: f64,
        targets: &[OrbCandidate],
        move_due: bool,
        fire_due: bool,
    ) -> BTreeMap<u64, u32> {
        let cfg = ext.sentry_flight.expect("flight configuration");
        let mut out = BTreeMap::new();
        if !move_due && !fire_due {
            return out;
        }
        let dt = cfg.physics_ticks as f64 / cfg.ticks_per_second as f64;
        let step =
            (0.1_f32 as f64).min(2.5 * dt * (1. + attack_speed / 16.)) * ext.enemy_radius_scale;
        let radius = (0.275_f32 * 0.3_f32 * 0.8_f32) as f64 * ext.enemy_radius_scale;
        let m = &mut self.metrics;
        if move_due {
            self.shots.retain_mut(|shot| {
                let Some(target) = targets.iter().find(|e| e.id == shot.target) else {
                    m.lost_target += 1;
                    return false;
                };
                shot.point = shot.point.toward(target.point, step);
                // Collision may be with another enemy; the game calls OrbHit on
                // the actual collider. On ties choose by distance then stable ID.
                if let Some(hit) = targets
                    .iter()
                    .filter(|e| shot.point.dist2(e.point) <= (radius + e.radius).powi(2))
                    .min_by(|a, b| {
                        shot.point
                            .dist2(a.point)
                            .total_cmp(&shot.point.dist2(b.point))
                            .then(a.id.cmp(&b.id))
                    })
                {
                    *out.entry(hit.id).or_default() += 1;
                    m.contacts += 1;
                    return false;
                }
                if t > shot.expires {
                    m.expired += 1;
                    return false;
                }
                true
            });
        }
        if !fire_due {
            return out;
        }
        for k in 0..32 {
            if frame.active & (1 << k) == 0 {
                self.last_fire[k] = None;
                continue;
            }
            let period = ext.sentry_period[k / 16];
            if self.last_fire[k].is_some_and(|last| t - last < period) {
                continue;
            }
            self.last_fire[k] = Some(t);
            let origin = frame.points[k];
            // At most four nearest candidates, no heap allocation per orb.
            let mut best: [Option<(f64, u64)>; 4] = [None; 4];
            for target in targets {
                let dist = origin.dist2(target.point);
                if dist > (ext.sentry_range + target.radius).powi(2) {
                    continue;
                }
                let v = (dist, target.id);
                let mut i = 0;
                while i < ext.sentry_minis as usize
                    && best[i].is_some_and(|x| x.0.total_cmp(&v.0).then(x.1.cmp(&v.1)).is_le())
                {
                    i += 1;
                }
                if i == ext.sentry_minis as usize {
                    continue;
                }
                for j in (i + 1..ext.sentry_minis as usize).rev() {
                    best[j] = best[j - 1];
                }
                best[i] = Some(v);
            }
            for (_, id) in best.into_iter().flatten() {
                if self.shots.len() >= 100 {
                    m.pool_blocked += 1;
                    continue;
                }
                self.shots.push(OrbShot {
                    target: id,
                    point: origin,
                    expires: t + 10 * cfg.ticks_per_second,
                });
                m.launched += 1;
            }
        }
        out
    }
}
/// CF restarts, BH queues. For duration >= cooldown, first activation is ready;
/// continuously active BH placements rotate at duration boundaries.
fn phase(t: u64, cd: u64, duration: u64, queued: bool) -> Option<u64> {
    if cd == 0 {
        return None;
    }
    if duration >= cd {
        return Some(t / if queued { duration } else { cd });
    }
    if t < cd {
        return None;
    }
    let elapsed = t - cd;
    (elapsed % cd < duration).then_some(elapsed / cd)
}
fn next_boundary(t: u64, cd: u64, duration: u64, queued: bool) -> u64 {
    if cd == 0 {
        return u64::MAX;
    }
    if duration >= cd {
        return if queued {
            (t / duration + 1) * duration
        } else {
            u64::MAX
        };
    }
    if t < cd {
        return cd;
    }
    let offset = (t - cd) % cd;
    t + if offset < duration {
        duration - offset
    } else {
        cd - offset
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kinematics {
    pub speed: f64,
    pub stop: f64,
    pub mass: f64,
    pub bh_immune: bool,
    pub kb_immune: bool,
    pub allow_held_attack: bool,
}
impl Kinematics {
    pub fn at_stop(self, p: Point) -> bool {
        p.norm2() <= self.stop * self.stop * (1. + 1e-12)
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Body {
    pub point: Point,
    pub last_tick: u64,
    pub knockback_ready: u64,
    orb_mask: u32,
    electron_mask: u32,
    electron_seen: bool,
    held: bool,
}
impl Body {
    pub fn mark_electron_seen(&mut self) -> bool {
        let first = !self.electron_seen;
        self.electron_seen = true;
        first
    }
    /// ES displacement reuses the radial +X zero-vector convention but none
    /// of ordinary knockback's immunity, mass, cadence, or spawn-radius clamp.
    pub fn repel_radially(&mut self, distance: f64) -> Result<(), String> {
        if !distance.is_finite() || distance < 0. || !self.point.norm2().is_finite() {
            return Err("invalid radial repel displacement".into());
        }
        let radius = self.point.norm2().sqrt() + distance;
        let next = self.point.radial(radius);
        if !radius.is_finite() || !next.norm2().is_finite() {
            return Err("radial repel position overflow".into());
        }
        self.point = next;
        Ok(())
    }
    /// Count changes redistribute model orb positions; do not retain old ring index latches.
    /// Electron ring state is independent and must not be reset.
    pub fn reset_orb_ring(&mut self, ring: usize) {
        self.orb_mask &= !(0xffffu32 << (ring * 16));
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Movement {
    pub slowed: bool,
    pub captured: bool,
    pub held: bool,
    pub contact: bool,
    pub loop_applied: bool,
    pub loop_rotated: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub motion_samples: u64,
    pub projectile_shots: u64,
    pub knockbacks: u64,
    pub cf_slowed_steps: u64,
    pub bh_capture_entries: u64,
    pub bh_held_steps: u64,
    pub orb_hits: u64,
    pub orb_kills: u64,
    pub orb_damage: f64,
    pub extensions: Option<OrbMetrics>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct OrbMetrics {
    pub sentry_shots: u64,
    pub nmp_touches: u64,
    pub electron_hits: u64,
    pub electron_unique_enemies: Option<u64>,
    pub sentry_flight: Option<FlightMetrics>,
    pub electron_damage: f64,
}
impl Metrics {
    pub fn json(self) -> String {
        let mut json=format!("{{\"motion_samples\":{},\"projectile_shots\":{},\"knockbacks\":{},\"cf_slowed_steps\":{},\"bh_capture_entries\":{},\"bh_held_steps\":{},\"orb_hits\":{},\"orb_kills\":{},\"orb_damage\":{}}}",self.motion_samples,self.projectile_shots,self.knockbacks,self.cf_slowed_steps,self.bh_capture_entries,self.bh_held_steps,self.orb_hits,self.orb_kills,self.orb_damage);
        if let Some(e) = self.extensions {
            json.pop();
            json.push_str(&format!(",\"orb_extensions\":{{\"sentry_shots\":{},\"nmp_touches\":{},\"electron_hits\":{},\"electron_damage\":{}}}}}",e.sentry_shots,e.nmp_touches,e.electron_hits,e.electron_damage));
            if let Some(m) = e.sentry_flight {
                json.truncate(json.len() - 2);
                json.push_str(&format!(",\"sentry_flight\":{{\"launched\":{},\"contacts\":{},\"lost_target\":{},\"expired\":{},\"pool_blocked\":{}}}}}}}",m.launched,m.contacts,m.lost_target,m.expired,m.pool_blocked));
            }
            if let Some(n) = e.electron_unique_enemies {
                json.truncate(json.len() - 2);
                json.push_str(&format!(",\"electron_unique_enemies\":{}}}}}", n));
            }
        }
        json
    }
}

#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        step: 1,
        spawn_radius: 10.,
        spawn_cloud: None,
        motion_unit_scale: 1.,
        source_bh_motion_units: 0.,
        source_bh_plus_active: false,
        contact_radius: 1.,
        range: 8.,
        basic_speed: 1.,
        boss_speed: 0.5,
        basic_mass: 2.,
        boss_first: false,
        damage_per_distance2: 0.,
        aura_slow: 0.,
        knockback_chance: 1.,
        knockback_force: 4.,
        knockback_resistance: 0.,
        knockback_lock: 3,
        rings: [Ring::default(); 2],
        orb_collision_radius: 0.,
        orb_resistance: 0.,
        orb_boss_hit: 0.,
        field: Field::default(),
        hole: Hole::default(),
        elite: None,
        orb_extensions: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn es_repel_radial_geometry_has_no_spawn_clamp_and_keeps_motion_and_lock_state() {
        let c = fixture();
        let mut b = c.spawn(0., 7);
        b.point = Point { x: 3., y: 4. };
        b.knockback_ready = 99;
        b.repel_radially(2.).unwrap();
        assert!((b.point.x - 4.2).abs() < 1e-12);
        assert!((b.point.y - 5.6).abs() < 1e-12);
        assert_eq!((b.last_tick, b.knockback_ready), (7, 99));
        b.repel_radially(100.).unwrap();
        assert!((b.point.norm2().sqrt() - 107.).abs() < 1e-10);
        b.point = Point::default();
        b.repel_radially(4.).unwrap();
        assert_eq!((b.point.x, b.point.y), (4., 0.));
        for distance in [-1., f64::NAN, f64::INFINITY] {
            assert!(b.repel_radially(distance).is_err());
            assert_eq!((b.point.x, b.point.y), (4., 0.));
        }
    }
    #[test]
    fn range_contact_motion_and_mass() {
        let c = fixture();
        let mut b = c.spawn(0., 0);
        assert!(!c.in_range(b.point));
        assert!(!c.advance(&mut b, false, 2, 1).contact);
        assert!(c.in_range(b.point));
        assert_eq!(b.point.x, 8.);
        assert!(c.knockback(&mut b, false, 2, 1));
        assert_eq!(b.point.x, 10.);
        assert!(!c.knockback(&mut b, false, 3, 1));
        assert!(!c.knockback(&mut b, true, 9, 1));
        assert!(c.advance(&mut b, false, 12, 1).contact);
        assert_eq!(b.point.x, 1.);
    }
    #[test]
    fn chrono_crossing_and_timer() {
        let mut c = fixture();
        c.field = Field {
            cooldown: 10,
            duration: 10,
            radius: 8.,
            slow: 0.5,
        };
        let mut b = c.spawn(0., 0);
        let x = c.advance(&mut b, false, 4, 1);
        assert!(x.slowed);
        assert_eq!(b.point.x, 7.);
        assert_eq!(phase(9, 10, 3, false), None);
        assert_eq!(phase(10, 10, 3, false), Some(0));
        assert_eq!(phase(13, 10, 3, false), None);
        assert_eq!(phase(20, 10, 3, false), Some(1));
        assert_eq!(phase(15, 10, 15, true), Some(1));
    }
    #[test]
    fn source_bh_motion_is_not_enemy_base_speed_and_plus_inner_is_separate() {
        let mut c = fixture();
        c.hole = Hole {
            count: 1,
            cooldown: 10,
            duration: 4,
            center_radius: 6.,
            radius: 4.,
            pull_per_tick: 1.,
        };
        let center = Point { x: 6., y: 0. };
        let outer = Point { x: 9., y: 0. };
        let inner = Point { x: 7., y: 0. };
        assert_eq!(c.bh_travel(outer, center, 1.), 1.);
        c.source_bh_motion_units = 30.;
        assert_eq!(c.bh_travel(outer, center, 300.), f64::from(0.41_f32) * 30.);
        assert_eq!(c.bh_travel(inner, center, 300.), f64::from(0.41_f32) * 30.);
        c.source_bh_plus_active = true;
        assert_eq!(c.bh_travel(inner, center, 300.), 30.);
        assert_eq!(c.bh_travel(outer, center, 300.), f64::from(0.41_f32) * 30.);
        let frame = HoleFrame {
            centers: [center; 3],
            count: 1,
            radius2: 16.,
        };
        let mut body = c.spawn(0., 0);
        body.point = outer;
        let k = c.legacy_motion(false);
        c.advance_timed(&mut body, k, 1, false, &frame, &frame);
        assert!((body.point.x - (outer.x - c.bh_travel(outer, center, 1.))).abs() < 1e-12);
        c.source_bh_motion_units = 0.;
        assert!(c.validate().is_err());
    }
    #[test]
    fn black_hole_pull_release_boss_immunity() {
        let mut c = fixture();
        c.hole = Hole {
            count: 1,
            cooldown: 10,
            duration: 4,
            center_radius: 6.,
            radius: 3.,
            pull_per_tick: 1.,
        };
        let mut rng = crate::Rng(1 ^ 0x8dc82d437d2b51e9);
        let a = rng.unit() * TAU;
        let mut b = c.spawn(a, 10);
        b.point = Point::polar(8., a);
        let center = c.capture(b.point, false, 10, 1).unwrap();
        assert!(c.capture(b.point, true, 10, 1).is_none());
        assert!(!c.knockback(&mut b, false, 10, 1));
        let d = b.point.dist2(center);
        assert!(c.advance(&mut b, false, 11, 1).held);
        assert!(b.point.dist2(center) < d);
        assert!(!c.advance(&mut b, false, 14, 1).held);
    }
    #[test]
    fn orb_entry_latch_and_two_rings() {
        let mut c = fixture();
        c.rings = [
            Ring {
                count: 1,
                radius: 5.,
                radians_per_tick: 0.,
            },
            Ring {
                count: 1,
                radius: 5.,
                radians_per_tick: 0.,
            },
        ];
        c.orb_collision_radius = 0.2;
        let mut b = c.spawn(0., 0);
        b.point.x = 5.;
        assert_eq!(c.orb_hits(&mut b, 1), 2);
        assert_eq!(c.orb_hits(&mut b, 2), 0);
        b.point.x = 4.;
        assert_eq!(c.orb_hits(&mut b, 3), 0);
        b.point.x = 5.;
        assert_eq!(c.orb_hits(&mut b, 4), 2);
    }
    #[test]
    fn invalid_spatial_parameters() {
        let mut c = fixture();
        assert!(c.validate().is_ok());
        c.basic_mass = 0.;
        assert!(c.validate().is_err());
        c = fixture();
        c.field.slow = 1.;
        assert!(c.validate().is_err());
        c = fixture();
        c.rings[0] = Ring {
            count: 1,
            radius: 5.,
            radians_per_tick: 1.,
        };
        assert!(c.validate().is_err());
    }
    #[test]
    fn chrono_activation_inside_motion_interval() {
        let mut c = fixture();
        c.field = Field {
            cooldown: 4,
            duration: 2,
            radius: 10.,
            slow: 0.5,
        };
        let mut b = c.spawn(0., 0);
        assert!(c.advance(&mut b, false, 5, 1).slowed);
        assert_eq!(b.point.x, 5.5);
        assert!(c.advance(&mut b, false, 6, 1).slowed);
        assert_eq!(b.point.x, 5.);
        assert!(!c.advance(&mut b, false, 7, 1).slowed);
        assert_eq!(b.point.x, 4.);
    }
    #[test]
    fn ring_topology_reset_does_not_clear_other_ring_or_electrons() {
        let mut b = fixture().spawn(0., 0);
        b.orb_mask = 0x000f000f;
        b.electron_mask = 0xf;
        b.reset_orb_ring(0);
        assert_eq!(b.orb_mask, 0x000f0000);
        assert_eq!(b.electron_mask, 0xf);
    }

    #[test]
    fn slow_aura_composes_with_cf_across_two_range_boundaries() {
        let mut g = fixture();
        g.range = 5.;
        g.aura_slow = 0.5;
        g.field.radius = 8.;
        g.field.slow = 0.5;
        // 10->8 takes2s,8->5 takes6s,5->4 takes4s at base1unit/s.
        let (d, slowed) = g.aura_travel(10., 1., 12., true);
        assert_eq!(d, 6.);
        assert!(slowed);
        assert_eq!(g.aura_travel(10., 1., 7., false), (6., false));
        // Reversing the fields preserves the same piecewise product.
        g.range = 8.;
        g.field.radius = 5.;
        assert_eq!(g.aura_travel(10., 1., 12., true), (6., true));
    }

    fn c14_frame() -> crate::chrono_loop::Frame {
        crate::chrono_loop::Config {
            radial: 0.95,
            radians_per_tick: 0.00025,
        }
        .frame()
    }
    #[test]
    fn c14_chrono_radial_and_angular_factors_are_separate_and_cached() {
        let mut g = fixture();
        g.spawn_radius = 200.;
        g.range = 200.;
        g.field = Field {
            cooldown: 1,
            duration: 1,
            radius: 200.,
            slow: 0.75,
        };
        g.aura_slow = 0.31;
        let holes = g.hole_frame(None, 1);
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 10., y: 0. };
        let mut k = g.legacy_motion(false);
        k.speed = 1.;
        g.advance_timed_with_loop(&mut b, k, 1, true, &holes, &holes, Some(c14_frame()));
        let radius = 10. - 1. * 0.95 * 0.25 * 0.69;
        assert!((b.point.x - radius * 0.00025_f64.cos()).abs() < 1e-12);
        assert!((b.point.y - radius * 0.00025_f64.sin()).abs() < 1e-12);
        // A different ordinary slow and speed changes radius, not angle.
        g.field.slow = 0.2;
        g.aura_slow = 0.;
        k.speed = 2.;
        let mut faster = g.spawn(0., 0);
        faster.point = Point { x: 10., y: 0. };
        g.advance_timed_with_loop(&mut faster, k, 1, true, &holes, &holes, Some(c14_frame()));
        assert!((faster.point.y.atan2(faster.point.x) - 0.00025).abs() < 1e-12);
        // Reuse one matrix for 300 samples; no per-enemy/per-sample trigonometry.
        let frame = c14_frame();
        g.field.slow = 0.;
        k.speed = 0.001;
        let mut one_second = g.spawn(0., 0);
        one_second.point = Point { x: 100., y: 0. };
        for t in 1..=300 {
            g.advance_timed_with_loop(&mut one_second, k, t, true, &holes, &holes, Some(frame));
        }
        assert!((one_second.point.norm2().sqrt() - (100. - 0.001 * 0.95 * 300.)).abs() < 1e-9);
        assert!((one_second.point.y.atan2(one_second.point.x) - 0.075).abs() < 1e-12);
    }
    #[test]
    fn c14_chrono_outside_inactive_stopped_and_zero_speed_keep_legacy_motion() {
        let mut g = fixture();
        g.field = Field {
            cooldown: 1,
            duration: 1,
            radius: 8.,
            slow: 0.5,
        };
        let holes = g.hole_frame(None, 1);
        for (x, cf, speed) in [
            (9., true, 0.1),
            (7., false, 1.),
            (1., true, 1.),
            (7., true, 0.),
        ] {
            let mut k = g.legacy_motion(false);
            k.speed = speed;
            let mut legacy = g.spawn(0., 0);
            legacy.point = Point { x, y: 0. };
            let mut looped = legacy;
            let a = g.advance_timed(&mut legacy, k, 1, cf, &holes, &holes);
            let b =
                g.advance_timed_with_loop(&mut looped, k, 1, cf, &holes, &holes, Some(c14_frame()));
            assert_eq!(legacy.point, looped.point, "x={x},cf={cf},speed={speed}");
            assert_eq!((a.slowed, a.held, a.contact), (b.slowed, b.held, b.contact));
        }
    }
    #[test]
    fn c14_chrono_previous_bh_hold_suppresses_loop_and_new_capture_uses_rotated_point() {
        let mut g = fixture();
        g.field = Field {
            cooldown: 1,
            duration: 1,
            radius: 10.,
            slow: 0.,
        };
        g.hole.pull_per_tick = 1.;
        let held = HoleFrame {
            centers: [Point { x: 8., y: 0. }; 3],
            count: 1,
            radius2: 4.,
        };
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 9., y: 0. };
        let k = g.legacy_motion(false);
        let movement =
            g.advance_timed_with_loop(&mut b, k, 1, true, &held, &held, Some(c14_frame()));
        assert_eq!(b.point, Point { x: 8., y: 0. });
        assert!(movement.held);
        // A BH opened at this tick is sampled after the prior interval's rotation.
        let empty = g.hole_frame(None, 1);
        let target = Point::polar(8.05, 0.00025);
        let newly_opened = HoleFrame {
            centers: [target; 3],
            count: 1,
            radius2: 1e-16,
        };
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 9., y: 0. };
        let movement =
            g.advance_timed_with_loop(&mut b, k, 1, true, &empty, &newly_opened, Some(c14_frame()));
        assert!(b.point.dist2(target) < 1e-24);
        assert!(movement.held && movement.captured);
    }
    #[test]
    fn c14_chrono_boundary_is_sampled_and_original_cf_crossing_is_retained() {
        let mut g = fixture();
        g.field = Field {
            cooldown: 1,
            duration: 1,
            radius: 8.,
            slow: 0.5,
        };
        let holes = g.hole_frame(None, 1);
        let k = g.legacy_motion(false);
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 8.25, y: 0. };
        g.advance_timed_with_loop(&mut b, k, 1, true, &holes, &holes, Some(c14_frame()));
        assert_eq!(b.point, Point { x: 7.625, y: 0. }); // First interval starts outside: old CF crossing only.
        g.advance_timed_with_loop(&mut b, k, 2, true, &holes, &holes, Some(c14_frame()));
        assert!((b.point.norm2().sqrt() - 7.15).abs() < 1e-12);
        assert!((b.point.y.atan2(b.point.x) - 0.00025).abs() < 1e-12);
    }

    #[test]
    fn c14_chrono_zero_dt_and_radial_capture_do_not_rotate() {
        let mut g = fixture();
        g.field = Field {
            cooldown: 1,
            duration: 1,
            radius: 10.,
            slow: 0.,
        };
        let holes = g.hole_frame(None, 1);
        let k = g.legacy_motion(false);
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 9., y: 0. };
        g.advance_timed_with_loop(&mut b, k, 0, true, &holes, &holes, Some(c14_frame()));
        assert_eq!(b.point, Point { x: 9., y: 0. });
        g.advance_timed_with_loop(&mut b, k, 1, true, &holes, &holes, Some(c14_frame()));
        let once = b.point;
        g.advance_timed_with_loop(&mut b, k, 1, true, &holes, &holes, Some(c14_frame()));
        assert_eq!(b.point, once);
        let mut b = g.spawn(0., 0);
        b.point = Point { x: 9., y: 0. };
        let current = HoleFrame {
            centers: [Point { x: 8.05, y: 0. }; 3],
            count: 1,
            radius2: 1e-16,
        };
        let m = g.advance_timed_with_loop(&mut b, k, 1, true, &holes, &current, Some(c14_frame()));
        assert_eq!(b.point, Point { x: 8.05, y: 0. });
        assert!(m.held && m.captured);
    }

    #[test]
    fn c16_sentry_due_matches_untouched_target_algorithm_for_both_rings() {
        for counts in [[0, 0], [1, 0], [0, 1], [1, 1], [16, 0], [0, 16], [16, 16]] {
            for periods in [[17, 1], [17, 52], [2, 3]] {
                let mut g = fixture();
                for (ring, count) in g.rings.iter_mut().zip(counts) {
                    ring.count = count;
                }
                let e = OrbExtensions {
                    sentry_nearest: false,
                    enemy_radius_scale: 0.,
                    sentry_flight: None,
                    electron_ellipse: None,
                    sentry_minis: 1,
                    sentry_range: 1e6,
                    sentry_period: periods,
                    nmp_fraction: 0.,
                    electron_rings: [Ring::default(); 4],
                    electron_radius: 0.,
                };
                g.orb_extensions = Some(e);
                for t in [0, 1, 2, 3, 16, 17, 34, 51, 52, 104, 884] {
                    let frame = g.orb_frame(t);
                    let targets = [(41, Point::default(), 0)];
                    let original = frame.sentry_targets(t, e, &targets);
                    assert_eq!(
                        frame.sentry_due(t, e),
                        !original.is_empty(),
                        "counts={counts:?}, periods={periods:?}, tick={t}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod electron_ellipse_tests {
    use super::*;
    #[test]
    fn four_pairs_have_rotated_offsets_and_opposite_phases() {
        let e = ElectronEllipse {
            pairs: 4,
            major: 3.,
            minor: 2.,
            offset: 1.,
            radians_per_tick: -TAU / 100.,
        };
        let f = e.frame(0, 0.2);
        assert_eq!(f.active, 255);
        for (i, (x, y)) in [
            (4., 0.),
            (-2., 0.),
            (0., 4.),
            (0., -2.),
            (-4., 0.),
            (2., 0.),
            (0., -4.),
            (0., 2.),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(f.points[i], Point { x, y });
        }
        let q = e.frame(25, 0.2);
        assert!((q.points[0].x - 1.).abs() < 1e-12);
        assert!((q.points[0].y + 2.).abs() < 1e-12);
        let r = e.frame(100, 0.2);
        assert!(r.points[0].dist2(f.points[0]) < 1e-20);
    }
    #[test]
    fn pairs_and_damage_fractions() {
        for pairs in 1..=4 {
            let e = ElectronEllipse {
                pairs,
                major: 3.,
                minor: 2.,
                offset: 1.,
                radians_per_tick: 0.,
            };
            assert!(e.validate(1));
            assert_eq!(e.frame(0, 1.).active.count_ones(), (2 * pairs) as u32);
        }
        assert_eq!(electron_fraction_v30(false), 0.15000000596046448);
        assert_eq!(electron_fraction_v30(true), 0.03750000149011612);
    }
    #[test]
    fn unique_enemy_counter_survives_repeat_contacts() {
        let mut b = fixture().spawn(0., 0);
        assert!(b.mark_electron_seen());
        assert!(!b.mark_electron_seen());
        b.reset_orb_ring(0);
        assert!(!b.mark_electron_seen());
        let mut next = fixture().spawn(0., 0);
        assert!(next.mark_electron_seen());
    }
}

#[cfg(test)]
mod c18_tests {
    use super::*;
    #[test]
    fn nearest_mode_changes_only_rank_order() {
        let mut g = fixture();
        g.rings[0] = Ring {
            count: 1,
            radius: 5.,
            radians_per_tick: 0.,
        };
        let frame = g.orb_frame(0);
        let mut ext = OrbExtensions {
            sentry_minis: 1,
            sentry_nearest: false,
            enemy_radius_scale: 0.,
            sentry_flight: None,
            sentry_range: 6.,
            sentry_period: [1, 1],
            nmp_fraction: 0.,
            electron_rings: [Ring::default(); 4],
            electron_ellipse: None,
            electron_radius: 0.,
        };
        let targets = [
            (1, Point { x: 6., y: 0. }, 1),
            (2, Point { x: 10., y: 0. }, 0),
        ];
        assert_eq!(
            frame.sentry_targets(0, ext, &targets),
            BTreeMap::from([(2, 1)])
        );
        ext.sentry_nearest = true;
        assert_eq!(
            frame.sentry_targets(0, ext, &targets),
            BTreeMap::from([(1, 1)])
        );
    }
    #[test]
    fn enemy_circle_expands_contact_and_latches() {
        let mut b = fixture().spawn(0., 0);
        b.point = Point { x: 1.5, y: 0. };
        let mut f = OrbFrame {
            points: [Point::default(); 32],
            active: 1,
            radius2: 1.,
        };
        assert_eq!(f.electron_hits(&mut b, 0.), 0);
        assert_eq!(f.electron_hits(&mut b, 0.6), 1);
        assert_eq!(f.electron_hits(&mut b, 0.6), 0);
        f.points[0].x = 5.;
        assert_eq!(f.electron_hits(&mut b, 0.6), 0);
        f.points[0].x = 0.;
        assert_eq!(f.electron_hits(&mut b, 0.6), 1);
    }
    #[test]
    fn flight_delays_hit_and_drops_dead_target() {
        let f = OrbFrame {
            points: [Point::default(); 32],
            active: 1,
            radius2: 0.,
        };
        let ext = OrbExtensions {
            sentry_minis: 1,
            sentry_nearest: true,
            enemy_radius_scale: 10.,
            sentry_flight: Some(SentryFlightConfig {
                frame_ticks: 1,
                physics_ticks: 1,
                ticks_per_second: 10,
            }),
            sentry_range: 8.,
            sentry_period: [10, 10],
            nmp_fraction: 0.,
            electron_rings: [Ring::default(); 4],
            electron_ellipse: None,
            electron_radius: 0.,
        };
        let target = [OrbCandidate {
            id: 1,
            point: Point { x: 3., y: 0. },
            radius: 0.1,
        }];
        let mut s = SentryFlight::default();
        assert!(s.advance(0, &f, ext, 80., &target).is_empty());
        assert_eq!(s.metrics.launched, 1);
        assert!(s.advance(1, &f, ext, 80., &target).is_empty());
        assert!(s.advance(2, &f, ext, 80., &target).is_empty());
        assert_eq!(
            s.advance(3, &f, ext, 80., &target),
            BTreeMap::from([(1, 1)])
        );
        assert_eq!(s.metrics.contacts, 1);
        s.advance(10, &f, ext, 80., &target);
        assert!(s.advance(11, &f, ext, 80., &[]).is_empty());
        assert_eq!(s.metrics.lost_target, 1);
    }
    #[test]
    fn source_sentry_separates_launch_and_physics_even_on_same_tick() {
        let f = OrbFrame {
            points: [Point::default(); 32],
            active: 1,
            radius2: 0.,
        };
        let ext = OrbExtensions {
            sentry_minis: 1,
            sentry_nearest: true,
            enemy_radius_scale: 10.,
            sentry_flight: Some(SentryFlightConfig {
                frame_ticks: 5,
                physics_ticks: 1,
                ticks_per_second: 10,
            }),
            sentry_range: 8.,
            sentry_period: [1, 1],
            nmp_fraction: 0.,
            electron_rings: [Ring::default(); 4],
            electron_ellipse: None,
            electron_radius: 0.,
        };
        let a = [OrbCandidate {
            id: 1,
            point: Point { x: 1., y: 0. },
            radius: 0.1,
        }];
        let mut s = SentryFlight::default();
        assert!(s
            .advance_phased(0, &f, ext, 80., &a, true, false)
            .is_empty());
        assert_eq!(s.metrics.launched, 0);
        assert!(s
            .advance_phased(0, &f, ext, 80., &a, false, true)
            .is_empty());
        assert_eq!(s.metrics.launched, 1);
        assert_eq!(
            s.advance_phased(1, &f, ext, 80., &a, true, false),
            BTreeMap::from([(1, 1)])
        );
        assert_eq!(s.metrics.launched, 1);
    }
    #[test]
    fn flight_uses_physics_clock_between_render_frames() {
        let f = OrbFrame {
            points: [Point::default(); 32],
            active: 1,
            radius2: 0.,
        };
        let ext = OrbExtensions {
            sentry_minis: 1,
            sentry_nearest: true,
            enemy_radius_scale: 10.,
            sentry_flight: Some(SentryFlightConfig {
                frame_ticks: 5,
                physics_ticks: 1,
                ticks_per_second: 10,
            }),
            sentry_range: 8.,
            sentry_period: [10, 10],
            nmp_fraction: 0.,
            electron_rings: [Ring::default(); 4],
            electron_ellipse: None,
            electron_radius: 0.,
        };
        let target = [OrbCandidate {
            id: 1,
            point: Point { x: 3., y: 0. },
            radius: 0.1,
        }];
        let mut s = SentryFlight::default();
        assert!(s.advance(0, &f, ext, 80., &target).is_empty());
        assert_eq!(s.metrics.launched, 1);
        assert!(s.advance(1, &f, ext, 80., &target).is_empty());
        assert!(s.advance(2, &f, ext, 80., &target).is_empty());
        assert_eq!(
            s.advance(3, &f, ext, 80., &target),
            BTreeMap::from([(1, 1)])
        );
        assert_eq!(s.metrics.contacts, 1);
        assert_eq!(s.metrics.launched, 1);
        assert!(s.advance(5, &f, ext, 80., &target).is_empty());
        assert_eq!(s.metrics.launched, 1);
        s.advance(10, &f, ext, 80., &target);
        assert!(s.advance(11, &f, ext, 80., &[]).is_empty());
        assert_eq!(s.metrics.lost_target, 1);
    }
}

#[cfg(test)]
mod source_motion_tests {
    use super::*;
    #[test]
    fn cloud_samples_and_bounds() {
        let c = SpawnCloud {
            parent_scale: 18.902400970458984,
            units_per_world: 35.32325821451197,
        };
        let mut g = fixture();
        g.spawn_radius = 370.;
        g.spawn_cloud = Some(c);
        assert!(c.validate(g));
        let mut r = crate::Rng(813100);
        for _ in 0..1000 {
            let p = g.spawn_sampled(&mut r, 0).point;
            assert!((304.9..=369.).contains(&p.norm2().sqrt()));
        }
        g.spawn_radius = 300.;
        assert!(!c.validate(g));
    }
    #[test]
    fn disabled_spawn_rng_is_identical() {
        let g = fixture();
        let (mut a, mut b) = (crate::Rng(123), crate::Rng(123));
        for t in 0..100 {
            assert_eq!(
                g.spawn_sampled(&mut a, t).point,
                g.spawn(b.unit() * TAU, t).point
            );
        }
        assert_eq!(a.0, b.0);
    }
}

#[test]
fn source_1330_early_open_geometry_matches_nominal_public_display() {
    // Narrow controlled component: ordinary T5 W1, range30m, explicit
    // workshop/labs/module range zero, no active motion modifiers, display5x.
    // MyTower build699bde8 Range Visualizer reports nominal spawn82m and
    // Basic/Fast open speeds29.9/62.9m per real second. Not a game trace.
    let g = source_1330_ordinary_range_geometry(0, 0, 0, 0.0).unwrap();
    assert_eq!(g.max_distance, 3.0);
    assert_eq!(g.chrono_distance, 3.0);
    assert_eq!(g.spawn_parent_scale, 9.0);
    assert_eq!(g.tower_world_edge.to_bits(), 1.6430699825286865_f32.to_bits());
    // A declared display-equivalent ratio at this specific source edge.
    let units = 30.0 / f64::from(g.tower_world_edge);
    let nominal = 0.5 * f64::from(g.spawn_parent_scale) * units;
    assert_eq!(nominal.round(), 82.0);
    let cloud = SpawnCloud { parent_scale: f64::from(g.spawn_parent_scale), units_per_world: units };
    let radii = (0..21).map(|i| cloud.point(i, 0, 0).norm2().sqrt()).collect::<Vec<_>>();
    assert!(radii.iter().all(|r| (81.5..83.7).contains(r)));
    // Actual source base Basic1/Fast2.1, Fast wave<100 extra1, lab114 and
    // vault3120 zero, both *0.41f, logical W1 multiplier1.0f.
    let real_speed = crate::firing::source_game_speed(5.0);
    assert_eq!(real_speed, 4.0);
    let basic = f64::from(1.0_f32 * 0.41_f32) * units * f64::from(real_speed);
    let fast = f64::from(2.1_f32 * 0.41_f32) * units * f64::from(real_speed);
    assert_eq!((basic * 10.0).round() / 10.0, 29.9);
    assert_eq!((fast * 10.0).round() / 10.0, 62.9);
    // Distinct real source cloud, not an old simulator constant ring.
    let mut extrema = [f64::INFINITY, f64::NEG_INFINITY];
    for i in 0..21 { for x in -60..60 { for y in -60..60 {
        let r = cloud.point(i, x, y).norm2().sqrt();
        extrema[0] = extrema[0].min(r); extrema[1] = extrema[1].max(r);
    }}}
    assert!(extrema[0] < nominal && extrema[1] > nominal);
    println!("early nominal radius {nominal:.6}m, exact jitter-radius extrema {extrema:?}, Basic {basic:.6}m/s, Fast {fast:.6}m/s");
}

#[test]
fn source_1330_w260_ordinary_spawn_geometry_keeps_real_edge_and_cloud() {
    let s = source_1330_ordinary_range_geometry(79, 39, 20, 0.0).unwrap();
    assert_eq!(s.max_distance, 11.75301456451416_f32);
    assert_eq!(s.chrono_distance, 17.753013610839844_f32);
    assert_eq!(s.spawn_parent_scale, 18.90241241455078_f32);
    assert_eq!(s.tower_world_edge, 3.3272719383239746_f32);
    let cloud = SpawnCloud {
        parent_scale: f64::from(s.spawn_parent_scale),
        units_per_world: 1.0,
    };
    assert_eq!(cloud.point(0, 0, -60).y, f64::from(-9.994499206542969_f32));
    // Source world units only. Ring radius uses the earlier qualified
    // diagnostic's exposed assumptions; neither motion nor damage is fitted.
    let ring = 370.0 / 35.32325821451197;
    let edge = f64::from(s.tower_world_edge);
    let mut n = 0_u32;
    let mut sum = 0.0_f64;
    let mut extrema = [f64::INFINITY, f64::NEG_INFINITY];
    let mut fires_by_6_5s = 0_u32;
    for i in 0..21 {
        for x in -60..60 {
            for y in -60..60 {
                let radius = cloud.point(i, x, y).norm2().sqrt();
                extrema[0] = extrema[0].min(radius);
                extrema[1] = extrema[1].max(radius);
                // Identical controlled inward speed 1 world unit/game second.
                let time = (radius - edge).max(0.0);
                n += 1;
                sum += time;
                fires_by_6_5s += u32::from(time <= 6.5);
            }
        }
    }
    assert_eq!(n, 302400);
    let ring_time = ring - edge;
    let mean = sum / f64::from(n);
    assert!(ring_time > 6.5 && mean < 6.5);
    assert!(fires_by_6_5s > 0 && fires_by_6_5s < n);
    println!("controlled source/ring boundary: cloud radius {:?}, mean entry {:.6}s, ring {:.6}s, cloud entered by 6.5s {}/{}; same scripted speed",extrema,mean,ring_time,fires_by_6_5s,n);
}

// Enemy.ApplyProjectileDamage VA22252dd..532e. Only for an already
// authenticated source callback and pre-roll type/heat gate; not movement.
#[allow(dead_code)] // No real native contact producer at this boundary yet.
pub(crate) fn projectile_knockback_attempt1330(
    hp_after_hit: f64,
    native_pre_roll_gate: bool,
    chance_pct: f32,
    marked_for_death: bool,
    already_knocked_back: bool,
    roll_int_0_99: impl FnOnce() -> i32,
) -> Option<bool> {
    if !hp_after_hit.is_finite() || !chance_pct.is_finite() {
        return None;
    }
    if !native_pre_roll_gate || hp_after_hit <= 0. {
        return Some(false);
    }
    let roll = roll_int_0_99();
    if !(0..100).contains(&roll) {
        return None;
    }
    Some((roll as f32) < chance_pct && !marked_for_death && !already_knocked_back)
}

#[cfg(test)]
mod native_knockback_roll_tests {
    use super::projectile_knockback_attempt1330 as attempt;

    #[test]
    fn installed_integer_roll_and_post_rng_guards_are_distinct() {
        assert_eq!(attempt(1., true, 80.25, false, false, || 80), Some(true));
        assert_eq!(attempt(1., true, 80., false, false, || 80), Some(false));
        assert_eq!(attempt(1., true, 80.25, false, false, || 81), Some(false));
        let count = (0..100)
            .filter(|&r| attempt(1., true, 80.25, false, false, || r) == Some(true))
            .count();
        assert_eq!(count, 81);
        assert_eq!(
            attempt(0., true, 80.25, false, false, || panic!("dead: no draw")),
            Some(false)
        );
        assert_eq!(
            attempt(1., false, 80.25, false, false, || panic!(
                "ineligible: no draw"
            )),
            Some(false)
        );
        let mut calls = 0;
        assert_eq!(
            attempt(1., true, 80.25, true, false, || {
                calls += 1;
                0
            }),
            Some(false)
        );
        assert_eq!(
            attempt(1., true, 80.25, false, true, || {
                calls += 1;
                0
            }),
            Some(false)
        );
        assert_eq!(calls, 2);
        assert_eq!(attempt(1., true, 80.25, false, false, || 100), None);
    }
}

// TotalLightshotDamage VA2229231..92b9: positive aggregate lane count,
// one integer attempt per remaining lane until first success. Target veto
// comes after that loop. This is not the physical projectile entry gate.
#[allow(dead_code)]
pub(crate) fn lightshot_knockback_attempt1330(
    native_pre_roll_gate: bool,
    remaining_hits: f32,
    chance_pct: f32,
    marked_for_death: bool,
    already_knocked_back: bool,
    mut roll_int_0_99: impl FnMut() -> i32,
) -> Option<bool> {
    // Bound the diagnostic; do not reinterpret impossible/nonfinite counts.
    if !remaining_hits.is_finite() || !chance_pct.is_finite() || remaining_hits > 1_000_000. {
        return None;
    }
    if !native_pre_roll_gate || remaining_hits <= 0. {
        return Some(false);
    }
    let mut remaining = remaining_hits;
    while remaining > 0. {
        let roll = roll_int_0_99();
        if !(0..100).contains(&roll) {
            return None;
        }
        if (roll as f32) < chance_pct {
            return Some(!marked_for_death && !already_knocked_back);
        }
        remaining -= 1.;
    }
    Some(false)
}

#[cfg(test)]
#[test]
fn lightshot_source_integer_retries_stop_at_first_success_even_if_vetoed() {
    let mut n = 0;
    let mut draws = [81, 80, 7].into_iter();
    let p = lightshot_knockback_attempt1330(true, 3., 80.9000015258789, true, false, || {
        n += 1;
        draws.next().unwrap()
    });
    assert_eq!((p, n), (Some(false), 2));
    assert_eq!(draws.next(), Some(7));
    let mut draws = [81, 80].into_iter();
    assert_eq!(
        lightshot_knockback_attempt1330(true, 1.5, 80.9000015258789, false, false, || draws
            .next()
            .unwrap()),
        Some(true)
    );
    assert_eq!(
        lightshot_knockback_attempt1330(false, 3., 80.9, false, false, || panic!(
            "no eligible contact"
        )),
        Some(false)
    );
}

// Installed v1330 ordinary EnemyUpdate speed subtotal, IF the authorized
// after-source contact/callback state is known. Not a clock/geometry model.
#[derive(Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct OrdinaryCcFrame1330 {
    pub speed: f32,        // already 0.41-scaled from native source speed input
    pub cf_reduction: f64, // zero only if active+range check failed
    pub fleet_kind: bool,  // exact enums 10..=12
    pub magic_orb_debuff: f32,
    pub thunder_halo: bool,
    pub linger_until: f64,
    pub now: f64,
    pub effective_linger_reduction: f32, // after native type and heat multipliers
    pub slow_aura_reduction: f32,        // zero only if selected+range check failed
}

#[allow(dead_code)]
pub(crate) fn ordinary_cc_speed_subtotal1330(i: OrdinaryCcFrame1330) -> Option<f32> {
    if !i.speed.is_finite()
        || i.speed < 0.
        || ![i.linger_until, i.now].iter().all(|x| x.is_finite())
        || !(0. ..=1.).contains(&i.cf_reduction)
        || ![
            i.magic_orb_debuff,
            i.effective_linger_reduction,
            i.slow_aura_reduction,
        ]
        .iter()
        .all(|x| (0. ..=1.).contains(x))
    {
        return None;
    }
    let slow = if i.fleet_kind {
        i.cf_reduction * 0.5
    } else {
        i.cf_reduction
    };
    let mut speed = i.speed * ((1. - slow) as f32);
    speed *= 1. - i.magic_orb_debuff;
    if i.thunder_halo {
        speed *= 0.5;
    } else if i.linger_until > i.now {
        speed = (speed * (1. - i.effective_linger_reduction)).max(0.);
    }
    Some(speed * (1. - i.slow_aura_reduction))
}

#[cfg(test)]
#[test]
fn ordinary_cc1330_halo_excludes_linger_and_expiration_is_strict() {
    let f = OrdinaryCcFrame1330 {
        speed: 1.,
        cf_reduction: 0.75,
        fleet_kind: false,
        magic_orb_debuff: 0.2,
        thunder_halo: true,
        linger_until: 10.,
        now: 9.,
        effective_linger_reduction: 0.25,
        slow_aura_reduction: f32::from_bits(0x3e9eb852),
    };
    let check = |v: OrdinaryCcFrame1330, expected: f32| {
        assert_eq!(
            ordinary_cc_speed_subtotal1330(v).unwrap().to_bits(),
            expected.to_bits()
        )
    };
    check(f, 0.069f32);
    check(
        OrdinaryCcFrame1330 {
            thunder_halo: false,
            ..f
        },
        0.1035f32,
    );
    check(
        OrdinaryCcFrame1330 {
            thunder_halo: false,
            now: 10.,
            ..f
        },
        0.138f32,
    );
    check(
        OrdinaryCcFrame1330 {
            fleet_kind: true,
            ..f
        },
        0.1725f32,
    );
    assert_eq!(
        ordinary_cc_speed_subtotal1330(OrdinaryCcFrame1330 {
            cf_reduction: f64::NAN,
            ..f
        }),
        None
    );
}

#[cfg(test)]
#[test]
fn source_mature_motion_active_cc_public_display_witness() {
    // Exact synthetic W6500 calculator input, not an owner or run fixture.
    // Aura/CF eligibility is independently set by nominal start position:
    // outside at 82m; inside at 16m. Poison is explicit in both arms.
    let wave_mult=3.0f32*(1.0f32+6400.0f32*f32::from_bits(0x399d4952));
    let conversion=18.2585040923f64*4.;
    let base=[1.0f32,2.1f32*1.8560928f32];
    let cases=[
        (false,false,false,[262.3,1022.4],[262.3,1022.4]),
        (true,false,false,[262.3,1022.4],[181.0,705.5]),
        (false,true,false,[262.3,1022.4],[65.6,255.6]),
        (false,false,true,[196.7,766.8],[196.7,766.8]),
        (true,true,false,[262.3,1022.4],[45.2,176.4]),
        (true,true,true,[196.7,766.8],[33.9,132.3]),
    ];
    for (aura,chrono,poison,outside,inside) in cases {
        for (in_range,expected) in [(false,outside),(true,inside)] {
            for (index,b) in base.iter().enumerate(){
                let source=ordinary_cc_speed_subtotal1330(OrdinaryCcFrame1330{
                    speed:*b*0.41f32,cf_reduction:if chrono&&in_range {0.75} else {0.},
                    fleet_kind:false,magic_orb_debuff:0.,thunder_halo:false,linger_until:0.,
                    now:0.,effective_linger_reduction:0.,
                    slow_aura_reduction:if aura&&in_range {f32::from_bits(0x3e9eb852)} else {0.}
                }).unwrap();
                let world=source*wave_mult*if poison {0.75f32}else{1.};
                let shown=(f64::from(world)*conversion*10.).round()/10.;
                assert_eq!(shown,expected[index], "aura={aura} cf={chrono} poison={poison} in_range={in_range} kind={index}");
            }
        }
    }
}

#[cfg(test)]
#[test]
fn mature_dynamic_public_crossing_distances_and_signed_pairs() {
    // Synthetic nominal range visualizer geometry, NOT real collider replay.
    // Exact source-derived range30 conversion and nominal spawn radius; CF
    // nominal radius from declared source distance and old display (27.4m).
    let geometry=source_1330_ordinary_range_geometry(0,0,0,0.).unwrap();
    let units=30./f64::from(geometry.tower_world_edge);
    let start=0.5*f64::from(geometry.spawn_parent_scale)*units;
    let cf_radius=0.5*f64::from(geometry.chrono_distance)*units;
    assert_eq!(start.round(),82.);
    assert_eq!((cf_radius*10.).round()/10.,27.4);
    let wm=3.0f32*(1.0f32+6400.0f32*f32::from_bits(0x399d4952));
    let v=[1.0f32,2.1f32*1.8560928f32].map(|x|f64::from(x*0.41f32*wm)*units*4.);
    let mut baseline=std::collections::BTreeMap::new();
    let mut observed=0;
    let mut decisive=0;
    let mut inconclusive=0;
    let mut reversal=0;
    let mut delta_errors=Vec::new();
    let mut g=fixture();
    g.range=30.;
    g.field.radius=cf_radius;
    for line in include_str!("../fixtures/mature-motion-display-differential.tsv").lines().skip(1) {
        let r=line.split('\t').collect::<Vec<_>>();
        assert_eq!(r.len(),4);
        let t=r[1].parse::<f64>().unwrap();
        let tkey=(t*100.).round() as u64;
        let old=[r[2].parse::<f64>().unwrap(),r[3].parse::<f64>().unwrap()];
        let aura=matches!(r[0],"a"|"ac");
        let cf=matches!(r[0],"c"|"ac");
        assert!(matches!(r[0],"none"|"a"|"c"|"ac"));
        g.aura_slow=if aura {0.31}else{0.};
        g.field.slow=if cf {0.75}else{0.};
        let native=v.map(|speed|g.aura_travel(start,speed,t,cf).0);
        for i in 0..2 {
            assert!((old[i]-native[i]).abs()<=0.5, "arm={} time={t} lane={i} old={} native={}",r[0],old[i],native[i]);
            observed+=1;
        }
        if r[0]=="none" {
            baseline.insert(tkey,(old,native));
        } else {
            let (oa,na)=baseline[&tkey];
            for i in 0..2 {
                let od=old[i]-oa[i];
                let nd=native[i]-na[i];
                delta_errors.push(nd-od);
                // Each old public integer display contributes ±.5m.
                if od.abs()<=1. {inconclusive+=1;}
                else {
                    decisive+=1;
                    if od.is_sign_positive()!=nd.is_sign_positive() {reversal+=1;}
                }
            }
        }
    }
    let max=delta_errors.iter().fold(0.0f64,|a,b|a.max(b.abs()));
    let signed_mean=delta_errors.iter().sum::<f64>()/delta_errors.len() as f64;
    println!("public dynamic observations={observed} deltas={} decisive={decisive} inconclusive={inconclusive} reversals={reversal} max_delta_error_m={max:.9} mean_signed_error_m={signed_mean:.9}",delta_errors.len());
    assert_eq!((observed,delta_errors.len(),decisive,inconclusive,reversal),(72,54,15,39,0));
    assert!(max<=1.);
}
