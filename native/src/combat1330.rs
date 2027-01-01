use crate::combat;
use std::collections::BTreeMap;
use std::io::{Read, Result as IoResult};

const SCHEMA: &str = "combat-static-1330-v1";
const ABSOLUTE_SCHEMA: &str = "combat-static-1330-absolute-v1";
const CONTEXT: [&str; 5] = [
    "cl_contact",
    "dimension_core",
    "chain_thunder",
    "smite_perks",
    "midrun_toggle",
];
const COMMON: [usize; 19] = [
    0, 1, 2, 3, 4, 5, 16, 17, 18, 19, 20, 27, 29, 30, 31, 32, 33, 34, 35,
];

#[derive(Debug)]
enum ShockSmite {
    Absent,
    Present {
        shock: [f64; 5],
        smite: [f64; 2],
        initial_stacks: u32,
    },
}
#[derive(Debug)]
enum ClProc {
    Disabled,
    Active([f64; 10]),
}
#[derive(Debug)]
enum Common {
    LegacyMath([f64; 19]),
    Absolute([f64; 18]),
}
#[derive(Debug)]
struct Combat {
    common: Common,
    proc: ClProc,
    shared: ShockSmite,
}

fn take<'a>(m: &mut BTreeMap<&str, &'a str>, key: &str) -> Result<&'a str, String> {
    m.remove(key).ok_or_else(|| format!("missing {key}"))
}
fn number(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<f64, String> {
    let f: f64 = take(m, key)?
        .parse()
        .map_err(|_| format!("invalid {key}"))?;
    if !f.is_finite() {
        return Err(format!("invalid {key}"));
    }
    Ok(f)
}
fn parse(text: &str) -> Result<Combat, String> {
    if text.len() > 16384 {
        return Err("combat input too large".into());
    }
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let (k, v) = l.split_once('=').ok_or("invalid key/value row")?;
        if m.insert(k, v).is_some() {
            return Err(format!("duplicate {k}"));
        }
    }
    let absolute = match take(&mut m, "schema")? {
        SCHEMA => false,
        ABSOLUTE_SCHEMA => true,
        _ => return Err("unsupported combat schema".into()),
    };
    let active = match take(&mut m, "cl_state")? {
        "active" => true,
        "disabled" => false,
        _ => return Err("unknown CL state".into()),
    };
    if absolute && active {
        return Err("absolute static contract is disabled-CL only".into());
    }
    let initial = take(&mut m, "initial_shock_stacks")?
        .parse::<u32>()
        .map_err(|_| "invalid shock stacks")?;
    if initial != 0 && !active {
        return Err("disabled CL requires absent initial shock stacks".into());
    }
    let mut effects = [false; 5];
    for (i, key) in CONTEXT.iter().enumerate() {
        effects[i] = match take(&mut m, key)? {
            "on" => true,
            "off" => false,
            _ => return Err(format!("unknown {key}")),
        };
        if !active && effects[i] {
            return Err(format!("disabled CL contradicts {key}"));
        }
    }
    let header: Vec<&str> = combat::HEADER.split('\t').collect();
    let common_keys = if absolute { &COMMON[1..] } else { &COMMON[..] };
    let mut values = Vec::with_capacity(common_keys.len());
    for j in common_keys.iter().copied() {
        let x = number(&mut m, header[j])?;
        if x < 0.
            || (absolute && j == 1 && x <= 0.)
            || (j == 3 && x > 10000.)
            || (j == 5 && x > 100.)
            || (j == 20 && x <= 0.)
            || ((31..=34).contains(&j) && x > 1.)
        {
            return Err(format!("invalid {}", header[j]));
        }
        values.push(x);
    }
    let common = if absolute {
        Common::Absolute(values.try_into().unwrap())
    } else {
        Common::LegacyMath(values.try_into().unwrap())
    };
    let (proc, shared) = if active {
        // Existing validator sees every original numeric field on this branch,
        // and no legacy row is manufactured on the disabled branch.
        let mut legacy = [0.; 36];
        let Common::LegacyMath(numeric) = &common else {
            return Err("active CL requires the full legacy math basis".into());
        };
        for (i, j) in COMMON.iter().copied().enumerate() {
            legacy[j] = numeric[i];
        }
        for j in [
            6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 21, 22, 23, 24, 25, 26, 28,
        ] {
            legacy[j] = number(&mut m, header[j])?;
        }
        combat::checked(&legacy)?;
        if initial > 1000
            || (initial > 0 && legacy[21] == 0.)
            || ((effects[1] || effects[2]) && legacy[21] == 0.)
            || (effects[3] && legacy[26] < 0.)
        {
            return Err("CL secondary input lacks its active provider".into());
        }
        (
            ClProc::Active(legacy[6..16].try_into().unwrap()),
            ShockSmite::Present {
                shock: legacy[21..26].try_into().unwrap(),
                smite: [legacy[26], legacy[28]],
                initial_stacks: initial,
            },
        )
    } else {
        (ClProc::Disabled, ShockSmite::Absent)
    };
    if !m.is_empty() {
        return Err("extra fields (including contradictory CL/shock/Smite)".into());
    }
    Ok(Combat {
        common,
        proc,
        shared,
    })
}

