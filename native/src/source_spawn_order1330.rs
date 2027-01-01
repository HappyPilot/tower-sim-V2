//! Conditional ordinary W1-5 *known* source draw roles and admission.
//! No Unity RNG identity or missing interleaved random consumers invented.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum DrawRole { Base,Kind,PrimaryX,PrimaryY,PrimaryMarker,PrimaryActivateX,PrimaryActivateY,Repeat,
    RepeatX,RepeatY,RepeatMarker,RepeatActivateX,RepeatActivateY }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum Kind { Basic,Fast,Tank }
struct Draws<'a>{input:&'a [(DrawRole,i32)],used:usize}
impl<'a> Draws<'a>{
    fn get(&mut self,role:DrawRole,lo:i32,hi:i32)->Result<i32,&'static str>{
        let &(actual,value)=self.input.get(self.used).ok_or("missing declared draw")?;
        if actual!=role || !(lo..hi).contains(&value){return Err("wrong draw role or range")}
        self.used+=1;Ok(value)
    }
}
#[derive(Debug,PartialEq,Eq)]
struct Record {kind:Option<Kind>,primary:bool,repeat:bool,primary_admitted:bool,repeat_requested:bool,repeat_admitted:bool,used:usize}
fn geometry(d:&mut Draws<'_>,repeat:bool,admit:bool)->Result<(),&'static str>{
    use DrawRole::*;
    let (x,y,m,ax,ay)=if repeat{(RepeatX,RepeatY,RepeatMarker,RepeatActivateX,RepeatActivateY)}
        else{(PrimaryX,PrimaryY,PrimaryMarker,PrimaryActivateX,PrimaryActivateY)};
    // SpawnEnemy calls GetRandomSpawnPosition before Enemy.Spawn dequeues.
    d.get(x,-60,60)?;d.get(y,-60,60)?;d.get(m,0,21)?;
    // Activate ordinary jitter only on a successful queue allocation.
    if admit{d.get(ax,-40,40)?;d.get(ay,-40,40)?;}
    Ok(())
}
#[derive(Default)]
struct Counts {fast:u32,tank:u32}
fn attempt(wave:u32,counts:&mut Counts,free:&mut usize,input:&[(DrawRole,i32)])->Result<Record,&'static str>{
    use DrawRole::*;
    if !(1..=5).contains(&wave)||*free>120{return Err("outside explicit W1-5 normal pool")}
    let mut d=Draws{input,used:0};
    let threshold=if wave<=2{10}else{11};
    let base=d.get(Base,0,100)?;
    if base>=threshold{
        if d.used!=input.len(){return Err("failed base cannot consume more declared rolls")}
        return Ok(Record{kind:None,primary:false,repeat:false,primary_admitted:false,repeat_requested:false,repeat_admitted:false,used:d.used})
    }
    let kind_draw=d.get(Kind,0,100)?;
    let basic=if wave<=2{95}else{93};let fast=5;
    let kind=if kind_draw<=basic{self::Kind::Basic}
        else if kind_draw<=basic+fast && counts.fast<3{self::Kind::Fast}
        else if kind_draw<=basic+fast || counts.tank>=2{self::Kind::Basic}else{self::Kind::Tank};
    let mut available=*free;
    let primary=available>0;
    geometry(&mut d,false,primary)?;
    if primary{available-=1;}
    // Primary SpawnEnemy/Activate returns before WaveUpdate repeat RNG.
    let repeat=d.get(Repeat,0,100)? as f32 <=1.0_f32/2.85_f32;
    let mut repeated=false;
    if repeat{repeated=available>0;geometry(&mut d,true,repeated)?;if repeated{available-=1;}}
    if d.used!=input.len(){return Err("unexpected declared later draw")}
    *free=available;
    let admitted=u32::from(primary)+u32::from(repeated);
    if kind==self::Kind::Fast{counts.fast+=admitted;}
    if kind==self::Kind::Tank{counts.tank+=admitted;}
    Ok(Record{kind:Some(kind),primary:true,repeat,primary_admitted:primary,repeat_requested:repeat,repeat_admitted:repeated,used:d.used})
}

