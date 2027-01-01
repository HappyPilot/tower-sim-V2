//! Explicit effective terms for v30 CL/DW power, not a complete save compiler.
//! Keep f32 factors and f64 accumulator ordering distinct. Original game
//! cache refresh and full battle modifiers are still separate evidence.
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Terms {
    pub table: f32,
    pub module: f64,
    pub shared_vault: f32,
    pub weapon_vault: f32,
    pub relic: f32,
    pub battle: f32,
}
impl Terms {
    pub fn cache(self, perk: f64) -> Result<f64, String> {
        if ![
            self.table,
            self.shared_vault,
            self.weapon_vault,
            self.relic,
            self.battle,
        ]
        .into_iter()
        .all(|x| x.is_finite() && x >= 0.)
            || !self.module.is_finite()
            || self.module < 0.
            || !perk.is_finite()
            || perk < 0.
        {
            return Err("invalid UW effective cache terms".into());
        }
        let v = (self.module + f64::from(self.table))
            * f64::from(1. + self.shared_vault)
            * f64::from(1. + self.weapon_vault)
            * f64::from(self.relic)
            * perk
            * f64::from(self.battle);
        if !v.is_finite() {
            return Err("UW cache overflow".into());
        }
        Ok(v)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub core: f32,
    pub cl: Terms,
    pub dw: Terms,
    pub cl_active: bool,
    pub dw_active: bool,
    pub dw_plus: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_uw_power_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid source UW power toggle".into()),
        }
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        fn terms(m: &mut BTreeMap<&str, &str>, w: &str) -> Result<Terms, String> {
            let read = |n: &str| format!("source_uw_{w}_{n}");
            Ok(Terms {
                table: get(m, &read("table"))?,
                module: get(m, &read("module"))?,
                shared_vault: get(m, &read("shared_vault"))?,
                weapon_vault: get(m, &read("weapon_vault"))?,
                relic: get(m, &read("relic"))?,
                battle: get(m, &read("battle"))?,
            })
        }
        let c = Self {
            core: get(m, "source_uw_core")?,
            cl: terms(m, "cl")?,
            dw: terms(m, "dw")?,
            cl_active: get(m, "source_uw_cl_active")?,
            dw_active: get(m, "source_uw_dw_active")?,
            dw_plus: get(m, "source_uw_dw_plus")?,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if !self.core.is_finite()
            || self.core <= 0.
            || !self.dw_plus.is_finite()
            || self.dw_plus <= 0.
        {
            return Err("invalid source UW power config".into());
        }
        self.cl.cache(1.)?;
        self.dw.cache(1.)?;
        Ok(())
    }
    pub fn cl_power(
        self,
        tower: f64,
        source: f64,
        perk: f64,
        crit: [f64; 4],
        st: [f64; 2],
        residual: f32,
        critical: Option<f32>,
    ) -> Result<f64, String> {
        if !self.cl_active {
            return Ok(0.);
        }
        let [a, b] = crit_factors(crit)?;
        // Historical double mastery and the corrected single application
        // share the same UW cache. Only CL had the extra cast multiplier.
        let [uw, extra] = st.map(|v| f64::from(v as f32));
        let cached = self.cl.cache(perk)? * uw;
        checked(
            (((((source * (tower * f64::from(self.core))) * cached) * a) * b)
                * f64::from(residual))
                * extra
                * critical.map_or(1., f64::from),
        )
    }
    pub fn dw_power(self, tower: f64, crit: [f64; 4], st: f64) -> Result<f64, String> {
        if !self.dw_active {
            return Ok(0.);
        }
        let [a, b] = crit_factors(crit)?;
        let cached = self.dw.cache(1.)? * f64::from(st as f32);
        checked((((tower * self.dw_plus) * f64::from(self.core)) * cached) * a * b)
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"explicit-effective-source-power","core":{},"cl_active":{},"dw_active":{},"nativeForecastReady":false}}"#,
            self.core, self.cl_active, self.dw_active
        )
    }
}
fn checked(v: f64) -> Result<f64, String> {
    if v.is_finite() && v >= 0. {
        Ok(v)
    } else {
        Err("source UW power overflow".into())
    }
}
fn crit_factors(crit: [f64; 4]) -> Result<[f64; 2], String> {
    if !crit.into_iter().all(|x| x.is_finite() && x >= 0.) {
        return Err("invalid source UW crit terms".into());
    }
    let [cf, cp, sc, sp] = crit.map(|x| x as f32);
    let c = cp * 0.01_f32;
    Ok([
        f64::from(1. + cf * c),
        f64::from(1. + (sc * c) * (sp * 0.01_f32)),
    ])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cfg() -> Config {
        let t = Terms {
            table: 3.,
            module: 0.,
            shared_vault: 0.,
            weapon_vault: 0.,
            relic: 1.,
            battle: 1.,
        };
        Config {
            core: 2.,
            cl: t,
            dw: t,
            cl_active: true,
            dw_active: true,
            dw_plus: 1.,
        }
    }
    #[test]
    fn shared_cache_and_weapon_specific_st() {
        let mut c = cfg();
        assert_eq!(
            c.cl_power(100., 4., 1., [4., 50., 10., 20.], [2., 2.], 3., Some(2.))
                .unwrap(),
            345600.
        );
        assert_eq!(c.dw_power(100., [4., 50., 10., 20.], 2.).unwrap(), 7200.);
        assert_eq!(
            c.cl_power(100., 4., 1., [4., 50., 10., 20.], [2., 1.], 3., Some(2.))
                .unwrap(),
            172800.
        );
        c.cl_active = false;
        assert_eq!(
            c.cl_power(100., 4., 1., [4., 50., 10., 20.], [2., 2.], 3., None)
                .unwrap(),
            0.
        );
        c.dw_active = false;
        assert_eq!(c.dw_power(100., [4., 50., 10., 20.], 2.).unwrap(), 0.);
    }
    #[test]
    fn f32_cache_terms_and_uncapped_crit() {
        let c = cfg();
        let t = Terms {
            table: 596.,
            module: 0.,
            shared_vault: 0.,
            weapon_vault: 0.,
            relic: 1.44,
            battle: 7.7,
        };
        assert_eq!(
            t.cache(2.).unwrap(),
            596. * f64::from(1.44_f32) * 2. * f64::from(7.7_f32)
        );
        assert!(
            c.dw_power(100., [4., 119., 10., 20.], 1.).unwrap()
                > c.dw_power(100., [4., 100., 10., 20.], 1.).unwrap()
        );
        assert!(Terms {
            table: f32::NAN,
            ..t
        }
        .cache(1.)
        .is_err());
    }
}
