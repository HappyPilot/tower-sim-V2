//! A short-range, same-run estimate for late T16 farm checkpoints.
//! Receives numeric observations from native/tools/elapsed-forecast.mjs only.
//! Never substitute these estimates for a combat trajectory.
use std::io::{self, Read};
const PERIOD: f64 = 300.0; // game waves
const PULSE: f64 = 300.0; // game seconds
const MAX_SECONDS: f64 = 8100.0; // four samples and, when needed, the next boundary
const COUNT_MAX: f64 = 9_007_199_254_740_991.0;
type Row = [f64; 8]; // game time, wave, kills, reach, shots, projectile kills, casts, cooldown
type Check = Result<(), &'static str>;

fn median(mut a: [f64; 4]) -> f64 {
    a.sort_by(f64::total_cmp);
    (a[1] + a[2]) / 2.
}

#[derive(Debug, Clone, Copy)]
struct Model {
    rates: [f64; 4],
    quiet: f64,
    excess: f64,
    trigger: f64,
    cycle: f64,
    decay: f64,
}
fn validate_rows(p: &[Row]) -> Check {
    for r in p {
        if !(0.0..=10_000_000.0).contains(&r[0])
            || r[0] == 0.0
            || r[1..]
                .iter()
                .any(|x| !x.is_finite() || *x < 0.0 || *x > COUNT_MAX || x.fract() != 0.)
            || r[1] <= 1800.
            || r[5] > r[2]
            || r[5] > r[3]
            || r[6] < 1.0
            || !(1.0..=PERIOD).contains(&r[7])
        {
            return Err("invalid post-sprint sample");
        }
    }
    Ok(())
}

fn validate(p: &[Row; 6]) -> Check {
    validate_rows(p)?;
    for (i, pair) in p.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let dt = b[0] - a[0];
        let dw = b[1] - a[1];
        let casts = b[6] - a[6];
        if dt <= 0.
            || dw <= 0.
            || !(0.0..=1.0).contains(&casts)
            || (1..7).any(|k| b[k] < a[k])
            || b[5] - a[5] > b[2] - a[2]
        {
            return Err("nonmonotone counters or unsuitable cadence");
        }
        if (i > 0 && (dt - 1500.).abs() > 120.) || (i == 0 && !(4200.0..=8100.0).contains(&dt)) {
            return Err("incomplete calibration interval");
        }
        // A skip can jump over the scheduled activation. Allow the documented
        // maximum skip chain plus the boundary wave, not a missed activation.
        if (dw + b[7] - a[7] - PERIOD * casts).abs() > 22.0 {
            return Err("inconsistent cooldown");
        }
    }
    if p[1][6] - p[0][6] != 1.
        || p[5][6] - p[1][6] != 1.
        || p[5][1] - p[1][1] < 245.
        || p[5][1] - p[1][1] > 355.
        || p[0][7] > 270.
        || p[1][7] > 270.
        || p[5][7] > 270.
    {
        return Err("need two complete activations with quiet boundaries");
    }
    Ok(())
}
fn fit(p: &[Row; 6]) -> Result<Model, &'static str> {
    validate(p)?;
    let rate = |i: usize, k: usize| (p[i + 1][k] - p[i][k]) / (p[i + 1][0] - p[i][0]);
    let rates: [f64; 4] =
        std::array::from_fn(|k| median(std::array::from_fn(|i| rate(i + 1, k + 1))));
    if !(0.03..=0.07).contains(&rates[0]) || rates.iter().any(|x| *x <= 0.) {
        return Err("unsupported rates");
    }
    // A cast can straddle a sample, so take the lowest observed background
    // rate among the non-trigger intervals. Fit the excess over whole cycles.
    let floor = (1..5)
        .filter(|i| p[*i][6] == p[*i + 1][6])
        .map(|i| rate(i, 5))
        .fold(f64::INFINITY, f64::min);
    let residual = |a: usize, b: usize| p[b][5] - p[a][5] - floor * (p[b][0] - p[a][0]);
    let old = residual(0, 1);
    let last = residual(1, 5);
    if !(old > 0. && last > 0.) {
        return Err("missing measurable pulse");
    }
    let decay = (last / old).clamp(0.25, 2.).powf(0.8);
    Ok(Model {
        rates,
        quiet: floor * decay,
        excess: last * decay,
        trigger: p[5][7] / rates[0],
        cycle: PERIOD / rates[0],
        decay,
    })
}
impl Model {
    fn project(&self, dt: f64) -> Result<[f64; 5], &'static str> {
        if !(0.0..=MAX_SECONDS).contains(&dt) {
            return Err("unsupported horizon");
        }
        let mut out = [0.; 5];
        for (x, r) in out.iter_mut().zip(self.rates) {
            *x = r * dt;
        }
        out[4] = self.quiet * dt;
        let mut t = self.trigger;
        let mut burst = self.excess;
        while t < dt {
            out[4] += burst * ((dt - t) / PULSE).min(1.);
            burst *= self.decay;
            t += self.cycle;
        }
        if out[4] > out[1] || out.iter().any(|x| !x.is_finite() || *x > COUNT_MAX) {
            return Err("inconsistent forecast");
        }
        Ok(out)
    }
}
// A second, shorter forecast made after observing a new activation.
// Only predict increments after this later anchor. Never revise a sealed
// pre-activation forecast using its holdout observations.
type TailEstimate = ([f64; 4], [f64; 2], [f64; 5]);
fn tail(p: &[Row; 7], dt: f64) -> Result<TailEstimate, &'static str> {
    if !(0.0..=3120.).contains(&dt) {
        return Err("outside two post-activation intervals");
    }
    validate_rows(p)?;
    for (i, q) in p.windows(2).enumerate() {
        let a = q[0];
        let b = q[1];
        let dw = b[1] - a[1];
        let casts = if i == 1 || i == 5 { 1. } else { 0. };
        if ((b[0] - a[0]) - 1500.).abs() > 120.
            || !(45.0..=105.0).contains(&dw)
            || (1..7).any(|k| b[k] < a[k])
            || b[5] - a[5] > b[2] - a[2]
            || b[6] - a[6] != casts
            || (dw + b[7] - a[7] - PERIOD * casts).abs() > 22.
        {
            return Err("need two comparable automatic activations");
        }
    }
    if p[6][7] < 270. || p[2][7] < 270. || (p[6][7] - p[2][7]).abs() > 10. {
        return Err("different activation phases");
    }
    let rate = |i: usize, k: usize| (p[i][k] - p[i - 1][k]) / (p[i][0] - p[i - 1][0]);
    let rates = std::array::from_fn(|k| median(std::array::from_fn(|i| rate(i + 3, k + 1))));
    if rates.iter().any(|r| *r <= 0.) || rate(2, 5) <= 0. || rate(6, 5) <= 0. {
        return Err("no activation contrast");
    }
    let scale = rate(6, 5) / rate(2, 5);
    let phase = [rate(3, 5) * scale, rate(4, 5) * scale];
    let mut out = [0.; 5];
    for (x, r) in out.iter_mut().zip(rates) {
        *x = r * dt;
    }
    out[4] = dt.min(1500.) * phase[0] + (dt - 1500.).max(0.) * phase[1];
    if out[4] > out[1] || !out.iter().all(|v| v.is_finite() && *v <= COUNT_MAX) {
        return Err("invalid tail estimate");
    }
    Ok((rates, phase, out))
}

