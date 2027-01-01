//! Experimental whole-battle scheduling. No shared mutable battle state or RNG.
//! Stable input order; caller owns durable identity, persistence and release gating.
use crate::{End, Outcome, PreparedBattle, Scheduler};
#[cfg(feature = "rayon")]
use rayon::prelude::*;
use std::{
    collections::HashSet,
    io::{self, Write},
};
#[cfg(feature = "rayon")]
use std::{path::Path, time::Instant};
/// This is an in-flight memory limit, not a limit on total study size.
pub const MAX_IN_FLIGHT: usize = 1024;
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    pub id: u64,
    pub seed: u64,
    pub battle: &'a PreparedBattle,
}
#[derive(Debug, PartialEq)]
pub struct JobResult {
    pub id: u64,
    pub seed: u64,
    pub outcome: Result<Outcome, String>,
}
fn one(job: &Job<'_>) -> JobResult {
    JobResult {
        id: job.id,
        seed: job.seed,
        outcome: job.battle.simulate(job.seed, Scheduler::Event),
    }
}
fn validate_jobs(jobs: &[Job<'_>]) -> Result<(), String> {
    if jobs.len() > MAX_IN_FLIGHT {
        return Err("in-flight batch exceeds memory bound; split into chunks".into());
    }
    let mut ids = HashSet::with_capacity(jobs.len());
    if jobs.iter().any(|j| !ids.insert(j.id)) {
        return Err("duplicate job id".into());
    }
    Ok(())
}
/// A local persistent Rayon pool; threads=1 uses the ordinary sequential baseline.
/// No global Rayon configuration is changed. A worker error remains a per-job error.
pub struct BatchRunner {
    threads: usize,
    #[cfg(feature = "rayon")]
    pool: Option<rayon::ThreadPool>,
}
impl BatchRunner {
    pub fn new(threads: usize) -> Result<Self, String> {
        let available = std::thread::available_parallelism()
            .map_err(|e| e.to_string())?
            .get();
        if threads == 0 || threads > available {
            return Err(format!("workers must be in 1..={available}"));
        }
        #[cfg(not(feature = "rayon"))]
        if threads > 1 {
            return Err("parallel mode requires the rayon feature".into());
        }
        #[cfg(feature = "rayon")]
        let pool = if threads > 1 {
            Some(
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .thread_name(|i| format!("tower-battle-{i}"))
                    .build()
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        Ok(Self {
            threads,
            #[cfg(feature = "rayon")]
            pool,
        })
    }
    pub fn threads(&self) -> usize {
        self.threads
    }
    pub fn run(&self, jobs: &[Job<'_>]) -> Result<Vec<JobResult>, String> {
        validate_jobs(jobs)?;
        #[cfg(feature = "rayon")]
        if let Some(pool) = &self.pool {
            return Ok(pool.install(|| jobs.par_iter().map(one).collect()));
        }
        Ok(jobs.iter().map(one).collect())
    }
}
fn seed_range(first: u64, count: u64) -> Result<(), String> {
    if count == 0 || first.checked_add(count - 1).is_none() {
        return Err("invalid or overflowing seed interval".into());
    }
    Ok(())
}
/// Bounded streaming of explicitly hypothetical results. No durable ledger or live forecasts.
pub fn run_cli(a: &[String]) -> Result<(), String> {
    let typed = a.get(1).map(String::as_str) == Some("typed-batch");
    if (!typed && a.len() != 8 && a.len() != 9) || (typed && a.len() != 9 && a.len() != 10) {
        return Err(
            "usage: batch STATS COMBAT SCENARIO FIRST_SEED COUNT THREADS [PROFILE]; typed-batch STATS COMBAT SCENARIO FIRST_SEED COUNT THREADS ROSTER [PROFILE]".into(),
        );
    }
    let first = a[5].parse::<u64>().map_err(|e| e.to_string())?;
    let count = a[6].parse::<u64>().map_err(|e| e.to_string())?;
    seed_range(first, count)?;
    let runner = BatchRunner::new(a[7].parse::<usize>().map_err(|e| e.to_string())?)?;
    let mut battle = PreparedBattle::load(&a[2], &a[3], &a[4])?;
    if typed {
        battle = battle.with_typed_roster(&a[8])?;
        if a.len() == 10 {
            battle = battle.with_wave_profile(&a[9])?;
        }
    } else if a.len() == 9 {
        battle = battle.with_wave_profile(&a[8])?;
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut offset = 0;
    let mut completed = 0u64;
    let mut censored = 0u64;
    while offset < count {
        let n = (count - offset).min(MAX_IN_FLIGHT as u64);
        let jobs: Vec<_> = (offset..offset + n)
            .map(|id| Job {
                id,
                seed: first + id,
                battle: &battle,
            })
            .collect();
        let rows = runner.run(&jobs)?;
        for row in rows {
            let result = row
                .outcome
                .map_err(|e| format!("job {} seed {}: {e}", row.id, row.seed))?;
            if result.end() == End::Capacity {
                censored += 1
            } else {
                completed += 1
            }
            writeln!(
                out,
                "{{\"job_id\":\"{}\",\"seed\":\"{}\",\"outcome\":{}}}",
                row.id,
                row.seed,
                result.json()
            )
            .map_err(|e| e.to_string())?;
        }
        out.flush().map_err(|e| e.to_string())?;
        offset += n;
    }
    writeln!(out,"{{\"type\":\"batch_summary\",\"scope\":\"hypothetical-not-game-calibrated\",\"requested\":\"{count}\",\"completed\":\"{completed}\",\"censored\":\"{censored}\",\"workers\":{}}}",runner.threads()).map_err(|e|e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}
/// Only a benchmark comparator, not a second production scheduler.
#[cfg(feature = "rayon")]
fn scoped(jobs: &[Job<'_>], n: usize) -> Vec<JobResult> {
    std::thread::scope(|s| {
        let chunk = jobs.len().div_ceil(n).max(1);
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|j| s.spawn(move || j.iter().map(one).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("benchmark worker panic"))
            .collect()
    })
}
#[cfg(feature = "rayon")]
pub fn benchmark_cli(a: &[String]) -> Result<(), String> {
    if a.len() != 4 {
        return Err("usage: rayon-bench NATIVE_DIR JOBS (3..1024)".into());
    }
    let n = a[3].parse::<usize>().map_err(|e| e.to_string())?;
    if !(3..=MAX_IN_FLIGHT).contains(&n) {
        return Err("invalid benchmark size".into());
    }
    let root = Path::new(&a[2]);
    let load = |name: &str, table: &str| {
        PreparedBattle::load(
            root.join(format!("generated/{table}-stats.tsv"))
                .to_str()
                .ok_or("non-UTF8 path")?,
            root.join(format!("fixtures/{name}-combat.tsv"))
                .to_str()
                .ok_or("non-UTF8 path")?,
            root.join(format!("fixtures/{name}.conf"))
                .to_str()
                .ok_or("non-UTF8 path")?,
        )
    };
    let builds = [
        load("farm", "farm")?,
        load("tour", "tour")?,
        load("stress", "tour")?,
    ];
    let jobs: Vec<_> = (0..n)
        .map(|i| Job {
            id: i as u64,
            seed: 10000 + i as u64,
            battle: &builds[i % 3],
        })
        .collect();
    let available = std::thread::available_parallelism()
        .map_err(|e| e.to_string())?
        .get();
    let expected = BatchRunner::new(1)?.run(&jobs)?;
    if expected.iter().any(|x| x.outcome.is_err()) {
        return Err("benchmark input failed".into());
    }
    // Construct at most one pool at a time. Warm it before each measured sample;
    // alternating order reduces bias from load/temperature changes.
    let mut options: Vec<(&str, usize, Vec<f64>)> = vec![("sequential", 1, Vec::new())];
    for workers in [2, 4, 8, 12, 16, 24]
        .into_iter()
        .filter(|n| *n <= available)
    {
        options.push(("rayon", workers, Vec::new()));
    }
    for workers in [8, 12, 24].into_iter().filter(|n| *n <= available) {
        options.push(("std-scoped", workers, Vec::new()));
    }
    for round in 0..5 {
        let size = options.len();
        for i in 0..size {
            let j = if round % 2 == 0 { i } else { size - 1 - i };
            let (backend, workers, samples) = &mut options[j];
            let pool = if *backend == "std-scoped" {
                None
            } else {
                Some(BatchRunner::new(*workers)?)
            };
            let perform = || -> Result<Vec<JobResult>, String> {
                match &pool {
                    Some(p) => p.run(&jobs),
                    None => Ok(scoped(&jobs, *workers)),
                }
            };
            if perform()? != expected {
                return Err("warmup outcome mismatch".into());
            }
            let t = Instant::now();
            let result = perform()?;
            let elapsed = t.elapsed().as_secs_f64() * 1000.;
            if result != expected {
                return Err("benchmark outcome mismatch".into());
            }
            samples.push(elapsed);
        }
    }
    for (backend, workers, mut samples) in options {
        samples.sort_by(f64::total_cmp);
        println!("{{\"backend\":\"{backend}\",\"workers\":{workers},\"jobs\":{n},\"median_ms\":{},\"min_ms\":{},\"max_ms\":{},\"all_outcomes_equal\":true,\"scope\":\"synthetic-same-model\"}}",samples[2],samples[0],samples[4]);
    }
    Ok(())
}
#[cfg(not(feature = "rayon"))]
pub fn benchmark_cli(_a: &[String]) -> Result<(), String> {
    Err("rayon-bench requires the rayon feature".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PreparedBattle {
        let scenario = crate::Scenario {
            wave_ticks: 67,
            spawn_gap: 7,
            shot_gap: 4,
            contact_delay: 9,
            attack_gap: 5,
            boss_every: 3,
            capacity: 96,
            health: 700.,
            regen: 0.25,
            package: 50.,
            package_p: 0.55,
            shock_p: 0.3,
            shock_cap: 4,
            scatter_cl_amp: 0.,
            hskip: 0.43,
            askip: 0.67,
            seed: 0,
            spatial: None,
            progression: None,
            els_clock: None,
            els_source_f32_tier: 0,
            accounting: false,
            projectile_frames: None,
            lss_sequential_targets: false,
            lss_group_armor: false,
            lss_residual_cl: false,
            lss_group_smite: false,
            smite_perks: None,
            protector_preselected: false,
            protector_spacing: 0,
            dome_schedule: Default::default(),
            lifetime_diagnostics: false,
            dw_source_amplifier: false,
            dw_scene_units: 0.,
            dw_scene_physics_ticks: 6,
            dw_scene_contact_phase_ticks: None,
            dw_target_multiplier: false,
            source_hit_multiplier: None,
            source_cl_contact: None,
            source_shared_damage_basis: false,
            source_uw_power: None,
            source_target_range: None,
            source_enemy_pool_order: false,
            source_pool_physics_ticks: 0,
            source_spawn_frames: false,
            source_contact_audit: false,
            shockwave: None,
            projectile_ledger: false,
            source_rend_report: false,
            source_sentry_phase: false,
            source_orb_physics_ticks: 0,
            source_bh_perk_wave: 0,
            source_bh_perk_ticks: 0,
            source_bh_hit: None,
            death_ray: None,
            source_attack_cache: false,
            firing_clock: None,
            effects: None,
            drop_mines: None,
            recovery_clock: None,
            uw: None,
            chrono_loop: None,
            ordnance: None,
            economy: None,
            support: None,
            control: None,
            workshop: None,
            wall: None,
            fleet: None,
            dome_skip_bonus: false,
            unique: None,
            extra: None,
            berserker: None,
            super_tower: None,
            targeting: None,
            active_cards: None,
            vampire_drain_source_policy: false,
            second_wind_blast: false,
            energy_shield_repel: 0.,
            survival_trace: false,
            rules: crate::Rules {
                projectile: 25.,
                armor: 2,
                chain_thunder: 20,
                melee_growth: true,
                thorns: 0.05,
                max_recovery: 2.,
                dome_block: 0.4,
                dome_amp: 0.03,
                dome_cd: 20,
                preservation: 2,
                dd: 0.2,
                shield_charges: 2,
                shield_ticks: 40,
                shield_lock_ticks: 7,
                second_wind_ticks: 12,
                dimension_core_p: 0.6,
                ..crate::Rules::default()
            },
        };
        let table = (0..40)
            .map(|i| crate::Stat {
                hp: 60. + i as f64 * 15.,
                damage: 1. + i as f64,
            })
            .collect();
        let combat = [
            100., 100., 0., 0., 0., 0., 1., 0., 0., 0., 0.37, 0., 2., 0., 1., 25., 1., 1., 1., 1.,
            5., 1., 8., 0., 1.32, 0., 3., 0., 0., 0., 30., 0.8, 1., 1., 1., 0.,
        ];
        PreparedBattle {
            scenario,
            table,
            combat,
            profile: None,
            roster: None,
        }
    }
    #[test]
    fn job_order_seed_and_sequential_repeat() {
        let b = fixture();
        let jobs: Vec<_> = (0..64)
            .rev()
            .map(|id| Job {
                id,
                seed: 10000 + id,
                battle: &b,
            })
            .collect();
        let r = BatchRunner::new(1).unwrap();
        let a = r.run(&jobs).unwrap();
        assert_eq!(a, r.run(&jobs).unwrap());
        for (row, j) in a.iter().zip(&jobs) {
            assert_eq!(row.id, j.id);
            assert_eq!(row.seed, j.seed);
            assert_eq!(row.outcome, b.simulate(j.seed, Scheduler::Event));
        }
    }
    #[test]
    fn invalid_batch_and_seed_range() {
        let b = fixture();
        let j = Job {
            id: 7,
            seed: 0,
            battle: &b,
        };
        let r = BatchRunner::new(1).unwrap();
        assert!(r.run(&[j, j]).is_err());
        assert!(r.run(&vec![j; MAX_IN_FLIGHT + 1]).is_err());
        assert!(r.run(&[]).unwrap().is_empty());
        assert!(BatchRunner::new(0).is_err());
        assert!(seed_range(u64::MAX, 2).is_err());
        assert!(seed_range(1, 0).is_err());
        assert!(seed_range(u64::MAX, 1).is_ok());
    }
    #[test]
    fn error_and_censor_are_not_death() {
        let good = fixture();
        let mut bad = good.clone();
        bad.scenario.health = 0.;
        let mut cap = good.clone();
        cap.scenario.capacity = 1;
        cap.scenario.rules.projectile = 0.;
        cap.combat[10] = 0.;
        let j = [
            Job {
                id: 0,
                seed: 1,
                battle: &bad,
            },
            Job {
                id: 1,
                seed: 2,
                battle: &cap,
            },
            Job {
                id: 2,
                seed: 3,
                battle: &good,
            },
        ];
        let r = BatchRunner::new(1).unwrap().run(&j).unwrap();
        assert!(r[0].outcome.is_err());
        assert_eq!(r[1].outcome.as_ref().unwrap().end(), End::Capacity);
        assert!(r[2].outcome.is_ok());
    }
    #[cfg(feature = "rayon")]
    #[test]
    fn all_available_worker_counts_equal_sequential() {
        let b = fixture();
        let mut other = b.clone();
        other.scenario.rules.projectile = 5.;
        let mut invalid = b.clone();
        invalid.scenario.health = 0.;
        let mut cap = b.clone();
        cap.scenario.capacity = 1;
        cap.scenario.rules.projectile = 0.;
        cap.combat[10] = 0.;
        let jobs: Vec<_> = (0..128)
            .rev()
            .map(|i| Job {
                id: i,
                seed: i + 456,
                battle: match i % 7 {
                    0 => &invalid,
                    1 => &cap,
                    2 | 3 => &other,
                    _ => &b,
                },
            })
            .collect();
        let expected = BatchRunner::new(1).unwrap().run(&jobs).unwrap();
        let max = std::thread::available_parallelism().unwrap().get();
        for n in [2, 4, 8, 12, 16, 24].into_iter().filter(|x| *x <= max) {
            let runner = BatchRunner::new(n).unwrap();
            assert_eq!(runner.run(&jobs).unwrap(), expected);
            assert_eq!(runner.run(&jobs).unwrap(), expected);
        }
    }
    #[cfg(feature = "rayon")]
    #[test]
    fn mixed_profiled_runs_are_parallel_deterministic() {
        let b = fixture();
        let mut p = b.clone();
        let mut text="wave\thealth_skip_fraction\tattack_skip_fraction\tarmor_points\tdeath_defy_fraction\tthorns_multiplier\tattack_interval_ticks\tboss_spawn\n".to_string();
        for w in 1..=40 {
            text.push_str(&format!(
                "{w}\t{}\t{}\t{}\t{}\t0.8\t{}\t{}\n",
                if w % 2 == 0 { 0.0 } else { 1.0 },
                if w % 3 == 0 { 0.75 } else { 0.25 },
                w / 10,
                if w < 20 { 0.2 } else { 0.0 },
                if w < 20 { 5 } else { 2 },
                u8::from(w % 5 == 0)
            ));
        }
        p.profile = Some(crate::profile::Profile::parse(&text, 40).unwrap());
        let jobs: Vec<_> = (0..128)
            .map(|id| Job {
                id,
                seed: 10000 + id,
                battle: if id % 2 == 0 { &p } else { &b },
            })
            .collect();
        let expected = BatchRunner::new(1).unwrap().run(&jobs).unwrap();
        assert!(expected.iter().all(|r| r.outcome.is_ok()));
        for n in [2, 4, 8, 12, 16, 24]
            .into_iter()
            .filter(|n| *n <= std::thread::available_parallelism().unwrap().get())
        {
            assert_eq!(BatchRunner::new(n).unwrap().run(&jobs).unwrap(), expected);
        }
    }
    #[cfg(feature = "rayon")]
    #[test]
    fn mixed_spatial_jobs_are_parallel_deterministic() {
        let plain = fixture();
        let mut spatial = plain.clone();
        let mut g = crate::spatial::fixture();
        g.step = 1;
        g.field = crate::spatial::Field {
            cooldown: 33,
            duration: 12,
            radius: 7.,
            slow: 0.6,
        };
        g.hole = crate::spatial::Hole {
            count: 2,
            cooldown: 31,
            duration: 21,
            center_radius: 6.,
            radius: 2.,
            pull_per_tick: 0.3,
        };
        g.rings[0] = crate::spatial::Ring {
            count: 3,
            radius: 5.,
            radians_per_tick: 0.1,
        };
        g.orb_collision_radius = 0.5;
        spatial.scenario.spatial = Some(g);
        let jobs: Vec<_> = (0..64)
            .rev()
            .map(|id| Job {
                id,
                seed: 1000 + id,
                battle: if id % 2 == 0 { &spatial } else { &plain },
            })
            .collect();
        let expected = BatchRunner::new(1).unwrap().run(&jobs).unwrap();
        assert!(expected.iter().all(|r| r.outcome.is_ok()));
        for workers in [2, 4, 8, 12, 16, 24]
            .into_iter()
            .filter(|n| *n <= std::thread::available_parallelism().unwrap().get())
        {
            assert_eq!(
                BatchRunner::new(workers).unwrap().run(&jobs).unwrap(),
                expected
            );
        }
    }
}
