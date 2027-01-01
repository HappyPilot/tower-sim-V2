//! Versioned explicit spawn trace, with effective per-enemy inputs in field units.
//! This is NOT a game spawn distribution generator. Unsupported types are rejected.
use crate::spatial::{Config, Kinematics};
use std::{fs, io::Read};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Basic,
    Fast,
    Tank,
    Ranged,
    Protector,
    Boss,
    Ray,
    Vampire,
    Scatter,
    ScatterChild,
    Saboteur,
    Commander,
    Overcharge,
}
impl Kind {
    pub const ALL: [Self; 13] = [
        Self::Basic,
        Self::Fast,
        Self::Tank,
        Self::Ranged,
        Self::Protector,
        Self::Boss,
        Self::Ray,
        Self::Vampire,
        Self::Scatter,
        Self::ScatterChild,
        Self::Saboteur,
        Self::Commander,
        Self::Overcharge,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Fast => "Fast",
            Self::Tank => "Tank",
            Self::Ranged => "Ranged",
            Self::Protector => "Protector",
            Self::Boss => "Boss",
            Self::Ray => "Ray",
            Self::Vampire => "Vampire",
            Self::Scatter => "Scatter",
            Self::ScatterChild => "ScatterChild",
            Self::Saboteur => "Saboteur",
            Self::Commander => "Commander",
            Self::Overcharge => "Overcharge",
        }
    }
    fn parse(s: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|k| k.name() == s)
            .ok_or_else(|| format!("unsupported enemy type: {s}"))
    }
    pub fn normal(self) -> bool {
        matches!(
            self,
            Self::Basic | Self::Fast | Self::Tank | Self::Ranged | Self::Protector
        )
    }
    pub fn fleet(self) -> bool {
        matches!(self, Self::Saboteur | Self::Commander | Self::Overcharge)
    }
    pub fn ranged(self) -> bool {
        matches!(
            self,
            Self::Ranged | Self::Ray | Self::Commander | Self::Overcharge
        )
    }
    pub fn bh_immune(self) -> bool {
        self.fleet()
            || matches!(
                self,
                Self::Boss | Self::Ray | Self::Vampire | Self::Scatter | Self::ScatterChild
            )
    }
    pub fn kb_immune(self) -> bool {
        matches!(self, Self::Boss | Self::Ray)
    }
    pub fn orb_immune(self) -> bool {
        self.fleet()
            || matches!(
                self,
                Self::Protector | Self::Ray | Self::Vampire | Self::Scatter | Self::ScatterChild
            )
    }
    pub fn cap(self) -> usize {
        if self.fleet() {
            10
        } else if self == Self::ScatterChild {
            20
        } else if matches!(self, Self::Ray | Self::Vampire | Self::Scatter) {
            8
        } else if self == Self::Boss || self == Self::Protector {
            10
        } else {
            120
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spawn {
    pub tick: u64,
    pub kind: Kind,
    pub hp_mult: f64,
    pub attack_mult: f64,
    pub speed: f64,
    pub mass: f64,
    pub stop: f64,
    pub windup: u64,
    pub interval: u64,
    pub shield_radius: f64,
    pub shield_damage: f64,
    pub shield_thorns: f64,
}
impl Spawn {
    pub fn motion(self) -> Kinematics {
        Kinematics {
            speed: self.speed,
            stop: self.stop,
            mass: self.mass,
            bh_immune: self.kind.bh_immune(),
            kb_immune: self.kind.kb_immune(),
            allow_held_attack: self.kind == Kind::Ranged,
        }
    }
    fn validate(self, g: Config, horizon: u64) -> Result<Self, String> {
        if self.kind == Kind::ScatterChild {
            return Err("Scatter children are derived, not external spawns".into());
        }
        if matches!(self.kind, Kind::Vampire | Kind::Scatter) && g.elite.is_none() {
            return Err("elite parameters required".into());
        }
        if self.tick >= horizon
            || self.windup > 1000000
            || !(1..=1000000).contains(&self.interval)
            || [
                self.hp_mult,
                self.attack_mult,
                self.speed,
                self.mass,
                self.stop,
            ]
            .iter()
            .any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
            || self.mass < 1e-6
            || self.stop < g.contact_radius
            || self.stop > g.range
            || (!self.kind.ranged() && self.stop != g.contact_radius)
            || !self.shield_radius.is_finite()
            || self.shield_radius < 0.
            || self.shield_radius > 1e6
            || [self.shield_damage, self.shield_thorns]
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1.).contains(v))
        {
            return Err("invalid typed spawn inputs".into());
        }
        if self.kind == Kind::Protector {
            if self.shield_radius <= 0. {
                return Err("protector needs explicit positive shield radius".into());
            }
        } else if self.shield_radius != 0. || self.shield_damage != 1. || self.shield_thorns != 1. {
            return Err("shield parameters on non-protector".into());
        }
        Ok(self)
    }
}
const HEADER:&str="tick\tkind\thp_multiplier\tattack_multiplier\tspeed_per_tick\tmass\tstop_radius\tfirst_attack_delay\tattack_interval\tshield_radius\tshield_damage_multiplier\tshield_thorns_multiplier";
// Resource bounds only: these do not change spawn sampling or combat semantics.
// Keep input bytes and row allocations finite, including files that grow while read.
const MAX_ROSTER_ROWS: usize = 2_500_000;
const MAX_ROSTER_INPUT_BYTES: usize = 256 * 1024 * 1024;

