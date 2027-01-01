//! Experimental ordinary workshop mines, NOT Inner Land Mines.
//! Source arithmetic, 50-slot scene pool, sampled circle geometry and synthetic RNG.
//! Exact Unity collision/coroutine ordering and stat cache remain uncalibrated.
use crate::{early_stats::MineTerms, spatial::Point, Rng};
use std::collections::BTreeMap;
const SLOTS: usize = 50;
const TICKS_PER_SECOND: u64 = 300;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub chance_level: u32,
    pub chance_module_pct: f32,
    pub radius_level: u32,
    pub radius_module: f32,
    pub start_level: u32,
    pub final_level: u32,
    pub final_wave: usize,
    pub terms: MineTerms,
    pub units_per_world: f64,
    pub timer_lab_seconds: f32,
    pub physics_ticks: u64,
    // Explicit historical first-observed perk schedule, no inferred purchases.
    pub perk_waves: [usize; 5],
    pub perk_values: [f64; 5],
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("source_drop_mines_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid source dropped mine toggle".into()),
        }
        fn get<T: std::str::FromStr>(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<T, String> {
            m.remove(key)
                .ok_or_else(|| format!("missing {key}"))?
                .parse()
                .map_err(|_| format!("invalid {key}"))
        }
        let mut perk_waves = [0; 5];
        let mut perk_values = [1.; 5];
        let schedule = m
            .remove("source_drop_mine_perks")
            .ok_or("missing source dropped mine perk schedule")?;
        if schedule != "none" {
            for (i, entry) in schedule.split(',').enumerate() {
                if i >= 5 {
                    return Err("too many mine perk segments".into());
                }
                let (w, v) = entry.split_once(':').ok_or("invalid mine perk segment")?;
                perk_waves[i] = w.parse().map_err(|_| "invalid mine perk wave")?;
                perk_values[i] = v.parse().map_err(|_| "invalid mine perk value")?;
                if perk_waves[i] == 0 || (i > 0 && perk_waves[i] <= perk_waves[i - 1]) {
                    return Err("invalid mine perk order".into());
                }
            }
        }
        let c = Self {
            chance_level: get(m, "source_drop_mine_chance_level")?,
            chance_module_pct: get(m, "source_drop_mine_chance_module_pct")?,
            radius_level: get(m, "source_drop_mine_radius_level")?,
            radius_module: get(m, "source_drop_mine_radius_module")?,
            start_level: get(m, "source_drop_mine_start_level")?,
            final_level: get(m, "source_drop_mine_final_level")?,
            final_wave: get(m, "source_drop_mine_final_wave")?,
            terms: MineTerms {
                research_add: get(m, "source_drop_mine_lab_add")?,
                module_add: get(m, "source_drop_mine_damage_module")?,
                enhancement: get(m, "source_drop_mine_enhancement")?,
                perk_multiplier: 1.,
                defense_disabled: false,
            },
            units_per_world: get(m, "source_drop_mine_units_per_world")?,
            timer_lab_seconds: get(m, "source_drop_mine_timer_lab_seconds")?,
            physics_ticks: get(m, "source_drop_mine_physics_ticks")?,
            perk_waves,
            perk_values,
        };
        c.validate()?;
        Ok(Some(c))
    }
    pub fn validate(self) -> Result<(), String> {
        if self.chance_level > 50
            || self.radius_level > 50
            || self.start_level > self.final_level
            || self.final_level > 200
            || self.final_wave == 0
            || self.final_wave > 10000
            || ![
                self.chance_module_pct,
                self.radius_module,
                self.timer_lab_seconds,
            ]
            .into_iter()
            .all(|x| x.is_finite() && x >= 0.)
            || self.chance_pct() > 100.
            || self.timer_lab_seconds > 1000.
            || !self.units_per_world.is_finite()
            || !(0.0001..=1e6).contains(&self.units_per_world)
            || !(1..=300).contains(&self.physics_ticks)
            || !self
                .perk_values
                .into_iter()
                .all(|v| v.is_finite() && (1. ..=1e6).contains(&v))
        {
            return Err("invalid ordinary mine configuration".into());
        }
        self.terms.calculate(self.start_level)?;
        self.terms.calculate(self.final_level)?;
        Ok(())
    }
    pub fn chance_pct(self) -> f32 {
        self.chance_module_pct + self.chance_level as f32 * 0.6_f32
    }
    pub fn trigger(self) -> f64 {
        f64::from(1.13_f32 * 0.2_f32) * self.units_per_world
    }
    pub fn blast(self) -> f64 {
        f64::from(0.9_f32 * (self.radius_module + (self.radius_level as f32 * 0.02_f32 + 0.5_f32)))
            * self.units_per_world
    }
    fn lifetime(self) -> u64 {
        (f64::from(25.0_f32 + self.timer_lab_seconds) * TICKS_PER_SECOND as f64).ceil() as u64
    }
    pub fn scalar(self, wave: usize, level: Option<u32>) -> Result<f64, String> {
        let mut t = self.terms;
        for (w, v) in self.perk_waves.into_iter().zip(self.perk_values) {
            if w > 0 && wave >= w {
                t.perk_multiplier = v;
            }
        }
        t.calculate(level.unwrap_or(if wave >= self.final_wave {
            self.final_level
        } else {
            self.start_level
        }))
    }
    /// Native GetDropLandmineDamage 2c50490: f64 base with binary32
    /// critical factors and capped critical chance. Constant pool .01 is f32->f64.
    pub fn power(
        self,
        wave: usize,
        level: Option<u32>,
        tower: f64,
        crit: [f64; 4],
    ) -> Result<f64, String> {
        if !tower.is_finite() || tower < 0. || !crit.into_iter().all(|v| v.is_finite() && v >= 0.) {
            return Err("invalid ordinary mine power inputs".into());
        }
        let [cf, cp, sc, sp] = crit.map(|v| v as f32);
        let p = cp.min(100.) * 0.01_f32;
        let first = 1. + cf * p;
        let second = 1. + (sc * p) * (sp * 0.01_f32);
        let result = tower
            * (self.scalar(wave, level)? * f64::from(0.01_f32))
            * f64::from(first)
            * f64::from(second);
        if !result.is_finite() {
            return Err("ordinary mine power overflow".into());
        }
        Ok(result)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Armed { expiry: u64 },
    Pending { blast: u64 },
    Cooling { release: u64 },
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mine {
    center: Point,
    phase: Phase,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub rolls: u64,
    pub successful_rolls: u64,
    pub placed: u64,
    pub pool_full: u64,
    pub triggered: u64,
    pub timed_out: u64,
    pub detonated: u64,
    pub released: u64,
    pub live: u64,
    pub hits: u64,
    pub armor_blocks: u64,
    pub kills: u64,
    pub hp_removed: f64,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.successful_rolls <= self.rolls
            && self.successful_rolls == self.placed + self.pool_full
            && self.placed == self.released + self.live
            && self.triggered + self.timed_out <= self.placed
            && self.detonated <= self.triggered + self.timed_out
            && self.released <= self.detonated
            && self.live <= SLOTS as u64
            && self.kills <= self.hits
            && self.armor_blocks <= self.hits
            && self.hp_removed.is_finite()
            && self.hp_removed >= 0.
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"sampled-circle-ordinary-mines","rng":"synthetic_splitmix","rolls":{},"successful_rolls":{},"placed":{},"pool_full":{},"triggered":{},"timed_out":{},"detonated":{},"released":{},"live":{},"hits":{},"armor_blocks":{},"kills":{},"hp_removed":{},"nativeForecastReady":false}}"#,
            self.rolls,
            self.successful_rolls,
            self.placed,
            self.pool_full,
            self.triggered,
            self.timed_out,
            self.detonated,
            self.released,
            self.live,
            self.hits,
            self.armor_blocks,
            self.kills,
            self.hp_removed
        )
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Contact {
    pub id: u64,
    pub point: Point,
    pub radius: f64,
}
#[derive(Clone)]
pub(crate) struct State {
    pool: [Option<Mine>; SLOTS],
    cursor: usize,
    rng: Rng,
    next: u64,
    pub metrics: Metrics,
}
impl State {
    pub fn new(seed: u64) -> Self {
        Self {
            pool: [None; SLOTS],
            cursor: 0,
            rng: Rng(seed ^ 0xb4679aa35fca16d3),
            next: u64::MAX,
            metrics: Metrics::default(),
        }
    }
    pub fn next(&self) -> u64 {
        self.next
    }
    fn boundary(t: u64, c: Config) -> Result<u64, String> {
        (t / c.physics_ticks + 1)
            .checked_mul(c.physics_ticks)
            .ok_or("mine clock overflow".into())
    }
    pub fn death(&mut self, c: Config, t: u64, p: Point) -> Result<(), String> {
        let draw = (self.rng.unit() * 100.) as u32;
        self.death_with_draw(c, t, p, draw)
    }
    fn death_with_draw(&mut self, c: Config, t: u64, p: Point, draw: u32) -> Result<(), String> {
        if draw >= 100 || !p.x.is_finite() || !p.y.is_finite() {
            return Err("invalid mine death event".into());
        }
        self.metrics.rolls += 1;
        if c.chance_pct() <= draw as f32 {
            return Ok(());
        }
        self.metrics.successful_rolls += 1;
        if let Some(i) = (0..SLOTS)
            .map(|n| (self.cursor + n) % SLOTS)
            .find(|&i| self.pool[i].is_none())
        {
            self.cursor = i;
            self.pool[i] = Some(Mine {
                center: p,
                phase: Phase::Armed {
                    expiry: t.checked_add(c.lifetime()).ok_or("mine expiry overflow")?,
                },
            });
            self.metrics.placed += 1;
            self.metrics.live += 1;
            self.next = self.next.min(Self::boundary(t, c)?);
        } else {
            self.metrics.pool_full += 1;
        }
        Ok(())
    }
    /// Sample triggers on a fixed grid. One sampled fixed-step delay from trigger
    /// to AoE callback, one game-second sprite cooldown. Native coroutine has
    /// another yield; actual render/fixed phase is not bound by these choices.
    pub fn advance(
        &mut self,
        c: Config,
        t: u64,
        targets: &[Contact],
    ) -> Result<Vec<Point>, String> {
        if t != self.next {
            return Ok(Vec::new());
        }
        let mut blasts = Vec::new();
        let trigger = c.trigger();
        for slot in &mut self.pool {
            let Some(m) = slot.as_mut() else { continue };
            match m.phase {
                Phase::Cooling { release } if release <= t => {
                    *slot = None;
                    self.metrics.live -= 1;
                    self.metrics.released += 1;
                }
                Phase::Pending { blast } if blast <= t => {
                    blasts.push(m.center);
                    self.metrics.detonated += 1;
                    m.phase = Phase::Cooling {
                        release: t
                            .checked_add(TICKS_PER_SECOND)
                            .ok_or("mine cooldown overflow")?,
                    };
                }
                Phase::Armed { expiry } => {
                    let timeout = t >= expiry;
                    let contact = !timeout
                        && targets
                            .iter()
                            .any(|p| p.point.dist2(m.center) <= (trigger + p.radius).powi(2));
                    if timeout || contact {
                        self.metrics.timed_out += u64::from(timeout);
                        self.metrics.triggered += u64::from(contact);
                        m.phase = Phase::Pending {
                            blast: Self::boundary(t, c)?,
                        };
                    }
                }
                _ => {}
            }
        }
        self.next = if self.metrics.live == 0 {
            u64::MAX
        } else {
            Self::boundary(t, c)?
        };
        Ok(blasts)
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        chance_level: 50,
        chance_module_pct: 0.,
        radius_level: 50,
        radius_module: 0.,
        start_level: 183,
        final_level: 200,
        final_wave: 80,
        terms: MineTerms {
            research_add: 110.,
            module_add: 0.,
            enhancement: 1.64,
            perk_multiplier: 1.,
            defense_disabled: false,
        },
        units_per_world: 1.,
        timer_lab_seconds: 3.,
        physics_ticks: 6,
        perk_waves: [0; 5],
        perk_values: [1.; 5],
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_chance_integer_and_pool() {
        let c = fixture();
        assert_eq!(c.chance_pct().to_bits(), 30.000001907348633_f32.to_bits());
        let mut s = State::new(1);
        for draw in 0..100 {
            s.death_with_draw(c, 0, Point::default(), draw).unwrap();
        }
        assert_eq!(s.metrics.successful_rolls, 31);
        for _ in 0..30 {
            s.death_with_draw(c, 0, Point::default(), 0).unwrap();
        }
        assert_eq!((s.metrics.placed, s.metrics.pool_full), (50, 11));
        assert!(s.metrics.valid());
    }
    #[test]
    fn sampled_trigger_timeout_and_cooldown() {
        let c = fixture();
        let p = Point::default();
        let mut s = State::new(1);
        s.death_with_draw(c, 0, p, 0).unwrap();
        let targets = [Contact {
            id: 1,
            point: p,
            radius: 0.,
        }];
        assert!(s.advance(c, 6, &targets).unwrap().is_empty());
        assert_eq!(s.advance(c, 12, &targets).unwrap(), vec![p]);
        for t in (18..=312).step_by(6) {
            assert!(s.advance(c, t, &[]).unwrap().is_empty());
        }
        assert_eq!(s.next(), u64::MAX);
        assert!(s.metrics.valid());
        let mut s = State::new(1);
        s.death_with_draw(c, 0, p, 0).unwrap();
        for t in (6..=8400).step_by(6) {
            assert!(s.advance(c, t, &[]).unwrap().is_empty());
        }
        assert_eq!(s.metrics.timed_out, 1);
        assert_eq!(s.advance(c, 8406, &[]).unwrap(), vec![p]);
        assert!(s.metrics.valid());
    }
    #[test]
    fn source_power_caps_crit_chance() {
        let mut c = fixture();
        c.terms = MineTerms {
            research_add: 0.,
            module_add: 0.,
            enhancement: 1.,
            perk_multiplier: 1.,
            defense_disabled: false,
        };
        assert_eq!(c.scalar(80, None).unwrap(), 2100.);
        let a = c.power(80, None, 10., [2., 100., 3., 50.]).unwrap();
        let b = c.power(80, None, 10., [2., 150., 3., 50.]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, 10. * (2100. * f64::from(0.01_f32)) * 3. * 2.5);
    }
}
