import {createHash} from 'node:crypto';

// Main..ctor +0x1668 is a Single[28], not an unrelated ELF integer table.
const RAW_HEX='0000204100003041000048410000684100008841000094410000a0410000b0410000c0410000d0410000e0410000f041000000420000084200001042000014420000184200001c4200002042000028420000304200003442000040420000444200004842000050420000584200006042';
export const nativeSpawnChanceSource1330=Object.freeze({
  elfSha256:'d1f590da334a1785e11c185ef22bc847169571a2b4a40c47e2b805b469eacc5a',
  metadataSha256:'f5380fc045bf02bce4c730f7c718da21557c050e8eb93bd1dcea45645fc5c3e0',
  blobSha256:'56f4193cb81b876a7c7360e751147b818f2a980e9e15e5923cefcdd2c16ae158',
  metadataBlobOffset:0x5f8700,fieldToken:0x04003dc2,ctorUsageSlot:0x4707a60,
  ctorFieldOffset:0x1668,newWaveChanceFieldOffset:0x1a8,
  scope:'base integer-roll thresholds only; no geometry, allocation, clock or replay admission',
});
export function decodeNativeSpawnChance1330(raw){
  if(!Buffer.isBuffer(raw)||raw.length!==112||
       createHash('sha256').update(raw).digest('hex')!==nativeSpawnChanceSource1330.blobSha256)
    throw Error('Unverified build1330 native enemySpawnChances blob');
  return Object.freeze(Array.from({length:28},(_,i)=>raw.readFloatLE(4*i)));
}
const source=decodeNativeSpawnChance1330(Buffer.from(RAW_HEX,'hex'));
export function nativeSpawnChance1330(index){
  if(!Number.isInteger(index)||index<0||index>=source.length)
    throw Error('Invalid build1330 spawn-chance source index');
  return source[index];
}

// Logical bands for the already-proven 2x Wave Accelerator ordinary scope.
// Keep the compiler's 1800..4900 coverage; the constructor decoder alone
// does not enable any early geometry, timing, fleet or scheduler behavior.
export function nativeOrdinarySpawnBands1330(){
  return [[1800,1999,21,44,20,19,17],[2000,2249,22,41,21,20,18],[2250,2499,23,40,21,20,19],
    [2500,2749,24,39,22,20,19],[2750,2999,25,37,23,21,19],[3000,3249,26,35,24,21,20],
    [3250,4900,27,33,24,22,21]].map(([first,last,sourceIndex,...rawBasicFastTankRanged])=>({
      first,last,sourceIndex,strictBaseChancePercent:nativeSpawnChance1330(sourceIndex),rawBasicFastTankRanged,
    }));
}