fn read_bounded(mut input: impl Read) -> IoResult<String> {
    let mut text = String::new();
    input.by_ref().take(16385).read_to_string(&mut text)?;
    Ok(text)
}
pub(crate) fn validate_cli(a: &[String]) -> Result<(), String> {
    if a.len() != 3 {
        return Err("usage: validate-combat-1330 COMBAT".into());
    }
    let f = std::fs::File::open(&a[2]).map_err(|e| e.to_string())?;
    let parsed = parse(&read_bounded(f).map_err(|e| e.to_string())?)?;
    let (proc, shock, smite, stacks, state) = match (parsed.proc, parsed.shared) {
        (ClProc::Disabled, ShockSmite::Absent) => (0, 0, 0, 0, "disabled"),
        (
            ClProc::Active(proc),
            ShockSmite::Present {
                shock,
                smite,
                initial_stacks,
            },
        ) => (
            proc.len(),
            shock.len(),
            smite.len(),
            initial_stacks,
            "active",
        ),
        _ => return Err("corrupt typed CL context".into()),
    };
    let (schema, common_fields) = match parsed.common {
        Common::LegacyMath(values) => (SCHEMA, values.len()),
        Common::Absolute(values) => (ABSOLUTE_SCHEMA, values.len()),
    };
    println!("{{\"status\":\"PASS\",\"schema\":\"{schema}\",\"clState\":\"{state}\",\"commonFields\":{common_fields},\"procFields\":{proc},\"shockFields\":{shock},\"smiteFields\":{smite},\"initialShockStacks\":{stacks},\"runtimeReady\":false}}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn input(active: bool) -> String {
        let state = if active { "active" } else { "disabled" };
        let mut s = format!("schema={SCHEMA}\ncl_state={state}\ninitial_shock_stacks=0\n");
        for k in CONTEXT {
            s += &format!("{k}=off\n");
        }
        for (i, k) in combat::HEADER.split('\t').enumerate() {
            if active || COMMON.contains(&i) {
                let n = match i {
                    20 | 24 => 1,
                    26 => -1,
                    _ => 0,
                };
                s += &format!("{k}={n}\n");
            }
        }
        s
    }
    #[test]
    fn explicit_disabled_omits_only_local_and_shared_confirmed_absent() {
        let s = input(false);
        let p = parse(&s).unwrap();
        assert!(matches!(p.proc, ClProc::Disabled));
        assert!(matches!(p.shared, ShockSmite::Absent));
        assert!(matches!(p.common,Common::LegacyMath(v) if v.len()==19));
        for k in CONTEXT {
            assert!(parse(&s.replace(&format!("{k}=off"), &format!("{k}=on"))).is_err());
        }
        for add in [
            "cl_base=0",
            "has_shock=0",
            "smite_hits=0",
            "cl_state=disabled",
            "future=off",
        ] {
            assert!(parse(&format!("{s}{add}\n")).is_err());
        }
        assert!(parse(&s.replace("initial_shock_stacks=0", "initial_shock_stacks=1")).is_err());
        assert!(parse(&s.replace("tower_damage=0\n", "")).is_err());
    }
    #[test]
    fn enabled_preserves_all_legacy_numeric_requirements() {
        let s = input(true);
        assert!(matches!(parse(&s).unwrap().proc, ClProc::Active(_)));
        for k in combat::HEADER.split('\t') {
            let removed = s
                .lines()
                .filter(|l| !l.starts_with(&format!("{k}=")))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(parse(&removed).is_err(), "{k}");
        }
        assert!(parse(&s.replace("initial_shock_stacks=0", "initial_shock_stacks=1")).is_err());
        assert!(parse(&s.replace("smite_perks=off", "smite_perks=on")).is_err());
        assert!(parse(&s.replace("cl_state=active", "cl_state=unknown")).is_err());
        assert!(parse(&s.replace(SCHEMA, "combat-static-1326-v1")).is_err());
    }
}

#[cfg(test)]
#[test]
fn absolute_normalized_basis_omits_legacy_math_percent() {
    use tests::input;
    let s = input(false)
        .replace(SCHEMA, "combat-static-1330-absolute-v1")
        .replace("damage_percent=0\n", "")
        .replace("tower_damage=0\n", "tower_damage=479246778368\n");
    assert!(matches!(parse(&s).unwrap().common,Common::Absolute(v) if v[0]==479246778368.));
    assert!(parse(&format!("{s}damage_percent=100\n")).is_err());
    for bad in ["0", "-1", "NaN", "inf", ""] {
        assert!(parse(&s.replace("479246778368", bad)).is_err());
    }
    assert!(parse(&s.replace("cl_state=disabled", "cl_state=active")).is_err());
    assert!(parse(&s.replace("tower_damage=479246778368\n", "")).is_err());
    assert!(parse(&s.replace("combat-static-1330-absolute-v1", SCHEMA)).is_err());
}
