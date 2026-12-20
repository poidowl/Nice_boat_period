'use strict'
// Same FS01 operation in the on-air bridge and the offline workers.
// Magnitude byte 0 is absence. One code step = 0.5 dB.
module.exports = function band(code, recipe) {
  if (!Array.isArray(recipe) || recipe.length !== 3) throw Error('bad band')
  const [low,high,step] = recipe
  if (!recipe.every(Number.isInteger) || low < 100 || high > 16000 ||
      low >= high || Math.abs(step) !== 1) throw Error('bad band')
  if (code.toString('ascii',0,4) !== 'FS01' || code.readUInt32LE(4) !== 48000 ||
      code.length !== 16+132*code.readUInt32LE(12)) throw Error('bad FS01')
  const out=Buffer.from(code)
  for (let start=16;start<code.length;start+=132) {
    let tone=0, noise=0
    for (let p=start+2;p<start+96;p+=4) if(code[p]) tone+=10**((code[p]-210)/20)
    for (let p=start+96;p<start+132;p++) if(code[p]) noise+=10**((code[p]-210)/20)
    if (tone<=noise || tone+noise<=1e-6) continue
    for (let p=start;p<start+96;p+=4) {
      const hz=code.readUInt16LE(p)/4
      if(code[p+2] && hz>=low && hz<high)
        out[p+2]=Math.max(1, Math.min(255, code[p+2]+step))
    }
  }
  return out
}
if(require.main===module) {
  const fs=require('node:fs')
  process.stdout.write(module.exports(fs.readFileSync(0),JSON.parse(process.argv[2])))
}
