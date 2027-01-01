//! Qualified reference policy: Vault kill charge plus farm-only Viking Funeral.
//! No damage-absorbed, Wall-hit, Vampire-drain or tournament policy is modeled.
//! Kill input is immutable Enemy.damage at spawn, not profile-adjusted incoming
//! damage: the historical profile also contains a Defense-percent workaround.
//! Source: BeardedUnicorn/TheTowerSDK 4da1f9eff1f6c858f8e9b65a599760d9cbf94da2,
//! src/mechanics/combat/berserker.ts and src/data/cards/data.ts; author-reference
//! arithmetic only, not independently verified original-game callbacks.
use crate::v30::Saver;
use std::collections::BTreeMap;
const KILL_FRACTION: f64 = 0.001;
const NORMAL_CAP: f64 = 8.;
const VIKING_CAP: f64 = 500.;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub kill_fraction: f64,
    /// Game ticks, resolved by the caller from the equipped mastery and timebase.
    /// Zero explicitly disables the mastery while retaining Vault kill charge.
    pub viking_ticks: u64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("berserker_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid berserker_enabled".into()),
        }
        if m.remove("berserker_policy") != Some("kill_only_spawn_attack") {
            return Err("unsupported Berserker charging policy".into());
        }
        if m.remove("berserker_mode") != Some("farm") {
            return Err("Berserker kill-only policy supports farm mode only".into());
        }
        let c = Self {
            kill_fraction: m
                .remove("berserker_kill_fraction")
                .ok_or("missing berserker_kill_fraction")?
                .parse()
                .map_err(|_| "invalid berserker_kill_fraction")?,
            viking_ticks: m
                .remove("berserker_viking_ticks")
                .ok_or("missing berserker_viking_ticks")?
                .parse()
                .map_err(|_| "invalid berserker_viking_ticks")?,
        };
        if m.keys().any(|k| k.starts_with("berserker_")) {
            return Err(
                "unsupported Berserker field; absorbed-damage charging is not modeled".into(),
            );
        }
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        // A source-bound coefficient, not an adjustable fit to a recorded run.
        if self.kill_fraction != KILL_FRACTION || self.viking_ticks > 100_000_000 {
            return Err("invalid source-bound Berserker inputs".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct State {
    bank: f64,
    kills: u64,
    viking_activations: u64,
    viking_until: u64,
}
impl State {
    pub fn kill(&mut self, c: Config, spawn_attack: f64) -> Result<(), String> {
        let bank = self.bank + c.kill_fraction * spawn_attack;
        if !spawn_attack.is_finite() || spawn_attack < 0. || !bank.is_finite() {
            return Err("Berserker kill bank overflow or invalid spawn attack".into());
        }
        self.kills = self
            .kills
            .checked_add(1)
            .ok_or("Berserker kill count overflow")?;
        self.bank = bank;
        Ok(())
    }
    pub fn observe_save(&mut self, c: Config, saver: Saver, t: u64) {
        if saver == Saver::DeathDefy && c.viking_ticks > 0 {
            self.viking_activations += 1;
            self.viking_until = t.saturating_add(c.viking_ticks);
        }
    }
    fn cap(self, t: u64) -> f64 {
        if t < self.viking_until {
            VIKING_CAP
        } else {
            NORMAL_CAP
        }
    }
    pub fn factor(self, t: u64, reference_damage: f64) -> f64 {
        if reference_damage == 0. {
            1.
        } else {
            // Divide before capping to avoid overflowing (cap-1)*reference_damage.
            1. + (self.bank / reference_damage).min(self.cap(t) - 1.)
        }
    }
    pub fn snapshot(self, t: u64, reference_damage: f64) -> Metrics {
        Metrics {
            kills: self.kills,
            bank: self.bank,
            viking_activations: self.viking_activations,
            viking_until: self.viking_until,
            cap: self.cap(t),
            reference_damage,
            factor: self.factor(t, reference_damage),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub kills: u64,
    pub bank: f64,
    pub viking_activations: u64,
    pub viking_until: u64,
    pub cap: f64,
    pub reference_damage: f64,
    pub factor: f64,
}
impl Metrics {
    pub fn valid(self, kills: u64, death_defies: u64) -> bool {
        self.kills == kills
            && self.viking_activations <= death_defies
            && self.bank.is_finite()
            && self.bank >= 0.
            && self.reference_damage.is_finite()
            && self.reference_damage >= 0.
            && (self.cap == NORMAL_CAP || self.cap == VIKING_CAP)
            && self.factor.is_finite()
            && (1.0..=self.cap).contains(&self.factor)
    }
    pub fn json(self) -> String {
        format!("{{\"policy\":\"kill_only_spawn_attack\",\"mode\":\"farm\",\"absorbed_damage_charging\":false,\"kill_events\":{},\"bank_damage\":{},\"viking_activations\":{},\"viking_until_tick\":{},\"active_cap\":{},\"reference_damage\":{},\"factor\":{}}}", self.kills, self.bank, self.viking_activations, self.viking_until, self.cap, self.reference_damage, self.factor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        Config {
            kill_fraction: KILL_FRACTION,
            viking_ticks: 5,
        }
    }
    fn fields() -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("berserker_enabled", "true"),
            ("berserker_policy", "kill_only_spawn_attack"),
            ("berserker_mode", "farm"),
            ("berserker_kill_fraction", "0.001"),
            ("berserker_viking_ticks", "90000"),
        ])
    }
    #[test]
    fn missing_and_false_are_off_and_other_policies_reject() {
        assert!(Config::take(&mut BTreeMap::new()).unwrap().is_none());
        assert!(
            Config::take(&mut BTreeMap::from([("berserker_enabled", "false")]))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            Config::take(&mut fields()).unwrap().unwrap().viking_ticks,
            90000
        );
        for (key, value) in [
            ("berserker_mode", "tournament"),
            ("berserker_policy", "absorbed_damage"),
            ("berserker_wall_absorption", "true"),
            ("berserker_kill_fraction", "0.014"),
            ("berserker_kill_fraction", "NaN"),
            ("berserker_viking_ticks", "100000001"),
        ] {
            let mut m = fields();
            m.insert(key, value);
            assert!(Config::take(&mut m).is_err());
        }
    }
    #[test]
    fn kill_charge_is_bonus_damage_not_card_fraction() {
        let mut s = State::default();
        assert_eq!(s.factor(0, 100.), 1.);
        s.kill(config(), 1000.).unwrap();
        assert_eq!(s.bank, 1.); // NOT 0.014: the Vault coefficient already adds damage.
        assert_eq!(s.factor(0, 100.), 1.01);
        assert_eq!(s.snapshot(0, 100.).kills, 1);
        let before = s.snapshot(0, 100.);
        assert!(s.kill(config(), f64::INFINITY).is_err());
        assert_eq!(s.snapshot(0, 100.), before);
    }
    #[test]
    fn raised_cap_does_not_create_bank_and_only_dd_refreshes() {
        let mut s = State::default();
        s.kill(config(), 700_000.).unwrap();
        s.observe_save(config(), Saver::DeathDefy, 10);
        assert_eq!(s.factor(10, 100.), 8.); // A cap of500 does not manufacture extra bank.
        assert_eq!(s.cap(10), 500.);
        for saver in [
            Saver::Shield,
            Saver::SecondWind,
            Saver::Immune,
            Saver::None,
            Saver::Dead,
        ] {
            s.observe_save(config(), saver, 14);
        }
        assert_eq!((s.viking_activations, s.viking_until), (1, 15));
        assert_eq!(s.cap(15), 8.);
        s.observe_save(config(), Saver::DeathDefy, 14);
        assert_eq!((s.viking_activations, s.viking_until), (2, 19));
    }
    #[test]
    fn expiry_retains_bank_and_dynamic_base_zero_is_neutral() {
        let mut s = State::default();
        s.kill(config(), 50_000_000.).unwrap();
        assert_eq!(s.factor(0, 100.), 8.);
        s.observe_save(config(), Saver::DeathDefy, 10);
        assert_eq!(s.factor(14, 100.), 500.);
        assert_eq!(s.factor(15, 100.), 8.);
        assert_eq!(s.bank, 50_000.);
        assert_eq!(s.factor(14, 10_000.), 6.);
        assert_eq!(s.factor(14, 0.), 1.);
        s.observe_save(config(), Saver::DeathDefy, 20);
        assert_eq!(s.factor(20, 100.), 500.);
        let mut c = config();
        c.viking_ticks = 0;
        let mut off = State::default();
        off.observe_save(c, Saver::DeathDefy, 1);
        assert_eq!(off.viking_activations, 0);
    }
}
