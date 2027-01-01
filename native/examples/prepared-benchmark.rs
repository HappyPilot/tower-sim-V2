//! Benchmark prepared native inputs without mixing file parsing with battle time.
//! Usage: cargo run --release --example prepared-benchmark -- STATS COMBAT SCENARIO SEED ROSTER_OR_- PROFILE_OR_- REPEATS
//! Every repetition must produce exactly the same full Outcome; a mismatch fails.
use std::{env, process, time::Instant};
use tower_event_experiment::{PreparedBattle, Scheduler};

fn repetitions(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if (1..=64).contains(&n) => Ok(n),
        _ => Err("repetitions must be an integer in 1..=64".into()),
    }
}

fn run(args: &[String]) -> Result<(), String> {
    if args.len() != 8 {
        return Err(
            "usage: prepared-benchmark STATS COMBAT SCENARIO SEED ROSTER_OR_- PROFILE_OR_- REPEATS"
                .into(),
        );
    }
    let seed = args[4].parse::<u64>().map_err(|_| "invalid seed")?;
    let count = repetitions(&args[7])?;
    let start = Instant::now();
    let mut prepared = PreparedBattle::load(&args[1], &args[2], &args[3])?;
    if args[6] != "-" {
        prepared = prepared.with_wave_profile(&args[6])?;
    }
    if args[5] != "-" {
        prepared = prepared.with_typed_roster(&args[5])?;
    }
    let load_ms = start.elapsed().as_secs_f64() * 1000.;
    let start = Instant::now();
    prepared.validate_inputs()?;
    let validation_ms = start.elapsed().as_secs_f64() * 1000.;
    let mut durations = Vec::with_capacity(count);
    let mut reference = None;
    for _ in 0..count {
        let start = Instant::now();
        let result = prepared.simulate(seed, Scheduler::Event)?;
        durations.push(start.elapsed().as_secs_f64() * 1000.);
        if let Some(expected) = &reference {
            if expected != &result {
                return Err(
                    "nondeterministic outcome for identical prepared inputs and seed".into(),
                );
            }
        } else {
            reference = Some(result);
        }
    }
    let mut sorted = durations.clone();
    sorted.sort_by(f64::total_cmp);
    let middle = count / 2;
    let median = if count % 2 == 0 {
        (sorted[middle - 1] + sorted[middle]) / 2.
    } else {
        sorted[middle]
    };
    println!(
        "{{\"schema\":\"prepared-benchmark-v1\",\"seed\":{},\"repetitions\":{},\"load_ms\":{},\"validation_ms\":{},\"simulation_ms\":{:?},\"median_simulation_ms\":{},\"determinism\":\"PASS\",\"outcome\":{}}}",
        seed, count, load_ms, validation_ms, durations, median,
        reference.ok_or("missing outcome")?.json()
    );
    Ok(())
}
fn main() {
    if let Err(message) = run(&env::args().collect::<Vec<_>>()) {
        eprintln!("{message}");
        process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_bounded_nonzero_repetitions() {
        for invalid in ["0", "65", "-1", "2.5", ""] {
            assert!(repetitions(invalid).is_err());
        }
        assert_eq!(repetitions("1").unwrap(), 1);
        assert_eq!(repetitions("64").unwrap(), 64);
    }
}
