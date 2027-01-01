//! Fixed-wave diagnostic. Reuse the battle's own transition path without
//! combat. Only valid when kills, cash and survival cannot alter upgrades.
use crate::{workshop, Battle, PreparedBattle};

pub(super) fn probe(p: &PreparedBattle, seed: u64, limit: usize) -> Result<String, String> {
    let mut s = p.scenario;
    s.seed = seed;
    let clock = s.progression.ok_or("workshop probe requires progression")?;
    let cfg = s.workshop.ok_or("workshop probe requires workshop")?;
    if s.els_source_f32_tier <= 0
        || cfg.policy != workshop::Policy::None
        || clock.sprint_stop_on_save
    {
        return Err(
            "workshop probe requires source ELS, no purchases and no save cancellation".into(),
        );
    }
    if limit == 0 || limit > p.table.len() {
        return Err("invalid workshop probe wave".into());
    }
    let mut b = Battle::with_profile(s, &p.table, p.combat, p.profile.as_ref())?;
    let mut landed = false;
    while b.wave < limit {
        let advance = clock.advance(b.wave, limit, &mut b.wave_skip_rng);
        landed = advance.landed;
        b.logical_wave_batch(b.wave + 1, advance.through, advance.card_skips > 0, landed)?;
        b.wave = advance.through;
    }
    // A truncated skipped batch is a logical ELS prefix. Its workshop draw
    // order can differ from the complete batch, so never export those levels.
    let ws = b.workshop.as_ref().unwrap().metrics;
    let rows = if landed { ws.json() } else { "null".to_owned() };
    Ok(format!(
        r#"{{"scope":"logical_wave_only","nativeForecastReady":false,"seed":"{seed}","wave":{limit},"landed":{landed},"health_stat_level":{},"attack_stat_level":{},"health_carry":{},"attack_carry":{},"workshop":{rows}}}"#,
        b.hl,
        b.al,
        b.variable_h.remainder(),
        b.variable_a.remainder()
    ))
}
pub(crate) fn run_cli(a: &[String]) -> Result<(), String> {
    if a.len() != 9 {
        return Err(
            "usage: workshop-probe STATS COMBAT SCENARIO PROFILE WAVE FIRST_SEED COUNT".into(),
        );
    }
    let wave = a[6].parse::<usize>().map_err(|_| "invalid probe wave")?;
    let first = a[7].parse::<u64>().map_err(|_| "invalid probe seed")?;
    let count = a[8].parse::<u64>().map_err(|_| "invalid probe count")?;
    if !(1..=10000).contains(&count) || first.checked_add(count - 1).is_none() {
        return Err("invalid workshop probe seed range".into());
    }
    let p = PreparedBattle::load(&a[2], &a[3], &a[4])?.with_wave_profile(&a[5])?;
    for i in 0..count {
        println!("{}", probe(&p, first + i, wave)?);
    }
    Ok(())
}
