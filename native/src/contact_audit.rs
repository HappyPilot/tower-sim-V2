//! Observational classifier for grouped LSS. A targeting frame is a sample,
//! not continuous time in range. Do not infer the absence of a hit merely
//! because the victim was never a possible main target (e.g. a bounce).
use crate::{
    attribution::{Ledger, Source},
    economy::Reward,
};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Exposure {
    in_main: bool,
    launch_in_main: bool,
    selected: bool,
}
impl Exposure {
    pub fn sample(&mut self, launching: bool) {
        self.in_main = true;
        self.launch_in_main |= launching;
    }
    pub fn selected(&mut self) {
        self.selected = true;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    no_main_sample: u64,
    no_launch: u64,
    not_selected: u64,
    selected_no_hit: u64,
    hit_without_main: u64,
    hit_with_main: u64,
    // Subsets, never added to the partition.
    no_main_sample_bh_damage: u64,
    no_main_sample_orb_contact: u64,
}
impl Counts {
    fn record(&mut self, r: &Reward) {
        let e = r.exposure;
        if r.projectile_seen {
            if e.in_main {
                self.hit_with_main += 1
            } else {
                self.hit_without_main += 1
            }
        } else if e.selected {
            self.selected_no_hit += 1;
        } else if e.launch_in_main {
            self.not_selected += 1;
        } else if e.in_main {
            self.no_launch += 1;
        } else {
            self.no_main_sample += 1;
            self.no_main_sample_bh_damage += u64::from(r.bh_damage_seen);
            self.no_main_sample_orb_contact += u64::from(r.orb_seen);
        }
    }
    fn hits(self) -> u64 {
        self.hit_with_main + self.hit_without_main
    }
    fn matches(self, n: u64) -> bool {
        self.no_main_sample_bh_damage <= self.no_main_sample
            && self.no_main_sample_orb_contact <= self.no_main_sample
            && self.no_main_sample
                + self.no_launch
                + self.not_selected
                + self.selected_no_hit
                + self.hits()
                == n
    }
    fn json(self, bh: bool, orbs: bool) -> String {
        let measured = |enabled: bool, n: u64| {
            if enabled {
                n.to_string()
            } else {
                String::from("null")
            }
        };
        format!(
            concat!(
                r#"{{"no_main_sample":{},"no_launch":{},"not_selected":{},"selected_no_hit":{},"hit_without_main":{},"hit_with_main":{},"#,
                r#""no_main_sample_bh_damage":{},"no_main_sample_orb_contact":{}}}"#
            ),
            self.no_main_sample,
            self.no_launch,
            self.not_selected,
            self.selected_no_hit,
            self.hit_without_main,
            self.hit_with_main,
            measured(bh, self.no_main_sample_bh_damage),
            measured(orbs, self.no_main_sample_orb_contact)
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Audit {
    deaths: [Counts; Source::ALL.len()],
    live: Counts,
}
impl Audit {
    pub fn death(&mut self, source: Source, r: &Reward) {
        self.deaths[source as usize].record(r);
    }
    pub fn snapshot<'a>(&self, live: impl Iterator<Item = &'a Reward>) -> Box<Self> {
        let mut audit = Box::new(self.clone());
        audit.live = Counts::default();
        for r in live {
            audit.live.record(r);
        }
        audit
    }
    pub fn valid(&self, ledger: &Ledger, remaining: usize, unique: u64) -> bool {
        self.live.matches(remaining as u64)
            && Source::ALL
                .iter()
                .all(|&s| self.deaths[s as usize].matches(ledger.row(s).kills))
            && self.deaths[Source::Projectile as usize].hits()
                == ledger.row(Source::Projectile).kills
            && self.deaths.iter().map(|c| c.hits()).sum::<u64>() + self.live.hits() == unique
    }
    pub fn json(&self, bh: bool, orbs: bool, ray: bool) -> String {
        let rows = Source::ALL
            .into_iter()
            .filter(|s| ray || *s != Source::DeathRay)
            .map(|s| {
                format!(
                    "\"{}\":{}",
                    s.name(),
                    self.deaths[s as usize].json(bh, orbs)
                )
            })
            .collect::<Vec<_>>();
        format!(
            r#"{{"deaths":{{{}}},"live":{}}}"#,
            rows.join(","),
            self.live.json(bh, orbs)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_overlap_counters_are_not_measured_zeros() {
        let a = Audit::default();
        let one = a.json(false, true, false);
        assert!(one.contains("\"no_main_sample_bh_damage\":null"));
        assert!(one.contains("\"no_main_sample_orb_contact\":0"));
        assert!(a
            .json(true, false, false)
            .contains("\"no_main_sample_orb_contact\":null"));
    }
    #[test]
    fn partitions_by_reach_launch_selection_and_actual_contact() {
        let mut a = Audit::default();
        let mut r = Reward {
            orb_seen: true,
            bh_damage_seen: true,
            ..Reward::default()
        };
        a.death(Source::Orb, &r);
        r.exposure.sample(false);
        a.death(Source::Orb, &r);
        r.exposure.sample(true);
        r.exposure.sample(false);
        a.death(Source::Orb, &r);
        r.exposure.selected();
        a.death(Source::Orb, &r);
        r.projectile_seen = true;
        a.death(Source::Orb, &r);
        r.exposure = Exposure::default();
        a.death(Source::Orb, &r);
        let row = a.deaths[Source::Orb as usize];
        assert_eq!(
            row,
            Counts {
                no_main_sample: 1,
                no_launch: 1,
                not_selected: 1,
                selected_no_hit: 1,
                hit_without_main: 1,
                hit_with_main: 1,
                no_main_sample_bh_damage: 1,
                no_main_sample_orb_contact: 1
            }
        );
        let mut l = Ledger::default();
        for _ in 0..6 {
            l.kill(Source::Orb);
        }
        assert!(a.valid(&l, 0, 2));
        assert!(!a.valid(&l, 0, 3));
        a.deaths[Source::Orb as usize].no_main_sample_bh_damage += 1;
        assert!(!a.valid(&l, 0, 2));
    }

    #[test]
    fn live_enemies_are_censored_and_repeated_snapshots_do_not_double_count() {
        let mut a = Audit::default();
        let mut l = Ledger::default();
        let r = Reward {
            projectile_seen: true,
            ..Default::default()
        };
        let live = [r, Reward::default()];
        let snapshot = a.snapshot(live.iter());
        assert_eq!(snapshot, a.snapshot(live.iter()));
        assert!(snapshot.valid(&l, 2, 1));
        assert!(!snapshot.valid(&l, 0, 1));
        assert!(a.valid(&l, 0, 0));
        a.death(Source::Projectile, &r);
        l.kill(Source::Projectile);
        assert!(a.valid(&l, 0, 1));
        let mut wrong = Ledger::default();
        wrong.kill(Source::Thorns);
        assert!(!a.valid(&wrong, 0, 1));
        a.death(Source::Projectile, &Reward::default());
        l.kill(Source::Projectile);
        assert!(!a.valid(&l, 0, 1));
    }
}
#[cfg(test)]
impl Audit {
    pub fn sampled_hits(&self) -> u64 {
        self.live.hit_with_main + self.deaths.iter().map(|c| c.hit_with_main).sum::<u64>()
    }
}
