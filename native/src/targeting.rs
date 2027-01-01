//! Source-bound target priority order shared by main shots and Sentry.
//! Priority ids: 0 Closest, 1 Basic, 2 Fast, 3 Tank, 4 Ranged, 5 Boss,
//! 6 Spotlight, 7 Protector, 8 Elites, 9 Fleets.
//! Closest is a catch-all: priorities after it cannot win.
use crate::roster::Kind;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Config {
    kind_rank: [u8; 13],
    spotlight_rank: u8,
}

impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("target_priority_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid target_priority_enabled".into()),
        }
        let order = m
            .remove("target_priority_order")
            .ok_or("missing target_priority_order")?;
        Ok(Some(Self::parse_order(order)?))
    }

    pub fn parse_order(text: &str) -> Result<Self, String> {
        let mut rank = [u8::MAX; 10];
        let mut count = 0;
        for (i, token) in text.split(',').enumerate() {
            let token = token.trim().as_bytes();
            if i >= rank.len() || token.len() != 1 || !token[0].is_ascii_digit() {
                return Err("target_priority_order must be a permutation of 0..9".into());
            }
            let id = (token[0] - b'0') as usize;
            if rank[id] != u8::MAX {
                return Err("duplicate target priority".into());
            }
            rank[id] = i as u8;
            count += 1;
        }
        if count != rank.len() {
            return Err("target_priority_order must contain all ten priorities".into());
        }
        // Priority ids differ from both native Kind and save enemy-type ids:
        // save enemy 3 (Boss) maps to priority 5; enemy 4 (Ranged) to priority 4.
        let mut kind_rank = [rank[0]; 13];
        for kind in Kind::ALL {
            let bucket = match kind {
                Kind::Basic => 1,
                Kind::Fast => 2,
                Kind::Tank => 3,
                Kind::Boss => 5,
                Kind::Ranged => 4,
                Kind::Protector => 7,
                Kind::Ray | Kind::Vampire | Kind::Scatter | Kind::ScatterChild => 8,
                Kind::Saboteur | Kind::Commander | Kind::Overcharge => 9,
            };
            kind_rank[kind as usize] = rank[bucket].min(rank[0]);
        }
        Ok(Self {
            kind_rank,
            spotlight_rank: rank[6].min(rank[0]),
        })
    }

    fn base_rank(self, kind: Option<Kind>, boss: bool) -> u8 {
        let kind = kind.unwrap_or(if boss { Kind::Boss } else { Kind::Basic });
        self.kind_rank[kind as usize]
    }

    /// Avoid computing beam geometry when illumination cannot improve this
    /// enemy's category rank. This does not change Spotlight damage handling.
    pub fn needs_spotlight(self, kind: Option<Kind>, boss: bool) -> bool {
        self.spotlight_rank < self.base_rank(kind, boss)
    }

    /// Smaller is preferred. The caller keeps its existing distance/id tie
    /// break, range eligibility, alive checks and shot-in-flight policy.
    pub fn rank(self, kind: Option<Kind>, boss: bool, lit: bool) -> u8 {
        let base = self.base_rank(kind, boss);
        if lit {
            base.min(self.spotlight_rank)
        } else {
            base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_priority_recorded_order_covers_all_enemy_types() {
        let c = Config::parse_order("9,8,2,4,7,3,6,5,1,0").unwrap();
        for (kind, rank) in [
            (Kind::Basic, 8),
            (Kind::Fast, 2),
            (Kind::Tank, 5),
            (Kind::Ranged, 3),
            (Kind::Protector, 4),
            (Kind::Boss, 7),
            (Kind::Ray, 1),
            (Kind::Vampire, 1),
            (Kind::Scatter, 1),
            (Kind::ScatterChild, 1),
            (Kind::Saboteur, 0),
            (Kind::Commander, 0),
            (Kind::Overcharge, 0),
        ] {
            assert_eq!(c.rank(Some(kind), false, false), rank);
        }
        assert_eq!(c.rank(None, false, false), 8);
        assert_eq!(c.rank(None, true, false), 7);
    }

    #[test]
    fn target_priority_spotlight_can_improve_but_not_worsen_a_category() {
        let c = Config::parse_order("9,8,2,4,7,3,6,5,1,0").unwrap();
        assert_eq!(c.rank(Some(Kind::Basic), false, true), 6);
        assert_eq!(c.rank(Some(Kind::Boss), true, true), 6);
        assert_eq!(c.rank(Some(Kind::Ranged), false, true), 3);
        assert_eq!(c.rank(Some(Kind::Fast), false, true), 2);
        assert_eq!(c.rank(Some(Kind::Ray), false, true), 1);
        assert!(c.needs_spotlight(Some(Kind::Basic), false));
        assert!(!c.needs_spotlight(Some(Kind::Ray), false));
        assert!(c.needs_spotlight(Some(Kind::Boss), true));
        assert!(!c.needs_spotlight(Some(Kind::Ranged), false));
    }

    #[test]
    fn target_priority_closest_ends_the_order() {
        let c = Config::parse_order("0,6,9,8,7,5,4,3,2,1").unwrap();
        for kind in Kind::ALL {
            assert_eq!(c.rank(Some(kind), false, false), 0);
            assert_eq!(c.rank(Some(kind), false, true), 0);
            assert!(!c.needs_spotlight(Some(kind), false));
        }
        let c = Config::parse_order("5,0,6,9,8,7,4,3,2,1").unwrap();
        assert_eq!(c.rank(Some(Kind::Boss), true, false), 0);
        assert_eq!(c.rank(Some(Kind::Fast), false, false), 1);
        assert_eq!(c.rank(Some(Kind::Fast), false, true), 1);
    }

    #[test]
    fn target_priority_rejects_ambiguous_orders() {
        for bad in [
            "",
            "9,8,2,4,7,3,6,5,1",
            "9,8,2,4,7,3,6,5,1,1",
            "9,8,2,4,7,3,6,5,1,0,0",
            "9,8,2,4,7,3,6,5,1,-1",
            "9,8,2,4,7,3,6,5,1,10",
            "9,8,2,4,7,3,6,5,1,0.0",
            "9,8,2,4,7,3,6,5,1,+0",
            "9,8,2,4,7,3,6,5,1,",
        ] {
            assert!(Config::parse_order(bad).is_err(), "accepted {bad}");
        }
        assert!(Config::parse_order("9, 8, 2, 4, 7, 3, 6, 5, 1, 0").is_ok());
    }

    #[test]
    fn target_priority_config_is_explicit_and_leaves_disabled_order_unknown() {
        let mut m = BTreeMap::new();
        assert!(Config::take(&mut m).unwrap().is_none());
        m.insert("target_priority_enabled", "false");
        m.insert("target_priority_order", "9,8,2,4,7,3,6,5,1,0");
        assert!(Config::take(&mut m).unwrap().is_none());
        assert!(m.contains_key("target_priority_order"));
        m.insert("target_priority_enabled", "true");
        let c = Config::take(&mut m).unwrap().unwrap();
        assert!(m.is_empty());
        assert_eq!(c.rank(Some(Kind::Overcharge), false, false), 0);
        m.insert("target_priority_enabled", "true");
        assert!(Config::take(&mut m).is_err());
        m.insert("target_priority_enabled", "TRUE");
        assert!(Config::take(&mut m).is_err());
    }
}
