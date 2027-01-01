//! Experimental sampled Poison Swamp / Smart Missile model. All field units,
//! effective damage and cadence inputs are explicit; no Unity trajectory claim.
use crate::{spatial::Point, uw::Timer, Rng};
use std::{collections::BTreeMap, f64::consts::TAU};
const NEVER: u64 = u64::MAX;
const MAX_PENDING: u64 = 100_000;
const MAX_MISSILES: usize = 150;
/// Optional v30 arithmetic. Isolated modes distinguish entry and Rend errors.
/// Sampled frame phase is a separate hypothesis, never implied by the math.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SwampRule {
    Entry,
    Product,
    Both,
    Frame,
}
impl SwampRule {
    fn read(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        Ok(match m.remove("source_swamp_model") {
            None => None,
            Some("first_only") => Some(Self::Entry),
            Some("rend_product") => Some(Self::Product),
            Some("first_and_product") => Some(Self::Both),
            Some("first_product_frame") => Some(Self::Frame),
            _ => return Err("invalid source_swamp_model".into()),
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::Entry => "first_only",
            Self::Product => "rend_product",
            Self::Both => "first_and_product",
            Self::Frame => "first_product_frame",
        }
    }
    pub fn product(self) -> bool {
        self != Self::Entry
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Swamp {
    pub rule: Option<SwampRule>,
    pub cd: u64,
    pub duration: u64,
    pub center: f64,
    pub radius: f64,
    pub center_radius_scale: f64,
    pub center_radius_offset: f64,
    pub damage: f64,
    pub pulse: u64,
    pub ramp: f64,
    pub stun_chance: f64,
    pub stun_ticks: u64,
}
impl Swamp {
    /// Optional author-model relation for new zones. A radius perk may move the
    /// center too; already created zones retain both their center and radius.
    /// Zero scale preserves the original fixed-center behavior exactly.
    pub fn with_radius_multiplier(mut self, multiplier: f64) -> Self {
        self.radius *= multiplier;
        if self.center_radius_scale > 0. {
            self.center =
                (self.radius * self.center_radius_scale + self.center_radius_offset).max(0.);
        }
        self
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Missiles {
    pub cd: u64,
    pub quantity: u32,
    pub gap: u64,
    pub lifetime: u64,
    pub speed: f64,
    pub search: f64,
    pub collision: f64,
    pub blast: f64,
    pub damage: f64,
    pub amplifier: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct SpotlightMissiles {
    pub interval: u64,
    pub first: u64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub swamp: Option<Swamp>,
    pub missiles: Option<Missiles>,
    pub spotlight_missiles: Option<SpotlightMissiles>,
    pub ps_rend_fraction: f64,
    pub ps_rend_additional_types: u32,
    pub crit_chance: f64,
    pub crit_factor: f64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        fn enabled(m: &mut BTreeMap<&str, &str>, key: &str) -> Result<bool, String> {
            match m.remove(key) {
                None | Some("false") => Ok(false),
                Some("true") => Ok(true),
                _ => Err(format!("invalid {key}")),
            }
        }
        macro_rules! get {
            ($k:literal,$ty:ty) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        let swamp = if enabled(m, "poison_swamp_enabled")? {
            Some(Swamp {
                rule: SwampRule::read(m)?,
                cd: get!("ps_cooldown_ticks", u64),
                duration: get!("ps_duration_ticks", u64),
                center: get!("ps_center_radius", f64),
                radius: get!("ps_radius", f64),
                center_radius_scale: m
                    .remove("ps_center_radius_scale")
                    .unwrap_or("0")
                    .parse()
                    .map_err(|_| "invalid ps_center_radius_scale")?,
                center_radius_offset: m
                    .remove("ps_center_radius_offset")
                    .unwrap_or("0")
                    .parse()
                    .map_err(|_| "invalid ps_center_radius_offset")?,
                damage: get!("ps_hit_damage", f64),
                pulse: get!("ps_pulse_ticks", u64),
                ramp: get!("ps_ramp_factor", f64),
                stun_chance: get!("ps_stun_chance", f64),
                stun_ticks: get!("ps_stun_ticks", u64),
            })
        } else {
            None
        };
        let missiles = if enabled(m, "smart_missiles_enabled")? {
            Some(Missiles {
                cd: get!("sm_cooldown_ticks", u64),
                quantity: get!("sm_quantity", u32),
                gap: get!("sm_launch_gap_ticks", u64),
                lifetime: get!("sm_lifetime_ticks", u64),
                speed: get!("sm_speed_per_tick", f64),
                search: get!("sm_search_radius", f64),
                collision: get!("sm_collision_radius", f64),
                blast: get!("sm_blast_radius", f64),
                damage: get!("sm_hit_damage", f64),
                amplifier: get!("sm_amplifier", f64),
            })
        } else {
            None
        };
        let spotlight_missiles = if enabled(m, "spotlight_missiles_enabled")? {
            Some(SpotlightMissiles {
                interval: get!("slm_interval_ticks", u64),
                first: get!("slm_first_tick", u64),
            })
        } else {
            None
        };
        if spotlight_missiles.is_some() && missiles.is_none() {
            return Err("Spotlight missiles require Smart Missile configuration".into());
        }
        if swamp.is_none() && missiles.is_none() {
            return Ok(None);
        }
        let c = Self {
            swamp,
            missiles,
            spotlight_missiles,
            ps_rend_fraction: m
                .remove("ps_rend_fraction")
                .unwrap_or("0")
                .parse()
                .map_err(|_| "invalid ps_rend_fraction")?,
            ps_rend_additional_types: m
                .remove("ps_rend_additional_types")
                .unwrap_or("0")
                .parse()
                .map_err(|_| "invalid ps_rend_additional_types")?,
            crit_chance: get!("ordnance_crit_chance", f64),
            crit_factor: get!("ordnance_crit_factor", f64),
        };
        c.validate()?;
        Ok(Some(c))
    }
    /// Both branches share the same class unlocks. The older SDK estimate
    /// omits Main.renderArmorMult. The recovered product uses the CURRENT
    /// workshop increment and the pre-hit target stack, rounded to binary32.
    pub fn swamp_rend(
        self,
        kind: Option<crate::roster::Kind>,
        boss: bool,
        rend: f64,
        step: Option<f64>,
    ) -> f64 {
        use crate::roster::Kind;
        if self.ps_rend_fraction == 0. {
            return 1.;
        }
        let required = match kind {
            Some(Kind::Ray) => return 1.,
            None if boss => 5,
            None | Some(Kind::Basic) => 0,
            Some(Kind::Ranged) => 1,
            Some(Kind::Fast) => 2,
            Some(Kind::Tank) => 3,
            Some(Kind::Protector) => 4,
            Some(Kind::Boss) => 5,
            Some(Kind::Vampire) => 6,
            Some(Kind::ScatterChild) => 7,
            Some(Kind::Scatter) => 8,
            Some(Kind::Saboteur) => 9,
            Some(Kind::Commander) => 10,
            Some(Kind::Overcharge) => 11,
        };
        if required <= self.ps_rend_additional_types {
            if let Some(step) = step {
                let value = self.ps_rend_fraction as f32 * step as f32;
                f64::from(1.0f32 + value * (rend as f32).max(1.))
            } else {
                1. + (rend - 1.) * self.ps_rend_fraction
            }
        } else {
            1.
        }
    }
    pub fn validate(self) -> Result<(), String> {
        let bounded = |x: f64, max: f64| x.is_finite() && (0.0..=max).contains(&x);
        let ticks = |x: u64| (1..=100_000_000).contains(&x);
        if self.swamp.is_none() && self.missiles.is_none()
            || !bounded(self.crit_chance, 1.)
            || !bounded(self.crit_factor, 1e6)
            || self.crit_factor < 1.
            || !bounded(self.ps_rend_fraction, 1.)
            || self.ps_rend_additional_types > 11
            || self.swamp.is_none()
                && (self.ps_rend_fraction != 0. || self.ps_rend_additional_types != 0)
        {
            return Err("invalid ordnance configuration".into());
        }
        if let Some(s) = self.spotlight_missiles {
            if self.missiles.is_none() || !ticks(s.interval) || s.first > 100_000_000 {
                return Err("invalid Spotlight Missile inputs".into());
            }
        }
        if let Some(s) = self.swamp {
            if !ticks(s.cd)
                || !ticks(s.duration)
                || s.duration > s.cd * 32
                || !ticks(s.pulse)
                || !bounded(s.center, 1e6)
                || !bounded(s.radius, 1e6)
                || !bounded(s.center_radius_scale, 1e6)
                || !s.center_radius_offset.is_finite()
                || s.center_radius_offset.abs() > 1e6
                || s.center_radius_scale == 0. && s.center_radius_offset != 0.
                || s.center_radius_scale > 0. && {
                    let expected =
                        (s.radius * s.center_radius_scale + s.center_radius_offset).max(0.);
                    (s.center - expected).abs() > 1e-12 * (1. + s.center.abs())
                }
                || s.radius == 0.
                || !bounded(s.damage, 1e200)
                || s.damage == 0.
                || !bounded(s.ramp, 100.)
                || s.ramp == 0.
                || !bounded(s.stun_chance, 1.)
                || s.stun_ticks > 1_000_000
                || s.stun_chance > 0. && s.stun_ticks == 0
            {
                return Err("invalid Poison Swamp inputs".into());
            }
        }
        if let Some(s) = self.missiles {
            if !ticks(s.cd)
                || !(1..=64).contains(&s.quantity)
                || !(1..=1_000_000).contains(&s.gap)
                || !(1..=1_000_000).contains(&s.lifetime)
                || !bounded(s.speed, 1e6)
                || s.speed == 0.
                || !bounded(s.search, 1e6)
                || s.search == 0.
                || !bounded(s.collision, 1e6)
                || s.collision == 0.
                || !bounded(s.blast, 1e6)
                || !bounded(s.damage, 1e200)
                || s.damage == 0.
                || !bounded(s.amplifier, 1e6)
                || s.amplifier < 1.
            {
                return Err("invalid Smart Missile inputs".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Poison {
    pub mask: u32,
    pub next: Option<u64>,
    pub pulses: u64,
    pub stunned_until: u64,
}
impl Poison {
    pub fn poisoned(self) -> bool {
        self.next.is_some()
    }
    pub fn enter(&mut self, mask: u32, t: u64, c: Swamp) -> u32 {
        let entered = mask & !self.mask;
        self.mask = mask;
        if entered != 0 && self.next.is_none() {
            self.next = Some(t + c.pulse);
        }
        entered.count_ones()
    }
    pub fn pulse(&mut self, t: u64, c: Swamp, frame: bool) -> Option<f64> {
        let deadline = self.next?;
        if c.rule == Some(SwampRule::Frame) {
            // A late update schedules from NOW. No catch-up or duplicate pulse.
            if !frame || t <= deadline {
                return None;
            }
        } else if t != deadline {
            return None;
        }
        self.pulses += 1;
        self.next = Some(t + c.pulse);
        if c.rule == Some(SwampRule::Frame) {
            Some(c.damage * f64::from(c.ramp as f32 * self.pulses as f32))
        } else {
            Some(c.damage * c.ramp * self.pulses as f64)
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Zone {
    slot: u32,
    end: u64,
    center: Point,
    radius2: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct TargetPoint {
    pub id: u64,
    pub p: Point,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Missile {
    pub position: Point,
    heading: f64,
    target: Option<u64>,
    pub expires: u64,
    pub tactical: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Impact {
    pub direct: u64,
    pub point: Point,
}
fn collision_fraction(a: Point, b: Point, p: Point, r: f64) -> Option<f64> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let x = a.x - p.x;
    let y = a.y - p.y;
    let c = x * x + y * y - r * r;
    if c <= 0. {
        return Some(0.);
    }
    let aa = dx * dx + dy * dy;
    if aa == 0. {
        return None;
    }
    let bb = x * dx + y * dy;
    let disc = bb * bb - aa * c;
    if bb >= 0. || disc < 0. {
        return None;
    }
    let f = (-bb - disc.sqrt()) / aa;
    (0.0..=1.).contains(&f).then_some(f)
}
impl Missile {
    pub fn new(t: u64, c: Missiles, rng: &mut Rng) -> Self {
        Self {
            position: Point::default(),
            heading: rng.unit() * TAU,
            target: None,
            expires: t + c.lifetime,
            tactical: false,
        }
    }
    pub fn lock(&mut self, id: u64) {
        self.target = Some(id);
    }
    pub fn travel(&mut self, c: Missiles, targets: &[TargetPoint]) -> Option<Impact> {
        let a = self.position;
        let locked = self
            .target
            .and_then(|id| targets.iter().find(|x| x.id == id));
        let target = locked.or_else(|| {
            targets
                .iter()
                .filter(|x| x.p.dist2(a) <= c.search * c.search)
                .min_by(|x, y| x.p.dist2(a).total_cmp(&y.p.dist2(a)).then(x.id.cmp(&y.id)))
        });
        let mut speed = c.speed;
        self.target = target.map(|x| x.id);
        if let Some(x) = target {
            let distance = x.p.dist2(a).sqrt();
            if distance > 0. {
                self.heading = (x.p.y - a.y).atan2(x.p.x - a.x);
            }
            speed = (3. * speed).min(distance);
        }
        let b = Point {
            x: a.x + speed * self.heading.cos(),
            y: a.y + speed * self.heading.sin(),
        };
        let hit = targets
            .iter()
            .filter(|x| !self.tactical || self.target == Some(x.id))
            .filter_map(|x| collision_fraction(a, b, x.p, c.collision).map(|f| (f, x.id)))
            .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        if let Some((f, id)) = hit {
            Some(Impact {
                direct: id,
                point: Point {
                    x: a.x + (b.x - a.x) * f,
                    y: a.y + (b.y - a.y) * f,
                },
            })
        } else {
            self.position = b;
            None
        }
    }
}
pub(crate) fn missile_multiplier(previous: u64, amplifier: f64) -> f64 {
    if previous == 0 || amplifier == 1. {
        1.
    } else {
        previous as f64 * amplifier
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SpotlightMetrics {
    pub due: u64,
    pub launched: u64,
    pub no_target: u64,
    pub dropped: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub ps_activations: u64,
    pub ps_entries: u64,
    pub ps_rule: Option<SwampRule>,
    pub ps_entry_hits: u64,
    pub ps_pulses: u64,
    pub ps_stuns: u64,
    pub ps_hp: f64,
    pub max_swamps: u64,
    pub sm_volleys: u64,
    pub sm_scheduled: u64,
    pub sm_launched: u64,
    pub sm_dropped: u64,
    pub sm_impacts: u64,
    pub sm_expired: u64,
    pub sm_pending: u64,
    pub sm_in_flight: u64,
    pub sm_hits: u64,
    pub sm_hp: f64,
    pub ultimate_crits: u64,
    pub spotlight: Option<SpotlightMetrics>,
}
impl Metrics {
    pub fn valid(self) -> bool {
        self.sm_scheduled == self.sm_launched + self.sm_dropped + self.sm_pending
            && self.sm_launched == self.sm_impacts + self.sm_expired + self.sm_in_flight
            && self.ps_entry_hits <= self.ps_entries
            && self.ps_hp.is_finite()
            && self.ps_hp >= 0.
            && self.sm_hp.is_finite()
            && self.sm_hp >= 0.
            && self.spotlight.is_none_or(|s| {
                s.due == s.launched + s.no_target + s.dropped
                    && s.launched <= self.sm_launched
                    && s.dropped <= self.sm_dropped
            })
    }
    pub fn json(self) -> String {
        let mut json = format!("{{\"ps_activations\":{},\"ps_entries\":{},\"ps_pulses\":{},\"ps_stuns\":{},\"ps_hp_removed\":{},\"max_swamps\":{},\"sm_volleys\":{},\"sm_scheduled\":{},\"sm_launched\":{},\"sm_dropped\":{},\"sm_impacts\":{},\"sm_expired\":{},\"sm_pending\":{},\"sm_in_flight\":{},\"sm_hits\":{},\"sm_hp_removed\":{},\"ultimate_crits\":{}}}",self.ps_activations,self.ps_entries,self.ps_pulses,self.ps_stuns,self.ps_hp,self.max_swamps,self.sm_volleys,self.sm_scheduled,self.sm_launched,self.sm_dropped,self.sm_impacts,self.sm_expired,self.sm_pending,self.sm_in_flight,self.sm_hits,self.sm_hp,self.ultimate_crits);
        if let Some(rule) = self.ps_rule {
            json.pop();
            json.push_str(&format!(r#","source_swamp":{{"model":"{}","initial_hits":{},"reentries_without_hit":{},"nativeForecastReady":false}}}}"#,rule.name(),self.ps_entry_hits,self.ps_entries-self.ps_entry_hits));
        }
        if let Some(s) = self.spotlight {
            json.pop();
            json.push_str(&format!(",\"spotlight_missiles\":{{\"due\":{},\"launched\":{},\"no_target\":{},\"dropped\":{}}}}}", s.due, s.launched, s.no_target, s.dropped));
        }
        json
    }
}
#[derive(Clone)]
pub(crate) struct State {
    next_swamp: u64,
    next_spotlight: u64,
    zones: Vec<Zone>,
    sm: Timer,
    pending: BTreeMap<u64, u64>,
    pub flight: Vec<Missile>,
    // Reused scratch arrays avoid allocating at every sampled movement tick.
    // They are empty between phases except targets, which are rebuilt in order.
    pub scratch_flight: Vec<Missile>,
    pub scratch_targets: Vec<TargetPoint>,
    pub scratch_ids: Vec<u64>,
    pub metrics: Metrics,
    heading_rng: Rng,
    spotlight_rng: Rng,
}
impl State {
    pub fn new(c: Config, seed: u64) -> Self {
        Self {
            next_swamp: c
                .swamp
                .map_or(NEVER, |s| if s.cd <= s.duration { 0 } else { s.cd }),
            next_spotlight: c.spotlight_missiles.map_or(NEVER, |s| s.first),
            zones: Vec::new(),
            sm: Timer::new(c.missiles.map_or(0, |s| s.cd), 0),
            pending: BTreeMap::new(),
            flight: Vec::new(),
            scratch_flight: Vec::new(),
            scratch_targets: Vec::new(),
            scratch_ids: Vec::new(),
            metrics: Metrics {
                ps_rule: c.swamp.and_then(|s| s.rule),
                spotlight: c.spotlight_missiles.map(|_| SpotlightMetrics::default()),
                ..Metrics::default()
            },
            heading_rng: Rng(seed ^ 0x2af36d9bd1c38e72),
            spotlight_rng: Rng(seed ^ 0xc2b8de1a8753f469),
        }
    }
    pub fn next(&self, t: u64) -> u64 {
        self.next_swamp
            .min(self.next_spotlight)
            .min(self.zones.iter().map(|z| z.end).min().unwrap_or(NEVER))
            .min(self.sm.due())
            .min(self.pending.keys().next().copied().unwrap_or(NEVER))
            .min(if self.flight.is_empty() { NEVER } else { t + 1 })
    }
    pub fn pickup(&mut self, cut: u64) {
        self.sm.cut(cut);
    }
    pub fn prepare(&mut self, t: u64, c: Config, seed: u64) -> Result<u32, String> {
        let mut reset = 0;
        self.zones.retain(|z| z.end > t);
        if let Some(s) = c.swamp {
            if self.next_swamp == t {
                let epoch = self.metrics.ps_activations;
                let slot = 1u32 << (epoch % 32);
                let mut rng =
                    Rng(seed ^ 0x5b52981d932a18e7 ^ epoch.wrapping_mul(0x9e3779b97f4a7c15));
                let center = Point::polar(s.center, rng.unit() * TAU);
                self.zones.push(Zone {
                    slot,
                    end: t + s.duration,
                    center,
                    radius2: s.radius * s.radius,
                });
                reset = slot;
                self.metrics.ps_activations += 1;
                self.next_swamp += s.cd;
                self.metrics.max_swamps = self.metrics.max_swamps.max(self.zones.len() as u64);
            }
        }
        if let Some(s) = c.missiles {
            let n = self.sm.mature(t, s.cd);
            let count = n
                .checked_mul(s.quantity as u64)
                .ok_or("missile schedule overflow")?;
            if count > MAX_PENDING || self.metrics.sm_pending + count > MAX_PENDING {
                return Err("missile launch backlog exceeds experimental limit".into());
            }
            self.metrics.sm_volleys += n;
            self.metrics.sm_scheduled += count;
            self.metrics.sm_pending += count;
            if n > 0 {
                for i in 0..s.quantity as u64 {
                    *self.pending.entry(t + i * s.gap).or_default() += n;
                }
            }
        }
        Ok(reset)
    }
    pub fn mask(&self, p: Point) -> u32 {
        self.zones
            .iter()
            .filter(|z| p.dist2(z.center) <= z.radius2)
            .fold(0, |m, z| m | z.slot)
    }
    pub fn launch(&mut self, t: u64, c: Missiles) {
        let n = self.pending.remove(&t).unwrap_or(0);
        self.metrics.sm_pending -= n;
        let allowed = n.min((MAX_MISSILES - self.flight.len()) as u64);
        for _ in 0..allowed {
            self.flight.push(Missile::new(t, c, &mut self.heading_rng));
        }
        self.metrics.sm_launched += allowed;
        self.metrics.sm_dropped += n - allowed;
    }
    pub fn launch_tactical(&mut self, t: u64, c: Missiles, id: u64) -> bool {
        self.metrics.sm_scheduled += 1;
        if self.flight.len() >= MAX_MISSILES {
            self.metrics.sm_dropped += 1;
            return false;
        }
        let mut m = Missile::new(t, c, &mut self.heading_rng);
        m.tactical = true;
        m.lock(id);
        self.flight.push(m);
        self.metrics.sm_launched += 1;
        true
    }
    pub fn spotlight_due(&self, t: u64) -> bool {
        self.next_spotlight == t
    }
    /// Independent clock. No-target cycles consume the interval; GComp only
    /// modifies the main SM timer. The phase is an explicit caller input.
    pub fn launch_spotlight(&mut self, t: u64, c: Config, targets: &[u64]) {
        let slm = c.spotlight_missiles.expect("validated SLM configuration");
        self.next_spotlight = t + slm.interval;
        let metric = self.metrics.spotlight.as_mut().unwrap();
        metric.due += 1;
        if targets.is_empty() {
            metric.no_target += 1;
            return;
        }
        let index = (self.spotlight_rng.unit() * targets.len() as f64) as usize;
        self.metrics.sm_scheduled += 1;
        if self.flight.len() >= MAX_MISSILES {
            self.metrics.sm_dropped += 1;
            metric.dropped += 1;
            return;
        }
        let mut missile = Missile::new(t, c.missiles.unwrap(), &mut self.heading_rng);
        missile.lock(targets[index]);
        self.flight.push(missile);
        self.metrics.sm_launched += 1;
        metric.launched += 1;
    }
    pub fn snapshot(&self) -> Metrics {
        Metrics {
            sm_in_flight: self.flight.len() as u64,
            ..self.metrics
        }
    }
}
#[cfg(test)]
pub(crate) fn fixture() -> Config {
    Config {
        swamp: Some(Swamp {
            rule: None,
            cd: 4,
            duration: 6,
            center: 0.,
            radius: 20.,
            center_radius_scale: 0.,
            center_radius_offset: 0.,
            damage: 10.,
            pulse: 2,
            ramp: 1.5,
            stun_chance: 0.,
            stun_ticks: 0,
        }),
        missiles: Some(Missiles {
            cd: 4,
            quantity: 2,
            gap: 1,
            lifetime: 5,
            speed: 2.,
            search: 20.,
            collision: 0.1,
            blast: 0.,
            damage: 10.,
            amplifier: 3.,
        }),
        spotlight_missiles: None,
        ps_rend_fraction: 0.,
        ps_rend_additional_types: 0,
        crit_chance: 0.,
        crit_factor: 2.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_swamp_product_rounds_to_float_and_respects_unlocks() {
        use crate::roster::Kind;
        let mut c = fixture();
        c.ps_rend_fraction = 0.9;
        c.ps_rend_additional_types = 4;
        let step = Some(0.5783399939537048);
        // Independent binary32 operations captured as exact f64 values.
        assert_eq!(c.swamp_rend(None, false, 31.185, step), 17.231977462768555);
        assert_eq!(
            c.swamp_rend(Some(Kind::Protector), false, 0., step),
            1.5205059051513672
        );
        assert_eq!(c.swamp_rend(None, true, 31.185, step), 1.);
        c.ps_rend_additional_types = 11;
        assert_eq!(
            c.swamp_rend(Some(Kind::Overcharge), false, 1., step),
            1.5205059051513672
        );
        assert_eq!(c.swamp_rend(Some(Kind::Ray), false, 31.185, step), 1.);
        assert_eq!(c.swamp_rend(None, true, 1., None), 1.);
        assert_eq!(c.swamp_rend(None, true, 1., Some(0.)), 1.);
        c.ps_rend_fraction = 0.;
        assert_eq!(c.swamp_rend(None, true, 31.185, step), 1.);
        assert!(SwampRule::read(&mut BTreeMap::from([("source_swamp_model", "guess")])).is_err());
    }
    #[test]
    fn sampled_poison_is_strict_and_does_not_replay_missed_updates() {
        let mut c = fixture().swamp.unwrap();
        c.rule = Some(SwampRule::Frame);
        let mut p = Poison::default();
        assert_eq!(p.enter(1, 0, c), 1);
        assert_eq!(p.pulse(2, c, true), None);
        assert_eq!(p.pulse(3, c, false), None);
        assert_eq!(p.enter(3, 5, c), 1);
        assert_eq!(p.pulse(8, c, true), Some(15.));
        assert_eq!(p.next, Some(10));
        assert_eq!(p.pulse(10, c, true), None);
        assert_eq!(p.pulse(11, c, true), Some(30.));
    }
    #[test]
    fn poison_lifetime_entry_and_pulse() {
        let c = fixture().swamp.unwrap();
        let mut p = Poison::default();
        assert_eq!(p.enter(3, 0, c), 2);
        assert_eq!(p.enter(3, 1, c), 0);
        assert_eq!(p.pulse(2, c, true), Some(15.));
        assert_eq!(p.enter(0, 3, c), 0);
        assert!(p.poisoned());
        assert_eq!(p.pulse(4, c, true), Some(30.));
        assert_eq!(p.enter(4, 4, c), 1);
        assert_eq!(p.pulse(6, c, true), Some(45.));
    }
    #[test]
    fn swamp_clock_not_cut_and_missile_overshoot() {
        let c = fixture();
        let mut a = State::new(c, 1);
        let mut b = State::new(c, 1);
        for t in 0..20 {
            if t == 2 {
                a.pickup(11)
            }
            a.prepare(t, c, 1).unwrap();
            b.prepare(t, c, 1).unwrap();
            assert_eq!(a.metrics.ps_activations, b.metrics.ps_activations);
            assert_eq!(a.mask(Point::default()), b.mask(Point::default()));
        }
        assert!(a.metrics.sm_volleys > b.metrics.sm_volleys);
        assert_eq!(a.metrics.max_swamps, 2);
    }
    #[test]
    fn missile_retargets_and_intercepts_other_enemy() {
        let c = fixture().missiles.unwrap();
        let mut m = Missile {
            position: Point::default(),
            heading: 0.,
            target: Some(3),
            expires: 100,
            tactical: false,
        };
        let targets = [
            TargetPoint {
                id: 1,
                p: Point { x: 2., y: 0. },
            },
            TargetPoint {
                id: 3,
                p: Point { x: 5., y: 0. },
            },
        ];
        assert_eq!(m.travel(c, &targets).unwrap().direct, 1);
        let mut m = Missile {
            position: Point::default(),
            heading: 0.,
            target: Some(99),
            expires: 100,
            tactical: false,
        };
        assert_eq!(m.travel(c, &targets).unwrap().direct, 1);
        assert_eq!(missile_multiplier(0, 3.), 1.);
        assert_eq!(missile_multiplier(1, 3.), 3.);
        assert_eq!(missile_multiplier(2, 3.), 6.);
        assert_eq!(missile_multiplier(9, 1.), 1.);
    }
    #[test]
    fn missile_capacity_and_backlog_reject() {
        let mut c = fixture();
        let mut m = c.missiles.unwrap();
        m.quantity = 64;
        m.cd = 1;
        c.missiles = Some(m);
        let mut s = State::new(c, 1);
        for t in 0..20 {
            s.prepare(t, c, 1).unwrap();
            s.launch(t, m);
        }
        assert_eq!(s.flight.len(), 150);
        assert!(s.metrics.sm_dropped > 0);
        assert!(s.snapshot().valid());
        s.pickup(100000);
        assert!(s.prepare(20, c, 1).is_err());
    }

    #[test]
    fn spotlight_clock_independent_of_gcomp_and_no_target_cycles() {
        let mut c = fixture();
        c.swamp = None;
        c.spotlight_missiles = Some(SpotlightMissiles {
            interval: 4,
            first: 5,
        });
        c.validate().unwrap();
        let mut s = State::new(c, 17);
        s.pickup(100);
        assert!(!s.spotlight_due(0));
        assert!(!s.spotlight_due(4));
        assert!(s.spotlight_due(5));
        s.launch_spotlight(5, c, &[]);
        assert_eq!(s.next_spotlight, 9);
        assert_eq!(s.metrics.spotlight.unwrap().no_target, 1);
        assert_eq!(s.metrics.sm_scheduled, 0);
        s.launch_spotlight(9, c, &[7, 19]);
        assert!(matches!(s.flight[0].target, Some(7 | 19)));
        assert!(!s.flight[0].tactical);
        assert_eq!(s.flight[0].expires, 9 + c.missiles.unwrap().lifetime);
        assert_eq!(s.next_spotlight, 13);
        assert!(s.snapshot().valid());
        let mut bad = c;
        bad.missiles = None;
        assert!(bad.validate().is_err());
    }
    #[test]
    fn spotlight_target_stream_is_separate_from_missile_headings() {
        let mut c = fixture();
        c.spotlight_missiles = Some(SpotlightMissiles {
            interval: 4,
            first: 5,
        });
        let mut a = State::new(c, 813100);
        let mut b = State::new(c, 813100);
        for _ in 0..9 {
            b.heading_rng.unit();
        }
        for t in [5, 9, 13, 17] {
            a.launch_spotlight(t, c, &[1, 7, 19]);
            b.launch_spotlight(t, c, &[1, 7, 19]);
            assert_eq!(
                a.flight.last().unwrap().target,
                b.flight.last().unwrap().target
            );
        }
        assert!(a.snapshot().valid());
        assert!(b.snapshot().valid());
    }

    #[test]
    fn swamp_rend_uses_live_multiplier_and_exact_author_enemy_unlock_order() {
        use crate::roster::Kind;
        let mut c = fixture();
        c.ps_rend_fraction = 0.9;
        let kinds = [
            Kind::Basic,
            Kind::Ranged,
            Kind::Fast,
            Kind::Tank,
            Kind::Protector,
            Kind::Boss,
            Kind::Vampire,
            Kind::ScatterChild,
            Kind::Scatter,
            Kind::Saboteur,
            Kind::Commander,
            Kind::Overcharge,
        ];
        for level in 0..=11 {
            c.ps_rend_additional_types = level;
            for (index, kind) in kinds.into_iter().enumerate() {
                assert_eq!(
                    c.swamp_rend(Some(kind), kind == Kind::Boss, 5., None),
                    if index <= level as usize { 4.6 } else { 1. }
                );
                assert_eq!(c.swamp_rend(Some(kind), kind == Kind::Boss, 1., None), 1.);
            }
            assert_eq!(c.swamp_rend(Some(Kind::Ray), false, 29.295, None), 1.);
        }
        assert!((c.swamp_rend(Some(Kind::Basic), false, 29.295, None) - 26.4655).abs() < 1e-12);
        c.ps_rend_fraction = 0.;
        assert_eq!(c.swamp_rend(Some(Kind::Basic), false, 29.295, None), 1.);
    }
    #[test]
    fn swamp_radius_perk_moves_only_new_centers_and_handles_clamp() {
        let mut c = fixture();
        let ps = c.swamp.as_mut().unwrap();
        ps.cd = 4;
        ps.duration = 6;
        ps.center = 0.;
        ps.radius = 1.;
        ps.center_radius_scale = 1.;
        ps.center_radius_offset = -2.;
        c.validate().unwrap();
        let mut state = State::new(c, 813100);
        state.prepare(0, c, 813100).unwrap();
        assert_eq!(state.zones.len(), 1);
        assert_eq!(state.zones[0].center.norm2(), 0.);
        assert_eq!(state.zones[0].radius2, 1.);
        let scaled = c.swamp.unwrap().with_radius_multiplier(3.);
        assert_eq!((scaled.center, scaled.radius), (1., 3.));
        c.swamp = Some(scaled);
        c.validate().unwrap();
        state.prepare(4, c, 813100).unwrap();
        assert_eq!(state.zones.len(), 2);
        assert_eq!(state.zones[0].center.norm2(), 0.);
        assert_eq!(state.zones[0].radius2, 1.);
        assert!((state.zones[1].center.norm2() - 1.).abs() < 1e-14);
        assert_eq!(state.zones[1].radius2, 9.);
    }
    #[test]
    fn swamp_center_relation_rejects_inconsistent_or_nonfinite_geometry() {
        let mut c = fixture();
        c.swamp.as_mut().unwrap().center_radius_offset = -1.;
        assert!(c.validate().is_err()); // Offset cannot silently enable policy.
        c.swamp.as_mut().unwrap().center_radius_scale = 1.;
        assert!(c.validate().is_err()); // Stored base center disagrees.
        c.swamp.as_mut().unwrap().center = 19.;
        c.validate().unwrap();
        for value in [f64::NAN, f64::INFINITY, -1., 1e6 + 1.] {
            let mut bad = c;
            bad.swamp.as_mut().unwrap().center_radius_scale = value;
            assert!(bad.validate().is_err());
        }
        for value in [f64::NAN, f64::INFINITY, -1e6 - 1., 1e6 + 1.] {
            let mut bad = c;
            bad.swamp.as_mut().unwrap().center_radius_offset = value;
            assert!(bad.validate().is_err());
        }
        let mut huge = c;
        huge.swamp = Some(c.swamp.unwrap().with_radius_multiplier(1e6));
        assert!(huge.validate().is_err());
        let fixed = fixture().swamp.unwrap().with_radius_multiplier(1.5);
        assert_eq!((fixed.center, fixed.radius), (0., 30.));
    }
}
