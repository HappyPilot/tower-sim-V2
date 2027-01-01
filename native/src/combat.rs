//! TheTowerSDK 0.13.0 MIT-derived combat arithmetic. See SDK-LICENSE and SDK-NOTICE.
//! Independent primitives, NOT a composed combat or survival simulation.
//! Inputs are effective numeric stats, not raw workshop levels. CL effective-hit damage
//! is supplied explicitly; no inferred conversion from the CL damage stat or shock factor.
use std::{
    env,
    fs::File,
    io::{self, BufRead, BufWriter, Write},
};
pub(crate) const HEADER:&str="damage_percent\ttower_damage\tcrit_factor\tcrit_chance_pct\tsuper_crit_mult\tsuper_crit_chance_pct\tcl_base\tcl_substat\tcl_perk\tvault_fraction\tcl_chance_base_fraction\tcl_chance_substat_fraction\tcl_quantity_base\tcl_quantity_substat\tdeath_chain\tcl_effective_hit_damage\tattack_speed\trapid_fire_mult\tmultishot_mult\tbounce_mult\tdisplayed_game_speed\thas_shock\tshock_lab_level\tdeath_chain_substat\tshock_multiplier\tshock_stack\tcl_plus_level\tbasic_wave_hp\tsmite_hits\traw_incoming_damage\tdefense_pct\tchrono_damage_mult\tflame_damage_mult\tmodule_defense_mult\trend_armor_mult\tdefense_absolute";
const OUT:&str="ability_damage\tcl_damage_stat\tcl_chance_fraction\tcl_quantity\tcl_dps\tshock_stat\tstacked_shock\tsmite_fraction\tsmite_damage\tincoming_after_defense";
const SMITE: [f64; 12] = [
    0.0005, 0.001, 0.0015, 0.002, 0.0025, 0.003, 0.0035, 0.004, 0.0045, 0.005, 0.0055, 0.006,
];
fn real_speed(s: f64) -> f64 {
    s * if s >= 5.0 {
        0.8
    } else if s >= 4.5 {
        0.82
    } else if s >= 4.0 {
        0.84
    } else if s >= 3.5 {
        0.88
    } else if s >= 3.0 {
        0.92
    } else if s >= 2.5 {
        0.95
    } else if s >= 2.0 {
        1.0
    } else {
        1.07
    }
}
fn ability_damage(x: &[f64]) -> f64 {
    (x[0] / 100.0)
        * x[1]
        * (1.0 + x[2] * x[3] / 100.0)
        * (1.0 + ((x[4] * x[3]) / 100.0) * x[5] / 100.0)
}
fn smite_fraction(level: f64) -> f64 {
    if level < 0.0 {
        0.0
    } else {
        SMITE[(level.floor() as usize).min(SMITE.len() - 1)]
    }
}
// Shared, already validated arithmetic. The caller validates effective inputs once.
pub(crate) fn shock_stack(mult: f64, stack: f64) -> f64 {
    if stack > 0.0 {
        (mult - 1.0) * stack + 1.0
    } else {
        mult
    }
}
pub(crate) fn smite_hit(level: f64, basic_hp: f64, hits: f64) -> f64 {
    if basic_hp <= 0.0 || hits <= 0.0 || level < 0.0 {
        0.0
    } else {
        smite_fraction(level) * basic_hp * hits
    }
}
pub(crate) fn reduce_incoming(raw: f64, defense: f64, multipliers: &[f64], absolute: f64) -> f64 {
    let mut incoming = raw * (1.0 - defense.min(98.0) / 100.0);
    for mult in multipliers {
        incoming *= mult;
    }
    (incoming - absolute).max(0.0)
}
pub(crate) fn checked(x: &[f64]) -> Result<[f64; 10], String> {
    if x.len() != 36 {
        return Err("expected 36 numeric columns".into());
    }
    for (i, v) in x.iter().enumerate() {
        if !v.is_finite() || (*v < 0.0 && i != 26) {
            return Err(format!("non-finite or negative input at column {}", i + 1));
        }
    }
    for i in [8, 14, 21] {
        if x[i] != 0.0 && x[i] != 1.0 {
            return Err("boolean columns must be 0 or 1".into());
        }
    }
    // Critical Chance is an uncapped stat in the SDK UW average formula.
    // The 10000-point engineering bound is not a gameplay cap.
    if x[3] > 10000.0
        || x[5] > 100.0
        || x[10] + x[11] > 1.0
        || x[20] <= 0.0
        || x[26] < -1.0
        || x[26].fract() != 0.0
        || x[22].fract() != 0.0
        || x[25].fract() != 0.0
        || x[28].fract() != 0.0
        || x[24] < 1.0
    {
        return Err("invalid percent, chance, speed, level or count".into());
    }
    for i in [31, 32, 33, 34] {
        if x[i] > 1.0 {
            return Err("incoming damage multipliers must be in [0,1]".into());
        }
    }
    let cl_stat = (x[6] + x[7]) * (if x[8] == 1.0 { 2.0 } else { 1.0 }) * (1.0 + x[9]);
    let chance = x[10] + x[11];
    let qty = (x[12] + x[13]).floor() + if x[14] == 1.0 { 0.6 } else { 0.0 };
    let speed = real_speed(x[20]);
    let bpf = (x[16] * x[17]) * speed / 120.0;
    let procs = 120.0 / speed * (1.0 - (1.0 - chance).powf(bpf));
    let dps = x[15] * qty * procs * x[18] * x[19] * bpf;
    let shock = if x[21] == 0.0 {
        1.0
    } else {
        1.0 + (0.1 + 0.04 * x[22]) * (if x[23] > 0.0 { 2.0 * x[23] } else { 1.0 })
    };
    let stack = shock_stack(x[24], x[25]);
    let fraction = smite_fraction(x[26]);
    let smite = smite_hit(x[26], x[27], x[28]);
    let incoming = reduce_incoming(x[29], x[30], &x[31..35], x[35]);
    let out = [
        ability_damage(x),
        cl_stat,
        chance,
        qty,
        dps,
        shock,
        stack,
        fraction,
        smite,
        incoming,
    ];
    if !speed.is_finite()
        || speed <= 0.0
        || !bpf.is_finite()
        || !procs.is_finite()
        || out.iter().any(|v| !v.is_finite() || *v < 0.0)
    {
        return Err("numeric overflow or invalid result".into());
    }
    Ok(out)
}
fn run(reader: impl BufRead, mut out: impl Write) -> Result<(), String> {
    let mut lines = reader.lines();
    if lines
        .next()
        .transpose()
        .map_err(|e| e.to_string())?
        .as_deref()
        != Some(HEADER)
    {
        return Err("input header mismatch".into());
    }
    writeln!(out, "{OUT}").map_err(|e| e.to_string())?;
    let mut count = 0;
    for (i, line) in lines.enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let x = line
            .split('\t')
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("row {}: {e}", i + 2))?;
        let y = checked(&x).map_err(|e| format!("row {}: {e}", i + 2))?;
        writeln!(
            out,
            "{}",
            y.iter()
                .map(|v| format!("{v:.17e}"))
                .collect::<Vec<_>>()
                .join("\t")
        )
        .map_err(|e| e.to_string())?;
        count += 1;
    }
    if count == 0 {
        return Err("no rows".into());
    }
    out.flush().map_err(|e| e.to_string())
}
#[allow(dead_code)]
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 2 {
        return Err("usage: combat_core INPUT.tsv (nonzero exit invalidates ALL output)".into());
    }
    let file = File::open(&args[1]).map_err(|e| e.to_string())?;
    run(
        io::BufReader::new(file),
        BufWriter::new(io::stdout().lock()),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Vec<f64> {
        vec![
            100., 1e12, 12., 80., 5., 20., 100., 20., 1., 0.2, 0.1, 0.05, 4., 1., 1., 1e12, 25.,
            2., 3., 4., 5., 1., 10., 0., 2., 4., 2., 1e30, 3., 1000., 98., 0.5, 1., 1., 1., 1.,
        ]
    }
    #[test]
    fn chance_zero_and_one() {
        let mut x = row();
        x[10] = 0.;
        x[11] = 0.;
        assert_eq!(checked(&x).unwrap()[4], 0.);
        x[10] = 1.;
        assert!(checked(&x).unwrap()[4] > 0.);
        x[16] = 0.;
        assert_eq!(checked(&x).unwrap()[4], 0.);
    }
    #[test]
    fn smite_bounds() {
        assert_eq!(smite_fraction(-1.), 0.);
        assert_eq!(smite_fraction(0.), 0.0005);
        assert_eq!(smite_fraction(100.), 0.006);
    }
    #[test]
    fn defense_cap_and_absolute() {
        let mut x = row();
        let a = checked(&x).unwrap()[9];
        x[30] = 100.;
        assert_eq!(checked(&x).unwrap()[9], a);
        x[35] = 1e6;
        assert_eq!(checked(&x).unwrap()[9], 0.);
    }
    #[test]
    fn rejects_invalid() {
        for (i, v) in [
            (10, 2.),
            (20, 0.),
            (3, 10001.),
            (24, 0.5),
            (26, 1.2),
            (8, 0.5),
            (1, f64::NAN),
            (34, 1.1),
        ] {
            let mut x = row();
            x[i] = v;
            assert!(checked(&x).is_err(), "{i}");
        }
        let mut x = row();
        x[1] = f64::MAX;
        assert!(checked(&x).is_err());
    }
    #[test]
    fn separate_outputs() {
        let mut x = row();
        let y = checked(&x).unwrap();
        x[25] = 0.;
        let z = checked(&x).unwrap();
        assert_eq!(y[4], z[4]);
        assert_eq!(y[8], z[8]);
        assert_eq!(z[6], 2.);
        assert_eq!(y[6], 5.);
    }
    #[test]
    fn overflow_crit_chance_keeps_uw_average_raw() {
        let mut x = row();
        x[3] = 100.;
        let base = checked(&x).unwrap()[0];
        x[3] = 107.;
        let y = checked(&x).unwrap()[0];
        assert!(y > base);
        assert_eq!(
            y,
            (x[0] / 100.) * x[1] * (1. + x[2] * 1.07) * (1. + ((x[4] * 107.) / 100.) * x[5] / 100.)
        );
    }
}

