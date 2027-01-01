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
