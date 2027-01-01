//! Optional fixed-size survival diagnostics. No RNG, event scheduling or damage decisions.
use crate::{
    roster::Kind,
    v30::{HitResult, Saver},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Attack,
    VampireDrain,
    FleetParting,
}
impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Attack => "attack",
            Self::VampireDrain => "vampire_drain",
            Self::FleetParting => "fleet_parting",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Site {
    pub tick: u64,
    pub wave: usize,
    pub attacker_kind: Option<Kind>,
    pub attacker_id: Option<u64>,
    pub phase: Phase,
}
impl Site {
    fn valid(self, tick: u64, wave: usize) -> bool {
        self.tick <= tick && self.wave <= wave
    }
    fn json(self) -> String {
        let kind = self
            .attacker_kind
            .map_or_else(|| "null".to_owned(), |k| format!("\"{}\"", k.name()));
        let id = self
            .attacker_id
            .map_or_else(|| "null".to_owned(), |id| id.to_string());
        format!(
            "{{\"tick\":{},\"wave\":{},\"attacker_kind\":{},\"attacker_id\":{},\"phase\":\"{}\"}}",
            self.tick,
            self.wave,
            kind,
            id,
            self.phase.label()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Before {
    pub health: f64,
    pub raw_to_survival: f64,
    pub wall_standing: bool,
    pub shield_meter: u64,
    pub shield_locked_until: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fatal {
    pub site: Site,
    pub before: Before,
    pub hp_removed: f64,
}
impl Fatal {
    fn valid(self, tick: u64, wave: usize) -> bool {
        self.site.valid(tick, wave)
            && [
                self.before.health,
                self.before.raw_to_survival,
                self.hp_removed,
            ]
            .into_iter()
            .all(|v| v.is_finite() && v >= 0.)
            && self.hp_removed <= self.before.health
    }
    fn json(self) -> String {
        let mut text = self.site.json();
        text.pop();
        text.push_str(&format!(",\"health_before\":{},\"raw_to_survival\":{},\"hp_removed\":{},\"wall_standing_before\":{},\"shield_meter_before\":{},\"shield_locked_until_before\":{}}}",
            self.before.health, self.before.raw_to_survival, self.hp_removed,
            self.before.wall_standing, self.before.shield_meter, self.before.shield_locked_until));
        text
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Trace {
    pub first_shield: Option<Site>,
    pub first_death_defy: Option<Site>,
    pub first_second_wind: Option<Site>,
    pub fatal: Option<Fatal>,
}
impl Trace {
    pub fn observe(&mut self, site: Site, before: Before, hit: HitResult) {
        match hit.saver {
            Saver::Shield => {
                self.first_shield.get_or_insert(site);
            }
            Saver::DeathDefy => {
                self.first_death_defy.get_or_insert(site);
            }
            Saver::SecondWind => {
                self.first_second_wind.get_or_insert(site);
            }
            Saver::Dead => {
                self.fatal.get_or_insert(Fatal {
                    site,
                    before,
                    hp_removed: hit.damage,
                });
            }
            Saver::None | Saver::Immune => {}
        }
    }
    pub fn valid(
        self,
        dead: bool,
        tick: u64,
        wave: usize,
        shields: u64,
        defies: u64,
        winds: u64,
    ) -> bool {
        [
            (self.first_shield, shields),
            (self.first_death_defy, defies),
            (self.first_second_wind, winds),
        ]
        .into_iter()
        .all(|(site, count)| {
            site.is_some() == (count > 0) && site.is_none_or(|site| site.valid(tick, wave))
        }) && self.fatal.is_some() == dead
            && self.fatal.is_none_or(|fatal| fatal.valid(tick, wave))
    }
    pub fn json(self) -> String {
        let site = |v: Option<Site>| v.map_or_else(|| "null".to_owned(), Site::json);
        let fatal = self.fatal.map_or_else(|| "null".to_owned(), Fatal::json);
        format!("{{\"schema\":\"native-survival-trace-v1\",\"first_shield\":{},\"first_death_defy\":{},\"first_second_wind\":{},\"fatal\":{}}}",
            site(self.first_shield), site(self.first_death_defy), site(self.first_second_wind), fatal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context(tick: u64) -> (Site, Before) {
        (
            Site {
                tick,
                wave: 1,
                attacker_kind: Some(Kind::Ray),
                attacker_id: Some(7),
                phase: Phase::Attack,
            },
            Before {
                health: 100.,
                raw_to_survival: 200.,
                wall_standing: false,
                shield_meter: 20,
                shield_locked_until: 0,
            },
        )
    }
    #[test]
    fn survival_trace_first_events_are_not_overwritten_and_fatal_is_separate() {
        let mut trace = Trace::default();
        for (tick, saver) in [
            (0, Saver::Shield),
            (2, Saver::Shield),
            (3, Saver::DeathDefy),
            (4, Saver::SecondWind),
            (5, Saver::Dead),
            (7, Saver::Dead),
        ] {
            let (site, before) = context(tick);
            trace.observe(
                site,
                before,
                HitResult {
                    saver,
                    damage: if saver == Saver::Dead { 100. } else { 0. },
                    dome_blocked: 0.,
                },
            );
        }
        assert_eq!(trace.first_shield.unwrap().tick, 0);
        assert_eq!(trace.first_death_defy.unwrap().tick, 3);
        assert_eq!(trace.first_second_wind.unwrap().tick, 4);
        assert_eq!(trace.fatal.unwrap().site.tick, 5);
        assert!(trace.valid(true, 7, 1, 2, 1, 1));
        assert!(!trace.valid(false, 7, 1, 2, 1, 1));
        assert!(!trace.valid(true, 7, 1, 0, 1, 1));
    }
    #[test]
    fn survival_trace_immune_none_and_unobserved_events_remain_null() {
        let mut trace = Trace::default();
        let (site, before) = context(0);
        for saver in [Saver::None, Saver::Immune] {
            trace.observe(
                site,
                before,
                HitResult {
                    saver,
                    damage: 0.,
                    dome_blocked: 0.,
                },
            );
        }
        assert_eq!(trace, Trace::default());
        assert!(trace.valid(false, 0, 0, 0, 0, 0));
        assert_eq!(
            trace.json(),
            r#"{"schema":"native-survival-trace-v1","first_shield":null,"first_death_defy":null,"first_second_wind":null,"fatal":null}"#
        );
    }
}