#[cfg(test)]
#[test]
fn native_chrono_attack_boundary() {
    let benefit = 0.10_f32 + (30_f32 * 0.005_f32);
    let active = source_1330_chrono_incoming_factor(30, benefit, true, true).unwrap();
    assert_eq!(active, 0.75);
    assert_eq!(
        source_1330_chrono_incoming_factor(30, benefit, false, true).unwrap(),
        1.
    );
    assert_eq!(
        source_1330_chrono_incoming_factor(30, benefit, true, false).unwrap(),
        1.
    );
    assert_eq!(
        source_1330_chrono_incoming_factor(0, 0.1, true, true).unwrap(),
        1.
    );
    assert_eq!((1000.0 * active - 100.0).max(0.0), 650.);
    assert_ne!((1000. - 100.) * active, 650.);
    assert!(source_1330_chrono_incoming_factor(30, f32::NAN, true, true).is_err());
}

/// Isolated witness of one factor in Enemy.CalculateDamageReductionResult;
/// caller supplies actual attacker membership and controller Active, not a
/// cohort or selected preset flag. No simulation dispatch or time conversion.
#[cfg(test)]
pub(crate) fn source_1330_chrono_incoming_factor(
    level: i32,
    benefit: f32,
    member: bool,
    active: bool,
) -> Result<f64, String> {
    if level < 0 || !benefit.is_finite() || !(0. ..=1.).contains(&benefit) {
        return Err("invalid source Chrono defense input".into());
    }
    Ok(if level > 0 && member && active {
        1. - f64::from(benefit)
    } else {
        1.
    })
}
