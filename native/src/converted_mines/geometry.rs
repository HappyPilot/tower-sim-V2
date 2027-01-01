//! Read-only extracted geometry for module mines in Unity scene level1 build1330.
use super::{ELF, META};

pub(crate) const LEVEL1: &str = "dd27f82eefcfbde893e298c474163b006a3c3a19c06529a220345c3914174ce1";

/// Radii and rotator increment at explicitly supplied simulation state. No
/// docking, spacing, contact scheduling or DOTween replay is implied.
pub(crate) fn sample(
    elf: &str,
    metadata: &str,
    scene: &str,
    module_scale: f32,
    first_aoe_bonus: f32,
    second_aoe_bonus: f32,
    rotation_factor: f32,
    secondary_rotation_factor: f32,
    fixed_delta: f32,
) -> Option<[f32; 3]> {
    if (elf, metadata, scene) != (ELF, META, LEVEL1)
        || !module_scale.is_finite()
        || module_scale <= 0.0
        || [first_aoe_bonus, second_aoe_bonus]
            .iter()
            .any(|x| !x.is_finite() || *x < -1.0)
        || [rotation_factor, secondary_rotation_factor, fixed_delta]
            .iter()
            .any(|x| !x.is_finite() || *x < 0.0)
    {
        return None;
    }
    let trigger = f32::from_bits(0x3f1c28f6) * module_scale;
    let aoe =
        f32::from_bits(0x3f666666) * ((1.0_f32 + first_aoe_bonus) * (1.0_f32 + second_aoe_bonus));
    let rotation =
        fixed_delta * ((f32::from_bits(0x3e3851ec) * rotation_factor) * secondary_rotation_factor);
    [trigger, aoe, rotation]
        .iter()
        .all(|x| x.is_finite())
        .then_some([trigger, aoe, rotation])
}

#[test]
fn source_verified_unity_prefab_channels_and_rotation_are_separate() {
    let scale = f32::from_bits(0x3e999999);
    let [trigger, aoe, angle] =
        sample(ELF, META, LEVEL1, scale, 0.25, 0.2, 2.0, 0.5, 0.02).unwrap();
    assert!((trigger - 0.183).abs() < 1e-6);
    assert!((aoe - 1.35).abs() < 1e-6);
    assert!((angle - 0.0036).abs() < 1e-7);
    assert!(sample(
        ELF,
        META,
        "different scene",
        scale,
        0.0,
        0.0,
        1.0,
        1.0,
        0.02
    )
    .is_none());
}

/// Module mine movement after the rotator's Z turn. The assigned direction
/// comes from Unity's Vector3/Quaternion calculation and has not been replayed.
pub(crate) fn dock_and_space(
    mut p: [f32; 3],
    center: [f32; 3],
    slot_direction: [f32; 3],
    dt: f32,
) -> Option<[f32; 3]> {
    const R: f32 = 1.8;
    const SPEED: f32 = 0.1;
    const CAP: f32 = 0.002;
    if !dt.is_finite()
        || dt < 0.0
        || p.iter()
            .chain(&center)
            .chain(&slot_direction)
            .any(|x| !x.is_finite())
        || !(0.999..=1.001).contains(&squared(slot_direction))
    {
        return None;
    }
    let offset = std::array::from_fn(|i| p[i] - center[i]);
    let dist2 = squared(offset);
    if !dist2.is_finite() {
        return None;
    }
    if dist2 > R * R {
        let dist = dist2.sqrt();
        let step = (((dist - R) * SPEED).min(CAP)) * dt;
        for i in 0..3 {
            p[i] -= (offset[i] / dist) * step;
        }
    }
    let spacing = (dt * SPEED).min(CAP).clamp(0.0, 1.0);
    let moved =
        std::array::from_fn(|i| p[i] + (center[i] + R * slot_direction[i] - p[i]) * spacing);
    moved.iter().all(|x| x.is_finite()).then_some(moved)
}

fn squared(x: [f32; 3]) -> f32 {
    (x[0] * x[0] + x[1] * x[1]) + x[2] * x[2]
}

