//! Conditional Update/FixedUpdate phase model. No Unity RNG or physics engine.
//! The roster is an explicit set of offers, not a source of observed outcomes.
use crate::roster::Spawn;
use std::collections::VecDeque;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpawnMetrics {
    pub waves: u64,
    pub updates: u64,
    pub native_attempts: u64,
    pub missing_offer_attempts: u64,
    pub unavailable_attempts: u64,
    pub scheduled_rows: u64,
    pub discarded_rows: u64,
    pub delivered_rows: u64,
    pub pending_rows: u64,
}
impl SpawnMetrics {
    pub fn valid(self) -> bool {
        self.scheduled_rows == self.delivered_rows + self.pending_rows
    }
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"source-reset-f32-timer-preselected-offers","waves":{},"updates":{},"attempts":{},"missing_offer_attempts":{},"unavailable_attempts":{},"scheduled_rows":{},"discarded_rows":{},"delivered_rows":{},"pending_rows":{},"nativeForecastReady":false}}"#,
            self.waves,
            self.updates,
            self.native_attempts,
            self.missing_offer_attempts,
            self.unavailable_attempts,
            self.scheduled_rows,
            self.discarded_rows,
            self.delivered_rows,
            self.pending_rows
        )
    }
}
#[derive(Clone, Default)]
pub(crate) struct SpawnSchedule {
    rows: VecDeque<(u64, Spawn)>,
    pub metrics: SpawnMetrics,
}
/// Main.WaveUpdate uses an f32 time accumulator, subtracts .125 once per
/// Update and resets at NewWave. We preserve the modeled logical boundary;
/// the first Update at/after the boundary is the reset frame. No fractional
/// carry from a prior wave or replay of multiple missed rolls in one frame.
pub(crate) fn attempts(
    start: u64,
    reset: u64,
    gap: u64,
    window: u64,
) -> Result<(Vec<u64>, u64), String> {
    if gap == 0
        || gap > 300
        || reset < start
        || reset - start > 300
        || window == 0
        || window > 300_000
    {
        return Err("invalid source spawn frame grid".into());
    }
    let mut out = Vec::new();
    let mut timer = 0_f32;
    let mut wave_timer = (reset - start) as f32 / 300.;
    let dt = gap as f32 / 300.;
    let mut t = reset;
    let mut updates = 1;
    let end = start
        .checked_add(window)
        .ok_or("source spawn window overflow")?;
    while t + gap < end {
        t += gap;
        updates += 1;
        timer += dt;
        wave_timer += dt;
        if wave_timer >= window as f32 / 300. {
            break;
        }
        if timer >= 0.125_f32 {
            timer -= 0.125_f32;
            out.push(t);
        }
    }
    Ok((out, updates))
}
impl SpawnSchedule {
    pub fn stage(
        &mut self,
        start: u64,
        reset: u64,
        gap: u64,
        window: u64,
        cycle: u64,
        rows: &[Spawn],
    ) -> Result<(), String> {
        if !self.rows.is_empty() {
            return Err("source spawn queue crossed wave boundary".into());
        }
        if window >= cycle || window != 7800 {
            return Err("source spawn frame mode requires explicit 26s/208-offer roster".into());
        }
        let (rolls, updates) = attempts(start, reset, gap, window)?;
        let m = &mut self.metrics;
        m.waves += 1;
        m.updates += updates;
        m.native_attempts += rolls.len() as u64;
        m.missing_offer_attempts += rolls.len().saturating_sub(208) as u64;
        m.unavailable_attempts += 208usize.saturating_sub(rolls.len()) as u64;
        let mut mapped = Vec::with_capacity(rows.len());
        for row in rows {
            let offset = row.tick % cycle;
            let due = if row.kind.normal() {
                let i = ((offset + 1) * 208 - 1) / window;
                if i >= 208 || i * window / 208 != offset {
                    return Err(
                        "source roster ordinary offer not on explicit 208-attempt grid".into(),
                    );
                }
                rolls.get(i as usize).copied()
            } else {
                // Special spawn thresholds are still an approximation: snap to next sampled Update, not a new elite RNG.
                let t = (start + offset).max(reset);
                let n = reset + (t - reset).div_ceil(gap) * gap;
                (n < start + window).then_some(n)
            };
            if let Some(t) = due {
                mapped.push((t, *row));
                m.scheduled_rows += 1;
                m.pending_rows += 1;
            } else {
                m.discarded_rows += 1;
            }
        }
        mapped.sort_by_key(|x| x.0);
        self.rows = mapped.into();
        Ok(())
    }
    pub fn next(&self) -> Option<u64> {
        self.rows.front().map(|x| x.0)
    }
    pub fn pop(&mut self, t: u64) -> Result<Spawn, String> {
        if self.next() != Some(t) {
            return Err("source roster schedule mismatch".into());
        }
        let (_, r) = self.rows.pop_front().unwrap();
        self.metrics.delivered_rows += 1;
        self.metrics.pending_rows -= 1;
        Ok(r)
    }
}
/// OrbHit increments its unique flag before immunity/armor checks. The actual
/// OrbDamage routine subtracts armor first; legacy damage accounting remains.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OrbMetrics {
    pub update_frames: u64,
    pub unique_hits: u64,
    pub physics_contact_samples: u64,
    pub contact_callbacks: u64,
}
impl OrbMetrics {
    pub fn json(self) -> String {
        format!(
            r#"{{"scope":"source-sentry-launch-and-sampled-collision","update_frames":{},"unique_orb_hits":{},"physics_contact_samples":{},"contact_callbacks":{},"nativeForecastReady":false}}"#,
            self.update_frames,
            self.unique_hits,
            self.physics_contact_samples,
            self.contact_callbacks
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::roster::Kind;
    #[test]
    fn spawn_reset_and_one_attempt_per_frame() {
        let (a, _) = attempts(0, 0, 20, 7800).unwrap();
        assert_eq!(a[0], 40);
        assert_eq!(a.len(), 207);
        assert!(a.windows(2).all(|x| x[1] > x[0]));
        let (b, _) = attempts(0, 0, 25, 7800).unwrap();
        assert_eq!(b[0], 50);
        assert_eq!(b.len(), 207);
        let (c, _) = attempts(7, 20, 20, 7800).unwrap();
        assert_eq!(c[0], 60);
        let (d, _) = attempts(0, 0, 60, 7800).unwrap();
        assert_eq!(d.len(), 129);
    }
    fn row(t: u64, k: Kind) -> Spawn {
        Spawn {
            tick: t,
            kind: k,
            hp_mult: 1.,
            attack_mult: 1.,
            speed: 1.,
            mass: 1.,
            stop: 1.,
            windup: 1,
            interval: 1,
            shield_radius: 0.,
            shield_damage: 1.,
            shield_thorns: 1.,
        }
    }
    #[test]
    fn map_same_roll_copies_and_special_rows() {
        let mut s = SpawnSchedule::default();
        s.stage(
            0,
            0,
            20,
            7800,
            9042,
            &[
                row(0, Kind::Basic),
                row(0, Kind::Basic),
                row(9, Kind::Boss),
                row(207 * 7800 / 208, Kind::Fast),
            ],
        )
        .unwrap();
        assert_eq!(s.metrics.discarded_rows, 1);
        assert_eq!(s.next(), Some(20));
        assert_eq!(s.pop(20).unwrap().kind, Kind::Boss);
        assert_eq!(s.pop(40).unwrap().kind, Kind::Basic);
        assert_eq!(s.pop(40).unwrap().kind, Kind::Basic);
        assert!(s.metrics.valid());
        assert!(s.next().is_none());
        assert!(s
            .stage(0, 0, 20, 7800, 9042, &[row(1, Kind::Basic)])
            .is_err());
    }
}

/// Independent source-conditioned neutral T1 diagnostic clock, fixed declared
/// 10-tick Update grid, initial waveTimer/spawnTimer zero, no special branches.
/// Not selected by production or original prospective profile.
#[cfg(test)]
#[derive(Clone,Debug)]
pub(crate) struct NeutralResidualClock {
    starts:[u64;6],
    residual_bits:[u32;6],
    pub attempts:[Vec<u64>;5],
}
#[cfg(test)]
impl NeutralResidualClock{
    pub fn exact_declared_grid()->Self{
        let mut q=Self{starts:[0;6],residual_bits:[0;6],attempts:std::array::from_fn(|_|Vec::new())};
        let mut wave=0usize;let mut wt=0_f32;let mut st=0_f32;
        let dt=10_f32/300_f32;
        for tick in (10u64..54000).step_by(10){
            // Retained WaveUpdate 1e7e6b6–c5, transition subtract 1e7e837–84b;
            // NewWave 1e87e3c zeros spawnTimer, not waveTimer.
            wt+=dt;st+=dt;
            if wt>=26_f32+9_f32{wt-=26_f32+9_f32;st=0.;wave+=1;
                q.starts[wave]=tick;q.residual_bits[wave]=wt.to_bits();
                if wave==5{break;}
            }
            // 1e7e8ca threshold and 1e7e975 strict wave spawn window.
            if st>=0.125_f32 && wt<26_f32{st-=0.125_f32;q.attempts[wave].push(tick);}
        }
        assert!(q.starts[5]>0);q
    }
    pub fn horizon(&self)->u64{self.starts[5]}
    pub fn wave_at(&self,tick:u64)->usize{
        self.starts.partition_point(|x|*x<=tick).clamp(1,5)
    }
    pub fn is_boundary(&self,tick:u64)->bool{self.starts[..5].contains(&tick)}
    pub fn contains_attempt(&self,wave:usize,tick:u64)->bool{(1..=5).contains(&wave)&&self.attempts[wave-1].binary_search(&tick).is_ok()}
    pub fn wave_before_update(&self,tick:u64)->usize{self.wave_at(tick.saturating_sub(1))}
}
#[test]
fn neutral_source_residual_clock_exact_c_oracle(){
    let c=NeutralResidualClock::exact_declared_grid();
    let mut starts=[0;6];let mut bits=[0;6];let mut rolls:[Vec<u64>;5]=std::array::from_fn(|_|Vec::new());
    for line in include_str!("../../wave-clock-oracle.tsv").lines(){
        let x=line.split_whitespace().collect::<Vec<_>>();
        let w=x[1].parse::<usize>().unwrap()-1;let t=x[2].parse::<u64>().unwrap();
        if x[0]=="B"{starts[w]=t;bits[w]=u32::from_str_radix(x[3],16).unwrap();}
        else{assert_eq!(x[0],"A");rolls[w].push(t);}
    }
    assert_eq!(c.starts,starts);assert_eq!(c.residual_bits,bits);assert_eq!(c.attempts,rolls);
    assert_eq!(c.starts,[0,10510,21010,31510,42010,52510]);
    assert_eq!(c.attempts.iter().map(Vec::len).collect::<Vec<_>>(),vec![208,207,207,207,207]);
    assert_eq!(attempts(0,0,10,7800).unwrap().0.len(),207); // frozen default unchanged
    assert!(c.contains_attempt(1,7800));assert!(!c.contains_attempt(1,7810));
    for w in 1..5{let t=c.starts[w];assert_eq!(c.wave_at(t-10),w);assert_eq!(c.wave_at(t),w+1);assert_eq!(c.wave_before_update(t),w);assert!(c.is_boundary(t));assert!(!c.is_boundary(t-10));assert!(!c.contains_attempt(w+1,t));}
    assert_eq!(c.horizon(),52510);assert!(!c.is_boundary(c.horizon()));
}
