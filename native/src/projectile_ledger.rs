//! Passive grouped projectile diagnostics. No RNG, HP or targeting writes.
//! Cells are disjoint by Demon Mode and Spotlight state at the contact.
use crate::roster::Kind;

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ledger {
    rows: [Row; 4],
    targets: [[[[StrikeRow; 2]; 4]; 2]; 14],
    strike: [StrikeRow; 2],
    pub strike_on_at_frame: bool,
    report: Option<f64>,
    pub first_swamp_contacts: u64,
}
#[derive(Default, Debug, Clone, Copy, PartialEq)]
struct Row {
    groups: u64,
    hits: u64,
    kills: u64,
    super_groups: u64,
    shielded: u64,
    pre_rend: f64,
    potential: f64,
    removed: f64,
    rend_extra: f64,
    excess: f64,
    mark_extra: f64,
}
#[derive(Default, Debug, Clone, Copy, PartialEq)]
struct StrikeRow {
    groups: u64,
    hits: u64,
    pre_rend: f64,
    potential: f64,
    removed: f64,
}

pub(crate) struct Hit {
    pub demon: bool,
    pub lit: bool,
    pub super_crit: bool,
    pub shielded: bool,
    pub hits: u32,
    pub killed: bool,
    pub base: f64,
    pub offered: f64,
    pub without_rend: f64,
    pub stack: f64,
    pub removed: f64,
}
impl Ledger {
    pub fn new(enabled: bool) -> Self {
        Self {
            report: enabled.then_some(0.),
            ..Self::default()
        }
    }
    pub fn add(&mut self, x: Hit) {
        // v30 report credits a fraction of capped HP on lethal and
        // surviving hits. Keep the historical marginal-HP counter separate.
        if let Some(total) = &mut self.report {
            *total += x.removed - x.removed / f64::from((x.stack as f32).max(1.));
        }
        let group = &mut self.strike[usize::from(self.strike_on_at_frame)];
        group.groups += 1;
        group.hits += u64::from(x.hits);
        group.pre_rend += x.base;
        group.potential += x.offered;
        group.removed += x.removed;
        let i = usize::from(x.demon) * 2 + usize::from(x.lit);
        let m = &mut self.rows[i];
        m.groups += 1;
        m.hits += u64::from(x.hits);
        m.kills += u64::from(x.killed);
        m.super_groups += u64::from(x.super_crit);
        m.shielded += u64::from(x.shielded);
        m.pre_rend += x.base;
        m.potential += x.offered;
        m.removed += x.removed;
        m.rend_extra += (x.removed - x.without_rend).max(0.);
        m.excess += (x.offered - x.removed).max(0.);
        m.mark_extra += (x.removed - x.offered).max(0.);
    }
    /// Groups by resolved radius relative to the simulator range. Repeat
    /// means a previous frame already credited this enemy as contacted.
    pub fn record_target(
        &mut self,
        kind: Option<Kind>,
        repeat: bool,
        distance2_in_ranges: f64,
        x: &Hit,
    ) {
        let k = kind.map_or(Kind::ALL.len(), |k| k as usize);
        let d = [0.25, 1., 2.25]
            .into_iter()
            .filter(|&edge| distance2_in_ranges >= edge)
            .count();
        let m = &mut self.targets[k][usize::from(repeat)][d][usize::from(x.lit)];
        m.groups += 1;
        m.hits += u64::from(x.hits);
        m.pre_rend += x.base;
        m.potential += x.offered;
        m.removed += x.removed;
    }
    fn targets_json(&self) -> String {
        let mut rows = Vec::new();
        for (k, by_repeat) in self.targets.iter().enumerate() {
            for (r, by_distance) in by_repeat.iter().enumerate() {
                for (d, by_light) in by_distance.iter().enumerate() {
                    for (l, m) in by_light.iter().enumerate().filter(|(_, m)| m.groups > 0) {
                        let kind = Kind::ALL.get(k).map_or("Unknown", |v| v.name());
                        rows.push(format!(r#"{{"kind":"{kind}","previous_contact":{},"distance_bucket":{d},"spotlight":{},"groups":{},"hits":{},"pre_rend":{},"potential":{},"hp_removed":{}}}"#,
                            r == 1, l == 1, m.groups, m.hits, m.pre_rend, m.potential, m.removed));
                    }
                }
            }
        }
        format!(
            r#"{{"range_units_edges":[0.5,1,1.5],"rows":[{}]}}"#,
            rows.join(",")
        )
    }
    pub fn valid(&self, groups: u64, hits: u64, kills: u64, hp: f64) -> bool {
        let close = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.max(y).max(1.);
        self.report
            .is_none_or(|v| v.is_finite() && v >= 0. && (v <= hp || close(v, hp)))
            && self.rows.iter().all(|m| {
                m.kills <= m.groups
                    && m.groups <= m.hits
                    && m.super_groups <= m.groups
                    && m.shielded <= m.groups
                    && [
                        m.pre_rend,
                        m.potential,
                        m.removed,
                        m.rend_extra,
                        m.excess,
                        m.mark_extra,
                    ]
                    .into_iter()
                    .all(|v| v.is_finite() && v >= 0.)
                    && m.rend_extra <= m.removed
                    && close(m.potential + m.mark_extra, m.removed + m.excess)
            })
            && self.rows.iter().map(|x| x.groups).sum::<u64>() == groups
            && self.rows.iter().map(|x| x.hits).sum::<u64>() == hits
            && self.rows.iter().map(|x| x.kills).sum::<u64>() == kills
            && close(self.rows.iter().map(|x| x.removed).sum(), hp)
            && self.strike.iter().map(|x| x.groups).sum::<u64>() == groups
            && self.strike.iter().map(|x| x.hits).sum::<u64>() == hits
            && self.strike.iter().all(|x| {
                [x.pre_rend, x.potential, x.removed]
                    .into_iter()
                    .all(|v| v.is_finite() && v >= 0.)
            })
            && close(
                self.strike.iter().map(|x| x.pre_rend).sum(),
                self.rows.iter().map(|x| x.pre_rend).sum(),
            )
            && close(
                self.strike.iter().map(|x| x.potential).sum(),
                self.rows.iter().map(|x| x.potential).sum(),
            )
            && close(self.strike.iter().map(|x| x.removed).sum(), hp)
    }
    pub fn json(&self) -> String {
        let mut rows = Vec::new();
        for (i, m) in self.rows.iter().enumerate() {
            rows.push(format!(r#"{{"demon":{},"spotlight":{},"groups":{},"hits":{},"kills":{},"super_groups":{},"shielded":{},"pre_rend":{},"potential":{},"hp_removed":{},"rend_extra_hp":{},"excess":{},"mark_extra":{}}}"#,i>=2,i%2==1,m.groups,m.hits,m.kills,m.super_groups,m.shielded,m.pre_rend,m.potential,m.removed,m.rend_extra,m.excess,m.mark_extra));
        }
        let strike = self.strike.iter().enumerate().map(|(i, m)| {
            format!(r#"{{"active_at_frame":{},"groups":{},"hits":{},"pre_rend":{},"potential":{},"hp_removed":{}}}"#,
                i == 1, m.groups, m.hits, m.pre_rend, m.potential, m.removed)
        }).collect::<Vec<_>>().join(",");
        let extra = self
            .report
            .map(|value| format!(r#","source_rend_credit":{}"#, value))
            .unwrap_or_default();
        format!(
            r#"{{"scope":"grouped-contact","nativeForecastReady":false,"first_swamp_contacts":{},"rows":[{}],"amplifying_strike":[{strike}],"target_distribution":{}{extra}}}"#,
            self.first_swamp_contacts,
            rows.join(","),
            self.targets_json()
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_distribution_partitions_repeats_and_range_boundaries() {
        let mut ledger = Ledger::default();
        let hit = Hit {
            demon: false,
            lit: true,
            super_crit: false,
            shielded: false,
            hits: 3,
            killed: false,
            base: 4.,
            offered: 8.,
            without_rend: 4.,
            stack: 2.,
            removed: 8.,
        };
        for (i, d2) in [0.249, 0.25, 1., 2.25].into_iter().enumerate() {
            ledger.record_target(Some(Kind::Fast), i > 0, d2, &hit);
            let row = ledger.targets[Kind::Fast as usize][usize::from(i > 0)][i][1];
            assert_eq!(
                (row.groups, row.hits, row.pre_rend, row.removed),
                (1, 3, 4., 8.)
            );
        }
        ledger.record_target(None, false, 0., &hit);
        assert!(ledger.targets_json().contains(r#""kind":"Unknown""#));
        assert!(ledger.targets_json().contains(r#""kind":"Fast""#));
    }
    #[test]
    fn reported_credit_partitions_capped_hp_including_on_overkill() {
        let mut x = Ledger::new(true);
        let hit = |base, stack, removed| Hit {
            demon: false,
            lit: false,
            super_crit: false,
            shielded: false,
            hits: 1,
            killed: removed < base * stack,
            base,
            stack,
            offered: base * stack,
            without_rend: f64::min(base, removed),
            removed,
        };
        x.add(hit(100., 4., 12.));
        assert_eq!(x.report, Some(9.));
        assert_eq!(x.rows[0].rend_extra, 0.);
        x.add(hit(5., 4., 20.));
        x.add(hit(3., 1., 3.));
        assert_eq!(x.report, Some(24.));
        assert_eq!(x.rows[0].rend_extra, 15.);
        assert!(x.valid(3, 3, 1, 35.));
        assert!(x.json().contains("source_rend_credit"));
        assert!(!Ledger::default().json().contains("source_rend_credit"));
    }
    #[test]
    fn separates_capped_damage_from_mark_extra_and_checks_conservation() {
        let mut x = Ledger::default();
        let hit = |demon, lit, offered, removed| Hit {
            demon,
            lit,
            super_crit: true,
            shielded: false,
            hits: 4,
            killed: true,
            base: 5.,
            stack: 10.,
            offered,
            without_rend: if lit { 5. } else { removed },
            removed,
        };
        x.strike_on_at_frame = true;
        x.add(hit(true, true, 50., 12.));
        x.strike_on_at_frame = false;
        x.add(hit(false, false, 5., 100.));
        assert_eq!(x.strike[0].removed, 100.);
        assert_eq!(x.strike[1].potential, 50.);
        assert!(x.valid(2, 8, 2, 112.));
        assert_eq!(x.rows[3].excess, 38.);
        assert_eq!(x.rows[3].rend_extra, 7.);
        assert_eq!(x.rows[0].mark_extra, 95.);
        assert!(!x.valid(2, 8, 1, 112.));
        x.rows[3].potential = f64::NAN;
        assert!(!x.valid(2, 8, 2, 112.));
    }
}
