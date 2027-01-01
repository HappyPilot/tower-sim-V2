//! Experimental in-run cash and workshop state. Pinned MIT SDK tables, see
//! native/licenses/SDK-0.14.1-LICENSE and tools/workshop-table.mjs.
use crate::{roster::Kind, Rng};
use std::collections::BTreeMap;
const LEGACY_N: usize = 12;
const N: usize = 15;
const SOURCE_SLOTS: usize = 20;
// Existing pinned SDK save-index mapping, corroborated for ELS by native fields.
const SOURCE_ROW_SLOTS: [usize; N] = [0, 1, 0, 1, 12, 11, 0, 1, 7, 4, 5, 6, 15, 16, 13];
/// Explicit slot binding: None means independently established unavailable for
/// the entire diagnostic, not a guessed missing workshop row.
type SourcePool = [[Option<usize>; SOURCE_SLOTS]; 3];
fn parse_source_pool(raw: [&str; 3]) -> Result<SourcePool, String> {
    let mut result = [[None; SOURCE_SLOTS]; 3];
    for (category, text) in raw.into_iter().enumerate() {
        let slots: Vec<_> = text.split(',').collect();
        if slots.len() != SOURCE_SLOTS {
            return Err("source free pool requires exactly 20 slots per category".into());
        }
        for (slot, name) in slots.into_iter().enumerate() {
            if name == "x" {
                continue;
            }
            let row = KEYS
                .iter()
                .position(|&key| key == name)
                .ok_or("unknown source free pool row")?;
            if CAT[row] != category {
                return Err("source free pool category mismatch".into());
            }
            result[category][slot] = Some(row);
        }
    }
    Ok(result)
}
/// Native probability arithmetic from v30 NewWave: unconditional inclusive
/// float draw, including when the remainder is zero. Draw itself is synthetic.
fn source_free_count(percent: f32, draw_percent: f32) -> u64 {
    (percent / 100.0_f32).floor() as u64 + u64::from(draw_percent <= percent % 100.0_f32)
}
fn source_pick(
    eligible: &[bool; SOURCE_SLOTS],
    mut draw: impl FnMut() -> usize,
) -> Result<Option<usize>, String> {
    if !eligible.iter().any(|&x| x) {
        return Ok(None);
    }
    // Never hang if the synthetic RNG or the explicit binding is inconsistent.
    for _ in 0..4096 {
        let i = draw();
        if i >= SOURCE_SLOTS {
            return Err("source free slot draw outside pool".into());
        }
        if eligible[i] {
            return Ok(Some(i));
        }
    }
    Err("source free pool retry bound exceeded".into())
}
const KEYS: [&str; N] = [
    "damage",
    "attack_speed",
    "health",
    "regen",
    "ehls",
    "eals",
    "cash_bonus",
    "cash_wave",
    "interest",
    "free_attack",
    "free_defense",
    "free_utility",
    "rend_chance",
    "rend_increment",
    "land_mine_damage",
];
const MAX: [u32; N] = [
    10000, 99, 10000, 10000, 699, 699, 149, 149, 99, 99, 99, 99, 299, 299, 200,
];
const BUY: [u32; N] = [
    6000, 99, 6000, 6000, 699, 699, 149, 149, 99, 99, 99, 99, 299, 299, 200,
];
const CAT: [usize; N] = [0, 0, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 0, 0, 1];
const DATA: &[u8; 515248] = include_bytes!("../fixtures/workshop-sdk-0141.bin");
pub(crate) const DAMAGE: usize = 0;
pub(crate) const SPEED: usize = 1;
pub(crate) const HEALTH: usize = 2;
pub(crate) const REGEN: usize = 3;
pub(crate) const EHLS: usize = 4;
pub(crate) const EALS: usize = 5;
pub(crate) const REND_CHANCE: usize = 12;
pub(crate) const REND_INCREMENT: usize = 13;
pub(crate) const LAND_MINE_DAMAGE: usize = 14;
fn read(i: usize, l: u32, cost: bool) -> f64 {
    // Added rows use native raw scalar arithmetic; cash prices are not yet
    // bound. Validation disallows paid purchases on these rows.
    if i >= LEGACY_N {
        assert!(!cost, "unbound cash price for source row");
        return match i {
            REND_CHANCE => f64::from((l as f32 * 0.1_f32) + 0.1_f32) / 100.,
            REND_INCREMENT => f64::from((l as f32 * 0.001_f32) + 0.001_f32),
            LAND_MINE_DAMAGE => f64::from(100 + 10 * l),
            _ => unreachable!(),
        };
    }
    let off = (MAX[..i].iter().map(|x| *x as usize + 1).sum::<usize>() + l as usize) * 16
        + if cost { 8 } else { 0 };
    f64::from_le_bytes(DATA[off..off + 8].try_into().unwrap())
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub start: u32,
    pub free_cap: u32,
    pub buy_cap: u32,
    pub free: bool,
    pub paid: bool,
    pub slope: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    None,
    Cheapest,
    Els,
}
/// Recorded picks are effective from the next batch. Increases are
/// fractions after all category modifiers. A boundary never splits a skip.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FreePerks {
    waves: [usize; 5],
    increments: [f64; 3],
}
impl FreePerks {
    fn parse(raw: &str) -> Result<Self, String> {
        let (schedule, terms) = raw.split_once(':').ok_or("missing free perk increments")?;
        let mut waves = [0; 5];
        for (i, value) in schedule.split(',').enumerate() {
            let wave = value
                .parse::<usize>()
                .map_err(|_| "invalid free perk wave")?;
            if i >= 5 || !(1..=10000).contains(&wave) || (i > 0 && wave < waves[i - 1]) {
                return Err("invalid free perk schedule".into());
            }
            waves[i] = wave;
        }
        let terms = terms
            .split(',')
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid free perk increment")?;
        let increments: [f64; 3] = terms
            .try_into()
            .map_err(|_| "expected attack,defense,utility perk increments")?;
        if !increments.iter().all(|&x| finite(x, 0., 10.)) {
            return Err("invalid free perk increments".into());
        }
        Ok(Self { waves, increments })
    }
    fn extra(self, first: usize, cat: usize) -> f64 {
        self.waves.iter().filter(|&&w| w > 0 && w < first).count() as f64 * self.increments[cat]
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub rows: [Option<Row>; N],
    pub initial: f64,
    pub bonus: f64,
    pub wave: f64,
    pub interest: f64,
    pub interest_cap: f64,
    pub free: [f64; 3],
    pub discount: f64,
    pub reserve: f64,
    pub keep_interest: bool,
    pub kill_cash: bool,
    pub enemy_balance: f64,
    pub digestor: f64,
    pub policy: Policy,
    pub source_pool: Option<SourcePool>,
    pub source_els: Option<[crate::els::SourceRate; 2]>,
    pub free_perks: Option<FreePerks>,
    pub source_rend: Option<crate::early_stats::RendTerms>,
    pub source_mine: Option<crate::early_stats::MineTerms>,
}
fn finite(x: f64, lo: f64, hi: f64) -> bool {
    x.is_finite() && (lo..=hi).contains(&x)
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("in_run_upgrades_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid in_run_upgrades_enabled".into()),
        }
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, k: &str) -> Result<T, String> {
            m.remove(k)
                .ok_or_else(|| format!("missing {k}"))?
                .parse()
                .map_err(|_| format!("invalid {k}"))
        }
        if m.remove("upgrade_scope") != Some("represented_rows_only") {
            return Err("explicit represented_rows_only scope required".into());
        }
        let policy = match m.remove("cash_purchase_policy") {
            Some("none") => Policy::None,
            Some("cheapest") => Policy::Cheapest,
            Some("els_only") => Policy::Els,
            _ => return Err("invalid cash purchase policy".into()),
        };
        let mut rows = [None; N];
        for (i, key) in KEYS.iter().enumerate() {
            if let Some(v) = m.remove(format!("upgrade_{key}").as_str()) {
                let a: Vec<_> = v.split(',').collect();
                if a.len() != 6 {
                    return Err(format!("invalid row {key}"));
                }
                let err = || format!("invalid row {key}");
                rows[i] = Some(Row {
                    start: a[0].parse().map_err(|_| err())?,
                    free_cap: a[1].parse().map_err(|_| err())?,
                    buy_cap: a[2].parse().map_err(|_| err())?,
                    free: a[3].parse().map_err(|_| err())?,
                    paid: a[4].parse().map_err(|_| err())?,
                    slope: a[5].parse().map_err(|_| err())?,
                });
            }
        }
        let source_pool = match m.remove("free_upgrade_model") {
            None | Some("legacy") => None,
            Some("source_pool_batch") => {
                if m.remove("free_source_pool_scope") != Some("explicit_all_60_slots") {
                    return Err("source free pool requires explicit_all_60_slots scope".into());
                }
                Some(parse_source_pool([
                    m.remove("free_source_attack_slots")
                        .ok_or("missing attack slots")?,
                    m.remove("free_source_defense_slots")
                        .ok_or("missing defense slots")?,
                    m.remove("free_source_utility_slots")
                        .ok_or("missing utility slots")?,
                ])?)
            }
            _ => return Err("invalid free_upgrade_model".into()),
        };
        let source_els = match (m.remove("source_ehls_terms"), m.remove("source_eals_terms")) {
            (None, None) => None,
            (Some(h), Some(a)) => Some([
                crate::els::SourceRate::terms(h)?,
                crate::els::SourceRate::terms(a)?,
            ]),
            _ => return Err("both source workshop ELS axes required".into()),
        };
        let c = Self {
            rows,
            source_pool,
            source_els,
            free_perks: m
                .remove("free_source_perks")
                .map(FreePerks::parse)
                .transpose()?,
            source_rend: crate::early_stats::RendTerms::take(m)?,
            source_mine: crate::early_stats::MineTerms::take(m)?,
            initial: get(m, "starting_cash")?,
            bonus: get(m, "cash_bonus_effective")?,
            wave: get(m, "cash_per_wave_before_bonus")?,
            interest: get(m, "interest_fraction")?,
            interest_cap: get(m, "interest_cap")?,
            free: [
                get(m, "free_attack_fraction")?,
                get(m, "free_defense_fraction")?,
                get(m, "free_utility_fraction")?,
            ],
            discount: get(m, "cash_price_multiplier")?,
            reserve: get(m, "cash_reserve")?,
            keep_interest: get(m, "keep_max_interest")?,
            kill_cash: get(m, "kill_cash_enabled")?,
            enemy_balance: get(m, "enemy_balance_cash_factor")?,
            digestor: get(m, "bhd_bonus_per_free_hit")?,
            policy,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if ![self.initial, self.wave, self.interest_cap, self.reserve]
            .into_iter()
            .all(|x| finite(x, 0., 1e100))
            || !finite(self.bonus, 0., 1e6)
            || !finite(self.interest, 0., 1.)
            || !self.free.into_iter().all(|x| finite(x, 0., 10.))
            || !finite(self.discount, 1e-6, 1e6)
            || !finite(self.enemy_balance, 0., 1e6)
            || !finite(self.digestor, 0., 100.)
        {
            return Err("invalid cash configuration".into());
        }
        for (i, r) in self.rows.iter().enumerate() {
            if let Some(r) = r {
                if r.start > BUY[i]
                    || r.free_cap < r.start
                    || r.free_cap > MAX[i]
                    || r.buy_cap < r.start
                    || r.buy_cap > BUY[i]
                    || r.free_cap < r.buy_cap
                    || !finite(r.slope, 0., 1e9)
                    || i >= LEGACY_N && r.paid
                {
                    return Err(format!("invalid upgrade {} bounds", KEYS[i]));
                }
                let max = (read(i, r.free_cap, false) - read(i, r.start, false)) * r.slope;
                if !finite(max, 0., 1e200)
                    || i == SPEED && max > 1e6
                    || i == 8 && self.interest + max > 1.
                    || (9..LEGACY_N).contains(&i) && self.free[i - 9] + max > 10.
                {
                    return Err(format!("invalid effective {} delta", KEYS[i]));
                }
            }
        }
        if self.rows[REND_CHANCE].is_some() != self.source_rend.is_some()
            || self.rows[REND_INCREMENT].is_some() != self.source_rend.is_some()
            || self.rows[LAND_MINE_DAMAGE].is_some() != self.source_mine.is_some()
        {
            return Err(
                "source stats require matching workshop rows and explicit effective terms".into(),
            );
        }
        if let Some(t) = self.source_rend {
            let c = self.rows[REND_CHANCE].unwrap();
            let i = self.rows[REND_INCREMENT].unwrap();
            t.calculate(c.start, i.start)?;
            t.calculate(c.free_cap, i.free_cap)?;
        }
        if let Some(t) = self.source_mine {
            let r = self.rows[LAND_MINE_DAMAGE].unwrap();
            t.calculate(r.start)?;
            t.calculate(r.free_cap)?;
        }
        if (self.source_els.is_some() || self.free_perks.is_some()) && self.source_pool.is_none() {
            return Err("dynamic ELS and free perks require source pool".into());
        }
        if self.source_els.is_some()
            && [EHLS, EALS]
                .iter()
                .any(|&i| self.rows[i].is_none_or(|r| r.slope != 0.))
        {
            return Err("source ELS requires both workshop rows with zero SDK slopes".into());
        }
        if let Some(p) = self.free_perks {
            for cat in 0..3 {
                let i = 9 + cat;
                let delta = self.rows[i].map_or(0., |r| {
                    (read(i, r.free_cap, false) - read(i, r.start, false)) * r.slope
                });
                if self.free[cat] + delta + p.extra(10001, cat) > 10. {
                    return Err("free perk chance exceeds bound".into());
                }
            }
        }
        if let Some(pool) = self.source_pool {
            let mut seen = [false; N];
            for (cat, slots) in pool.iter().enumerate() {
                for (slot, entry) in slots.iter().enumerate() {
                    let Some(row) = *entry else {
                        continue;
                    };
                    if row >= N
                        || CAT[row] != cat
                        || SOURCE_ROW_SLOTS[row] != slot
                        || seen[row]
                        || self.rows[row].is_none()
                    {
                        return Err("invalid or duplicate source free pool binding".into());
                    }
                    seen[row] = true;
                }
            }
            if (0..N).any(|i| self.rows[i].is_some() != seen[i]) {
                return Err("source free pool omits a represented row".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub initial: f64,
    pub balance: f64,
    pub kill_cash: f64,
    pub wave_cash: f64,
    pub interest_cash: f64,
    pub skip_cash: f64,
    pub combo_cash: f64,
    pub spent: f64,
    pub free_hits: [u64; 3],
    pub free_lost: [u64; 3],
    pub free_levels: [u32; N],
    pub paid_levels: [u32; N],
    pub levels: [u32; N],
    pub represented: [bool; N],
    pub logical_rolls: u64,
    pub purchase_boundaries: u64,
    pub last_free_hits: u64,
}
impl Metrics {
    pub fn valid(self, c: Config) -> bool {
        let income = self.initial
            + self.kill_cash
            + self.wave_cash
            + self.interest_cash
            + self.skip_cash
            + self.combo_cash;
        [income, self.balance, self.spent]
            .into_iter()
            .all(|x| x.is_finite() && x >= 0.)
            && (income - self.spent - self.balance).abs() <= 1e-10 * income.max(1.)
            && (0..N).all(|i| {
                self.represented[i] == c.rows[i].is_some()
                    && self.levels[i]
                        == c.rows[i].map_or(0, |r| r.start)
                            + self.free_levels[i]
                            + self.paid_levels[i]
                    && self.levels[i] <= c.rows[i].map_or(0, |r| r.free_cap)
            })
            && (0..3).all(|cat| {
                self.free_hits[cat]
                    == self.free_lost[cat]
                        + (0..N)
                            .filter(|i| CAT[*i] == cat)
                            .map(|i| self.free_levels[i] as u64)
                            .sum::<u64>()
            })
    }
    pub fn json(self) -> String {
        let rows = (0..N)
            .filter(|&i| i < LEGACY_N || self.represented[i])
            .map(|i| {
                format!(
                    "\"{}\":{{\"represented\":{},\"level\":{},\"free\":{},\"paid\":{}}}",
                    KEYS[i],
                    self.represented[i],
                    self.levels[i],
                    self.free_levels[i],
                    self.paid_levels[i]
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"starting_cash\":{},\"balance\":{},\"kill_cash\":{},\"wave_cash\":{},\"interest\":{},\"skip_cash\":{},\"combo_cash\":{},\"spent\":{},\"free_hits\":{:?},\"free_lost\":{:?},\"logical_rolls\":{},\"purchase_boundaries\":{},\"last_free_hits\":{},\"rows\":{{{rows}}}}}",self.initial,self.balance,self.kill_cash,self.wave_cash,self.interest_cash,self.skip_cash,self.combo_cash,self.spent,self.free_hits,self.free_lost,self.logical_rolls,self.purchase_boundaries,self.last_free_hits)
    }
}
#[derive(Clone)]
pub(crate) struct State {
    pub cfg: Config,
    pub metrics: Metrics,
    rng: Rng,
    wave_earn: f64,
    last_wave_earn: f64,
    gt_extra: f64,
}
impl State {
    pub fn new(c: Config, seed: u64) -> Self {
        let mut m = Metrics {
            initial: c.initial,
            balance: c.initial,
            ..Metrics::default()
        };
        for i in 0..N {
            m.represented[i] = c.rows[i].is_some();
            m.levels[i] = c.rows[i].map_or(0, |r| r.start)
        }
        Self {
            cfg: c,
            metrics: m,
            rng: Rng(seed ^ 0x1e41a0960fa27861),
            wave_earn: 0.,
            last_wave_earn: 0.,
            gt_extra: 0.,
        }
    }
    pub fn delta(&self, i: usize) -> f64 {
        self.cfg.rows[i].map_or(0., |r| {
            (read(i, self.metrics.levels[i], false) - read(i, r.start, false)) * r.slope
        })
    }
    pub fn source_stats(&self) -> Result<Option<crate::early_stats::Snapshot>, String> {
        let rend = self
            .cfg
            .source_rend
            .map(|t| {
                t.calculate(
                    self.metrics.levels[REND_CHANCE],
                    self.metrics.levels[REND_INCREMENT],
                )
            })
            .transpose()?;
        let mine = self
            .cfg
            .source_mine
            .map(|t| t.calculate(self.metrics.levels[LAND_MINE_DAMAGE]))
            .transpose()?;
        Ok(if rend.is_some() || mine.is_some() {
            Some(crate::early_stats::Snapshot { rend, mine })
        } else {
            None
        })
    }
    pub fn scale(&self, i: usize) -> f64 {
        1. + self.delta(i)
    }
    fn bonus(&self) -> f64 {
        self.cfg.bonus + self.delta(6)
    }
    fn rate(&self) -> f64 {
        self.cfg.interest + self.delta(8)
    }
    pub fn digestor(&self) -> f64 {
        1. + self.cfg.digestor * self.metrics.last_free_hits as f64
    }
    fn check(&self) -> Result<(), String> {
        if !self.metrics.valid(self.cfg)
            || !self.wave_earn.is_finite()
            || !self.gt_extra.is_finite()
        {
            return Err("invalid cash conservation".into());
        }
        Ok(())
    }
    pub fn kill(&mut self, kind: Kind, born: usize, gt: f64) -> Result<(), String> {
        self.kill_with_summon(kind, born, gt, 1.)
    }
    pub fn kill_with_summon(
        &mut self,
        kind: Kind,
        born: usize,
        gt: f64,
        summon: f64,
    ) -> Result<(), String> {
        if !self.cfg.kill_cash {
            return Ok(());
        }
        let base = if born <= 199 {
            1 + born / 10
        } else {
            10 + born / 20
        };
        let ty = match kind {
            Kind::Basic => 1.,
            Kind::Fast | Kind::Ranged | Kind::Protector => 1.5,
            Kind::Boss => 5.,
            _ => 3.,
        };
        let v = base as f64 * ty * self.bonus() * self.cfg.enemy_balance * gt * summon;
        self.metrics.kill_cash += v;
        self.metrics.balance += v;
        self.wave_earn += v;
        self.gt_extra += v * (1. - 1. / gt);
        self.check()
    }
    pub fn gt_close(&mut self, mult: f64) -> Result<(), String> {
        let v = self.gt_extra * mult;
        self.gt_extra = 0.;
        self.metrics.combo_cash += v;
        self.metrics.balance += v;
        self.wave_earn += v;
        self.check()
    }
    pub fn close_played(&mut self) {
        self.last_wave_earn = self.wave_earn;
        self.wave_earn = 0.;
    }
    fn free_rolls(&mut self) {
        let chances = std::array::from_fn::<_, 3, _>(|i| self.cfg.free[i] + self.delta(9 + i));
        self.metrics.last_free_hits = 0;
        self.metrics.logical_rolls += 1;
        for (cat, p) in chances.into_iter().enumerate() {
            let hits = p.floor() as u64 + u64::from(p.fract() > 0. && self.rng.chance(p.fract()));
            self.metrics.last_free_hits += hits;
            self.metrics.free_hits[cat] += hits;
            for _ in 0..hits {
                let mut eligible = [0; N];
                let mut n = 0;
                for i in 0..N {
                    if CAT[i] == cat
                        && self.cfg.rows[i]
                            .is_some_and(|r| r.free && self.metrics.levels[i] < r.free_cap)
                    {
                        eligible[n] = i;
                        n += 1;
                    }
                }
                if n == 0 {
                    self.metrics.free_lost[cat] += 1;
                } else {
                    let i = eligible[(self.rng.unit() * n as f64) as usize];
                    self.metrics.levels[i] += 1;
                    self.metrics.free_levels[i] += 1;
                }
            }
        }
    }
    /// C35 diagnostic: the source processes all eligible logical waves of one
    /// category before the next category. Rates are captured at batch entry.
    /// Explicit pool + existing synthetic RNG, not Unity random-state replay.
    fn source_free_batch(&mut self, first: usize, waves: usize) -> Result<(), String> {
        let pool = self.cfg.source_pool.ok_or("source free pool missing")?;
        let chance_percent = std::array::from_fn::<_, 3, _>(|i| {
            let perk = self.cfg.free_perks.map_or(0., |p| p.extra(first, i));
            ((self.cfg.free[i] + self.delta(9 + i) + perk) * 100.) as f32
        });
        self.metrics.last_free_hits = 0;
        self.metrics.logical_rolls += waves as u64;
        for (cat, slots) in pool.into_iter().enumerate() {
            for _ in 0..waves {
                let hits = source_free_count(chance_percent[cat], (self.rng.unit() as f32) * 100.0);
                self.metrics.free_hits[cat] += hits;
                self.metrics.last_free_hits += hits;
                for _ in 0..hits {
                    let eligible = slots.map(|slot| {
                        slot.is_some_and(|i| {
                            self.cfg.rows[i]
                                .is_some_and(|r| r.free && self.metrics.levels[i] < r.free_cap)
                        })
                    });
                    match source_pick(&eligible, || {
                        (self.rng.unit() * SOURCE_SLOTS as f64) as usize
                    })? {
                        Some(slot) => {
                            let i = slots[slot].ok_or("eligible source slot missing row")?;
                            self.metrics.levels[i] += 1;
                            self.metrics.free_levels[i] += 1;
                        }
                        None => self.metrics.free_lost[cat] += 1,
                    }
                }
            }
        }
        self.check()
    }
    /// Apply free phase once for the whole logical boundary. Retain existing
    /// cash/paid policy after it; exact native cash chronology is not asserted.
    pub fn source_boundary(
        &mut self,
        first: usize,
        through: usize,
        card_skip: bool,
        landed: bool,
    ) -> Result<(), String> {
        if first == 0 || first > through || through > 10000 {
            return Err("invalid source workshop boundary".into());
        }
        let waves = through.saturating_add(1).saturating_sub(first.max(2));
        self.source_free_batch(first, waves)?;
        for w in first..=through {
            let final_landing = landed && w == through;
            self.wave_inner(w, card_skip && !final_landing, final_landing, false)?;
        }
        Ok(())
    }
    fn price(&self, i: usize) -> Option<f64> {
        let r = self.cfg.rows[i]?;
        let l = self.metrics.levels[i];
        if !r.paid
            || l >= r.buy_cap
            || self.cfg.policy == Policy::None
            || self.cfg.policy == Policy::Els && !(i == EHLS || i == EALS)
        {
            None
        } else {
            Some(read(i, l - r.start, true) * self.cfg.discount)
        }
    }
    fn spend(&mut self) {
        self.metrics.purchase_boundaries += 1;
        loop {
            let reserve = if self.cfg.keep_interest && self.rate() > 0. {
                self.cfg.reserve.max(self.cfg.interest_cap / self.rate())
            } else {
                self.cfg.reserve
            };
            let best = (0..N)
                .filter_map(|i| self.price(i).map(|v| (i, v)))
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            let Some((i, cost)) = best else { break };
            if cost > (self.metrics.balance - reserve).max(0.) {
                break;
            }
            self.metrics.balance -= cost;
            self.metrics.spent += cost;
            self.metrics.levels[i] += 1;
            self.metrics.paid_levels[i] += 1;
        }
    }
    /// One logical boundary; card-skip repeats original played-wave income, not
    /// prior skip rewards. Purchases only at landed boundaries (including first).
    pub fn wave(&mut self, w: usize, card_skip: bool, landed: bool) -> Result<(), String> {
        if self.cfg.source_pool.is_some() {
            return Err("source free pool requires batch boundary".into());
        }
        self.wave_inner(w, card_skip, landed, true)
    }
    fn wave_inner(
        &mut self,
        w: usize,
        card_skip: bool,
        landed: bool,
        legacy_free: bool,
    ) -> Result<(), String> {
        if w > 1 {
            let wave = (self.cfg.wave + self.delta(7)) * self.bonus();
            self.metrics.wave_cash += wave;
            self.metrics.balance += wave;
            if card_skip {
                let v = 1.1 * self.last_wave_earn;
                self.metrics.skip_cash += v;
                self.metrics.balance += v;
            }
            let interest = (self.metrics.balance * self.rate()).min(self.cfg.interest_cap);
            self.metrics.interest_cash += interest;
            self.metrics.balance += interest;
            if legacy_free {
                self.free_rolls();
            }
        }
        if landed && self.cfg.policy != Policy::None {
            self.spend();
        }
        self.check()
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        rows: [None; N],
        initial: 80.,
        bonus: 1.,
        wave: 10.,
        interest: 0.1,
        interest_cap: 100.,
        free: [0.; 3],
        discount: 1.,
        reserve: 0.,
        keep_interest: false,
        kill_cash: true,
        enemy_balance: 1.,
        digestor: 0.,
        policy: Policy::None,
        source_pool: None,
        source_els: None,
        free_perks: None,
        source_rend: None,
        source_mine: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_count_inclusive_and_overcap() {
        assert_eq!(source_free_count(100., 0.), 2);
        assert_eq!(source_free_count(100., 0.0001), 1);
        assert_eq!(source_free_count(250., 50.), 3);
        assert_eq!(source_free_count(250., 50.0001), 2);
        assert_eq!(source_free_count(0., 0.), 1);
        assert_eq!(source_free_count(0., 100.), 0);
    }
    #[test]
    fn observed_free_perks_apply_after_pick_and_never_split_a_batch() {
        let p = FreePerks::parse("3,3,9:0.25,0.5,1").unwrap();
        assert_eq!(p.extra(3, 2), 0.);
        assert_eq!(p.extra(4, 0), 0.5);
        assert_eq!(p.extra(4, 1), 1.);
        assert_eq!(p.extra(10, 2), 3.);
        let mut c = fixture();
        c.free_perks = Some(p);
        assert!(c.validate().is_err());
        c.source_pool = Some([[None; 20]; 3]);
        c.validate().unwrap();
        let mut state = State::new(c, 7);
        state.source_boundary(1, 1, false, true).unwrap();
        state.source_boundary(2, 5, true, true).unwrap();
        assert_eq!(state.metrics.free_hits, [0; 3]);
        state.source_boundary(6, 7, false, true).unwrap();
        assert_eq!(state.metrics.free_hits[2], 4);
        assert_eq!(state.metrics.free_lost, state.metrics.free_hits);
        assert_eq!(state.metrics.logical_rolls, 6);
    }
    #[test]
    fn invalid_perk_inputs_and_combined_rate_rejected() {
        for s in [
            "",
            "0:1,1,1",
            "10001:1,1,1",
            "8,2:1,1,1",
            "1,2,3,4,5,6:0,0,0",
            "5:1,2",
            "5:1,2,3,4",
            "4:1,NaN,2",
            "3:-1,1,0",
            "2:0,0,inf",
        ] {
            assert!(FreePerks::parse(s).is_err(), "{s}");
        }
        let mut c = fixture();
        c.source_pool = Some([[None; 20]; 3]);
        c.free = [0., 0., 9.5];
        c.free_perks = Some(FreePerks::parse("10000:0,0,1").unwrap());
        assert!(c.validate().is_err());
    }
    #[test]
    fn source_full_pool_retries_and_no_eligible_consumes_no_draw() {
        let mut eligible = [false; 20];
        eligible[19] = true;
        let mut draws = [1, 0, 18, 19].into_iter();
        assert_eq!(
            source_pick(&eligible, || draws.next().unwrap()).unwrap(),
            Some(19)
        );
        assert_eq!(draws.next(), None);
        assert_eq!(
            source_pick(&[false; 20], || panic!("unexpected draw")).unwrap(),
            None
        );
        assert!(source_pick(&eligible, || 0).is_err());
        assert!(source_pick(&eligible, || 20).is_err());
    }
    #[test]
    fn source_pool_parser_and_fail_closed_validation() {
        let x = std::iter::repeat_n("x", 20).collect::<Vec<_>>().join(",");
        let attack = format!(
            "damage,{}",
            std::iter::repeat_n("x", 19).collect::<Vec<_>>().join(",")
        );
        let mut c = fixture();
        c.rows[DAMAGE] = Some(Row {
            start: 0,
            free_cap: 3,
            buy_cap: 3,
            free: true,
            paid: false,
            slope: 1.,
        });
        c.source_pool = Some(parse_source_pool([&attack, &x, &x]).unwrap());
        assert!(c.validate().is_ok());
        assert!(parse_source_pool(["damage", &x, &x]).is_err());
        assert!(parse_source_pool([&x, &attack, &x]).is_err());
        c.source_pool.as_mut().unwrap()[0][1] = Some(DAMAGE);
        assert!(c.validate().is_err());
        c.source_pool = Some([[None; 20]; 3]);
        assert!(c.validate().is_err());
    }
    #[test]
    fn source_batch_matches_independent_category_major_reference() {
        let mut c = fixture();
        c.free = [1.37, 0.83, 2.16];
        c.digestor = 0.1;
        let mut pool = [[None; 20]; 3];
        for (i, cat, slot) in [
            (DAMAGE, 0, 0),
            (SPEED, 0, 1),
            (HEALTH, 1, 0),
            (REGEN, 1, 1),
            (EALS, 2, 11),
            (EHLS, 2, 12),
        ] {
            c.rows[i] = Some(Row {
                start: 0,
                free_cap: 3,
                buy_cap: 3,
                free: true,
                paid: false,
                slope: 1.,
            });
            pool[cat][slot] = Some(i);
        }
        c.source_pool = Some(pool);
        c.validate().unwrap();
        for seed in 0..64 {
            let mut s = State::new(c, seed);
            let mut r = Rng(seed ^ 0x1e41a0960fa27861);
            let mut levels = [0u32; N];
            let mut hits = [0u64; 3];
            let mut lost = [0u64; 3];
            // Independently expressed reference loop; explicit array positions.
            for cat in 0..3 {
                let pct = (c.free[cat] * 100.) as f32;
                for _ in 0..5 {
                    let roll = (r.unit() as f32) * 100.;
                    let mut n = (pct / 100.).floor() as u64;
                    if roll <= pct % 100. {
                        n += 1;
                    }
                    hits[cat] += n;
                    for _ in 0..n {
                        if !pool[cat].iter().flatten().any(|&i| levels[i] < 3) {
                            lost[cat] += 1;
                            continue;
                        }
                        loop {
                            if let Some(i) = pool[cat][(r.unit() * 20.) as usize] {
                                if levels[i] < 3 {
                                    levels[i] += 1;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            s.source_boundary(2, 6, true, true).unwrap();
            assert_eq!(s.metrics.free_hits, hits);
            assert_eq!(s.metrics.free_lost, lost);
            assert_eq!(s.metrics.free_levels, levels);
            assert_eq!(s.rng.0, r.0);
            assert_eq!(s.metrics.logical_rolls, 5);
            assert_eq!(s.metrics.last_free_hits, hits.iter().sum());
            assert!(s.metrics.valid(c));
        }
    }
    #[test]
    fn source_first_wave_no_rolls_and_terminal_no_purchase() {
        let mut c = fixture();
        c.source_pool = Some([[None; 20]; 3]);
        c.free = [1., 1., 1.];
        c.policy = Policy::Els;
        let mut s = State::new(c, 5);
        let initial = s.rng.0;
        s.source_boundary(1, 1, false, true).unwrap();
        assert_eq!(s.rng.0, initial);
        assert_eq!(s.metrics.logical_rolls, 0);
        let purchases = s.metrics.purchase_boundaries;
        s.source_boundary(2, 5, true, false).unwrap();
        assert_eq!(s.metrics.free_lost, [4; 3]);
        assert_eq!(s.metrics.purchase_boundaries, purchases);
        assert!(s.metrics.valid(c));
    }
    #[test]
    fn wave_cash_interest_skips_and_gt_combo() {
        let mut s = State::new(fixture(), 1);
        s.wave(1, false, true).unwrap();
        s.kill(Kind::Boss, 1, 5.).unwrap();
        s.gt_close(0.5).unwrap();
        s.close_played();
        s.wave(2, true, false).unwrap();
        s.wave(3, false, true).unwrap();
        assert_eq!(s.metrics.kill_cash, 25.);
        assert_eq!(s.metrics.combo_cash, 10.);
        assert_eq!(s.metrics.skip_cash, 38.5);
        assert!((s.metrics.interest_cash - 35.335).abs() < 1e-10);
        assert!((s.metrics.balance - 208.835).abs() < 1e-10);
    }
    #[test]
    fn free_counts_price_from_gained_levels_and_lock_only_free() {
        let mut c = fixture();
        c.initial = 100.;
        c.policy = Policy::Els;
        c.free = [0., 0., 2.];
        c.rows[EHLS] = Some(Row {
            start: 500,
            free_cap: 503,
            buy_cap: 503,
            free: true,
            paid: true,
            slope: 1.,
        });
        let mut s = State::new(c, 1);
        s.wave(1, false, true).unwrap();
        s.wave(2, false, true).unwrap();
        assert_eq!(s.metrics.levels[EHLS], 502);
        assert_eq!(s.price(EHLS), Some(449.));
        assert!((s.delta(EHLS) - 0.001).abs() < 1e-6);
        s.wave(3, false, true).unwrap();
        assert_eq!(s.metrics.free_lost[2], 1);
        assert!(s.metrics.valid(c));
        let mut c = fixture();
        c.initial = 250.;
        c.policy = Policy::Els;
        c.rows[EALS] = Some(Row {
            start: 500,
            free_cap: 503,
            buy_cap: 503,
            free: false,
            paid: true,
            slope: 1.,
        });
        let mut s = State::new(c, 1);
        s.wave(1, false, true).unwrap();
        assert_eq!(s.metrics.levels[EALS], 501);
        assert_eq!(s.metrics.spent, 240.);
    }
    #[test]
    fn free_overcap_and_digestor_lost_hits() {
        let mut c = fixture();
        c.free = [3., 0., 0.];
        c.digestor = 0.1;
        c.rows[DAMAGE] = Some(Row {
            start: 6000,
            free_cap: 6001,
            buy_cap: 6000,
            free: true,
            paid: true,
            slope: 1. / read(DAMAGE, 6000, false),
        });
        let mut s = State::new(c, 1);
        s.wave(2, false, true).unwrap();
        assert_eq!(s.metrics.free_levels[DAMAGE], 1);
        assert_eq!(s.metrics.free_lost[0], 2);
        assert_eq!(s.digestor(), 1.3);
        assert!(s.scale(DAMAGE) > 1.);
        assert_eq!(s.price(DAMAGE), None);
    }
    #[test]
    fn table_units_and_caps() {
        assert_eq!(read(DAMAGE, 0, false), 3.);
        assert_eq!(read(EHLS, 0, true), 240.);
        assert!((read(EHLS, 699, false) - 0.35).abs() < 1e-6);
        assert!((read(8, 99, false) - 0.0594).abs() < 1e-6);
        assert_eq!(read(9, 99, false), 0.495);
        assert!(read(HEALTH, 10000, false) > read(HEALTH, 6000, false));
    }
    #[test]
    fn keep_interest_reserve_and_cheapest_policy() {
        let mut c = fixture();
        c.initial = 1010.;
        c.keep_interest = true;
        c.policy = Policy::Cheapest;
        c.rows[DAMAGE] = Some(Row {
            start: 100,
            free_cap: 104,
            buy_cap: 104,
            free: false,
            paid: true,
            slope: 0.001,
        });
        c.rows[EHLS] = Some(Row {
            start: 500,
            free_cap: 501,
            buy_cap: 501,
            free: true,
            paid: true,
            slope: 1.,
        });
        let mut s = State::new(c, 0);
        s.wave(1, false, true).unwrap();
        assert_eq!(s.metrics.balance, 1000.);
        assert_eq!(s.metrics.spent, 10.);
        assert_eq!(s.metrics.paid_levels[DAMAGE], 1);
        assert!(s.metrics.represented[EHLS]);
        assert!(!s.metrics.represented[HEALTH]);
        s.wave(2, false, true).unwrap();
        assert_eq!(s.metrics.interest_cash, 100.);
        assert!(s.metrics.balance >= 1000.);
        assert!(s.metrics.valid(c));
    }
}
