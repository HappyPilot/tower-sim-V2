//! Sampled firing clock. Curve is a port of the pinned MIT TheTowerSDK 0.14.1
//! sheet model (effective-paths/firing/compute.js); not a measured Unity clock.
//! License/provenance: native/licenses/SDK-0.14.1-LICENSE and SDK-0.14.1-NOTICE.
use crate::Rng;
use std::collections::BTreeMap;
const SCALE: u128 = 1_000_000_000;
const KEYS: [f64; 23] = [
    0., 2., 2.5, 3., 3.5, 4., 4.5, 5., 5.5, 6., 6.5, 7., 7.5, 8., 8.5, 9., 9.5, 10., 11., 12., 13.,
    14., 15.,
];
const RATES: [f64; 23] = [
    1., 0.96, 0.93, 0.9, 0.87, 0.84, 0.81, 0.79, 0.77, 0.75, 0.73, 0.71, 0.69, 0.67, 0.65, 0.63,
    0.61, 0.58, 0.56, 0.54, 0.53, 0.52, 0.51,
];
pub(crate) fn bullets(a: f64) -> f64 {
    if a >= 42. {
        a * 0.375
    } else if a >= 16. {
        a * (0.505 - 0.005 * (a - 16.).floor())
    } else {
        let i = KEYS.partition_point(|v| *v <= a).saturating_sub(1);
        a * RATES[i]
    }
}
pub(crate) fn game_speed(s: f64) -> f64 {
    s * if s >= 5. {
        0.8
    } else if s >= 4.5 {
        0.82
    } else if s >= 4. {
        0.84
    } else if s >= 3.5 {
        0.88
    } else if s >= 3. {
        0.92
    } else if s >= 2.5 {
        0.95
    } else if s >= 2. {
        1.
    } else {
        1.07
    }
}
pub(crate) fn rapid_factor(a: f64) -> f64 {
    if a < 2.3 {
        3.75
    } else if a < 4. {
        3.65
    } else if a < 8. {
        3.5
    } else {
        3.35
    }
}
/// Source Main._calculateAttackSpeedUpgradeBonuses. Explicit effective terms
/// from one pinned save, not an inferred live cache. Dynamic restorative
/// effects are applied by the caller; the native module timer remains separate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AttackSpeedTerms {
    pub level: u32,
    pub card: f32,
    pub lab: f32,
    pub mastery: f32,
    pub module: f32,
    pub enhancement: f32,
    pub vault: f32,
    pub relic: f32,
}
impl AttackSpeedTerms {
    pub fn parse(s: &str) -> Result<Self, String> {
        let a: Vec<_> = s.split(',').collect();
        if a.len() != 8 {
            return Err("source attack speed requires eight explicit terms".into());
        }
        let f = |i: usize| {
            a[i].parse::<f32>()
                .map_err(|_| "invalid source attack speed term".to_string())
        };
        let t = Self {
            level: a[0]
                .parse()
                .map_err(|_| "invalid source attack speed level")?,
            card: f(1)?,
            lab: f(2)?,
            mastery: f(3)?,
            module: f(4)?,
            enhancement: f(5)?,
            vault: f(6)?,
            relic: f(7)?,
        };
        t.calculate()?;
        Ok(t)
    }
    pub fn calculate(self) -> Result<f32, String> {
        if self.level > 99
            || ![
                self.card,
                self.lab,
                self.mastery,
                self.module,
                self.enhancement,
                self.vault,
                self.relic,
            ]
            .into_iter()
            .all(|v| v.is_finite() && (0. ..=1e6).contains(&v))
            || self.card < 1.
            || self.lab < 1.
            || self.mastery < 1.
            || self.enhancement < 1.
            || self.relic < 1.
        {
            return Err("invalid source attack speed terms".into());
        }
        let a = (1. + self.level as f32 * 0.05_f32) * self.card;
        let a = (a * self.lab) * self.mastery;
        let a = ((a + self.module) * self.enhancement) * (1. + self.vault);
        let a = a * self.relic;
        if !valid_speed(f64::from(a)) {
            return Err("source attack speed exceeds model bound".into());
        }
        Ok(a)
    }
}
/// Binary32 reducer branch values from the native 2c5b7f4 table.
fn source_reducer(a: f32) -> f32 {
    const MID: [f32; 27] = [
        0.505, 0.5, 0.495, 0.49, 0.485, 0.48, 0.475, 0.47, 0.465, 0.46, 0.455, 0.45, 0.445, 0.44,
        0.435, 0.43, 0.425, 0.42, 0.415, 0.41, 0.405, 0.4, 0.395, 0.39, 0.385, 0.38, 0.375,
    ];
    if a >= 42. {
        0.375
    } else if a >= 16. {
        MID[(a as usize) - 16]
    } else {
        RATES[KEYS.partition_point(|v| (*v as f32) <= a).saturating_sub(1)] as f32
    }
}
/// Ordinary, non-FTUE GameSpeedModifier branch. Source timeScale is not the
/// displayed value. Unity render cadence is separately declared, not inferred.
pub(crate) fn source_game_speed(s: f32) -> f32 {
    if s < 1. {
        0.
    } else if s < 2. {
        s * 1.07_f32
    } else if s < 2.5 {
        s
    } else if s < 3. {
        s * 0.95_f32
    } else if s < 3.5 {
        s * 0.92_f32
    } else if s < 4. {
        s * 0.88_f32
    } else if s < 4.5 {
        s * 0.84_f32
    } else if s < 5. {
        s * 0.82_f32
    } else {
        s * 0.8_f32
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub attack_speed: f64,
    pub displayed_speed: f64,
    pub fps: u32,
    pub ticks_per_second: u64,
    pub chance: f64,
    pub duration: f64,
    pub source_clock: bool,
    pub source_speed_terms: Option<AttackSpeedTerms>,
    pub source_speed_after: Option<(usize, f32)>,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("firing_clock_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid firing_clock_enabled".into()),
        }
        macro_rules! get {
            ($key:literal,$ty:ty) => {
                m.remove($key)
                    .ok_or(concat!("missing ", $key))?
                    .parse::<$ty>()
                    .map_err(|_| concat!("invalid ", $key))?
            };
        }
        Ok(Some(Self {
            attack_speed: get!("attack_speed_stat", f64),
            displayed_speed: get!("displayed_game_speed", f64),
            fps: get!("render_fps", u32),
            ticks_per_second: get!("game_ticks_per_second", u64),
            chance: get!("rapid_fire_chance", f64),
            duration: get!("rapid_fire_duration_seconds", f64),
            source_clock: m
                .remove("source_firing_clock")
                .unwrap_or("false")
                .parse()
                .map_err(|_| "invalid source firing clock")?,
            source_speed_terms: m
                .remove("source_attack_speed_terms")
                .map(AttackSpeedTerms::parse)
                .transpose()?,
            source_speed_after: match m.remove("source_game_speed_perk_wave") {
                None => None,
                Some(w) => Some((
                    w.parse().map_err(|_| "invalid source game speed wave")?,
                    get!("source_game_speed_after", f32),
                )),
            },
        }))
    }
    pub fn validate(self, frame_ticks: u64) -> Result<(), String> {
        if !valid_speed(self.attack_speed)
            || !self.displayed_speed.is_finite()
            || !(0.1..=20.).contains(&self.displayed_speed)
            || !(1..=1000).contains(&self.fps)
            || !(1..=1_000_000).contains(&self.ticks_per_second)
            || !self.chance.is_finite()
            || !(0.0..=1.).contains(&self.chance)
            || !self.duration.is_finite()
            || !(0.0..=1000.).contains(&self.duration)
            || self.chance > 0. && self.duration == 0.
        {
            return Err("invalid firing clock inputs".into());
        }
        if (self.source_speed_terms.is_some() || self.source_speed_after.is_some())
            && !self.source_clock
        {
            return Err("source speed binding requires source firing clock".into());
        }
        if let Some(t) = self.source_speed_terms {
            t.calculate()?;
        }
        if let Some((w, s)) = self.source_speed_after {
            if w == 0
                || w > 1_000_000
                || !s.is_finite()
                || !(1. ..=20.).contains(&s)
                || !(1. ..=20.).contains(&self.displayed_speed)
            {
                return Err("invalid source game speed schedule".into());
            }
            self.frame_ticks_for(w)?;
            if self.frame_ticks_for(0)? != frame_ticks {
                return Err("source game speed initial frame gap mismatch".into());
            }
        }
        let exact =
            game_speed(self.displayed_speed) * self.ticks_per_second as f64 / self.fps as f64;
        if frame_ticks == 0 || (frame_ticks as f64 - exact).abs() > 1e-8 {
            return Err("frame ticks must match declared FPS/game speed/tick timebase".into());
        }
        Ok(())
    }
    pub fn frame_ticks_for(self, w: usize) -> Result<u64, String> {
        let s = self
            .source_speed_after
            .filter(|(wave, _)| w >= *wave)
            .map_or(self.displayed_speed as f32, |(_, v)| v);
        let n = f64::from(source_game_speed(s)) * self.ticks_per_second as f64 / self.fps as f64;
        if !n.is_finite() || !(1. ..=1e6).contains(&n) || (n - n.round()).abs() > 1e-5 {
            return Err("source time scale requires an integral modeled frame gap".into());
        }
        Ok(n.round() as u64)
    }
    pub fn bound_speed(self, old: f64) -> f64 {
        self.source_speed_terms.map_or(old, |t| {
            f64::from(t.calculate().expect("validated source speed terms"))
        })
    }
    fn active_ticks(self) -> u64 {
        (self.duration * 0.9 * self.ticks_per_second as f64).ceil() as u64
    }
    fn cooldown_ticks(self) -> u64 {
        (3 * self.ticks_per_second).div_ceil(4)
    }
}
pub(crate) fn valid_speed(a: f64) -> bool {
    a.is_finite() && (0.0..=1e6).contains(&a)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Metrics {
    pub sampled_frames: u64,
    pub due_main_shots: u64,
    pub frame_limited_shots: u64,
    pub no_target_shots: u64,
    pub rapid_rolls: u64,
    pub rapid_activations: u64,
    pub rapid_active_ticks: u64,
    source_binding: bool,
    source_attack_stat_bits: Option<u32>,
    source_frame_min: u64,
    source_frame_max: u64,
    source_frame_changes: u64,
    source_last_gap: u64,
}
impl Metrics {
    pub fn json(self) -> String {
        let mut s=format!("{{\"sampled_frames\":{},\"due_main_shots\":{},\"frame_limited_shots\":{},\"no_target_shots\":{},\"rapid_rolls\":{},\"rapid_activations\":{},\"rapid_active_ticks\":{}}}",self.sampled_frames,self.due_main_shots,self.frame_limited_shots,self.no_target_shots,self.rapid_rolls,self.rapid_activations,self.rapid_active_ticks);
        if self.source_binding {
            s.pop();
            let stat = self
                .source_attack_stat_bits
                .map_or("null".to_string(), |b| f32::from_bits(b).to_string());
            s.push_str(&format!(",\"source_speed_binding\":true,\"source_base_attack_stat\":{},\"source_frame_min_ticks\":{},\"source_frame_max_ticks\":{},\"source_frame_gap_changes\":{}}}",stat,self.source_frame_min,self.source_frame_max,self.source_frame_changes));
        }
        s
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Clock {
    last: u64,
    credit: u128,
    active_until: u64,
    ready_at: u64,
    source_accumulated: f32,
    source_frame_tick: u64,
    source_rapid_start: Option<u64>,
    source_rapid_end: u64,
    pub metrics: Metrics,
}
impl Clock {
    /// Accumulate elapsed game ticks, including a partial interval at expiry.
    /// The previous effective attack speed applies up to the event boundary.
    pub fn advance(&mut self, t: u64, speed: f64) {
        debug_assert!(t >= self.last && speed.is_finite() && (0.0..=1.5e6).contains(&speed));
        let active = t.min(self.active_until).saturating_sub(self.last);
        let idle = t - self.last - active;
        let base = bullets(speed);
        let fixed = |r: f64| (r * SCALE as f64).round() as u128;
        self.credit +=
            fixed(base) * idle as u128 + fixed(base * rapid_factor(speed)) * active as u128;
        self.metrics.rapid_active_ticks += active;
        self.last = t;
    }
    /// Tick-start sampled linear decay, independent of unrelated event segmentation.
    /// Constant-rate intervals use the existing bulk accumulator.
    pub fn advance_restorative(
        &mut self,
        t: u64,
        speed: f64,
        rb: Option<crate::effects::Restorative>,
    ) {
        let Some(r) = rb else {
            self.advance(t, speed);
            return;
        };
        if self.last < r.hold_until {
            self.advance(t.min(r.hold_until), speed * 1.5);
        }
        if self.last < t && self.last < r.end {
            let end = t.min(r.end);
            if r.fade == crate::effects::Fade::Linear && speed > 0. {
                while self.last < end {
                    self.advance(self.last + 1, speed * r.factor(self.last));
                }
            } else {
                self.advance(end, speed * r.factor(self.last));
            }
        }
        if self.last < t {
            self.advance(t, speed);
        }
    }
    /// Consume all whole credits, even when the frame cap or absence of a target
    /// prevents a shot. Fractional credit alone survives to the next frame.
    pub fn take_due(&mut self, c: Config, lss: bool) -> u32 {
        let denominator = SCALE * c.ticks_per_second as u128;
        let due = (self.credit / denominator) as u64;
        self.credit %= denominator;
        let allowed = due.min(if lss { 1000 } else { 1 });
        self.metrics.sampled_frames += 1;
        self.metrics.due_main_shots += due;
        self.metrics.frame_limited_shots += due - allowed;
        allowed as u32
    }
    /// Main.TowerFireFunction accumulates sampled deltaTime, not shot credits.
    /// The reducer table is already present in bullets(); use separately
    /// rounded f32 factors. Runtime FPS/speed and FTUE extra remain explicit
    /// model bindings (FTUE extra=0 for this experienced farm experiment).
    pub fn advance_source(&mut self, t: u64) {
        debug_assert!(t >= self.last);
        self.last = t;
    }
    pub fn source_due(&mut self, c: Config, speed: f64, has_target: bool) -> Result<u32, String> {
        let a = speed as f32;
        if !a.is_finite() || a < 0. {
            return Err("invalid source firing speed".into());
        }
        let delta = self.last - self.source_frame_tick;
        self.source_frame_tick = self.last;
        if c.source_speed_terms.is_some() || c.source_speed_after.is_some() {
            let m = &mut self.metrics;
            m.source_binding = true;
            m.source_attack_stat_bits = c
                .source_speed_terms
                .map(|t| t.calculate().unwrap().to_bits());
            if delta > 0 {
                m.source_frame_min = if m.source_frame_min == 0 {
                    delta
                } else {
                    m.source_frame_min.min(delta)
                };
                m.source_frame_max = m.source_frame_max.max(delta);
                m.source_frame_changes +=
                    u64::from(m.source_last_gap != 0 && m.source_last_gap != delta);
                m.source_last_gap = delta;
            }
        }
        let rapid = if let Some(start) = self.source_rapid_start {
            self.metrics.rapid_active_ticks += delta;
            // The expiring frame still uses the factor chosen on entry.
            if (self.last - start) as f64 / c.ticks_per_second as f64
                > f64::from(c.duration as f32 * 0.9_f32)
            {
                self.source_rapid_start = None;
                self.source_rapid_end = self.last;
            }
            if a < 2.3_f32 {
                3.75_f32
            } else if a < 4_f32 {
                3.65_f32
            } else if a < 8_f32 {
                3.5_f32
            } else {
                3.35_f32
            }
        } else {
            1.
        };
        let dt = (delta as f64 / c.ticks_per_second as f64) as f32;
        self.source_accumulated += dt;
        let reducer = if c.source_speed_terms.is_some() {
            source_reducer(a)
        } else if a == 0. {
            1.
        } else {
            (bullets(f64::from(a)) / f64::from(a)) as f32
        };
        let period = 1_f32 / ((a * rapid) * reducer);
        self.metrics.sampled_frames += 1;
        if self.source_accumulated <= period {
            return Ok(0);
        }
        let n = (self.source_accumulated / period).floor().max(1.);
        if !n.is_finite() || n > u32::MAX as f32 {
            return Err("source firing budget overflow".into());
        }
        self.source_accumulated -= period * n;
        let due = n as u32;
        self.metrics.due_main_shots += u64::from(due);
        if !has_target {
            self.source_accumulated = period;
            self.metrics.no_target_shots += u64::from(due);
            return Ok(0);
        }
        let allowed = due.min(1000);
        self.metrics.frame_limited_shots += u64::from(due - allowed);
        Ok(allowed)
    }
    pub fn no_target(&mut self, n: u32) {
        self.metrics.no_target_shots += n as u64;
    }
    /// One opportunity for the main batch and one per selected Multishot root;
    /// neither bounce contacts nor individual bullets in a batch reroll Rapid Fire.
    pub fn fired(&mut self, t: u64, c: Config, roots: usize, rng: &mut Rng) {
        debug_assert_eq!(t, self.last);
        if c.source_clock {
            if roots == 0
                || self.source_rapid_start.is_some()
                || t.saturating_sub(self.source_rapid_end) as f64 / c.ticks_per_second as f64
                    <= 0.75
            {
                return;
            }
            for _ in 0..roots {
                self.metrics.rapid_rolls += 1;
                if (rng.unit() * 100.) as f32 <= (c.chance * 100.) as f32 {
                    self.source_rapid_start = Some(t);
                    self.metrics.rapid_activations += 1;
                    break;
                }
            }
            return;
        }
        if c.chance == 0. || roots == 0 || t < self.ready_at {
            return;
        }
        for _ in 0..roots {
            self.metrics.rapid_rolls += 1;
            if rng.chance(c.chance) {
                self.active_until = t + c.active_ticks();
                self.ready_at = self.active_until + c.cooldown_ticks();
                self.metrics.rapid_activations += 1;
                break;
            }
        }
    }
}
pub(crate) fn curve_cli(args: &[String]) -> Result<(), String> {
    if args.len() < 3 || args.len() > 4098 {
        return Err("usage: firing-curve ATTACK_SPEED... (1–4096 values)".into());
    }
    for arg in &args[2..] {
        let a = arg.parse::<f64>().map_err(|_| "invalid attack speed")?;
        if !valid_speed(a) {
            return Err("invalid attack speed".into());
        }
        println!(
            "{{\"attack_speed\":{a},\"bullets_per_game_second\":{},\"rapid_factor\":{}}}",
            bullets(a),
            rapid_factor(a)
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    pub fn config() -> Config {
        Config {
            attack_speed: 40.,
            displayed_speed: 5.,
            fps: 60,
            ticks_per_second: 60,
            chance: 0.,
            duration: 0.,
            source_clock: false,
            source_speed_terms: None,
            source_speed_after: None,
        }
    }
    #[test]
    fn source_conditional_w2_clock_bound_vs_actual_old_as20_prefix() {
        // Source Main static ftue extra array length10, so workshop L20
        // extra is zero regardless of remote feature. Condition here on
        // ordinary fully effective AS2, zero Rapid Fire, exact 120 fps,
        // 8.75 real seconds at timeScale4. Unbound old effective buffs remain
        // a comparison admission limitation, not a reason to tune source.
        let count=|level: u32,phase: f32,frames:u64|{
            let mut c=config();
            c.source_clock=true;
            c.fps=120;
            c.ticks_per_second=300;
            let terms=AttackSpeedTerms {
                level,card:1.,lab:1.,mastery:1.,module:0.,enhancement:1.,vault:0.,relic:1.,
            };
            c.source_speed_terms=Some(terms);
            let a=terms.calculate().unwrap();
            let period=1./(a*source_reducer(a));
            let mut clock=Clock::default();
            clock.source_accumulated=period*phase;
            let dt=c.frame_ticks_for(1).unwrap();
            let mut n=0;
            for frame in 1..=frames {
                clock.advance_source(frame*dt);
                n+=u64::from(clock.source_due(c,f64::from(a),true).unwrap());
            }
            n
        };
        // Continuous capacity bound: 35 game seconds × AS2*.96 =67.2;
        // initial accumulator <=one period, one extra frame for phase,
        // conservative rounding drift <.01 game seconds => floor <=68.
        let p=1.0f64/f64::from(2.0f32*source_reducer(2.));
        assert!(((35.0+4.0/120.0+0.01)/p+1.).floor()<=68.);
        let mut a_min=u64::MAX;
        let mut a_max=0;
        let mut b_min=u64::MAX;
        let mut b_max=0;
        for phase in [0.,0.25,0.5,0.75,1.] {
            let a=count(0,phase,1050);
            let b=count(20,phase,1050);
            println!("conditional 1050 frames phase={phase} source A={a} B={b}");
            a_min=a_min.min(a);a_max=a_max.max(a);
            b_min=b_min.min(b);b_max=b_max.max(b);
            assert!(count(20,phase,1051)<=68);
        }
        assert!(b_max<=68);
        assert!(70>b_max);
        println!("source clock samples A=[{a_min},{a_max}] B=[{b_min},{b_max}]; old W2 observed A35 B70 all3; conditional absolute B exceeds bound2+");
    }

    #[test]
    fn mature_t1_late_as_continuous_clock_capacity() {
        let count=|level: u32,phase: f32|{
            let mut c=config();
            c.source_clock=true;
            c.fps=120;
            c.ticks_per_second=300;
            let terms=AttackSpeedTerms{level,card:1.,lab:1.,mastery:1.,module:0.,enhancement:1.,vault:0.,relic:1.};
            c.source_speed_terms=Some(terms);
            let a=terms.calculate().unwrap();
            assert_eq!(a,if level==20{2.}else{3.});
            let mut clock=Clock::default();
            clock.source_accumulated=phase/(a*source_reducer(a));
            let dt=c.frame_ticks_for(1).unwrap();
            (1..=1050).map(|frame|{clock.advance_source(frame*dt);clock.source_due(c,f64::from(a),true).unwrap()}).sum::<u32>()
        };
        for phase in [0.,0.25,0.5,0.75,1.] {
            let a=count(20,phase);let b=count(40,phase);
            assert!((67..=68).contains(&a)&&(94..=95).contains(&b));
            assert!((26..=28).contains(&(b-a)));
            println!("mature T1 continuous target phase={phase} A={a} B={b} signed={}",b-a);
        }
    }

    #[test]
    fn source_1330_reducer_exact_threshold_neighbors() {
        // Source decision tree 1e803e2..1e8099a, 49 binary32 cutoffs.
        // Exact input bits and decoded output bits, including both adjacent
        // representable values. Public calculators are not the oracle.
        let rows = include_str!("../fixtures/firing-reducer-1330-boundaries.tsv");
        assert_eq!(rows.lines().count(), 149);
        for line in rows.lines() {
            let (a, expected) = line.split_once('\t').unwrap();
            let a = f32::from_bits(u32::from_str_radix(a, 16).unwrap());
            let expected = u32::from_str_radix(expected, 16).unwrap();
            assert_eq!(source_reducer(a).to_bits(), expected, "attack speed {a}");
        }
    }

    #[test]
    fn source_attack_speed_order_and_reducer() {
        let t = AttackSpeedTerms::parse("99,2.15,2.98,1.3,5.55,1.33,0,1.2").unwrap();
        assert_eq!(
            t.calculate().unwrap().to_bits(),
            87.95260620117188_f32.to_bits()
        );
        assert_eq!(source_reducer(t.calculate().unwrap()), 0.375);
        assert_eq!(source_reducer(16.), 0.505_f32);
        assert_eq!(source_reducer(41.), 0.38_f32);
        assert!(AttackSpeedTerms::parse("100,2.15,2.98,1.3,5.55,1.33,0,1.2").is_err());
    }
    #[test]
    fn source_game_speed_perk_changes_frame_cadence() {
        let mut c = config();
        c.source_clock = true;
        c.ticks_per_second = 300;
        c.source_speed_after = Some((240, 6.25));
        assert_eq!(source_game_speed(5.), 4.);
        assert_eq!(source_game_speed(6.25), 5.);
        assert_eq!(source_game_speed(0.5), 0.);
        assert_eq!(c.frame_ticks_for(239).unwrap(), 20);
        assert_eq!(c.frame_ticks_for(240).unwrap(), 25);
        assert!(c.validate(20).is_ok());
        c.source_speed_after = Some((240, 6.2));
        assert!(c.validate(20).is_err());
    }
    #[test]
    fn source_clock_strict_boundary_and_idle_period_carry() {
        let mut c = config();
        c.source_clock = true;
        c.ticks_per_second = 60;
        let mut a = Clock::default();
        // At speed 8 (reducer .67) use explicit f32 interval for the boundary.
        a.source_accumulated = 1_f32 / (8_f32 * 0.67_f32);
        assert_eq!(a.source_due(c, 8., true).unwrap(), 0);
        a.advance_source(60);
        assert_eq!(a.source_due(c, 8., false).unwrap(), 0);
        assert_eq!(a.source_accumulated, 1_f32 / (8_f32 * 0.67_f32));
        a.advance_source(61);
        assert_eq!(a.source_due(c, 8., true).unwrap(), 1);
        assert_eq!(a.metrics.due_main_shots, a.metrics.no_target_shots + 1);
    }
    #[test]
    fn source_rapid_expiry_frame_uses_old_factor_and_strict_cooldown() {
        let mut c = config();
        c.source_clock = true;
        c.chance = 1.;
        c.duration = 1.;
        let mut a = Clock::default();
        let mut r = Rng(1);
        a.advance_source(45);
        a.fired(45, c, 1, &mut r);
        assert_eq!(a.source_rapid_start, None);
        a.advance_source(46);
        a.fired(46, c, 1, &mut r);
        assert_eq!(a.source_rapid_start, Some(46));
        a.advance_source(101);
        assert!(a.source_due(c, 100., true).unwrap() > 100);
        assert_eq!(a.source_rapid_start, None);
        assert_eq!(a.source_rapid_end, 101);
        a.advance_source(146);
        a.fired(146, c, 1, &mut r);
        assert_eq!(a.source_rapid_start, None);
        a.advance_source(147);
        a.fired(147, c, 1, &mut r);
        assert_eq!(a.source_rapid_start, Some(147));
    }
    #[test]
    fn fixed_point_conserves_fractional_shots_and_cap() {
        let mut c = config();
        c.attack_speed = 100.;
        let mut a = Clock::default();
        let mut b = Clock::default();
        let mut total = 0;
        let mut capped = 0;
        for t in (0..=600).step_by(4) {
            a.advance(t, 100.);
            total += a.take_due(c, true) as u64;
            b.advance(t, 100.);
            capped += b.take_due(c, false) as u64;
        }
        assert_eq!(total, 375);
        assert_eq!(capped, 150);
        assert_eq!(b.metrics.frame_limited_shots, 225);
        assert_eq!(a.metrics.due_main_shots, b.metrics.due_main_shots);
    }
    #[test]
    fn rapid_expiry_and_cooldown_split_exactly() {
        let mut c = config();
        c.chance = 1.;
        c.duration = 1.;
        let mut a = Clock::default();
        let mut rng = Rng(1);
        a.advance(10, 100.);
        a.fired(10, c, 4, &mut rng);
        assert_eq!(a.active_until, 64);
        assert_eq!(a.ready_at, 109);
        a.advance(64, 100.);
        a.fired(64, c, 4, &mut rng);
        a.advance(108, 100.);
        a.fired(108, c, 4, &mut rng);
        assert_eq!(a.metrics.rapid_activations, 1);
        a.advance(109, 100.);
        assert_eq!(a.metrics.rapid_active_ticks, 54);
        a.fired(109, c, 4, &mut rng);
        assert_eq!(a.metrics.rapid_activations, 2);
        assert_eq!(a.metrics.rapid_rolls, 2);
    }
    #[test]
    fn rate_changes_do_not_reset_credit() {
        let c = config();
        let mut a = Clock::default();
        a.advance(1, 1.);
        assert_eq!(a.take_due(c, true), 0);
        a.advance(60, 2.);
        assert_eq!(a.take_due(c, true), 1);
        assert_eq!(a.credit, 54_280_000_000);
    }
    #[test]
    fn frame_timebase_validation() {
        let c = config();
        assert!(c.validate(4).is_ok());
        assert!(c.validate(5).is_err());
        assert!(Config {
            chance: 1.,
            duration: 0.,
            ..c
        }
        .validate(4)
        .is_err());
        assert!(Config {
            attack_speed: f64::NAN,
            ..c
        }
        .validate(4)
        .is_err());
        assert!(Config { fps: 0, ..c }.validate(4).is_err());
    }
    #[test]
    fn restorative_decay_credit_is_segment_invariant() {
        use crate::effects::{Fade, Restorative};
        let rb = Restorative::pickup(0, 15, 1, Fade::Linear);
        let mut bulk = Clock::default();
        bulk.advance_restorative(75, 100., Some(rb));
        assert_eq!(bulk.credit, 3_665_625_000_000);
        let mut split = Clock::default();
        for t in 1..=75 {
            split.advance_restorative(t, 100., Some(rb));
        }
        assert_eq!(bulk.credit, split.credit);
        assert_eq!(bulk.metrics, split.metrics);
        let mut drop = Clock::default();
        drop.advance_restorative(
            75,
            100.,
            Some(Restorative {
                fade: Fade::Drop,
                ..rb
            }),
        );
        let mut hold = Clock::default();
        hold.advance_restorative(
            75,
            100.,
            Some(Restorative {
                fade: Fade::Hold,
                ..rb
            }),
        );
        assert_eq!(drop.credit, 3_093_750_000_000);
        assert_eq!(hold.credit, 4_218_750_000_000);
        assert!(drop.credit < bulk.credit && bulk.credit < hold.credit);
    }
}