fn read_roster_text(reader: impl Read, max_bytes: usize) -> Result<String, String> {
    let mut text = String::new();
    reader
        .take(max_bytes as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > max_bytes {
        return Err("typed roster input too large".into());
    }
    Ok(text)
}

#[derive(Clone, Debug)]
pub(crate) struct Plan(Vec<Spawn>, Option<(u64, usize, usize, u64)>);
impl Plan {
    pub fn load(path: &str, g: Config, horizon: u64) -> Result<Self, String> {
        let file = fs::File::open(path).map_err(|e| e.to_string())?;
        if file.metadata().map_err(|e| e.to_string())?.len() > MAX_ROSTER_INPUT_BYTES as u64 {
            return Err("typed roster input too large".into());
        }
        let text = read_roster_text(file, MAX_ROSTER_INPUT_BYTES)?;
        Self::parse(&text, g, horizon)
    }
    pub fn parse(text: &str, g: Config, horizon: u64) -> Result<Self, String> {
        Self::parse_bounded(text, g, horizon, MAX_ROSTER_ROWS, MAX_ROSTER_INPUT_BYTES)
    }
    fn parse_bounded(
        text: &str,
        g: Config,
        horizon: u64,
        max_rows: usize,
        max_bytes: usize,
    ) -> Result<Self, String> {
        if text.len() > max_bytes {
            return Err("typed roster input too large".into());
        }
        let mut lines = text.lines();
        let first = lines.next();
        let fleet = first == Some("fleet-roster-v1");
        if (if fleet { lines.next() } else { first }) != Some(HEADER) {
            return Err("typed roster header mismatch".into());
        }
        let row_count = lines.clone().count();
        if row_count > max_rows {
            return Err("typed roster too large".into());
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(row_count)
            .map_err(|_| "typed roster allocation failed".to_string())?;
        for (i, line) in lines.enumerate() {
            let a: Vec<_> = line.split('\t').collect();
            if a.len() != 12 {
                return Err(format!("bad typed roster row {}", i + 1));
            }
            let err = || format!("invalid typed roster value row {}", i + 1);
            let f = |j: usize| a[j].parse::<f64>().map_err(|_| err());
            let u = |j: usize| a[j].parse::<u64>().map_err(|_| err());
            let row = Spawn {
                tick: u(0)?,
                kind: Kind::parse(a[1])?,
                hp_mult: f(2)?,
                attack_mult: f(3)?,
                speed: f(4)?,
                mass: f(5)?,
                stop: f(6)?,
                windup: u(7)?,
                interval: u(8)?,
                shield_radius: f(9)?,
                shield_damage: f(10)?,
                shield_thorns: f(11)?,
            }
            .validate(g, horizon)?;
            if row.kind.fleet() && !fleet {
                return Err("fleet-roster-v1 marker required".into());
            }
            if rows.last().is_some_and(|p: &Spawn| p.tick > row.tick) {
                return Err("typed spawn times must be sorted".into());
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err("empty typed roster".into());
        }
        Ok(Self(rows, None))
    }
    pub fn summon_templates(&self) -> Result<[Spawn; 4], String> {
        let mut out = Vec::new();
        for k in crate::extra::SUMMON_KINDS {
            let row = self
                .0
                .iter()
                .find(|r| r.kind == k)
                .copied()
                .ok_or("Summon requires all four ordinary trace templates")?;
            out.push(row);
        }
        out.try_into()
            .map_err(|_| "Summon template mismatch".into())
    }
    pub fn has_fleet(&self) -> bool {
        self.0.iter().any(|r| r.kind.fleet())
    }
    pub fn validate_progression(
        &self,
        p: crate::progression::Config,
        cycle: u64,
        limit: usize,
    ) -> Result<(), String> {
        p.validate(cycle)?;
        if p.sprint_stop_on_save {
            return Err("dynamic sprint cancellation requires procedural roster; typed sprint boss rows unresolved".into());
        }
        if self.has_fleet() {
            return Err(
                "fleet trace with logical wave progression not supported: relocation unresolved"
                    .into(),
            );
        }
        if !(1..=10000).contains(&limit) {
            return Err("invalid progression roster horizon".into());
        }
        if self.1 == Some((cycle, limit, p.sprint_until, p.spawn_ticks)) {
            return Ok(());
        }
        let mut bosses = vec![0usize; limit + 1];
        for row in &self.0 {
            if row.tick % cycle >= p.spawn_ticks {
                return Err("roster spawn during cooldown".into());
            }
            let w = (row.tick / cycle + 1) as usize;
            if w > limit {
                return Err("roster outside progression horizon".into());
            }
            if row.kind == Kind::Boss {
                bosses[w] += 1;
            }
        }
        if p.sprint_until > 1 {
            let mut w = 1;
            while w <= limit {
                if bosses[w] != 1 {
                    return Err(format!("sprint landing {w} needs one explicit boss row"));
                }
                if w >= p.sprint_until {
                    break;
                }
                w = ((w / 10 + 1) * 10).min(p.sprint_until);
            }
        }
        Ok(())
    }
    /// A preselected trace can be legal for a different skip sequence.
    /// Re-evaluate the actual landings for each seed, outside the geometry cache.
    pub fn check_protectors(
        &self,
        p: crate::progression::Config,
        cycle: u64,
        limit: usize,
        seed: u64,
        spacing: usize,
    ) -> Result<(), String> {
        let (_, landings) = crate::progression::plan_to(p, limit, seed, true);
        let mut active = vec![false; limit + 1];
        for w in landings {
            active[w] = true;
        }
        let mut last = 0;
        let mut base = None;
        for row in &self.0 {
            if row.kind != Kind::Protector {
                continue;
            }
            let w = (row.tick / cycle + 1) as usize;
            if !*active.get(w).ok_or("Protector outside the plan")? {
                continue;
            }
            // One base and at most one simultaneous same-type copy.
            if w == last && base == Some(*row) {
                base = None;
            } else {
                if w - last < spacing {
                    return Err(format!(
                        "preselected Protector spacing or copy mismatch at wave {w}"
                    ));
                }
                last = w;
                base = Some(*row);
            }
        }
        Ok(())
    }
    pub fn bind_progression(
        mut self,
        p: crate::progression::Config,
        cycle: u64,
        limit: usize,
    ) -> Result<Self, String> {
        self.validate_progression(p, cycle, limit)?;
        self.1 = Some((cycle, limit, p.sprint_until, p.spawn_ticks));
        Ok(self)
    }
    pub fn get(&self, i: usize) -> Option<Spawn> {
        self.0.get(i).copied()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    spawned: [u64; 13],
    killed: [u64; 13],
    by_source: [[u64; crate::attribution::Source::ALL.len()]; 13],
    dropped: [u64; 13],
    pub ranged_attacks: u64,
    pub ray_attacks: u64,
    pub protected_orb_contacts: u64,
    pub vampire_pulses: u64,
    pub vampire_damage: f64,
    pub garlic_damage: f64,
    pub regen_blocked_ticks: u64,
}
impl Metrics {
    pub fn spawn(&mut self, k: Kind) {
        self.spawned[k.index()] += 1
    }
    pub fn kill(&mut self, k: Kind, source: crate::attribution::Source) {
        self.killed[k.index()] += 1;
        self.by_source[k.index()][source as usize] += 1;
    }
    pub fn matches_sources(&self, counts: &[u64; crate::attribution::Source::ALL.len()]) -> bool {
        counts
            .iter()
            .enumerate()
            .all(|(j, n)| self.by_source.iter().map(|r| r[j]).sum::<u64>() == *n)
    }
    /// Sparse counts for each type. A missing entry means zero last hits.
    pub fn source_json(&self) -> String {
        let rows = Kind::ALL
            .into_iter()
            .filter(|k| self.killed[k.index()] > 0)
            .map(|k| {
                let counts = self.by_source[k.index()];
                let cells = crate::attribution::Source::ALL
                    .into_iter()
                    .filter_map(|s| {
                        let n = counts[s as usize];
                        (n > 0).then(|| format!("\"{}\":{n}", s.name()))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                format!("\"{}\":{{{cells}}}", k.name())
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{{rows}}}")
    }
    pub fn drop(&mut self, k: Kind) {
        self.dropped[k.index()] += 1
    }
    pub fn valid(&self, spawned: u64, killed: u64, dropped: u64) -> bool {
        self.by_source
            .iter()
            .zip(self.killed)
            .all(|(r, n)| r.iter().sum::<u64>() == n)
            && self.spawned.iter().sum::<u64>() == spawned
            && self.killed.iter().sum::<u64>() == killed
            && self.dropped.iter().sum::<u64>() == dropped
            && self.spawned.iter().zip(self.killed).all(|(a, b)| *a >= b)
            && self.vampire_damage.is_finite()
            && self.vampire_damage >= 0.
            && self.garlic_damage.is_finite()
            && self.garlic_damage >= 0.
    }
    pub fn json(&self, fleet: bool) -> String {
        let rows = Kind::ALL
            .into_iter()
            .take(if fleet { 13 } else { 10 })
            .map(|k| {
                let i = k.index();
                format!(
                    "\"{}\":{{\"spawned\":{},\"killed\":{},\"dropped\":{}}}",
                    k.name(),
                    self.spawned[i],
                    self.killed[i],
                    self.dropped[i]
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"types\":{{{rows}}},\"ranged_attacks\":{},\"ray_attacks\":{},\"protected_orb_contacts\":{},\"vampire_pulses\":{},\"vampire_damage\":{},\"garlic_damage\":{},\"regen_blocked_ticks\":{}}}",self.ranged_attacks,self.ray_attacks,self.protected_orb_contacts,self.vampire_pulses,self.vampire_damage,self.garlic_damage,self.regen_blocked_ticks)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_hit_counts_keep_both_margins_and_skip_zeros() {
        use crate::attribution::Source;
        let mut m = Metrics::default();
        for (k, s) in [
            (Kind::Basic, Source::BlackHole),
            (Kind::Basic, Source::Orb),
            (Kind::ScatterChild, Source::Thorns),
        ] {
            m.spawn(k);
            m.kill(k, s);
        }
        assert!(m.valid(3, 3, 0));
        let mut cols = [0; crate::attribution::Source::ALL.len()];
        for s in [Source::BlackHole, Source::Orb, Source::Thorns] {
            cols[s as usize] = 1;
        }
        assert!(m.matches_sources(&cols));
        assert_eq!(
            m.source_json(),
            r#"{"Basic":{"orb":1,"black_hole":1},"ScatterChild":{"thorns":1}}"#
        );
        cols[0] += 1;
        assert!(!m.matches_sources(&cols));
        m.by_source[0][0] += 1;
        assert!(!m.valid(3, 3, 0));
    }
    #[test]
    fn resource_bounds_accept_exact_limits_and_reject_one_more() {
        let g = crate::spatial::fixture();
        let row = "0\tFast\t1\t1\t2\t1\t1\t0\t2\t0\t1\t1\n";
        let two_rows = format!("{HEADER}\n{row}{row}");
        let plan = Plan::parse_bounded(&two_rows, g, 100, 2, two_rows.len()).unwrap();
        assert!(plan.get(0).is_some());
        assert!(plan.get(1).is_some());
        assert!(plan.get(2).is_none());
        assert_eq!(
            Plan::parse_bounded(&two_rows, g, 100, 1, two_rows.len()).unwrap_err(),
            "typed roster too large"
        );
        assert_eq!(
            Plan::parse_bounded(&two_rows, g, 100, 2, two_rows.len() - 1).unwrap_err(),
            "typed roster input too large"
        );
        let three_rows = format!("{two_rows}{row}");
        assert_eq!(
            Plan::parse_bounded(&three_rows, g, 100, 2, three_rows.len()).unwrap_err(),
            "typed roster too large"
        );
        assert_eq!(MAX_ROSTER_ROWS, 2_500_000);
        assert_eq!(MAX_ROSTER_INPUT_BYTES, 256 * 1024 * 1024);
        assert!(std::mem::size_of::<Spawn>() <= 128);
    }

    #[test]
    fn bounded_reader_rejects_oversize_even_without_metadata() {
        use std::io::Cursor;
        assert_eq!(read_roster_text(Cursor::new(b"abc"), 3).unwrap(), "abc");
        assert_eq!(
            read_roster_text(Cursor::new(b"abcd"), 3).unwrap_err(),
            "typed roster input too large"
        );
        assert_eq!(read_roster_text(Cursor::new(b""), 0).unwrap(), "");
        assert_eq!(
            read_roster_text(Cursor::new(b"x"), 0).unwrap_err(),
            "typed roster input too large"
        );
    }

    #[test]
    fn validation_and_unsupported_enemy() {
        let g = crate::spatial::fixture();
        let row = "0\tFast\t1\t1\t2\t1\t1\t0\t2\t0\t1\t1";
        assert!(Plan::parse(&format!("{HEADER}\n{row}\n"), g, 100).is_ok());
        for bad in [
            row.replace("Fast", "Saboteur"),
            row.replace("Fast", "Vampire"),
            row.replace("Fast", "Protector"),
            row.replacen("0\tFast", "100\tFast", 1),
            row.replacen("\t2\t1\t1\t", "\tNaN\t1\t1\t", 1),
        ] {
            assert!(
                Plan::parse(&format!("{HEADER}\n{bad}\n"), g, 100).is_err(),
                "{bad}"
            )
        }
    }
}
