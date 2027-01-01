//! Conditional static arithmetic only, build1330/37, no runtime source flags/mass invented.
//! Android log10f bit parity for arbitrary mass is not established; host f32::log10.
const THUNDER_BASE:f32=f32::from_bits(0x3d4ccccd);
const THUNDER_PER:f32=f32::from_bits(0x3c23d70a);
const BOT_BASE:f32=f32::from_bits(0x3fa00000);
const BOT_PER:f32=f32::from_bits(0x3d4ccccd);
fn plus_cache(thunder:u8,bot:u8)->Result<[f32;2],&'static str>{
    if thunder>20 || bot>20 {return Err("invalid installed-source plus level");}
    Ok([THUNDER_BASE+(thunder as f32)*THUNDER_PER,BOT_BASE+(bot as f32)*BOT_PER])
}
#[derive(Clone,Copy)]
struct Input {thunder:u8,bot:u8,normal:bool,boosted:bool,enemy_mass_now:f32,base_cooldown:f32}
fn cooldown(i:Input)->Result<f32,&'static str>{
    let c=plus_cache(i.thunder,i.bot)?;
    if !i.enemy_mass_now.is_finite() || i.enemy_mass_now<0. || !i.base_cooldown.is_finite() || i.base_cooldown<=0. {
        return Err("explicit source callback mass and base cooldown required");
    }
    if !i.normal && !i.boosted {return Ok(i.base_cooldown);}
    let coefficient=if i.boosted {c[0]*c[1]} else {c[0]};
    let mass_factor=1.+i.enemy_mass_now.max(1.).log10();
    let additive=coefficient*mass_factor;
    let multiplier=1.+additive;
    let result=i.base_cooldown*multiplier;
    if !result.is_finite() || result<=0. {return Err("invalid cooldown result");}
    Ok(result)
}
fn fixture()->Input {Input{thunder:0,bot:20,normal:true,boosted:false,enemy_mass_now:100.,base_cooldown:1000.}}
#[test] fn exact_static_cache_bits() {
    let base=plus_cache(0,0).unwrap();assert_eq!(base.map(f32::to_bits),[0x3d4ccccd,0x3fa00000]);
    let cap=plus_cache(20,20).unwrap();assert_eq!(cap.map(f32::to_bits),[0x3e7fffff,0x40100000]);
}
#[test] fn native_additive_interval_not_reciprocal() {
    let i=fixture();let c=cooldown(i).unwrap();
    let reduction=THUNDER_BASE*3.;
    assert_eq!(c.to_bits(),(1000f32*(1.+reduction)).to_bits());
    assert_ne!(c.to_bits(),(1000f32/(1.-reduction)).to_bits());
}
#[test] fn explicit_boost_precedence_and_off_are_distinct() {
    let i=Input{boosted:true,enemy_mass_now:10.,base_cooldown:2.,..fixture()};
    let b=cooldown(i).unwrap();
    assert_eq!(b.to_bits(),(2f32*(1.+THUNDER_BASE*2.25*2.)).to_bits());
    assert_eq!(b,cooldown(Input{normal:false,..i}).unwrap());
    assert_eq!(cooldown(Input{normal:false,boosted:false,..i}).unwrap(),2.);
}
#[test] fn mass_clamps_at_one_and_no_reciprocal_or_cap() {
    let i=Input{enemy_mass_now:0.5,base_cooldown:1.,..fixture()};
    assert_eq!(cooldown(i).unwrap(),1.+THUNDER_BASE);
    let high=Input{enemy_mass_now:1000.,base_cooldown:1.,thunder:20,..fixture()};
    assert_eq!(cooldown(high).unwrap(),2.);
}
#[test] fn fail_closed_when_inputs_outside_source_domain() {
    let i=fixture();for bad in [Input{thunder:21,..i},Input{bot:21,..i},Input{enemy_mass_now:f32::NAN,..i},Input{enemy_mass_now:-1.,..i},Input{base_cooldown:0.,..i}]{assert!(cooldown(bad).is_err())}
}
