'use strict'
const fs=require('node:fs'),path=require('node:path')
const dir=path.join(require('node:os').homedir(),'.local/share/nukumi-genesis/current'),pilot=dir+'/pilot'
const timer=setTimeout(()=>process.exit(1),5000)
if(['bank','clauses'].includes(process.argv[1])){
 async function streamBank(){
 for(const [[c,v],[l,r,h,s,e],i,a,b,hex] of JSON.parse(fs.readFileSync(dir+(process.argv[1]==='bank'?'/units.json':'/clauses.json'),'utf8'))){
  if(!(b>a&&a>=0&&hex.length===264*(b-a)&&/^[0-9a-f]+$/.test(hex)))throw Error('invalid span')
  if(!process.stdout.write([i,(c||'_')+'/'+v,a,b,l,r,h,+s,+e].join(' ')+'|'+hex+'\n')) await require('node:events').once(process.stdout,'drain')
 }
 }
 streamBank().then(()=>clearTimeout(timer)).catch(()=>process.exit(1))
}else{
const crypto=require('node:crypto')
for(const [name,sha] of Object.entries({
 'dsp.cjs':'025cbab4b919c8991e7616de8499a76066028a2e700b20080afc1d66e66ab360',
 'speak.cjs':'536f74ea36dd804c2b021d1241bb5708c0954285400458cb874eff9ca2abccf0'
})) {
 if(crypto.createHash('sha256').update(fs.readFileSync(pilot+'/'+name)).digest('hex')!==sha)throw Error('pilot mismatch '+name)
}
const decode=sparklessV2()
const raw=fs.readFileSync(pilot+'/speak.cjs','utf8').split("const fs=require('fs');")[0]
const sing=new Function('require',raw+'\nreturn sing;')(require('node:module').createRequire(pilot+'/speak.cjs'))
const even=x=>x%1===.5?Math.floor(x)+(Math.floor(x)%2):Math.round(x)
function score(line){
 let t=9,spans=[],marks=[],base=[]
 for(let j=0;j<line.length;j++){
  let [r,c,v,dc,dv,h,i,n,,q]=line[j],a=even(t*256/240)
  dc=even(dc*93.75); dv=even(dv*93.75); const onset=c?even((t+dc)*256/240)-a:0; t+=dc+dv
  base.push([r,c,v,dc*256/240,dv*256/240,h])
  if(q&&i===n-1&&h&&'aiueo'.includes(v))base.push([r,null,v,0,14*256/240,Math.min(h+.3,6.5)])
  if(v==='pau')continue
  const b=even(t*256/240),next=line[j+1]
  marks.push(a,b)
  spans.push([(c||'_')+'/'+v,a,b,j?line[j-1][2]:'pau',next?(next[1]||next[2]):'pau',h,+(i===0),+(i===n-1),onset].join(' '))
 }
 return {marks,body:Buffer.concat([Buffer.from(spans.join('\n')+'\0'),Buffer.from(sing(base).koe)])}
}
// Match NumPy float32 eight-accumulator reductions, in one contiguous slice.
function sum32(x){
 const f=Math.fround
 function block(i,n){
  if(n<8){let s=0;for(let j=0;j<n;j++)s=f(s+x[i+j]);return s}
  if(n>128){const l=Math.floor(n/16)*8;return f(block(i,l)+block(i+l,n-l))}
  let b=new Float32Array(8),j=0
  for(;j+8<=n;j+=8)for(let k=0;k<8;k++)b[k]+=x[i+j+k]
  const four=k=>f(f(b[k]+b[k+1])+f(b[k+2]+b[k+3]))
  let s=f(four(0)+four(4))
  for(;j<n;j++)s=f(s+x[i+j])
  return s
 }
 return block(0,x.length)
}
function pcm(koe){
 const x=stationVoice(koe,decode,path.join(dir,'..','engines')),y=Buffer.alloc(x.length*2)
 let peak=0,m=0,s=0
 for(const v of x){peak=Math.max(peak,Math.abs(v));}
 m=Math.fround(sum32(x)/x.length)
 s=sum32(x.map(v=>Math.fround(v-m)**2))
 if(!(s>0&&Number.isFinite(s)))throw Error('invalid PCM')
 const f=Math.fround,g=f(Math.min(f(.78)/peak,f(.06)/f(Math.sqrt(f(s/x.length)))))
 for(let i=0;i<x.length;i++){let v=f(f(x[i]*g)*32767);y.writeInt16LE(Math.sign(v)*even(Math.abs(v)),2*i)}
 return y
}
async function query(text){
 const speaker=Number(process.env.NUKUMI_STYLE || 69)
 if(!Number.isSafeInteger(speaker)||speaker<0)throw Error('set NUKUMI_STYLE')
 if(!text.trim()||text.length>2048)throw Error('text length')
 const u=new URL('http://127.0.0.1:50021/audio_query')
 u.search=new URLSearchParams({speaker,text})
 const res=await fetch(u,{method:'POST',redirect:'error',signal:AbortSignal.timeout(3500)})
 if(!res.ok)throw Error('query '+res.status)
 return rows(await res.json())
}
function rows(q){
 const out=[]
 for(const a of q.accent_phrases){
 a.moras.forEach((m,i)=>out.push([m.text,m.consonant??null,m.vowel,m.consonant_length||0,m.vowel_length,m.pitch,i,a.moras.length,a.accent,a.is_interrogative]))
 if(a.pause_mora)out.push(['、',null,'pau',0,a.pause_mora.vowel_length,0,0,0,0,false])
 }
 return out
}
async function speak(){
 const text=process.argv[2].replace(/[…・　 ]+/gu,"、").replace(/^[、。！？,.!?]+/u,"")
 const {marks,body}=score(await query(text))
 const len=Buffer.alloc(4);len.writeUInt32LE(body.length)
 process.stdout.write(len);process.stdout.write(body)
 const parts=[]
 for await(const chunk of process.stdin)parts.push(chunk)
 const audio=pcm(Buffer.concat(parts))
 if(!marks.length||marks.at(-1)>=audio.length/960)throw Error('alignment')
 const head=Buffer.alloc(4+marks.length*4)
 ;[marks.length,...marks].forEach((v,i)=>head.writeUInt32LE(v,i*4))
 process.stdout.write(head);process.stdout.write(audio)
 clearTimeout(timer)
}
speak().catch(()=>process.exit(1))
}

 // Pin one release for the whole utterance. Never send text or bank paths to the CLI.