// Stationary one-cycle alternative. Four intervals, with two quiet ones,
// one activation and its remainder. Exposure uses only the anchor clock.
fn stationary(p: &[Row; 5]) -> Result<Model, &'static str> {
    validate_rows(p)?;
    for (i, q) in p.windows(2).enumerate() {
        let a = q[0];
        let b = q[1];
        let dw = b[1] - a[1];
        let casts = b[6] - a[6];
        if !(1050.0..=1680.0).contains(&(b[0] - a[0]))
            || !(40.0..=105.0).contains(&dw)
            || casts != if i == 2 { 1. } else { 0. }
            || (dw + b[7] - a[7] - PERIOD * casts).abs() > 22.
            || (1..7).any(|k| b[k] < a[k])
            || b[5] - a[5] > b[2] - a[2]
        {
            return Err("incomplete sequence for stationary rate");
        }
    }
    if p[0][7] > 270.
        || p[4][7] > 270.
        || p[2][7] < 20.
        || !(245.0..=355.0).contains(&(p[4][1] - p[0][1]))
    {
        return Err("need quiet boundaries and one complete activation");
    }
    let rates = std::array::from_fn(|k| {
        median(std::array::from_fn(|i| {
            (p[i + 1][k + 1] - p[i][k + 1]) / (p[i + 1][0] - p[i][0])
        }))
    });
    let quiet = (p[2][5] - p[0][5]) / (p[2][0] - p[0][0]);
    let excess = p[4][5] - p[2][5] - quiet * (p[4][0] - p[2][0]);
    if !(0.03..=0.07).contains(&rates[0]) || rates.iter().any(|r| *r <= 0.) || excess <= 0. {
        return Err("no usable stationary pulse");
    }
    Ok(Model {
        rates,
        quiet,
        excess,
        trigger: p[4][7] / rates[0],
        cycle: PERIOD / rates[0],
        decay: 1.0,
    })
}

