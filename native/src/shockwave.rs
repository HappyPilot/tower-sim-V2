//! Explicit expanding-ring diagnostic. The laboratory size, wait, ACP duration
//! and scene-unit conversion are inputs. The contact surface, first cast and
//! the interaction with Black Hole remain hypotheses.
use crate::spatial::Point;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Config {
    pub first: u64,
    pub wait: u64,
    pub travel: u64,
    pub radius: f64,
    pub push_held: bool,
    pub acp: f64,
    pub duration: u64,
}
impl Config {
    pub fn take(m: &mut BTreeMap<&str, &str>) -> Result<Option<Self>, String> {
        match m.remove("shockwave_enabled") {
            None | Some("false") => return Ok(None),
            Some("true") => {}
            _ => return Err("invalid shockwave_enabled".into()),
        }
        macro_rules! val {
            ($k:literal) => {
                m.remove($k)
                    .ok_or(concat!("missing ", $k))?
                    .parse()
                    .map_err(|_| concat!("invalid ", $k))?
            };
        }
        Ok(Some(Self {
            first: val!("shockwave_first_tick"),
            wait: val!("shockwave_wait_ticks"),
            travel: val!("shockwave_travel_ticks"),
            radius: val!("shockwave_radius"),
            push_held: val!("shockwave_push_captured"),
            acp: val!("shockwave_acp_factor"),
            duration: val!("shockwave_acp_ticks"),
        }))
    }
    pub fn validate(self, spawn: f64) -> Result<(), String> {
        if self.first > 100_000_000
            || !(1..=100_000_000).contains(&self.wait)
            || !(1..=100_000_000).contains(&self.travel)
            || !self.radius.is_finite()
            || self.radius <= 0.
            || self.radius > spawn
            || ![1., 10., 15., 20., 25.].contains(&self.acp)
            || self.duration > 100_000_000
            || (self.acp == 1.) != (self.duration == 0)
        {
            return Err("invalid shockwave geometry, clock or ACP policy".into());
        }
        Ok(())
    }
    pub fn at(self, t: u64) -> Option<Front> {
        let elapsed = t.checked_sub(self.first)?;
        let period = self.wait + self.travel;
        let age = elapsed % period;
        if age == 0 || age > self.travel {
            return None;
        }
        let radius = |n| self.radius * n as f64 / self.travel as f64;
        Some(Front {
            tick: t,
            cast: t - age + 1,
            old2: radius(age - 1).powi(2),
            radius: radius(age),
            config: self,
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Front {
    tick: u64,
    cast: u64,
    old2: f64,
    radius: f64,
    config: Config,
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Target {
    last: u64,
    until: u64,
}
impl Target {
    pub fn multiplier(self, c: Config, t: u64) -> Option<f64> {
        (t < self.until).then_some(c.acp)
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub contacts: u64,
    pub pushed: u64,
    pub held: u64,
    pub immune: u64,
    pub marks: u64,
}
impl Metrics {
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"sampled-expanding-ring","contacts":{},"pushed":{},"held_back":{},"immune":{},"acp_marks":{},"nativeForecastReady":false}}"#,
            self.contacts, self.pushed, self.held, self.immune, self.marks
        )
    }
}
impl Front {
    // Contact is counted once per target and cast. A caught enemy follows
    // the front while it is in reach. An enemy born behind it is not swept.
    pub fn apply(
        self,
        enemy: &mut Target,
        metrics: &mut Metrics,
        old: Point,
        p: &mut Point,
        immune: bool,
        held: bool,
    ) -> bool {
        if p.norm2() > self.radius * self.radius {
            return false;
        }
        if enemy.last != self.cast {
            if old.norm2() < self.old2 {
                return false;
            }
            enemy.last = self.cast;
            metrics.contacts += 1;
            if self.config.duration > 0 {
                enemy.until = self.tick + self.config.duration;
                metrics.marks += 1;
            }
            if immune {
                metrics.immune += 1
            } else if held && !self.config.push_held {
                metrics.held += 1
            } else {
                metrics.pushed += 1
            }
        }
        if immune || held && !self.config.push_held {
            return false;
        }
        *p = p.radial(self.radius);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Config {
        Config {
            first: 10,
            travel: 4,
            wait: 14,
            radius: 4.,
            push_held: false,
            acp: 10.,
            duration: 7,
        }
    }
    #[test]
    fn travel_precedes_full_wait() {
        let c = fixture();
        assert!(c.at(10).is_none());
        assert_eq!(c.at(11).unwrap().radius, 1.);
        assert_eq!(c.at(14).unwrap().radius, 4.);
        assert!(c.at(15).is_none() && c.at(28).is_none());
        assert_eq!(c.at(29).unwrap().radius, 1.);
        for bad in [
            Config {
                radius: f64::NAN,
                ..c
            },
            Config { travel: 0, ..c },
            Config { acp: 1., ..c },
            Config { duration: 0, ..c },
            Config {
                wait: u64::MAX,
                ..c
            },
        ] {
            assert!(bad.validate(10.).is_err());
        }
    }
    #[test]
    fn swept_once_boss_is_marked_without_motion_and_effect_expires() {
        let c = fixture();
        let mut metrics = Metrics::default();
        for (immune, held) in [(false, false), (true, false), (false, true)] {
            let mut target = Target::default();
            let mut p = Point::polar(1.5, 0.);
            for t in 11..=14 {
                c.at(t)
                    .unwrap()
                    .apply(&mut target, &mut metrics, p, &mut p, immune, held);
            }
            assert_eq!(p.x, if immune || held { 1.5 } else { 4. });
            assert_eq!(target.multiplier(c, 18), Some(10.));
            assert_eq!(target.multiplier(c, 19), None);
        }
        assert_eq!(
            metrics,
            Metrics {
                contacts: 3,
                immune: 1,
                held: 1,
                pushed: 1,
                marks: 3
            }
        );
    }
    #[test]
    fn no_mark_behind_front_or_without_portal() {
        let c = Config {
            duration: 0,
            acp: 1.,
            ..fixture()
        };
        let mut e = Target::default();
        let mut p = Point::polar(1., 0.);
        let mut m = Metrics::default();
        assert!(!c
            .at(14)
            .unwrap()
            .apply(&mut e, &mut m, p, &mut p, false, false));
        assert!(c.at(14).unwrap().apply(
            &mut e,
            &mut m,
            Point::polar(3.5, 0.),
            &mut p,
            false,
            false
        ));
        assert_eq!(e.multiplier(c, 14), None);
        assert_eq!(m.marks, 0);
    }
}
