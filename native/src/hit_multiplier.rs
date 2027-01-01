//! v30 source arithmetic with explicit effective state. Runtime flag bindings,
//! distance cache and module effects remain separate from arithmetic evidence.
use std::collections::BTreeMap;
// Thresholds and factors decoded directly from 2c6f720 MOV/MOVK constants.
const TIERS: [(u32, u32); 14] = [
    (0x47435000, 0x3f7ae148),
    (0x47c35000, 0x3f7851ec),
    (0x48742400, 0x3f733333),
    (0x48f42400, 0x3f6f5c29),
    (0x49742400, 0x3f6b851f),
    (0x4a989680, 0x3f68f5c3),
    (0x4b189680, 0x3f666666),
    (0x4c3ebc20, 0x3f63d70a),
    (0x4cbebc20, 0x3f6147ae),
    (0x4dee6b28, 0x3f5eb852),
    (0x4e6e6b28, 0x3f5c28f6),
    (0x501502f9, 0x3f59999a),
    (0x51ba43b7, 0x3f570a3d),
    (0x7f800000, 0x3f570a3d),
];
pub(crate) fn tier_factor(raw: f32) -> f32 {
    let mut out = 1.;
    for (t, f) in TIERS {
        if raw < f32::from_bits(t) {
            break;
        }
        out = f32::from_bits(f);
    }
    out
}
pub(crate) fn impetus(
    stat: f32,
    distance: f32,
    extra: f32,
    distance_mult: f32,
) -> Result<f32, String> {
    if ![stat, distance, extra, distance_mult]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.)
    {
        return Err("invalid effective Impetus input".into());
    }
    let coefficient = stat * 0.01_f32;
    let raw = extra * ((distance * distance_mult) * coefficient) + 1.;
    let result = raw * tier_factor(raw);
    if !result.is_finite() {
        return Err("Impetus overflow".into());
    }
    Ok(result)
}
/// Full scalar order of HitMultiplier. Optional values represent *already
/// established* native guards, not invented timers or raw module levels.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Terms {
    pub shock: Option<(f32, i32)>,
    pub spotlight: Option<(f64, Option<f32>)>,
    pub spot_reflect: Option<f64>,
    pub amplify: Option<f32>,
    pub flame_debuff: bool,
    pub protector: Option<f32>,
    pub shockwave: Option<f64>,
    pub net: Option<f32>,
    pub wildfire: Option<f32>,
}
impl Terms {
    pub fn calculate(self) -> Result<f64, String> {
        let mut m = 1.;
        if let Some((a, n)) = self.shock {
            if !a.is_finite() || a < 0. {
                return Err("invalid source Shock".into());
            }
            let v = if n < 1 { a } else { (a - 1.) * n as f32 + 1. };
            m = f64::from(v);
        }
        if let Some((sl, light)) = self.spotlight {
            let v = sl * light.map_or(1., f64::from);
            if !v.is_finite() || v < 0. {
                return Err("invalid source Spotlight".into());
            }
            m *= v;
        }
        if let Some(v) = self.spot_reflect {
            m = mul(m, v)?;
        }
        if let Some(v) = self.amplify {
            m = mul(m, f64::from(v))?;
        }
        if self.flame_debuff {
            m += m;
        }
        if let Some(v) = self.protector {
            m = mul(m, f64::from(v))?;
        }
        if let Some(v) = self.shockwave {
            m = mul(m, v)?;
        }
        if let Some(v) = self.net {
            m = mul(m, f64::from(v))?;
        }
        if let Some(v) = self.wildfire {
            m = mul(m, f64::from(v))?;
        }
        if !m.is_finite() || m < 0. {
            return Err("invalid source hit multiplier".into());
        }
        Ok(m)
    }
}
fn mul(a: f64, b: f64) -> Result<f64, String> {
    if !b.is_finite() || b < 0. {
        return Err("invalid source hit factor".into());
    }
    Ok(a * b)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub stat: f32,
    pub light_range: f32,
    pub units_per_world: f64,
    pub squared: bool,
    pub direct: bool,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_hit_multiplier_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid source hit multiplier toggle".into()),
        }
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        let squared = match m.remove("source_hit_distance_proxy") {
            Some("world_radius") => false,
            Some("world_radius_squared") => true,
            _ => return Err("explicit source hit distance proxy required".into()),
        };
        let c = Self {
            stat: get(m, "source_impetus_stat")?,
            light_range: get(m, "source_light_range")?,
            units_per_world: get(m, "source_hit_units_per_world")?,
            squared,
            direct: get(m, "source_direct_impetus")?,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if !self.stat.is_finite()
            || !(0. ..=1e9).contains(&self.stat)
            || !self.light_range.is_finite()
            || !(0. ..=1.).contains(&self.light_range)
            || !self.units_per_world.is_finite()
            || !(0.0001..=1e6).contains(&self.units_per_world)
        {
            return Err("invalid source hit multiplier config".into());
        }
        Ok(())
    }
    pub fn distance(self, point: crate::spatial::Point) -> f32 {
        if self.squared {
            point.world_norm2(self.units_per_world)
        } else {
            // Preserve the historic radius-only sensitivity control.
            (point.norm2() / (self.units_per_world * self.units_per_world)).sqrt() as f32
        }
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"source-scalar-order-existing-state-proxies","impetus_stat":{},"light_range":{},"units_per_world":{},"distance_proxy":"{}","direct_impetus":{},"nativeForecastReady":false}}"#,
            self.stat,
            self.light_range,
            self.units_per_world,
            if self.squared {
                "world_radius_squared"
            } else {
                "world_radius"
            },
            self.direct
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targeting_and_impetus_share_binary32_distance() {
        let p = crate::spatial::Point { x: 100., y: 50. };
        let units = 35.32325821451197;
        let c = Config {
            stat: 607.14166,
            light_range: 0.01,
            units_per_world: units,
            squared: true,
            direct: true,
        };
        let old = (p.norm2() / (units * units)) as f32;
        assert_eq!(c.distance(p), 10.018173217773438_f32);
        assert_ne!(c.distance(p), old);
        assert_eq!(c.distance(crate::spatial::Point::default()), 0.);
        assert_eq!(
            Config {
                squared: false,
                ..c
            }
            .distance(p),
            (p.norm2() / (units * units)).sqrt() as f32
        );
    }
    #[test]
    fn native_tier_boundaries() {
        let expected = [
            (50_000., 0.98),
            (100_000., 0.97),
            (250_000., 0.95),
            (500_000., 0.935),
            (1_000_000., 0.92),
            (5_000_000., 0.91),
            (10_000_000., 0.90),
            (50_000_000., 0.89),
            (100_000_000., 0.88),
            (500_000_000., 0.87),
            (1_000_000_000., 0.86),
            (10_000_000_000., 0.85),
            (100_000_000_000., 0.84),
        ];
        let mut previous = 1.;
        for (t, f) in expected {
            let t: f32 = t;
            assert_eq!(tier_factor(f32::from_bits(t.to_bits() - 1)), previous);
            assert_eq!(tier_factor(t), f);
            previous = f;
        }
        assert_eq!(tier_factor(f32::MAX), 0.84_f32);
    }
    #[test]
    fn native_impetus_sequence_and_guards() {
        assert_eq!(impetus(100., 2., 0.5, 3.).unwrap(), 4.);
        assert_eq!(impetus(100., 0., 1., 1.).unwrap(), 1.);
        assert!(impetus(f32::MAX, f32::MAX, 1., 1.).is_err());
        assert!(impetus(1., -1., 1., 1.).is_err());
    }
    #[test]
    fn parsed_source_impetus_composition_changes_effective_hit_at_fixed_distance() {
        let parsed = |stat| {
            let mut m = BTreeMap::from([
                ("source_hit_multiplier_enabled", "true"),
                ("source_hit_distance_proxy", "world_radius"),
                ("source_impetus_stat", stat),
                ("source_light_range", "0"),
                ("source_hit_units_per_world", "1"),
                ("source_direct_impetus", "true"),
            ]);
            let c = Config::take(&mut m).unwrap().unwrap();
            assert!(m.is_empty());
            c
        };
        let exact = parsed("718.8921508789062");
        let omitted = parsed("657.2151489257812");
        let exact_hit = impetus(exact.stat, 20.0, 1.0, 1.0).unwrap();
        let omitted_hit = impetus(omitted.stat, 20.0, 1.0, 1.0).unwrap();
        assert!((exact_hit - 144.77843).abs() < 0.00003);
        assert!((1.09..1.10).contains(&(exact_hit / omitted_hit)));
    }

    #[test]
    fn complete_scalar_order() {
        let t = Terms {
            shock: Some((2., 3)),
            spotlight: Some((5., Some(1.5))),
            spot_reflect: Some(2.),
            amplify: Some(3.),
            flame_debuff: true,
            protector: Some(0.5),
            shockwave: Some(2.),
            net: Some(4.),
            wildfire: Some(1.5),
        };
        assert_eq!(t.calculate().unwrap(), 2160.);
        assert_eq!(Terms::default().calculate().unwrap(), 1.);
        assert_eq!(
            Terms {
                shock: Some((2., 0)),
                ..Terms::default()
            }
            .calculate()
            .unwrap(),
            2.
        );
        assert!(Terms {
            protector: Some(f32::NAN),
            ..Terms::default()
        }
        .calculate()
        .is_err());
    }
}
