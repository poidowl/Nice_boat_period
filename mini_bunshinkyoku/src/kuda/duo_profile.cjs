// Optional, local-only FS01 articulation for the two manzai seats.
// The operator selects one immutable JSON file for both seats, never executable code.
// Read once per utterance so a warm worker also sees a switch back to the built-in voice.
function readDuoProfile() {
  try {
    const fs = require("node:fs");
    const path = require("node:path");
    const dir = path.join(process.env.HOME, ".local/share/nukumi-genesis/duo-pairs");
    const uid = process.getuid();
    const privateEntry = st => st.uid === uid && (st.mode & 0o077) === 0;
    const parent = fs.lstatSync(dir);
    if (!parent.isDirectory() || !privateEntry(parent)) return null;
    function read(name, maxSize) {
      const fd = fs.openSync(path.join(dir, name),
        fs.constants.O_RDONLY | fs.constants.O_NOFOLLOW | fs.constants.O_NONBLOCK);
      try {
        const st = fs.fstatSync(fd);
        if (!st.isFile() || !privateEntry(st) || st.size < 1 || st.size > maxSize) {
          throw new Error("invalid local profile");
        }
        return fs.readFileSync(fd);
      } finally {
        fs.closeSync(fd);
      }
    }
    const key = read("selected", 65).toString("utf8").trim();
    if (!/^[0-9a-f]{64}$/.test(key)) return null;
    const bytes = read(key + ".json", 4096);
    if (require("node:crypto").createHash("sha256").update(bytes).digest("hex") !== key) return null;
    const { schema, profiles } = JSON.parse(bytes.toString("utf8"));
    if (schema !== 1) return null;
    // Rows are strong vowels, weak vowels and fricatives, in dB.
    const validRow = row => Array.isArray(row) && row.length === 10 &&
      row.every(v => Number.isFinite(v) && Math.abs(v) <= 10);
    for (const seat of ["Mac", "PC"]) {
      const rows = profiles[seat];
      if (!Array.isArray(rows) || rows.length !== 3 || !rows.every(validRow)) return null;
    }
    return profiles;
  } catch {
    return null;
  }
}

function shapeDuoOnsets(applied, shapedFrames, seat, voiceLaws, clamp) {
  const profiles = readDuoProfile();
  if (!profiles) return;
  const centers = [215, 500, 825, 1225, 1700, 2275, 3000, 3950, 5300, 7050];
  const gain = profiles[seat].map(knots => Array.from({ length: 129 }, (_, k) => {
    const f = 93.75 * k;
    let j = 1;
    while (j < centers.length - 1 && centers[j] < f) ++j;
    const w = clamp((f - centers[j - 1]) / (centers[j] - centers[j - 1]), 0, 1);
    return (knots[j - 1] * (1 - w) + knots[j] * w) * clamp((10000 - f) / 3000, 0, 1);
  }));
  // Shape existing frames only. Preserve the mora clock, gaps and seed.
  const bell = (f, c, w) => Math.exp(-0.5 * ((f - c) / w) ** 2);
  const vowel = /^[aiueo]$/;
  const loci = { k: 1900, ky: 2450, p: 920, py: 2150, t: 1760, b: 900, by: 2150, d: 1740, g: 1770, gy: 2380, m: 960, n: 1650, r:1650, ry:2300 };
  const depths = {k:9,ky:10,t:8,p:11,py:10};
  const unvoiced = /^(k|ky|p|py|t)$/;
  const voicedStop = /^(b|by|d|g|gy)$/;
  for (let ei=0;ei<applied.events.length;ei++) {
    const e=applied.events[ei], s=e.symbol, prev=applied.events[ei-1], next=applied.events[ei+1];
    if (e.group<0 || s==="cl") continue;
    // Leave the leading release after an internal comma gap at the
    // station setting. Advancing it can erase a 105 ms backchannel slot.
    if (ei > 1 && prev.group < 0 && unvoiced.test(s)) continue;
    const len=e.hi-e.lo;
    const hasVowel=next?.group===e.group && vowel.test(next.symbol);
    const dest=hasVowel && shapedFrames[Math.min(next.hi-1,next.lo+2)]?.row;
    for (let t=e.lo;t<e.hi;t++) {
      const frame=shapedFrames[t];
      if (!frame) continue;
      const row=frame.row, l=t-e.lo, r=e.hi-t-1;
      if (unvoiced.test(s) && dest && r<Math.min(3,len-1)) {
        // Open the stop into 1–3 frames of vowel-colored aspiration.
        const burst=r===Math.min(2,len-2);
        const mix=burst ? 0.25 : r ? 0.58 : 0.80;
        const last = applied.frames[e.hi - 1]?.row;
        if (!last) continue;
        const cf=s==='t'?4400:s==='p'?1150:s==='k'&&next.symbol==='i'?2800:loci[s];
        for (let k=0;k<129;k++) {
          const f=93.75*k;
          row[k]=(1-mix)*last[k]+mix*dest[k]+(burst?11:6)*bell(f,cf,cf>3000?1350:600) - 12*bell(f,0,560);
        }
        for (let k=129;k<=133;k++) row[k]=1;
        row[140]=clamp(dest[140]-depths[s],-30,-25)+(burst?6:r?0:-4);
      } else if (voicedStop.test(s) && dest) {
        if (r>1) row[140]+=6;
        else {
          for (let k=0;k<129;k++) row[k]+= (r?15:5)*bell(93.75*k,s==="d"?3200:loci[s],670) - (r?12:2)*bell(93.75*k,0,460);
          row[140]=r?-23:-25;
          row[129]=r?0.93:0.22;
          row[130]=0.93;
        }
      } else if (vowel.test(s)) {
        // Restore the glide without inserting an extra mora.
        const palatal=prev?.group===e.group && /^(ky|gy|ny|ry|hy|py|by|my)$/.test(prev.symbol) && s!=="i";
        if (palatal && l<3) {
          const glide = voiceLaws.A.targets.y || voiceLaws.A.targets.i;
          if (glide) {
            const weight = [0.85,0.58,0.26][l];
            for(let k=0;k<129;k++) row[k]+=weight*(glide[3][k]-row[k]);
          }
        }
        const start=prev?.group===e.group&&loci[prev.symbol] && l<3 ? (3-l)/3 : 0;
        const weak=clamp((-20-row[140])/11,0,1);
        const tilt=(s==="i"||s==="u")?0.8:0;
        for (let k=1;k<129;k++) {
          const f=k*93.75;
          row[k]+=0.38*((1-weak)*gain[0][k]+weak*gain[1][k]);
          if (start) row[k]+=start*6*bell(f,loci[prev.symbol],400);
        }
        row[140]+=tilt;
        row[129]=Math.max(row[129],0.05);
        row[130]=Math.max(row[130],0.33);
      } else if (/^(ch|ts)$/.test(s) && len>=4) {
        if (l<len*0.31) row[140]-=23;
        else if (l===Math.ceil(len*0.31)) row[140]+=7;
        for(let k=1;k<129;k++) row[k]+=7*bell(93.75*k,s==='ch'?3400:5500,1000);
      } else if (/^(s|sh|h|hy|f)$/.test(s)) {
        for(let k=1;k<129;k++) row[k]+=0.30*gain[2][k];
      } else if (/^(r|ry)$/.test(s)) {
        row[140]+=r ? 5 : 2;
      }
    }
  }
}