#[test]
fn source_role_order_success_failure_pool_cut() {
    use DrawRole::*;
    let mut free=120;let mut counts=Counts::default();
    let failed=attempt(1,&mut counts,&mut free,&[(Base,10)]).unwrap();
    assert_eq!(failed.used,1);assert_eq!(free,120);
    assert!(attempt(1,&mut counts,&mut free,&[(Base,10),(Kind,0),(Repeat,0)]).is_err());
    let primary=[(Base,0),(Kind,0),(PrimaryX,-60),(PrimaryY,59),(PrimaryMarker,20),
        (PrimaryActivateX,-40),(PrimaryActivateY,39),(Repeat,99)];
    assert_eq!(attempt(1,&mut counts,&mut free,&primary).unwrap().used,8);
    assert_eq!(free,119);
    let mut wrong=primary;wrong.swap(2,7);
    assert!(attempt(1,&mut counts,&mut free,&wrong).is_err());assert_eq!(free,119);
    let full=[(Base,0),(Kind,99),(PrimaryX,0),(PrimaryY,0),(PrimaryMarker,0),(Repeat,0),
        (RepeatX,0),(RepeatY,0),(RepeatMarker,0)];
    free=0;let x=attempt(3,&mut counts,&mut free,&full).unwrap();
    assert_eq!(x.kind,Some(self::Kind::Tank));assert!(x.repeat_requested);assert!(!x.primary_admitted&&!x.repeat_admitted);
    assert_eq!(x.used,9);
    let partial=[(Base,0),(Kind,99),(PrimaryX,0),(PrimaryY,0),(PrimaryMarker,0),
        (PrimaryActivateX,0),(PrimaryActivateY,0),(Repeat,0),(RepeatX,0),(RepeatY,0),(RepeatMarker,0)];
    free=1;counts.tank=2;let x=attempt(3,&mut counts,&mut free,&partial).unwrap();
    assert_eq!(x.kind,Some(self::Kind::Basic));assert!(x.primary_admitted&&!x.repeat_admitted);assert_eq!(free,0);
    let both=[(Base,0),(Kind,99),(PrimaryX,0),(PrimaryY,0),(PrimaryMarker,0),
        (PrimaryActivateX,0),(PrimaryActivateY,0),(Repeat,0),(RepeatX,0),(RepeatY,0),(RepeatMarker,0),
        (RepeatActivateX,0),(RepeatActivateY,0)];
    free=2;counts.tank=1;let x=attempt(3,&mut counts,&mut free,&both).unwrap();assert!(x.primary_admitted&&x.repeat_admitted);
    assert_eq!(x.used,13);assert_eq!(free,0);assert_eq!(counts.tank,3); // copy bypasses primary cap
    free=2;let x=attempt(3,&mut counts,&mut free,&both).unwrap();assert_eq!(x.kind,Some(self::Kind::Basic));
    let mut fast_pair=both;fast_pair[1]=(Kind,94);
    free=2;counts.fast=2;let x=attempt(3,&mut counts,&mut free,&fast_pair).unwrap();
    assert_eq!(x.kind,Some(self::Kind::Fast));assert_eq!(counts.fast,4);
    free=2;let x=attempt(3,&mut counts,&mut free,&fast_pair).unwrap();
    assert_eq!(x.kind,Some(self::Kind::Basic));assert_eq!(counts.fast,4);
}
fn birth_distribution(attempts:usize)->Vec<f64>{
    let mut p=vec![1.];
    for _ in 0..attempts{
        let mut next=vec![0.;p.len()+2];
        for(i,x)in p.into_iter().enumerate(){next[i]+=x*0.9;next[i+1]+=x*0.099;next[i+2]+=x*0.001;}
        p=next;
    }
    p
}
#[test]
fn frozen_w1_birth_tail_not_seed_equivalence(){
    // Exact if independent integer draws, W1 neutral, pool never full,
    // no special/other offers. Not actual game RNG or observed old births.
    let cases=[(193,19.493,0.0005628903434013214),(207,20.907,0.0019467364050480705)];
    for (n,expected,tail) in cases {
        let p=birth_distribution(n);let mean=p.iter().enumerate().map(|(i,x)|i as f64*x).sum::<f64>();
        let observed_tail=p[35..].iter().sum::<f64>();
        assert!((p.iter().sum::<f64>()-1.).abs()<1e-12);
        assert!((mean-expected).abs()<1e-10);assert!((observed_tail-tail).abs()<1e-15);
        println!("attempts={n} mean={mean:.9} tail35={observed_tail:.12}");
    }
}

// Exact neutral ordinary source comparison only, GameClock.Time is scaled
// Unity timeAsDouble. Caller supplies actual last attack timestamp; this
// function cannot infer initial, reused, or battle-relative slot clock state.
fn source_neutral_melee_due(game_now:f64,last_attack:f64,eligible:bool)->Result<bool,&'static str>{
    if !game_now.is_finite()||!last_attack.is_finite()||game_now<0.||last_attack<0.||last_attack>game_now{
        return Err("unknown or invalid scaled slot clock")
    }
    Ok(eligible&&game_now>=last_attack+f64::from(2.0_f32))
}
#[test]
fn source_scaled_session_origin_and_explicit_slot_history(){
    // First-life lastTimeAttack=0, ordinary contact >2s relative time means
    // unknown nonnegative application start offset cannot affect first hit.
    for t in [2.,5.,20.,30.]{
        for offset in [0.,1.,100.,10000.]{
            assert_eq!(source_neutral_melee_due(t+offset,0.,true),Ok(true));
        }
    }
    // Retained vs reset timestamp is a conditional distinction; no claim
    // about indirect reset or actual captured slot state in target battle.
    assert_eq!(source_neutral_melee_due(103.,102.5,true),Ok(false));
    assert_eq!(source_neutral_melee_due(103.,0.,true),Ok(true));
    assert_eq!(source_neutral_melee_due(f64::from_bits(104.5_f64.to_bits()-1),102.5,true),Ok(false));
    assert_eq!(source_neutral_melee_due(104.5,102.5,true),Ok(true));
    assert_eq!(source_neutral_melee_due(104.5,102.5,false),Ok(false));
    assert!(source_neutral_melee_due(3.,102.5,true).is_err());
}
