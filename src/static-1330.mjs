import {createHash} from 'node:crypto';
const check=(ok,msg)=>{if(!ok)throw Error(msg)};
const groups=['Workshop','Cards','Module','Bot','Guardian','Perk'];
const indices=['WorkshopIndex','CardsIndex','ModulesIndex','BotsIndex','GuardiansIndex','PerksIndex'];
const active=['CurrentWorkshopPreset','CurrentPreset','CurrentModulePreset','CurrentBotPreset','CurrentGuardianPreset','CurrentPerkPreset'];
const required=['GlobalPresets','ModulePresets','ModuleEquipped','AssistModuleSlots','SlotPresetCardAssignedBool','SlotPresetCardInt','CardLevel','CardMasteryUnlocked','ResearchLevel','UltimateWeaponLevel','UltimateWeaponSelectedLevel','UltimateWeaponUnlocked','UltimateWeaponOn','UltimateWeaponPlusOn','UltimateWeaponPlusLevel','UltimateWeaponPlusUnlocked','GoldenBotPresets','FlameBotPresets','ThunderBotPresets','AmplifyBotPresets','GuardianPresets','PerkPresets','RelicsUnlocked','Vault'];
const stats=['UpgradeWorkshopLevel','UpgradeWorkshopDefenseLevel','UpgradeWorkshopUtilityLevel','EnhancementLevel','EnhancementDefenseLevel','EnhancementUtilityLevel'];
const hash=x=>createHash('sha256').update(x).digest('hex');
const nat=x=>Number.isSafeInteger(x)&&x>=0;
const record=x=>x!==null&&typeof x==='object'&&!Array.isArray(x);
// Build-1330 source-shape checks only. The pinned SDK catalog caps are
// purchased stone levels, not the effective percentages or application order.
const assistCaps={MainEffectEfficiencyLevel:99,SubstatEfficiencyLevel:69,UniqueEffectEfficiencyLevel:3};
const legacyFields=['PowerNodesUnlocked','PowerNodesLevel','HarmonyNodesUnlocked'];
function structuralEvidence(raw){
 let migration='UNKNOWN_ABSENT';
 if(Object.hasOwn(raw,'HasMigratedModuleLevelsToSlots')){
  check(raw.HasMigratedModuleLevelsToSlots===true,'MODULE_MIGRATION_NOT_TRUE');
  migration='PRESENT_TRUE';
 }
 let completeLegacy=true;
 for(const k of legacyFields){
  if(!Object.hasOwn(raw,k)){completeLegacy=false;continue;}
  const a=raw[k];
  check(Array.isArray(a),'INVALID_LEGACY_VAULT');
  check(a.every(v=>v===0||v===false),'MIXED_LEGACY_VAULT');
  if(!a.length)completeLegacy=false;
 }
 let completeAssist=true;
 for(const [i,slot] of raw.AssistModuleSlots.entries()){
  // Static-inventory exports may have placeholder slots. Never promote one.
  if(slot===0||slot===null){completeAssist=false;continue;}
  check(record(slot),'INVALID_ASSIST_SLOT');
  if(Object.hasOwn(slot,'Type'))check(slot.Type===i,'INVALID_ASSIST_SLOT_TYPE');
  else completeAssist=false;
  if(Object.hasOwn(slot,'Unlocked'))check(typeof slot.Unlocked==='boolean','INVALID_ASSIST_UNLOCKED');
  if(slot.Unlocked!==true)completeAssist=false;
  for(const [key,max] of Object.entries(assistCaps)){
   if(!Object.hasOwn(slot,key)){completeAssist=false;continue;}
   check(nat(slot[key])&&slot[key]<=max,'INVALID_ASSIST_EFFICIENCY');
  }
 }
 const v=raw.Vault;
 check(record(v),'INVALID_VAULT_SHAPE');
 if(Object.hasOwn(v,'UnlockedGroups')){
  const g=v.UnlockedGroups;
  check(Array.isArray(g)&&g.every(nat)&&new Set(g).size===g.length,'INVALID_VAULT_GROUPS');
 }
 if(Object.hasOwn(v,'UpgradesLevel')){
  check(record(v.UpgradesLevel),'INVALID_VAULT_LEVELS');
  for(const [key,level] of Object.entries(v.UpgradesLevel)){
   check(/^(0|[1-9][0-9]*)$/.test(key)&&nat(Number(key))&&nat(level),'INVALID_VAULT_LEVEL');
  }
 }
 return {migration,legacyVault:completeLegacy?'PRESENT_NEUTRAL':'UNKNOWN_INCOMPLETE',
  assistSlots:completeAssist?'PURCHASED_LEVELS_ONLY':'UNKNOWN_INCOMPLETE',
  vault:Object.hasOwn(v,'UnlockedGroups')&&Object.hasOwn(v,'UpgradesLevel')?'SHAPE_ONLY':'UNKNOWN_INCOMPLETE',
  effectiveInputsReady:false};
}
export function projectStatic1330(bytes){
 const raw=JSON.parse(bytes);check(raw.ExportVersion===1&&raw.VersionNumber===1330&&raw.DataVersion===37,'Unsupported static export version');
 for(const key of required)check(key==='Vault'?!!raw[key]&&typeof raw[key]==='object':Array.isArray(raw[key])&&raw[key].length>0,'Missing static '+key);
 check(nat(raw.CurrentGlobalPreset),'Missing active global preset');
 const ref=raw.GlobalPresets[raw.CurrentGlobalPreset];check(typeof ref?.PresetName==='string'&&ref.PresetName.length>0,'Missing active global preset');
 const selected=Object.fromEntries(groups.map((g,i)=>{const v=ref[indices[i]];check(nat(v)&&v<5&&v===raw[active[i]],'Mismatched active '+g+' preset');return [g,v]}));
 const differences=[];
 for(const f of stats){const baseline=raw['Preset'+f], observed=raw[f];check(Array.isArray(baseline)&&baseline.length===100&&baseline.every(nat)&&Array.isArray(observed)&&observed.length===20&&observed.every(nat),'Invalid '+f);
 for(let i=0;i<20;i++)if(baseline[selected.Workshop*20+i]!==observed[i])differences.push({field:f,index:i});}
 check(raw.ModuleEquipped.length===4&&raw.AssistModuleSlots.length===4&&raw.SlotPresetCardInt.length===140&&raw.SlotPresetCardAssignedBool.length===140,'Invalid slots');
 return {kind:'static-input-inventory-v1',build:1330,dataVersion:37,rawSha256:hash(bytes),preset:ref.PresetName,selected,present:[...required,...stats.map(k=>'Preset'+k)],activeVsPresetDifferences:differences,structuralEvidence:structuralEvidence(raw),exactReplayReady:false,nativeForecastReady:false,
 unresolved:['active-vs-saved enhancement precedence or in-run changes','effective Intro Sprint and battle-condition profile','full composed stats and native rules for v1330'],
 excluded:['wave and combat clocks','per-enemy state and RNG','temporary buffs and run activations','accumulated current-run upgrades and perks']};
}
