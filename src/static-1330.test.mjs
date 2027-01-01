import {test} from 'node:test';
import assert from 'node:assert/strict';
import {projectStatic1330 as p} from './static-1330.mjs';
const a={ExportVersion:1,VersionNumber:1330,DataVersion:37,CurrentGlobalPreset:0};
for(const k of ['CurrentWorkshopPreset','CurrentPreset','CurrentModulePreset','CurrentBotPreset','CurrentGuardianPreset','CurrentPerkPreset'])a[k]=0;
a.GlobalPresets=[{PresetName:'Fixture',WorkshopIndex:0,CardsIndex:0,ModulesIndex:0,BotsIndex:0,GuardiansIndex:0,PerksIndex:0}];
for(const k of ['ModulePresets','CardLevel','CardMasteryUnlocked','ResearchLevel','UltimateWeaponLevel','UltimateWeaponSelectedLevel','UltimateWeaponUnlocked','UltimateWeaponOn','UltimateWeaponPlusOn','UltimateWeaponPlusLevel','UltimateWeaponPlusUnlocked','GoldenBotPresets','FlameBotPresets','ThunderBotPresets','AmplifyBotPresets','GuardianPresets','PerkPresets','RelicsUnlocked'])a[k]=[0];
a.ModuleEquipped=Array(4).fill(0);a.AssistModuleSlots=Array(4).fill(0);a.SlotPresetCardInt=Array(140).fill(0);a.SlotPresetCardAssignedBool=Array(140).fill(false);a.Vault={};
for(const k of ['UpgradeWorkshopLevel','UpgradeWorkshopDefenseLevel','UpgradeWorkshopUtilityLevel','EnhancementLevel','EnhancementDefenseLevel','EnhancementUtilityLevel']){a[k]=Array(20).fill(0);a['Preset'+k]=Array(100).fill(0);}
const run=(f=()=>{})=>{const b=structuredClone(a);f(b);return p(Buffer.from(JSON.stringify(b)));};
test('v1330 static inventory refuses malformed identity and never admits forecast',()=>{
 const x=run(), y=run(b=>b.HighestWaveReachedThisRound=500);
 assert.deepEqual({...x,rawSha256:null},{...y,rawSha256:null});
 assert.equal(x.nativeForecastReady,false);assert.equal(x.exactReplayReady,false);
 assert.throws(()=>run(b=>b.VersionNumber=1326),/Unsupported/);
 assert.throws(()=>run(b=>b.CurrentModulePreset=1),/Mismatched/);
 assert.throws(()=>run(b=>delete b.AssistModuleSlots),/Missing/);
 assert.throws(()=>run(b=>b.PresetEnhancementLevel.pop()),/Invalid/);
 assert.deepEqual(run(b=>b.EnhancementLevel[2]=1).activeVsPresetDifferences,[{field:'EnhancementLevel',index:2}]);
});

test('migration proof is explicit; absence is not success',()=>{
 assert.equal(run().structuralEvidence.migration,'UNKNOWN_ABSENT');
 assert.equal(run(b=>b.HasMigratedModuleLevelsToSlots=true).structuralEvidence.migration,'PRESENT_TRUE');
 for(const v of [false,0,'true',null]) assert.throws(()=>run(b=>b.HasMigratedModuleLevelsToSlots=v),/MODULE_MIGRATION_NOT_TRUE/);
});
test('legacy Vault proof distinguishes absent, empty and neutral arrays',()=>{
 const keys=['PowerNodesUnlocked','PowerNodesLevel','HarmonyNodesUnlocked'];
 assert.equal(run().structuralEvidence.legacyVault,'UNKNOWN_INCOMPLETE');
 const complete=b=>{for(const k of keys)b[k]=[0,false];};
 assert.equal(run(complete).structuralEvidence.legacyVault,'PRESENT_NEUTRAL');
 assert.equal(run(b=>{complete(b);b.PowerNodesLevel=[];}).structuralEvidence.legacyVault,'UNKNOWN_INCOMPLETE');
 for(const k of keys){
  assert.throws(()=>run(b=>b[k]=[0,1]),/MIXED_LEGACY_VAULT/);
  assert.throws(()=>run(b=>b[k]=null),/INVALID_LEGACY_VAULT/);
 }
});
const slot=(i)=>({Type:i,Unlocked:true,MainEffectEfficiencyLevel:99,SubstatEfficiencyLevel:69,UniqueEffectEfficiencyLevel:3});
test('source Assist proof recognizes bounds and refuses contradictory slots',()=>{
 assert.equal(run().structuralEvidence.assistSlots,'UNKNOWN_INCOMPLETE');
 const all=b=>{b.AssistModuleSlots=Array.from({length:4},(_,i)=>slot(i));};
 assert.equal(run(all).structuralEvidence.assistSlots,'PURCHASED_LEVELS_ONLY');
 for(const [k,v] of [['Type',2],['Unlocked','true'],['MainEffectEfficiencyLevel',100],['SubstatEfficiencyLevel',70],['UniqueEffectEfficiencyLevel',4],['MainEffectEfficiencyLevel',-1]])assert.throws(()=>run(b=>{all(b);b.AssistModuleSlots[0][k]=v;}),/INVALID_ASSIST/);
 assert.equal(run(b=>{all(b);delete b.AssistModuleSlots[0].MainEffectEfficiencyLevel;}).structuralEvidence.assistSlots,'UNKNOWN_INCOMPLETE');
 assert.equal(run(b=>{all(b);b.AssistModuleSlots[0]={Type:0,Unlocked:false};}).structuralEvidence.assistSlots,'UNKNOWN_INCOMPLETE');
});
test('Vault shape rejects array/object confusion and malformed levels; never effective',()=>{
 assert.throws(()=>run(b=>b.Vault=[]),/INVALID_VAULT/);
 assert.throws(()=>run(b=>b.Vault={UnlockedGroups:[100,100],UpgradesLevel:{}}),/INVALID_VAULT/);
 assert.throws(()=>run(b=>b.Vault={UnlockedGroups:[100],UpgradesLevel:{'1':-1}}),/INVALID_VAULT/);
 const x=run(b=>b.Vault={UnlockedGroups:[100],UpgradesLevel:{'1':2}});
 assert.equal(x.structuralEvidence.vault,'SHAPE_ONLY');
 assert.equal(x.nativeForecastReady,false);assert.equal(x.exactReplayReady,false);
 assert.equal(x.structuralEvidence.effectiveInputsReady,false);
});