// Re-estimate only the background after two more quiet intervals. The
// activation mass is determined before those intervals and never re-fitted.
fn refresh(p: &[Row; 7]) -> Result<Model, &'static str> {
    validate_rows(p)?;
    let initial: &[Row; 5] = p[..5].try_into().map_err(|_| "invalid history")?;
    let base = stationary(initial)?;
    for pair in p[4..].windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let dw = b[1] - a[1];
        if !(1050.0..=1680.0).contains(&(b[0] - a[0]))
            || !(40.0..=105.0).contains(&dw)
            || b[6] != a[6]
            || b[7] >= a[7]
            || (dw + b[7] - a[7]).abs() > 22.
            || (1..7).any(|k| b[k] < a[k])
            || b[5] - a[5] > b[2] - a[2]
        {
            return Err("need two quiet observations after the anchor");
        }
    }
    let rate = |k: usize| (p[6][k] - p[4][k]) / (p[6][0] - p[4][0]);
    let rates = std::array::from_fn(|i| rate(i + 1));
    if !(0.03..=0.07).contains(&rates[0]) || rates.iter().any(|r| *r <= 0.) {
        return Err("invalid refreshed rates");
    }
    Ok(Model {
        rates,
        quiet: rate(5),
        trigger: p[6][7] / rates[0],
        cycle: PERIOD / rates[0],
        ..base
    })
}

// Test the inverse-yield hypothesis for one activation only. Mean damage
// per orb kill is an observed proxy. It is not an enemy health measurement.
fn orb_adjusted(p: &[Row; 5], first: f64, last: f64, dt: f64) -> Result<Model, &'static str> {
    let mut m = stationary(p)?;
    if !first.is_finite()
        || !last.is_finite()
        || first <= 0.
        || last <= first
        || dt >= m.trigger + m.cycle
    {
        return Err("outside one growing exposure cycle");
    }
    let spacing = ((p[4][1] - p[1][1]) + (p[3][1] - p[0][1])) / 2.;
    let growth = ((last / first).ln() * PERIOD / spacing).exp();
    if !growth.is_finite() || growth <= 1. || growth >= 10. {
        return Err("unsupported exposure growth");
    }
    m.quiet /= growth;
    m.excess /= growth;
    Ok(m)
}

fn parse<const N: usize>(
    tokens: &mut std::str::SplitWhitespace<'_>,
) -> Result<[Row; N], &'static str> {
    let mut rows = [[0.; 8]; N];
    for r in &mut rows {
        for x in r {
            *x = tokens
                .next()
                .ok_or("missing field")?
                .parse::<f64>()
                .map_err(|_| "invalid number")?;
        }
    }
    if tokens.next().is_some() {
        return Err("extra fields");
    }
    Ok(rows)
}

