//! Experimental v30 build 1320 scalar arithmetic, transcribed from the
//! source-bound CalculateUpgradeBonuses observations. Inputs are explicitly
//! bound effective terms; this is not a complete raw-save stat compiler.
use std::collections::BTreeMap;
fn term<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<T, String> {
    m.remove(key)
        .ok_or_else(|| format!("missing {key}"))?
        .parse()
        .map_err(|_| format!("invalid {key}"))
}
fn enabled(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<bool, String> {
    match m.remove(key) {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        _ => Err(format!("invalid {key}")),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RendTerms {
    pub enhancement: f32,
    pub module_chance_pct: f32,
    pub module_increment: f32,
    pub vault_chance_fraction: f32,
    pub vault_increment_fraction: f32,
    pub relic_increment_multiplier: f32,
    pub attack_disabled: bool,
}
impl RendTerms {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        if !enabled(m, "source_rend_workshop_enabled")? {
            return Ok(None);
        }
        Ok(Some(Self {
            enhancement: term(m, "source_rend_enhancement")?,
            module_chance_pct: term(m, "source_rend_module_chance_pct")?,
            module_increment: term(m, "source_rend_module_increment")?,
            vault_chance_fraction: term(m, "source_rend_vault_chance_fraction")?,
            vault_increment_fraction: term(m, "source_rend_vault_increment_fraction")?,
            relic_increment_multiplier: term(m, "source_rend_relic_increment_multiplier")?,
            attack_disabled: term(m, "source_rend_attack_disabled")?,
        }))
    }
    /// Source fields renderArmorChance and renderArmorMult, 0x434/0x438.
    /// Chance receives only half enhancement on its workshop component;
    /// increment receives full enhancement before module/vault/relic composition.
    /// The maximum Rend cap and per-contact RNG are separate mechanisms.
    pub fn calculate(
        self,
        chance_level: u32,
        increment_level: u32,
    ) -> Result<crate::profile::RendRow, String> {
        if chance_level > 299
            || increment_level > 299
            || ![
                self.enhancement,
                self.module_chance_pct,
                self.module_increment,
                self.vault_chance_fraction,
                self.vault_increment_fraction,
                self.relic_increment_multiplier,
            ]
            .into_iter()
            .all(|v| v.is_finite() && v >= 0.)
            || self.enhancement < 1.
            || self.relic_increment_multiplier <= 0.
        {
            return Err("invalid source Rend terms".into());
        }
        let c = f32::from_bits(0x3dcccccd);
        let s = f32::from_bits(0x3a83126f);
        let half = (self.enhancement - 1.) * 0.5 + 1.;
        let workshop_chance = (chance_level as f32 * c + c) * half;
        let chance = (self.module_chance_pct + workshop_chance) + self.vault_chance_fraction * 100.;
        let workshop_increment = (increment_level as f32 * s + s) * self.enhancement;
        let increment = ((self.module_increment + workshop_increment)
            * (1. + self.vault_increment_fraction))
            * self.relic_increment_multiplier;
        if !chance.is_finite() || !increment.is_finite() {
            return Err("source Rend overflow".into());
        }
        let (chance, increment) = if self.attack_disabled {
            (0., s)
        } else {
            (chance.min(100.), increment)
        };
        Ok(crate::profile::RendRow {
            chance: f64::from(chance) / 100.,
            increment: f64::from(increment),
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MineTerms {
    pub research_add: f32,
    pub module_add: f32,
    pub enhancement: f32,
    pub perk_multiplier: f64,
    pub defense_disabled: bool,
}
impl MineTerms {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        if !enabled(m, "source_mine_workshop_enabled")? {
            return Ok(None);
        }
        Ok(Some(Self {
            research_add: term(m, "source_mine_research_add")?,
            module_add: term(m, "source_mine_module_add")?,
            enhancement: term(m, "source_mine_enhancement")?,
            perk_multiplier: term(m, "source_mine_perk_multiplier")?,
            defense_disabled: term(m, "source_mine_defense_disabled")?,
        }))
    }
    /// Main.mineDamage field, ordinary dropped mines only. This is the
    /// effective scalar stat, not HP removed; never feed it into Inner Mines.
    pub fn calculate(self, level: u32) -> Result<f64, String> {
        if level > 200
            || ![self.research_add, self.module_add, self.enhancement]
                .into_iter()
                .all(|v| v.is_finite() && v >= 0.)
            || self.enhancement < 1.
            || !self.perk_multiplier.is_finite()
            || self.perk_multiplier <= 0.
        {
            return Err("invalid source mine terms".into());
        }
        let base = (100 + 10 * level) as f32;
        let value = f64::from((self.research_add + base) + self.module_add)
            * f64::from(self.enhancement)
            * self.perk_multiplier;
        if !value.is_finite() {
            return Err("source mine overflow".into());
        }
        Ok(if self.defense_disabled { 100. } else { value })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub rend: Option<crate::profile::RendRow>,
    pub mine: Option<f64>,
}
impl Snapshot {
    pub fn json(self) -> String {
        let rend = self.rend.map_or("null".into(), |r| {
            format!(
                "{{\"chance_fraction\":{},\"increment\":{}}}",
                r.chance, r.increment
            )
        });
        let mine = self.mine.map_or("null".into(), |x| x.to_string());
        format!("{{\"rend\":{rend},\"dropped_mine_damage_stat\":{mine},\"dropped_mine_combat_integrated\":false,\"nativeForecastReady\":false}}")
    }
}
fn cli_term<T: std::str::FromStr>(a: &[String], i: usize) -> Result<T, String> {
    a[i].parse()
        .map_err(|_| format!("invalid source stat term {i}"))
}
pub(crate) fn run_cli(a: &[String]) -> Result<(), String> {
    match a.get(1).map(String::as_str){
        Some("rend-source-stat") if a.len()==11=>{
            let r=RendTerms{enhancement:cli_term(a,4)?,module_chance_pct:cli_term(a,5)?,module_increment:cli_term(a,6)?,vault_chance_fraction:cli_term(a,7)?,vault_increment_fraction:cli_term(a,8)?,relic_increment_multiplier:cli_term(a,9)?,attack_disabled:cli_term(a,10)?}.calculate(cli_term(a,2)?,cli_term(a,3)?)?;
            println!("{}",Snapshot{rend:Some(r),mine:None}.json());Ok(())
        },
        Some("mine-source-stat") if a.len()==8=>{
            let m=MineTerms{research_add:cli_term(a,3)?,module_add:cli_term(a,4)?,enhancement:cli_term(a,5)?,perk_multiplier:cli_term(a,6)?,defense_disabled:cli_term(a,7)?}.calculate(cli_term(a,2)?)?;
            println!("{}",Snapshot{rend:None,mine:Some(m)}.json());Ok(())
        },
        _=>Err("usage: rend-source-stat CHANCE_LEVEL STEP_LEVEL ENHANCEMENT MODULE_CHANCE_PCT MODULE_STEP VAULT_CHANCE_FRACTION VAULT_STEP_FRACTION RELIC_STEP_MULT DISABLED; mine-source-stat LEVEL RESEARCH_ADD MODULE_ADD ENHANCEMENT PERK_MULT DISABLED".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_half_chance_full_increment_and_disabled() {
        let mut t = RendTerms {
            enhancement: 1.89,
            module_chance_pct: 0.,
            module_increment: 0.,
            vault_chance_fraction: 0.,
            vault_increment_fraction: 0.,
            relic_increment_multiplier: 1.,
            attack_disabled: false,
        };
        let r = t.calculate(299, 299).unwrap();
        assert!((r.chance - 0.4335).abs() < 1e-6);
        assert!((r.increment - 0.567).abs() < 1e-6);
        t.module_chance_pct = 100.;
        assert_eq!(t.calculate(299, 299).unwrap().chance, 1.);
        t.attack_disabled = true;
        let r = t.calculate(299, 299).unwrap();
        assert_eq!(r.chance, 0.);
        assert_eq!(r.increment, f64::from(0.001_f32));
        assert!(t.calculate(300, 0).is_err());
        t.enhancement = f32::NAN;
        assert!(t.calculate(0, 0).is_err());
    }
    #[test]
    fn source_dropped_mine_stat_order() {
        let mut t = MineTerms {
            research_add: 15.,
            module_add: 25.,
            enhancement: 2.,
            perk_multiplier: 1.5,
            defense_disabled: false,
        };
        assert_eq!(t.calculate(183).unwrap(), 5910.);
        assert_eq!(t.calculate(200).unwrap(), 6420.);
        t.defense_disabled = true;
        assert_eq!(t.calculate(200).unwrap(), 100.);
        assert!(t.calculate(201).is_err());
    }
}

#[cfg(test)]
#[test]
fn v1330_historical_rend_increment_bridge() {
    let e = 1.0_f32 + 90.0_f32 * 0.01_f32;
    let terms = RendTerms {
        enhancement: e,
        module_chance_pct: 0.,
        module_increment: 0.,
        vault_chance_fraction: 0.,
        vault_increment_fraction: 0.,
        relic_increment_multiplier: 1.0_f32 + 0.02_f32,
        attack_disabled: false,
    };
    let x = terms.calculate(0, 152).unwrap();
    assert_eq!(x.increment, 0.29651400446891785);
    let no_relic = RendTerms {
        relic_increment_multiplier: 1.,
        ..terms
    }
    .calculate(0, 152)
    .unwrap();
    assert!(no_relic.increment < x.increment);
    let cap = crate::effects::SourceRend {
        lab_additive: 15.5,
        module_additive: 0.,
        enhancement: e,
        gate_proxy: false,
        non_lss_unlock15: None,
        lss_unlock15: None,
    };
    assert_eq!(cap.threshold(), 29.44999885559082_f32);
    assert_eq!(cap.cap(), 31.350000381469727_f32);
}
