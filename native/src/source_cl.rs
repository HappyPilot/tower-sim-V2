//! Experimental no-Dimension-Core LSS contact sequence from v30.
//! Explicit effective probabilities; synthetic streams, not Unity RNG replay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub thunder_cap: f32,
}
impl Config {
    pub fn validate(self) -> Result<(), String> {
        if !self.thunder_cap.is_finite() || !(0. ..=1.).contains(&self.thunder_cap) {
            return Err("invalid source CL Thunder cap".into());
        }
        Ok(())
    }
}
pub(crate) fn first_success(
    chance: f64,
    original: f32,
    mut draw: impl FnMut() -> f32,
) -> Result<(bool, u64), String> {
    if !chance.is_finite()
        || !(0. ..=1.).contains(&chance)
        || !original.is_finite()
        || !(0. ..=16_777_216.).contains(&original)
        || original.fract() != 0.
    {
        return Err("invalid source CL roll budget".into());
    }
    for n in 0..original as u64 {
        let x = draw();
        if !x.is_finite() || !(0. ..=1.).contains(&x) {
            return Err("invalid source CL draw".into());
        }
        if f64::from(x) <= chance {
            return Ok((true, n + 1));
        }
    }
    Ok((false, original as u64))
}
/// Effective Shock chance is binary32. Smite uses a single strict roll
/// against chance times remaining hits, rather than independent Bernoulli trials.
pub(crate) fn shock(draw: f32, chance: f32, hits: u32) -> bool {
    draw < chance * (hits as f32)
}
pub(crate) fn thunder(total: f64, max_hp: f64, cap: f32) -> Result<f32, String> {
    if !total.is_finite()
        || total < 0.
        || !max_hp.is_finite()
        || max_hp <= 0.
        || !cap.is_finite()
        || !(0. ..=1.).contains(&cap)
    {
        return Err("invalid source Thunder terms".into());
    }
    Ok(((total / max_hp) as f32 * f32::from_bits(0x3fd55555)).min(cap))
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Metrics {
    pub groups: u64,
    pub draws: u64,
    pub successes: u64,
    pub empty_casts: u64,
    pub dead_origin_snapshots: u64,
    pub ordinary_armor: u64,
    pub ordinary_shock_rolls: u64,
    pub ordinary_shock_successes: u64,
    pub smite_rolls: u64,
    pub smite_successes: u64,
    pub smite_attempts: u64,
    pub smite_absorbed: u64,
    pub smite_shock_rolls: u64,
    pub smite_shock_successes: u64,
    pub dc_rolls: u64,
    pub dc_origin_hits: u64,
    pub dc_missing_origin: u64,
    pub reported_cl_damage: f64,
    pub reported_smite_damage: f64,
}
impl Metrics {
    pub fn valid(self, casts: u64, hits: u64) -> bool {
        self.draws >= self.groups
            && self.successes <= self.groups
            && self.successes == casts
            && self.empty_casts <= casts
            && self.dead_origin_snapshots <= casts
            && self.ordinary_armor <= hits
            && self.ordinary_shock_rolls <= hits - self.ordinary_armor
            && self.ordinary_shock_successes <= self.ordinary_shock_rolls
            && self.smite_successes <= self.smite_rolls
            && self.smite_absorbed <= self.smite_attempts
            && self.smite_shock_successes <= self.smite_shock_rolls
            && self.smite_shock_rolls <= self.smite_successes
            && self.dc_rolls <= casts
            && self.dc_origin_hits + self.dc_missing_origin <= self.dc_rolls
            && self.reported_cl_damage.is_finite()
            && self.reported_cl_damage >= 0.
            && self.reported_smite_damage.is_finite()
            && self.reported_smite_damage >= 0.
    }
    pub fn json(self, c: Config) -> String {
        let mut s = format!(
            r#"{{"scope":"source-contact-order-no-dimension-core","rng":"synthetic_splitmix","thunder_cap":{},"groups":{},"draws":{},"successes":{},"empty_casts":{},"dead_origin_snapshots":{},"ordinary_armor":{},"ordinary_shock_rolls":{},"ordinary_shock_successes":{},"smite_rolls":{},"smite_successes":{},"smite_attempts":{},"smite_absorbed":{},"smite_shock_rolls":{},"smite_shock_successes":{},"nativeForecastReady":false}}"#,
            c.thunder_cap,
            self.groups,
            self.draws,
            self.successes,
            self.empty_casts,
            self.dead_origin_snapshots,
            self.ordinary_armor,
            self.ordinary_shock_rolls,
            self.ordinary_shock_successes,
            self.smite_rolls,
            self.smite_successes,
            self.smite_attempts,
            self.smite_absorbed,
            self.smite_shock_rolls,
            self.smite_shock_successes
        );
        // Preserve exact C40 diagnostic keys when no new path is enabled;
        // the additional counters are attached only for explicit DC or power mode
        // by the caller (see json_extended).
        if self.dc_rolls > 0 {
            s = s.replace(
                "source-contact-order-no-dimension-core",
                "source-contact-order-dimension-core",
            );
            s.pop();
            s.push_str(&format!(
                ",\"dc_rolls\":{},\"dc_origin_hits\":{},\"dc_missing_origin\":{}}}",
                self.dc_rolls, self.dc_origin_hits, self.dc_missing_origin
            ));
        }
        s
    }
    pub fn json_extended(self, c: Config) -> String {
        let mut s = self.json(c);
        s.pop();
        s.push_str(&format!(
            ",\"reported_cl_damage\":{},\"reported_smite_damage\":{}}}",
            self.reported_cl_damage, self.reported_smite_damage
        ));
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_first_success_and_exhaustion() {
        let mut a = [0.6, 0.3, 0.25, 0.].into_iter();
        assert_eq!(
            first_success(0.25, 4., || a.next().unwrap()).unwrap(),
            (true, 3)
        );
        assert_eq!(a.next(), Some(0.));
        assert_eq!(first_success(0.25, 2., || 0.5).unwrap(), (false, 2));
        assert_eq!(first_success(0., 1., || 0.).unwrap(), (true, 1));
        assert!(first_success(1., 1.5, || 0.).is_err());
    }
    #[test]
    fn strict_shock_and_f32_thunder() {
        assert!(!shock(0.25, 0.25, 1));
        assert!(shock(0.49, 0.25, 2));
        assert!(!shock(0.5, 0.25, 2));
        assert!(shock(1., 0.25, 5));
        assert_eq!(
            thunder(15., 100., 0.9).unwrap(),
            (0.15_f32 * f32::from_bits(0x3fd55555)).min(0.9)
        );
        assert_eq!(thunder(90., 100., 0.9).unwrap(), 0.9);
        assert!(thunder(1., 0., 1.).is_err());
    }
}