function stationVoice(koe,decode,root){
 const fs=require('node:fs'),path=require('node:path')
 const fallback=()=>decode(koe,{restartAfterRest:true})
 const pointer=path.join(root,'Genesis.json')
 if(!fs.existsSync(pointer)||fs.existsSync(path.join(root,'off')))return fallback()
 function record(info){
  try{
   const tmp=path.join(root,'.render-'+process.pid)
   fs.writeFileSync(tmp,JSON.stringify({...info,time:Date.now()}))
   fs.renameSync(tmp,path.join(root,'last-render.json'))
  }catch{} // diagnostics must never interrupt speech
 }
 let id
 try{
  const {active}=JSON.parse(fs.readFileSync(pointer,'utf8'))
  id=active.id
  if(typeof id!=='string'||!/^[0-9a-f]{64}$/.test(id))throw Error('bad release')
  const folder=path.join(root,'Genesis',id),bytes=koe.readUInt32LE(8)*4
  if(!bytes||bytes>128*1024*1024)throw Error('bad length')
  // Keep at most one short score for the next background tick. No text or bank.
  const lab=path.join(root,'lab')
  let input=koe, trial='base', experiment=null
  if(fs.existsSync(lab) && !fs.existsSync(path.join(lab,'off')) && !fs.existsSync(path.join(root,'hold'))){
   try{
    const request=path.join(lab,'request')
    if(bytes>=48000 && bytes<=48000*4*12 && fs.existsSync(request)){
     const temp=path.join(lab,'.score-'+process.pid)
     try{
      fs.writeFileSync(temp,koe,{mode:0o600})
      fs.renameSync(request,temp+'.claim')
      fs.renameSync(temp,path.join(lab,'sample.koe'))
     }finally{
      for(const f of [temp,temp+'.claim'])try{fs.unlinkSync(f)}catch{}
     }
    }
   }catch{} // sampling is expendable
   try{
    const selected=JSON.parse(fs.readFileSync(path.join(lab,'air.json'),'utf8'))
    if(selected.release===id && selected.until>Date.now() && selected.recipe){
     input=require(path.resolve(folder,'band.cjs'))(koe,selected.recipe)
     trial=selected.name
     experiment=selected.run
    }
   }catch{} // missing, stale or malformed plan: use the current voice
  }
  const args=['render.cjs']
  if(active.model)args.push('model.json')
  const result=require('node:child_process').spawnSync(process.execPath,args,{
   cwd:folder,input,timeout:1500,killSignal:'SIGKILL',maxBuffer:bytes+65536,
   stdio:['pipe','pipe','ignore']
  })
  const out=result.stdout
  if(result.error||result.status!==0||out.length!==bytes)throw Error('renderer failed')
  const x=new Float32Array(out.buffer.slice(out.byteOffset,out.byteOffset+bytes))
  let lo=Infinity,hi=-Infinity
  for(const v of x){lo=Math.min(lo,v);hi=Math.max(hi,v)}
  if(!(hi-lo>1e-6&&lo>-100&&hi<100))throw Error('invalid PCM')
  record({id,commit:active.commit,model:active.model,renderer:'Genesis',trial,experiment,changed:!input.equals(koe)})
  return x
 }catch(err){
  record({id,renderer:'embedded',error:err.message})
  return fallback()
 }
}
