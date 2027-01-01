//! Explicit farm-source arithmetic only. Base array is initialized by source;
//! game layer matrix and solver remain unknown. Raw currentTier is not a display index.
fn farm_mass_multiplier(wave: i32, raw_tier: i32) -> Result<f32, &'static str> {
    if wave < 1 || !(0..=24).contains(&raw_tier) {
        return Err("outside explicit source farm domain");
    }
    // Main.NewWave VA1e8b991-1e8b9c4.
    let base = if wave < 4000 {
        1.0
    } else {
        1.0 + (wave - 4000) as f32 * f32::from_bits(0x3a83126f)
    };
    // Raw currentTier +0x658, jump table VAa82ee4. No tournament or
    // challenge branch is admitted by this function.
    let (start, slope_bits) = match raw_tier {
        13 => (3000, 0x3a03126f),
        14 => (3000, 0x3a1d4952),
        15 => (3000, 0x3a378034),
        16 => (0, 0x3a51b717),
        17 => (0, 0x3a83126f),
        18 => (0, 0x3b03126f),
        19 => (0, 0x3b449ba6),
        20 => (0, 0x3b83126f),
        21 => (0, 0x3ba3d70a),
        22 => (0, 0x3bc49ba6),
        23 => (0, 0x3be56042),
        24 => (0, 0x3c03126f),
        _ => (0, 0),
    };
    let tier = if wave < start {
        1.0
    } else {
        1.0 + (wave - start) as f32 * f32::from_bits(slope_bits)
    };
    Ok(base * tier)
}

// Enemy.GetEnemyBaseMass VA2233ac2-2233b54. Caller must supply the
// exact authored typed mass and effective TankMass value; never default.
fn explicit_birth_mass(
    authored: f32, multiplier: f32, tank_lab: Option<f32>,
) -> Result<f32, &'static str> {
    if !authored.is_finite() || authored <= 0.0 || !multiplier.is_finite() || multiplier <= 0.0 {
        return Err("missing or invalid source mass");
    }
    let mut mass = authored * multiplier;
    if let Some(lab) = tank_lab {
        if !lab.is_finite() || !(0.0..1.0).contains(&lab) {
            return Err("missing or invalid effective tank mass reduction");
        }
        mass *= 1.0 - lab;
    }
    if !mass.is_finite() || mass <= 0.0 { return Err("invalid source mass product"); }
    Ok(mass)
}

#[test]
fn mass_boundary_and_cross_wave_invariance() {
    for wave in 1..=4000 {
        assert_eq!(farm_mass_multiplier(wave, 1), Ok(1.0));
        assert_eq!(farm_mass_multiplier(wave, 12), Ok(1.0));
    }
    for tier in 13..=15 {
        assert_eq!(farm_mass_multiplier(2999, tier), Ok(1.0));
        assert_eq!(farm_mass_multiplier(3000, tier), Ok(1.0));
        assert!(farm_mass_multiplier(3001, tier).unwrap() > 1.0);
    }
    for tier in 16..=24 {
        assert!(farm_mass_multiplier(1, tier).unwrap() > 1.0);
    }
    assert_eq!(farm_mass_multiplier(4001, 1).unwrap().to_bits(), 0x3f8020c5);
    assert!(farm_mass_multiplier(0,1).is_err());
    assert!(farm_mass_multiplier(1,25).is_err());
    assert!(explicit_birth_mass(f32::NAN,1.0,None).is_err());
    assert!(explicit_birth_mass(1.,1.,Some(1.)).is_err());
    assert_eq!(explicit_birth_mass(5.,2.,Some(0.25)),Ok(7.5));
}

#[test]
fn mass_source_fixture_rows() {
    // Independent exact SSE reference generated from the source jump table.
    // Raw authored bases below are synthetic test inputs, not game values.
    let mut rows = String::new();
    for tier in 0..=24 {
        for wave in [1,2999,3000,3001,3999,4000,4001,6000,20000] {
            let m=farm_mass_multiplier(wave,tier).unwrap();
            let tank=explicit_birth_mass(3.25,m,Some(0.1375)).unwrap();
            let basic=explicit_birth_mass(1.125,m,None).unwrap();
            rows.push_str(&format!("massfixture {tier} {wave} {:08x} {:08x} {:08x}\n",m.to_bits(),tank.to_bits(),basic.to_bits()));
        }
    }
    assert_eq!(rows, include_str!("source_enemy_mass1330.tsv"));
}

// Main.Initialize VA1e6214f-1e6222a, 13 explicit indexed writes.
// EnemyType enum 0..12; None=-1 is never admitted. Exact source bits.
const SOURCE_BASE_MASS: [u32; 13] = [
    0x3f866666, 0x3f866666, 0x40a33333, 0x41500000,
    0x3f866666, 0x40066666, 0x43480000, 0x43480000,
    0x42c80000, 0x43fa0000, 0x447a0000, 0x447a0000, 0x447a0000,
];
fn typed_farm_birth_mass(wave: i32, raw_tier: i32, raw_type: usize, tank_lab: Option<f32>) -> Result<f32, &'static str> {
    let base = *SOURCE_BASE_MASS.get(raw_type).ok_or("unknown source enemy type")?;
    if (raw_type == 2) != tank_lab.is_some() {
        return Err("effective TankMass must be explicit only for Tank");
    }
    explicit_birth_mass(f32::from_bits(base), farm_mass_multiplier(wave,raw_tier)?,tank_lab)
}
#[test]
fn initialized_source_array_and_effective_mass() {
    let observed: String = SOURCE_BASE_MASS.iter().enumerate().map(|(i,bits)|format!("{i} {bits:08x}\n")).collect();
    assert_eq!(observed,include_str!("source_enemy_base_mass1330.tsv"));
    assert!(typed_farm_birth_mass(1,1,2,None).is_err());
    assert!(typed_farm_birth_mass(1,1,0,Some(0.)).is_err());
    assert!(typed_farm_birth_mass(1,1,13,None).is_err());
    let mut rows=String::new();
    for tier in 0..=24 {
        for wave in [1,2999,3000,3001,3999,4000,4001,6000,20000] {
            for kind in 0..13 {
                let neutral=typed_farm_birth_mass(wave,tier,kind,(kind==2).then_some(0.)).unwrap();
                let alternative=typed_farm_birth_mass(wave,tier,kind,(kind==2).then_some(0.1375)).unwrap();
                rows.push_str(&format!("{tier} {wave} {kind} {:08x} {:08x}\n",neutral.to_bits(),alternative.to_bits()));
            }
        }
    }
    assert_eq!(rows,include_str!("source_enemy_typed_mass1330.tsv"));
}
