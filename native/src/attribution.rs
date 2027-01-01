//! Own-model accounting. These counters are not claimed to have game report semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Projectile,
    ChainLightning,
    Smite,
    Orb,
    OrbitalAugment,
    Thorns,
    GarlicThorns,
    BlackHole,
    Consume,
    PoisonSwamp,
    SmartMissiles,
    DeathWave,
    InnerLandMines,
    FlameBot,
    GuardianAttack,
    Nuke,
    SecondWindBlast,
    DroppedLandMines,
    DeathRay,
}
impl Source {
    pub(crate) const ALL: [Self; 19] = [
        Self::Projectile,
        Self::ChainLightning,
        Self::Smite,
        Self::Orb,
        Self::OrbitalAugment,
        Self::Thorns,
        Self::GarlicThorns,
        Self::BlackHole,
        Self::Consume,
        Self::PoisonSwamp,
        Self::SmartMissiles,
        Self::DeathWave,
        Self::InnerLandMines,
        Self::FlameBot,
        Self::GuardianAttack,
        Self::Nuke,
        Self::SecondWindBlast,
        Self::DroppedLandMines,
        Self::DeathRay,
    ];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Projectile => "projectile",
            Self::ChainLightning => "chain_lightning",
            Self::Smite => "smite",
            Self::Orb => "orb",
            Self::OrbitalAugment => "orbital_augment",
            Self::Thorns => "thorns",
            Self::GarlicThorns => "garlic_thorns",
            Self::BlackHole => "black_hole",
            Self::Consume => "consume",
            Self::PoisonSwamp => "poison_swamp",
            Self::SmartMissiles => "smart_missiles",
            Self::DeathWave => "death_wave",
            Self::InnerLandMines => "inner_land_mines",
            Self::FlameBot => "flame_bot",
            Self::GuardianAttack => "guardian_attack",
            Self::Nuke => "nuke",
            Self::SecondWindBlast => "second_wind_blast",
            Self::DroppedLandMines => "dropped_land_mines",
            Self::DeathRay => "death_ray",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Row {
    pub kills: u64,
    pub hp_removed: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ledger([Row; Source::ALL.len()]);
impl Ledger {
    pub fn hit(&mut self, source: Source, damage: f64) {
        self.0[source as usize].hp_removed += damage;
    }
    pub fn kill(&mut self, source: Source) {
        self.0[source as usize].kills += 1;
    }
    pub fn row(&self, source: Source) -> Row {
        self.0[source as usize]
    }
    pub fn valid(&self, total_kills: u64) -> bool {
        self.0.iter().map(|r| r.kills).sum::<u64>() == total_kills
            && self
                .0
                .iter()
                .all(|r| r.hp_removed.is_finite() && r.hp_removed >= 0.)
    }
    pub fn json(
        &self,
        uw: bool,
        ordnance: bool,
        economy: bool,
        support: bool,
        control: bool,
        extra: bool,
        active_cards: bool,
        second_wind_blast: bool,
        dropped_mines: bool,
        death_ray: bool,
    ) -> String {
        let rows = Source::ALL
            .into_iter()
            .filter(|s| {
                (*s as usize)
                    < if economy {
                        12
                    } else if ordnance {
                        11
                    } else if uw {
                        9
                    } else {
                        7
                    }
                    || support && *s == Source::InnerLandMines
                    || control && *s == Source::FlameBot
                    || extra && *s == Source::GuardianAttack
                    || active_cards && *s == Source::Nuke
                    || second_wind_blast && *s == Source::SecondWindBlast
                    || dropped_mines && *s == Source::DroppedLandMines
                    || death_ray && *s == Source::DeathRay
            })
            .map(|s| {
                let r = self.row(s);
                format!(
                    "\"{}\":{{\"kills\":{},\"hp_removed\":{}}}",
                    s.name(),
                    r.kills,
                    r.hp_removed
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"scope\":\"exclusive-last-hit;clipped-hp-removed;own-model-only\",\"sources\":{{{rows}}}}}")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_and_damage_separate() {
        let mut l = Ledger::default();
        l.hit(Source::Projectile, 10.);
        l.hit(Source::Smite, 5.);
        l.kill(Source::Smite);
        assert!(l.valid(1));
        assert!(!l.valid(2));
        assert_eq!(
            l.row(Source::Projectile),
            Row {
                kills: 0,
                hp_removed: 10.
            }
        );
        assert_eq!(
            l.row(Source::Smite),
            Row {
                kills: 1,
                hp_removed: 5.
            }
        );
        assert!(l
            .json(false, false, false, false, false, false, false, false, false, false)
            .contains("clipped-hp-removed"));
    }
}