/// Equal spacing uses active *module* mines in native pool order. The
/// coefficient and fmodf order follow FixedUpdate, VAs 1e47de0 and 1e48012.
pub(crate) fn slot_angle(z_deg: f32, index: u8, active_module_count: u8) -> Option<f32> {
    if !z_deg.is_finite()
        || !(0.0..=360.0).contains(&z_deg)
        || active_module_count > 50
        || index >= active_module_count
    {
        return None;
    }
    Some((f32::from(index) * (360.0_f32 / f32::from(active_module_count)) + z_deg) % 360.0_f32)
}

/// Geometry event phase transitions from DoExplode's coroutine. No Unity
/// frame-time or transform callback schedule is inferred.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MinePhase {
    Armed,
    TriggeredWaitFrame,
    BurstWaitFixedUpdate,
    BurstOff,
}
impl MinePhase {
    pub(crate) fn colliders(self) -> (bool, bool) {
        (self == Self::Armed, self == Self::BurstWaitFixedUpdate)
    }
    pub(crate) fn next(self) -> Option<Self> {
        match self {
            Self::Armed => Some(Self::TriggeredWaitFrame),
            Self::TriggeredWaitFrame => Some(Self::BurstWaitFixedUpdate),
            Self::BurstWaitFixedUpdate => Some(Self::BurstOff),
            Self::BurstOff => None,
        }
    }
}

#[test]
fn source_mine_fixed_update_docks_before_lerp_and_caps_per_step() {
    let p = dock_and_space([2.0, 0.0, 0.0], [0.0; 3], [0.0, 1.0, 0.0], 0.02).unwrap();
    let expected_x = 1.99996_f32 + (0.0 - 1.99996_f32) * 0.002_f32;
    assert!((p[0] - expected_x).abs() < 1e-7);
    assert!((p[1] - 0.0036).abs() < 1e-7);
    assert_eq!(slot_angle(350.0, 1, 3), Some(110.0));
    assert_eq!(slot_angle(350.0, 3, 3), None);
    let inside = dock_and_space([1.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0], 0.02).unwrap();
    assert_eq!(inside[0], 1.0_f32 + (1.8_f32 - 1.0_f32) * 0.002_f32);
}

#[test]
fn source_mine_does_not_overlap_module_trigger_and_burst() {
    let armed = MinePhase::Armed;
    let yielded = armed.next().unwrap();
    let burst = yielded.next().unwrap();
    let off = burst.next().unwrap();
    assert_eq!(
        [
            armed.colliders(),
            yielded.colliders(),
            burst.colliders(),
            off.colliders()
        ],
        [(true, false), (false, false), (false, true), (false, false)]
    );
    assert_eq!(off.next(), None);
}

/// FixedUpdate 1e47b0c..1e47c49: slot 68 current benefit is used when
/// researched; level zero instead uses the next-level value without damping.
pub(crate) fn rotation_factors(
    level: u32,
    current: f32,
    next: f32,
    space_displacer_resolved: bool,
) -> Option<(f32, f32)> {
    if [current, next].iter().any(|x| !x.is_finite() || *x < 0.0) {
        return None;
    }
    let damping = if level == 0 {
        1.0
    } else if current < 5.0 {
        f32::from_bits(0x3f7851ec)
    } else if current < 8.0 {
        f32::from_bits(0x3f733333)
    } else if current < 12.0 {
        f32::from_bits(0x3f6e147b)
    } else if current < 14.0 {
        f32::from_bits(0x3f68f5c3)
    } else if current < 17.0 {
        f32::from_bits(0x3f6147ae)
    } else {
        1.0
    };
    // The call uses the resolver boolean, not the out double probability.
    space_displacer_resolved.then_some((if level == 0 { next } else { current }, damping))
}

#[test]
fn native_rotation_damping_uses_rend_lab_value_not_conversion_probability() {
    assert_eq!(rotation_factors(13, 10.4, 11.2, true), Some((10.4, 0.93)));
    assert_eq!(rotation_factors(1, 5.0, 1.0, true), Some((5.0, 0.95)));
    assert_eq!(rotation_factors(1, 17.0, 1.0, true), Some((17.0, 1.0)));
    assert_eq!(rotation_factors(0, 0.0, 0.8, true), Some((0.8, 1.0)));
    assert_eq!(rotation_factors(13, 10.4, 11.2, false), None);
}