fn run() -> Result<(), &'static str> {
    let mut input = String::new();
    io::stdin()
        .take(4097)
        .read_to_string(&mut input)
        .map_err(|_| "read error")?;
    if input.len() > 4096 {
        return Err("payload too large");
    }
    let mut tokens = input.split_whitespace();
    let dt = tokens
        .next()
        .ok_or("missing horizon")?
        .parse::<f64>()
        .map_err(|_| "invalid horizon")?;
    let m = match std::env::args().nth(1).as_deref() {
        Some("orb") => {
            let mut mean = || {
                tokens
                    .next()
                    .ok_or("missing exposure")?
                    .parse::<f64>()
                    .map_err(|_| "invalid exposure")
            };
            let first = mean()?;
            let last = mean()?;
            orb_adjusted(&parse(&mut tokens)?, first, last, dt)?
        }
        Some("cycle") => fit(&parse(&mut tokens)?)?,
        Some("refresh") => refresh(&parse(&mut tokens)?)?,
        Some("steady") => stationary(&parse(&mut tokens)?)?,
        Some("tail") => {
            let (rates, phase, y) = tail(&parse(&mut tokens)?, dt)?;
            println!(
                r#"{{"rates":{:?},"phase":{:?},"prediction":{:?}}}"#,
                rates, phase, y
            );
            return Ok(());
        }
        _ => return Err("expected cycle, steady or tail"),
    };
    let y = m.project(dt)?;
    println!(
        r#"{{"rates":{:?},"quiet":{},"excess":{},"trigger":{},"duration":{},"cycle":{},"decay":{},"prediction":{:?}}}"#,
        m.rates, m.quiet, m.excess, m.trigger, PULSE, m.cycle, m.decay, y
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn history() -> [Row; 6] {
        let mut rows = [[0.; 8]; 6];
        for (i, n) in [0., 4., 5., 6., 7., 8.].into_iter().enumerate() {
            rows[i] = [
                1500. + 1500. * n,
                2300. + 75. * n,
                10000. * n,
                8000. * n,
                120000. * n,
                [0., 640., 650., 960., 970., 980.][i],
                [2., 3., 3., 4., 4., 4.][i],
                [130., 130., 55., 280., 205., 130.][i],
            ];
        }
        rows
    }
    #[test]
    fn exposure_splits_without_double_counting() {
        let m = fit(&history()).unwrap();
        assert!((m.excess - 300. * 0.5_f64.powf(0.8)).abs() < 1e-7);
        for (t, want) in [
            (2599., 0.),
            (2600., 0.),
            (2750., 0.5),
            (2900., 1.),
            (6000., 1.),
        ] {
            let y = m.project(t).unwrap();
            assert!((y[4] - m.quiet * t - m.excess * want).abs() < 1e-6);
            assert!((y[0] - t / 20.).abs() < 1e-6);
        }
        assert!(m.project(8101.).is_err());
        assert!(m.project(f64::NAN).is_err());
    }
    #[test]
    fn observable_cooldown_moves_pulse() {
        let mut p = history();
        let a = fit(&p).unwrap();
        for r in &mut p {
            r[7] += 5.;
        }
        let b = fit(&p).unwrap();
        assert_eq!(b.trigger - a.trigger, 100.);
        assert_eq!(a.rates, b.rates);
    }
    #[test]
    fn reject_missing_or_invalid_evidence() {
        for (i, k, v) in [
            (2, 1, 0.),
            (3, 6, 3.),
            (5, 7, 90.),
            (2, 0, f64::NAN),
            (2, 5, 0.),
            (3, 5, 50000.),
            (2, 4, 8.5),
            (4, 0, 100.),
            (1, 7, 301.),
        ] {
            let mut x = history();
            x[i][k] = v;
            assert!(fit(&x).is_err());
        }
    }
    #[test]
    fn reject_incomplete_or_extra_payload() {
        assert!(parse::<1>(&mut "2 3 4 5 6 7 8".split_whitespace()).is_err());
        assert!(parse::<1>(&mut "2 3 4 5 6 7 8 9 0".split_whitespace()).is_err());
    }
    #[test]
    fn flat_background_is_not_a_pulse() {
        let mut x = history();
        for r in &mut x {
            r[5] = (r[0] - 1500.) / 150.;
        }
        assert!(fit(&x).is_err());
    }
    #[test]
    fn post_activation_only_uses_increments() {
        let mut p = [[0.; 8]; 7];
        for i in 0..7 {
            let n = i as f64;
            p[i] = [
                3000. + 1500. * n,
                3100. + 75. * n,
                1e4 * n,
                8000. * n,
                12e4 * n,
                [0., 30., 430., 490., 510., 530., 730.][i],
                [1., 1., 2., 2., 2., 2., 3.][i],
                [140., 65., 290., 215., 140., 65., 290.][i],
            ];
        }
        assert_eq!(tail(&p, 1500.).unwrap().2[4], 30.);
        assert_eq!(tail(&p, 3000.).unwrap().2[4], 40.);
        assert!(tail(&p, 3200.).is_err());
        p[6][6] = 2.;
        assert!(tail(&p, 1200.).is_err());
    }
    #[test]
    fn stationary_preserves_pulse_mass() {
        let mut p = [[0.; 8]; 5];
        for i in 0..5 {
            let n = i as f64;
            p[i] = [
                3000. + 1500. * n,
                3100. + 75. * n,
                1e4 * n,
                8000. * n,
                12e4 * n,
                [0., 10., 20., 320., 540.][i],
                [2., 2., 2., 3., 3.][i],
                [220., 145., 70., 295., 220.][i],
            ];
        }
        let m = stationary(&p).unwrap();
        assert_eq!(m.project(6000.).unwrap()[4], 540.);
        let adj = orb_adjusted(&p, 1., 8_f64.powf(0.75), 6000.).unwrap();
        assert_eq!(m.rates, adj.rates);
        assert!((adj.project(6000.).unwrap()[4] - 540. / 8.).abs() < 1e-8);
        for (a, b) in [(0., 1.), (1., f64::NAN), (1., 1.), (2., 1.), (1., 11.)] {
            assert!(orb_adjusted(&p, a, b, 6000.).is_err());
        }
        assert_eq!(m.project(1500.).unwrap()[4], 10.);
        let mut next = [[0.; 8]; 7];
        next[..5].copy_from_slice(&p);
        for i in [5, 6] {
            next[i] = next[i - 1];
            for (k, delta) in [1500., 70., 12000., 9000., 140000., 3., 0., -70.]
                .iter()
                .enumerate()
            {
                next[i][k] += delta;
            }
        }
        let updated = refresh(&next).unwrap();
        assert_eq!(updated.excess, m.excess);
        assert_eq!(updated.project(1500.).unwrap()[4], 3.);
        assert_eq!(updated.project(3000.).unwrap()[4], m.excess + 6.);
        next[6][6] += 1.;
        assert!(refresh(&next).is_err());
        p[3][6] = 2.;
        assert!(stationary(&p).is_err());
    }
}
