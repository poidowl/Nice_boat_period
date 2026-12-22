// Trial B. Port of poidowl/TTS-LABO Genesis concepts/genesis/solo02.py
// body() (MIT, copyright 2026 poidowl). Neon owns all timing and voiced PCM.
function genesisB(events, a) {
  const replace = new Set(['k','t','p','s','sh','h','f','ch','ts'])
  if (!events.some(e=>replace.has(e.sym))) return null
  const targets = {a:[875,1610,3050],i:[340,2770,3530],u:[415,1640,3030],
    e:[570,2260,3050],o:[550,1050,2840],N:[285,1270,2450],m:[275,1000,2490],
    n:[290,1950,2750],y:[325,2650,3290],w:[365,990,2420],r:[440,1710,2560]}
  const even = x => x%1===.5 ? Math.floor(x)+Math.floor(x)%2 : Math.round(x)
  const level = x => Math.min(255,Math.max(0,even(210+40*Math.log10(Math.max(x,1e-9)))))
  const bell = (f,c,w) => Math.exp(-.5*((f-c)/w)**2)
  const bands = Array.from({length:36},(_,i)=>400*30**((i+.5)/36)-200)
  // Genesis starts at tick 8, DM02 at tick 6. Trim two leading ticks after decoding.
  const ticks = a.length/480+2
  if (!Number.isInteger(ticks) || ticks>3000) throw Error('FS01 length')
  const code = Buffer.alloc(16+132*ticks)
  code.write('FS01')
  ;[48000,ticks*480,ticks].forEach((x,i)=>code.writeUInt32LE(x,4+i*4))
  const windows = []
  let t=8, tract, phase=0, prev=events[0].f0??280
  for (const [i,e] of events.entries()) {
    const s=e.sym, hops=Math.max(1,Math.round(e.ms/10))
    const next=events.slice(i+1).find(x=>targets[x.sym])
    const goal=[...(targets[s] || targets[next?.sym] || targets.a)]
    if (['b','p','f','v'].includes(s)) goal[1]=1100
    else if (['d','t','z','s','ts'].includes(s)) goal[1]=1900
    else if (s==='g'||s==='k') goal[1]=(goal[1]+2600)/2
    tract ??= goal.slice()
    if (replace.has(s)) windows.push([(t-2)*480,(t-2+hops)*480])
    for (let j=0;j<hops;j++,t++) {
      const offset=16+t*132, u=(j+.5)/hops, start=e.f0??280
      const f0=start+((e.f0End??start)-start)*u
      for(let k=0;k<3;k++) tract[k]+=(goal[k]-tract[k])*[.62,.49,.52][k]
      phase=(phase+.005*(f0+prev))%1
      prev=f0
      if(s==='sil') continue
      let voice=1, jet=()=>0
      if (['s','sh','z','j','ts','ch'].includes(s)) {
        if ((s==='ts'||s==='ch') && j<3) continue
        const c=['s','ts','z'].includes(s)?7100:4300
        jet=f=>(.023*bell(f,c,1350)+.002*bell(f,8600,2100))*Math.sqrt(Math.sin(Math.PI*u))
        voice=(s==='z'||s==='j')?.36:0
      } else if (['k','t','p','g','d','b'].includes(s)) {
        voice=['g','d','b'].includes(s)?(j<hops-2?.17:.5):0
        const rel=j-(hops-3)
        const c=['p','b'].includes(s)?1100:['t','d'].includes(s)?3600:goal[1]
        if(rel>=0) jet=f=>(.028*bell(f,c,730)+.004*bell(f,6500,2600))*Math.exp(-rel)
      } else if (['h','f','v'].includes(s)) {
        jet=f=>.009*(bell(f,tract[1],620)+bell(f,4600,2400))
        voice=s==='v'?.25:0
      } else if(s==='r') voice=j===1?.07:.58
      else if(['n','m','N'].includes(s)) voice=.37
      if(voice) {
        const amps=[]
        for(let h=1;h<=24;h++) {
          const f=even(f0*h*4)/4
          amps.push((.055+bell(f,tract[0],105)+.85*bell(f,tract[1],145)
            +.53*bell(f,tract[2],200)+.14*bell(f,4100,350))/h**.79)
        }
        const gain=.091*voice/Math.hypot(...amps)
        amps.forEach((v,k)=>{
          const p=offset+k*4, amp=level(v*gain)
          if(!amp) return
          code.writeUInt16LE(even(f0*(k+1)*4),p)
          code[p+2]=amp
          code[p+3]=even(256*phase*(k+1))%256
        })
      }
      bands.forEach((f,k)=>code[offset+96+k]=level(jet(f)+.00045*voice*bell(f,3800,1700)))
    }
  }
  if(t+8!==ticks) throw Error('score drift')
  const g=sparklessV2()(code,{restartAfterRest:true}).subarray(960)
  const rms=x=>Math.sqrt(x.reduce((sum,v)=>sum+v*v,0)/x.length)
  const gain=rms(a)/rms(g)
  if(g.length!==a.length || !Number.isFinite(gain) || gain<=0) throw Error('FS01 audio')
  const b=a.slice()
  for(const [lo,hi] of windows) {
    for(let i=lo;i<hi;i++) {
      const w=Math.min(1,Math.min(i-lo,hi-1-i)/144)
      b[i]=a[i]*(1-w)+g[i]*w*gain
      if(!Number.isFinite(b[i])||Math.abs(b[i])>1) throw Error('B peak')
    }
  }
  return b
}
