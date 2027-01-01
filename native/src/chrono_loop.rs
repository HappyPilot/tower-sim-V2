//! Optional empirical Chrono Loop motion. Source rates are distinct radial and
//! angular effects; immunity/geometry boundaries remain an explicit author model.
//! At step=1 the signed rotation matrix is cached once per battle, not per enemy.
use crate::spatial::{Config as Geometry, Point};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub radial: f64,
    pub radians_per_tick: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub radial: f64,
    sin: f64,
    cos: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("chrono_loop_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid chrono_loop_enabled".into()),
        }
        let mut number = |key| {
            m.remove(key)
                .ok_or_else(|| format!("missing {key}"))?
                .parse::<f64>()
                .map_err(|_| format!("invalid {key}"))
        };
        Ok(Some(Self {
            radial: number("chrono_loop_radial_multiplier")?,
            radians_per_tick: number("chrono_loop_radians_per_tick")?,
        }))
    }
    pub fn validate(self, g: Geometry) -> Result<(), String> {
        if g.step != 1
            || g.field.cooldown == 0
            || g.field.duration == 0
            || !self.radial.is_finite()
            || !(0. ..=1.).contains(&self.radial)
            || !self.radians_per_tick.is_finite()
            || self.radians_per_tick.abs() > 0.5
        {
            return Err(
                "invalid Chrono Loop inputs; active CF and step-one motion required".into(),
            );
        }
        Ok(())
    }
    pub fn frame(self) -> Frame {
        let (sin, cos) = self.radians_per_tick.sin_cos();
        Frame {
            radial: self.radial,
            sin,
            cos,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Metrics {
    pub eligible_moves: u64,
    pub rotations: u64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.rotations <= self.eligible_moves
    }
    pub fn json(self) -> String {
        format!(
            "{{\"schema\":\"native-chrono-loop-v1\",\"eligible_moves\":{},\"rotations\":{}}}",
            self.eligible_moves, self.rotations
        )
    }
}
impl Frame {
    pub fn rotates(self) -> bool {
        self.sin != 0. || self.cos != 1.
    }
    pub fn rotate(self, p: Point) -> Point {
        Point {
            x: p.x * self.cos - p.y * self.sin,
            y: p.x * self.sin + p.y * self.cos,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn c14_chrono_config_strict_optional_and_finite_bounds() {
        assert!(Config::take(&mut BTreeMap::new()).unwrap().is_none());
        assert!(
            Config::take(&mut BTreeMap::from([("chrono_loop_enabled", "false")]))
                .unwrap()
                .is_none()
        );
        for bad in ["1", "TRUE", "yes"] {
            assert!(Config::take(&mut BTreeMap::from([("chrono_loop_enabled", bad)])).is_err());
        }
        assert!(Config::take(&mut BTreeMap::from([("chrono_loop_enabled", "true")])).is_err());
        let c = Config::take(&mut BTreeMap::from([
            ("chrono_loop_enabled", "true"),
            ("chrono_loop_radial_multiplier", "0.95"),
            ("chrono_loop_radians_per_tick", "0.00025"),
        ]))
        .unwrap()
        .unwrap();
        let mut g = crate::spatial::fixture();
        g.step = 1;
        g.field.cooldown = 10;
        g.field.duration = 5;
        c.validate(g).unwrap();
        for bad in [
            Config {
                radial: f64::NAN,
                ..c
            },
            Config { radial: 1.001, ..c },
            Config {
                radians_per_tick: f64::INFINITY,
                ..c
            },
            Config {
                radians_per_tick: 0.501,
                ..c
            },
        ] {
            assert!(bad.validate(g).is_err());
        }
        g.step = 2;
        assert!(c.validate(g).is_err());
        g.step = 1;
        g.field.cooldown = 0;
        assert!(c.validate(g).is_err());
        let mut disabled = BTreeMap::from([
            ("chrono_loop_enabled", "false"),
            ("chrono_loop_radial_multiplier", "0.95"),
        ]);
        assert!(Config::take(&mut disabled).unwrap().is_none());
        assert!(disabled.contains_key("chrono_loop_radial_multiplier"));
    }
}
