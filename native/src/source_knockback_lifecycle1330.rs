//! Source-bound, test-only native v1330 callback contract. Does not schedule,
//! resolve physics contact, normalize projectile force, or consume live traces.
//! Exact source proof: ELF d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a.
const BASE_DURATION: f32 = f32::from_bits(0x3e051eb8);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Latch { active: bool, end_game_seconds: f64 }
#[derive(Clone, Copy, Debug, PartialEq)]
struct ImpulseCommand { world_force_xy: [f32; 2] }
#[derive(Clone, Copy, Debug, PartialEq)]
enum MovementCommand {
    MainFixedSuppressed, // Main.gameSpeed < 1
    EnemyMovementSuppressed, // towerSpawning or knockbackBool
    DelegateToNativeMovePosition, // no invented collision result
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum UpdateCommand { PreserveVelocity, SetVelocityZero }

// Explicitly provided callback boundary. Caller must already have the actual
// vector, eligibility and game clock; no generated "effective" stat packet.
fn add_knockback(
    latch: &mut Latch, behaviour_active: bool, world_force_xy: [f32; 2],
    ignore_resistance: bool, resistance_duration_factor: Option<f32>, now: f64,
) -> Result<Option<ImpulseCommand>, &'static str> {
    if !behaviour_active { return Ok(None); } // VA22224c2..24c9
    if !world_force_xy.iter().all(|v|v.is_finite()) || !now.is_finite() ||
        !latch.end_game_seconds.is_finite() { return Err("invalid explicit callback input"); }
    let duration = if ignore_resistance {
        BASE_DURATION
    } else {
        let factor = resistance_duration_factor.ok_or("missing source-qualified duration factor")?;
        if !factor.is_finite() || factor < 0. { return Err("invalid duration factor"); }
        BASE_DURATION * factor
    };
    let new_end = now + f64::from(duration);
    if !new_end.is_finite() { return Err("clock overflow"); }
    // Math.Max(oldEnd, Time.timeAsDouble + duration) VA2222559..25c1.
    latch.end_game_seconds=latch.end_game_seconds.max(new_end);
    latch.active=true;
    // VA222248d preserves the vector, VA22225d3 reloads it unchanged into AddForce(mode=Impulse).
    Ok(Some(ImpulseCommand{world_force_xy}))
}
fn fixed_movement_command(game_speed:f32,tower_spawning:bool,latch:Latch)->Result<MovementCommand,&'static str> {
    if !game_speed.is_finite() { return Err("invalid explicit game speed"); }
    if game_speed<1. { return Ok(MovementCommand::MainFixedSuppressed); }
    if tower_spawning || latch.active { return Ok(MovementCommand::EnemyMovementSuppressed); }
    Ok(MovementCommand::DelegateToNativeMovePosition)
}
// Explicit callback where the ordinary source update reaches the generic latch
// check. Do not infer it happens at a given fixed tick or on all special paths.
fn enemy_update_latch_check(latch:&mut Latch,now:f64)->Result<UpdateCommand,&'static str> {
    if !now.is_finite() || !latch.end_game_seconds.is_finite() { return Err("invalid explicit callback clock"); }
    if latch.active && now<latch.end_game_seconds { return Ok(UpdateCommand::PreserveVelocity); }
    latch.active=false;
    Ok(UpdateCommand::SetVelocityZero)
}
fn fresh()->Latch {Latch{active:false,end_game_seconds:0.}}
#[test]
fn source_duration_changes_not_vector() {
    let mut a=fresh(); let mut b=fresh();
    let full=add_knockback(&mut a,true,[2.,-1.],true,None,10.).unwrap().unwrap();
    let reduced=add_knockback(&mut b,true,[2.,-1.],false,Some(0.25),10.).unwrap().unwrap();
    assert_eq!(full,reduced);
    assert_eq!(a.end_game_seconds,10.+f64::from(BASE_DURATION));
    assert_eq!(b.end_game_seconds,10.+f64::from(BASE_DURATION*0.25));
    assert!(a.active && b.active);
}
#[test]
fn deadline_is_max_not_reset_to_shorter_deadline() {
    let mut s=fresh();
    add_knockback(&mut s,true,[2.,-1.],true,None,10.).unwrap();
    let old=s.end_game_seconds;
    add_knockback(&mut s,true,[1.,3.],false,Some(0.1),10.01).unwrap();
    assert_eq!(s.end_game_seconds,old);
    add_knockback(&mut s,true,[1.,3.],true,None,10.1).unwrap();
    assert_eq!(s.end_game_seconds,10.1+f64::from(BASE_DURATION));
}
#[test]
fn fixed_callback_does_not_clear_expired_latch_until_update() {
    let mut s=fresh(); add_knockback(&mut s,true,[2.,-1.],true,None,4.).unwrap();
    let deadline=s.end_game_seconds;
    assert_eq!(enemy_update_latch_check(&mut s,deadline-0.001),Ok(UpdateCommand::PreserveVelocity));
    assert_eq!(fixed_movement_command(5.,false,s),Ok(MovementCommand::EnemyMovementSuppressed));
    // Only reached update callback clears on >=, not the FixedUpdate movement.
    assert_eq!(enemy_update_latch_check(&mut s,deadline),Ok(UpdateCommand::SetVelocityZero));
    assert!(!s.active);
    assert_eq!(fixed_movement_command(5.,false,s),Ok(MovementCommand::DelegateToNativeMovePosition));
}
#[test]
fn main_game_speed_gate_and_spawning_are_distinct() {
    assert_eq!(fixed_movement_command(0.,false,fresh()),Ok(MovementCommand::MainFixedSuppressed));
    assert_eq!(fixed_movement_command(0.5,false,fresh()),Ok(MovementCommand::MainFixedSuppressed));
    assert_eq!(fixed_movement_command(1.,true,fresh()),Ok(MovementCommand::EnemyMovementSuppressed));
    assert_eq!(fixed_movement_command(1.,false,fresh()),Ok(MovementCommand::DelegateToNativeMovePosition));
}
#[test]
fn inactive_and_missing_native_inputs_are_not_guessed() {
    let mut s=fresh();
    assert_eq!(add_knockback(&mut s,false,[2.,-1.],false,None,1.),Ok(None));
    assert_eq!(s,fresh());
    assert!(add_knockback(&mut s,true,[2.,-1.],false,None,1.).is_err());
    assert!(add_knockback(&mut s,true,[f32::NAN,0.],true,None,1.).is_err());
    assert!(add_knockback(&mut s,true,[2.,-1.],false,Some(-1.),1.).is_err());
    assert_eq!(s,fresh());
}
#[test]
fn zero_duration_still_sets_latch_and_passes_vector_until_update() {
    let mut s=fresh();
    let cmd=add_knockback(&mut s,true,[2.,-1.],false,Some(0.),2.).unwrap();
    assert_eq!(cmd,Some(ImpulseCommand{world_force_xy:[2.,-1.]}));
    assert_eq!(s.end_game_seconds,2.);
    assert_eq!(fixed_movement_command(5.,false,s),Ok(MovementCommand::EnemyMovementSuppressed));
    assert_eq!(enemy_update_latch_check(&mut s,2.),Ok(UpdateCommand::SetVelocityZero));
}
