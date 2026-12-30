const assert = require('node:assert/strict')
const decode = require('./sparkless_v2.cjs')
function frames(hz,band=28,q=155){
  const buf=Buffer.alloc(16+132*8)
  buf.write('FS01')
  ;[48000,3840,8].forEach((v,i)=>buf.writeUInt32LE(v,4+4*i))
  for(let i=16;i<buf.length;i+=132){
    buf.writeUInt16LE(hz*4,i)
    buf[i+2]=hz?170:0
    buf[i+96+band]=q
  }
  return buf
}
for(const hz of [70,380,380.25,460,650]){
  const x=frames(hz), pcm=decode(x)
  assert.equal(pcm.length,3840)
  assert.ok(pcm.every(Number.isFinite))
  assert.notDeepEqual(pcm,decode(x,{glottalDepth:0}))
  assert.deepEqual(pcm,decode(x))
}
assert.notDeepEqual(decode(frames(0)),decode(frames(0),{plosiveGuard:false}))
assert.notDeepEqual(decode(frames(210)),decode(frames(210),{fricativeGuard:false}))
assert.deepEqual(decode(frames(210,20)),decode(frames(210,20),{fricativeGuard:false}))
const a=frames(300), b=frames(210)
for(const x of [a,b]) x.fill(0,16+132*2,16+132*4)
b.set(a.subarray(16+132*4),16+132*4)
assert.deepEqual(decode(a).slice(4*480),decode(b).slice(4*480))

// Same decoder, two score policies. A coherent 210 Hz tone advances 0.1 cycle per hop.
const tone = frames(210, 20, 0)
for (let i=0;i<8;i++) tone[16+132*i+3]=Math.round(25.6*i)
const seats = decode(tone,{connectHarmonics:false})
assert.deepEqual(seats,decode(tone))
assert.notDeepEqual(seats,decode(tone,{connectHarmonics:true}))
