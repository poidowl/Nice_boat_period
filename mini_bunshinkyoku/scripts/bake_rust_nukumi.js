// Injected into Canvasぬくみ (nukumi_opus.html) by bake_rust_nukumi.py.
// Freezes her motion, splits a frame into layers, and records the eyes/brows and mouth draw calls
// as flattened polygons in output pixels. Nothing here runs on the live machine.
(() => {
  const RN = window.__RN = { phase: 0, mode: 'full', recPhase: 0, blink: 0, brow: 0, shape: null, rec: null, K: 1, X0: 0, Y0: 0 };
  const C2D = CanvasRenderingContext2D.prototype;
  const TAU = Math.PI * 2;
  const isMain = c => window.NK && c === NK.ctx;
  const drawing = c => {            // false = this draw call is muted for the current layer
    if (!isMain(c)) return true;
    const p = RN.phase;
    if (RN.mode === 'full') return true;
    if (RN.mode === 'under') return p === 0 || p === 2;
    if (RN.mode === 'over') return p === 4;
    if (RN.mode === 'parts') return p === 1 || p === 3;
    return true;
  };
  const recording = c => isMain(c) && RN.rec && RN.phase === RN.recPhase;

  // ---- colours
  const scratch = document.createElement('canvas').getContext('2d');
  function rgba(css) {
    scratch.fillStyle = '#000'; scratch.fillStyle = css; const v = scratch.fillStyle;
    if (v[0] === '#') return [parseInt(v.slice(1, 3), 16), parseInt(v.slice(3, 5), 16), parseInt(v.slice(5, 7), 16), 1];
    const m = v.match(/rgba?\(([^)]+)\)/); const a = m[1].split(',').map(Number); return [a[0], a[1], a[2], a.length > 3 ? a[3] : 1];
  }
  const G = CanvasGradient.prototype, addStop = G.addColorStop;
  G.addColorStop = function (o, c) { (this.__stops = this.__stops || []).push([o, rgba(c)]); return addStop.call(this, o, c); };
  const mkLin = C2D.createLinearGradient, mkRad = C2D.createRadialGradient;
  C2D.createLinearGradient = function (...a) { const g = mkLin.apply(this, a); g.__g = ['L', a]; return g; };
  C2D.createRadialGradient = function (...a) { const g = mkRad.apply(this, a); g.__g = ['R', a]; return g; };

  // ---- path geometry in local units (flattened), turned into output pixels at fill/stroke/clip time
  function arcPts(cx, cy, rx, ry, rot, s, e, ccw) {
    let sw;
    if (!ccw) { sw = e - s; sw = sw >= TAU ? TAU : ((sw % TAU) + TAU) % TAU; }
    else { sw = s - e; sw = sw >= TAU ? TAU : ((sw % TAU) + TAU) % TAU; sw = -sw; }
    const n = Math.max(6, Math.ceil(Math.abs(sw) / TAU * 40)), cr = Math.cos(rot), sr = Math.sin(rot), out = [];
    for (let i = 0; i <= n; i++) { const t = s + sw * i / n, x = rx * Math.cos(t), y = ry * Math.sin(t); out.push([cx + x * cr - y * sr, cy + x * sr + y * cr]); }
    return out;
  }
  class PathRec {
    constructor() { this.subs = []; this.cur = null; }
    start(x, y) { this.cur = { pts: [[x, y]], closed: false }; this.subs.push(this.cur); }
    last() { return this.cur && this.cur.pts[this.cur.pts.length - 1]; }
    ensure(x, y) { if (!this.cur) this.start(x, y); }
    moveTo(x, y) { this.start(x, y); }
    lineTo(x, y) { if (!this.cur) { this.start(x, y); return; } this.cur.pts.push([x, y]); }
    quadraticCurveTo(cx, cy, x, y) { this.ensure(cx, cy); const [x0, y0] = this.last(); for (let i = 1; i <= 10; i++) { const t = i / 10, a = (1 - t) * (1 - t), b = 2 * t * (1 - t), d = t * t; this.cur.pts.push([a * x0 + b * cx + d * x, a * y0 + b * cy + d * y]); } }
    bezierCurveTo(c1x, c1y, c2x, c2y, x, y) { this.ensure(c1x, c1y); const [x0, y0] = this.last(); for (let i = 1; i <= 12; i++) { const t = i / 12, u = 1 - t; this.cur.pts.push([u * u * u * x0 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x, u * u * u * y0 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y]); } }
    ellipse(cx, cy, rx, ry, rot, s, e, ccw) { const p = arcPts(cx, cy, rx, ry, rot, s, e, !!ccw); if (!this.cur) this.start(p[0][0], p[0][1]); else this.cur.pts.push(p[0]); for (let i = 1; i < p.length; i++) this.cur.pts.push(p[i]); }
    arc(cx, cy, r, s, e, ccw) { this.ellipse(cx, cy, r, r, 0, s, e, ccw); }
    rect(x, y, w, h) { this.start(x, y); this.cur.pts.push([x + w, y], [x + w, y + h], [x, y + h]); this.cur.closed = true; this.cur = null; }
    roundRect(x, y, w, h, r) { r = Array.isArray(r) ? r[0] : (r || 0); r = Math.min(r, Math.abs(w) / 2, Math.abs(h) / 2);
      this.start(x + r, y); this.lineTo(x + w - r, y); this.arc(x + w - r, y + r, r, -Math.PI / 2, 0); this.lineTo(x + w, y + h - r); this.arc(x + w - r, y + h - r, r, 0, Math.PI / 2);
      this.lineTo(x + r, y + h); this.arc(x + r, y + h - r, r, Math.PI / 2, Math.PI); this.lineTo(x, y + r); this.arc(x + r, y + r, r, Math.PI, Math.PI * 1.5); this.cur.closed = true; this.cur = null; }
    closePath() { if (this.cur) { this.cur.closed = true; const f = this.cur.pts[0]; this.cur = { pts: [[f[0], f[1]]], closed: false }; this.subs.push(this.cur); } }
    copy() { const p = new PathRec(); p.subs = this.subs.map(s => ({ pts: s.pts.slice(), closed: s.closed })); return p; }
  }
  // ctx path: points go through the transform current at the time they are added (canvas rule).
  // Curves are flattened in local units, then mapped to output pixels.
  const OPS = ['moveTo', 'lineTo', 'quadraticCurveTo', 'bezierCurveTo', 'ellipse', 'arc', 'rect', 'roundRect', 'closePath'];
  const fresh = op => op === 'moveTo' || op === 'rect' || op === 'roundRect';
  function devPath(rec, m) { const p = rec.copy(); for (const s of p.subs) s.pts = s.pts.map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]); return p; }
  const beginPath = C2D.beginPath;
  C2D.beginPath = function () { this.__p = new PathRec(); return beginPath.call(this); };
  for (const op of OPS) {
    const orig = C2D[op];
    C2D[op] = function (...a) {
      if (isMain(this) && RN.rec) {
        const P = this.__p || (this.__p = new PathRec());
        if (op === 'closePath') P.closePath();
        else {
          const m = this.getTransform(), inv = m.inverse(), pen = P.last(), tmp = new PathRec();
          if (pen && !fresh(op)) tmp.start(inv.a * pen[0] + inv.c * pen[1] + inv.e, inv.b * pen[0] + inv.d * pen[1] + inv.f);
          tmp[op](...a);
          devPath(tmp, m).subs.forEach((s, i) => {
            if (i === 0 && pen && !fresh(op)) { for (let k = 1; k < s.pts.length; k++) P.cur.pts.push(s.pts[k]); if (s.closed) P.cur.closed = true; }
            else { P.subs.push(s); P.cur = s; }
          });
          if (fresh(op) && op !== 'moveTo') P.cur = null;
        }
      }
      return orig.apply(this, a);
    };
  }
  const P2 = Path2D.prototype;
  for (const op of OPS) { const orig = P2[op]; P2[op] = function (...a) { if (!this.__r) this.__r = new PathRec(); this.__r[op](...a); return orig.apply(this, a); }; }

  // ---- emit
  const f1 = v => (Math.round(v * 100) / 100).toString();
  function polys(path) { return path.subs.filter(s => s.pts.length >= 2).map(s => s.pts); }
  function strokePolys(path, hw, cap) {
    const out = [];
    for (const s of path.subs) {
      let p = s.pts.filter((q, i, A) => i === 0 || Math.hypot(q[0] - A[i - 1][0], q[1] - A[i - 1][1]) > 1e-3);
      if (s.closed && p.length > 2 && Math.hypot(p[0][0] - p[p.length - 1][0], p[0][1] - p[p.length - 1][1]) < 1e-3) p.pop();
      if (p.length < 2) continue;   // canvas prunes zero-length subpaths before stroking
      const n = p.length, L = [], R = [];
      for (let i = 0; i < n; i++) {
        const a = s.closed ? p[(i - 1 + n) % n] : p[Math.max(0, i - 1)], b = s.closed ? p[(i + 1) % n] : p[Math.min(n - 1, i + 1)];
        let dx = b[0] - a[0], dy = b[1] - a[1]; const l = Math.hypot(dx, dy) || 1; dx /= l; dy /= l;
        // miter length so the band keeps its width through the bend, capped
        let k = 1;
        if (s.closed || (i > 0 && i < n - 1)) { const pa = p[(i - 1 + n) % n], pb = p[(i + 1) % n]; let ux = p[i][0] - pa[0], uy = p[i][1] - pa[1]; const ul = Math.hypot(ux, uy) || 1; ux /= ul; uy /= ul; const c = Math.max(.5, ux * dx + uy * dy); k = 1 / c; }
        const nx = -dy * hw * k, ny = dx * hw * k;
        L.push([p[i][0] + nx, p[i][1] + ny]); R.push([p[i][0] - nx, p[i][1] - ny]);
      }
      if (s.closed) { out.push(L); out.push(R.reverse()); continue; }
      const poly = L.slice();
      if (cap === 'round') { const e = p[n - 1], q = p[n - 2], ang = Math.atan2(e[1] - q[1], e[0] - q[0]); poly.push(...arcPts(e[0], e[1], hw, hw, 0, ang + Math.PI / 2, ang - Math.PI / 2, true).slice(1, -1)); }
      poly.push(...R.slice().reverse());
      if (cap === 'round') { const e = p[0], q = p[1], ang = Math.atan2(e[1] - q[1], e[0] - q[0]); poly.push(...arcPts(e[0], e[1], hw, hw, 0, ang + Math.PI / 2, ang - Math.PI / 2, true).slice(1, -1)); }
      out.push(poly);
    }
    return out;
  }
  function paint(ctx, style) {
    const ga = ctx.globalAlpha, m = ctx.getTransform();
    if (typeof style === 'string') { const c = rgba(style); return 'C ' + c.slice(0, 3).join(' ') + ' ' + f1(c[3] * ga); }
    const stops = (style.__stops || []).map(([o, c]) => [f1(o), c[0], c[1], c[2], f1(c[3] * ga)].join(' ')).join(' ');
    const [t, a] = style.__g || ['C', []];
    const X = (x, y) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f], sc = Math.sqrt(Math.abs(m.a * m.d - m.b * m.c));
    if (t === 'L') { const p0 = X(a[0], a[1]), p1 = X(a[2], a[3]); return 'L ' + [p0[0], p0[1], p1[0], p1[1]].map(f1).join(' ') + ' ' + (style.__stops || []).length + ' ' + stops; }
    const p0 = X(a[0], a[1]), p1 = X(a[3], a[4]);
    return 'R ' + [p0[0], p0[1], a[2] * sc, p1[0], p1[1], a[5] * sc].map(f1).join(' ') + ' ' + (style.__stops || []).length + ' ' + stops;
  }
  function emit(kind, ctx, rule, plist, style) {
    if (!plist.length) return;
    RN.rec.push((kind === 'clip' ? 'K ' : 'F ') + (rule === 'evenodd' ? 'E' : 'N') + (kind === 'clip' ? '' : ' ' + paint(ctx, style)));
    for (const p of plist) RN.rec.push('P ' + p.length + ' ' + p.map(q => f1(q[0]) + ' ' + f1(q[1])).join(' '));
    RN.rec.push('Z');
  }
  function pathOf(ctx, a) { if (a[0] instanceof Path2D) return [devPath(a[0].__r || new PathRec(), ctx.getTransform()), a[1]]; return [ctx.__p || new PathRec(), a[0]]; }
  const W = { fill: C2D.fill, stroke: C2D.stroke, clip: C2D.clip, fillRect: C2D.fillRect, strokeRect: C2D.strokeRect, fillText: C2D.fillText, strokeText: C2D.strokeText, drawImage: C2D.drawImage, save: C2D.save, restore: C2D.restore };
  C2D.fill = function (...a) { if (recording(this)) { const [p, rule] = pathOf(this, a); emit('fill', this, rule, polys(p), this.fillStyle); } if (drawing(this)) return W.fill.apply(this, a); };
  C2D.stroke = function (...a) {
    if (recording(this)) { const [p] = pathOf(this, a); const m = this.getTransform(), sc = Math.sqrt(Math.abs(m.a * m.d - m.b * m.c)); emit('fill', this, 'nonzero', strokePolys(p, Math.max(.35, this.lineWidth * sc / 2), this.lineCap), this.strokeStyle); }
    if (drawing(this)) return W.stroke.apply(this, a);
  };
  C2D.clip = function (...a) { if (recording(this)) { const [p, rule] = pathOf(this, a); emit('clip', this, rule, polys(p)); } return W.clip.apply(this, a); };
  C2D.fillRect = function (x, y, w, h) { if (recording(this)) { const r = new PathRec(); r.rect(x, y, w, h); emit('fill', this, 'nonzero', polys(devPath(r, this.getTransform())), this.fillStyle); } if (drawing(this)) return W.fillRect.call(this, x, y, w, h); };
  for (const k of ['strokeRect', 'fillText', 'strokeText', 'drawImage']) C2D[k] = function (...a) { if (recording(this)) RN.unsupported = (RN.unsupported || 0) + 1; if (drawing(this)) return W[k].apply(this, a); };
  C2D.save = function () { if (recording(this)) RN.rec.push('V'); return W.save.call(this); };
  C2D.restore = function () { if (recording(this)) RN.rec.push('R'); return W.restore.call(this); };

  // ---- hooks into the page once its globals exist
  RN.install = function () {
    const _eyes = window.eyes, _mouth = window.mouth, _face = window.face;
    window.eyes = function (ctx, s, g) { const ph = RN.phase; RN.phase = 1; try { return _eyes(ctx, Object.assign({}, s, { blink: RN.blink, brow: RN.brow, look: { x: 0, y: 0 } }), g); } finally { RN.phase = ph === 0 ? 2 : ph; } };
    window.mouth = function (ctx, mx, my) { RN.phase = 3; try { return _mouth(ctx, mx, my); } finally { RN.phase = 4; } };
    window.face = function (ctx, s) { if (RN.shape) Object.assign(M, { w: 36, h: 0, teeth: 0, round: 0, spread: 0, tongue: 0, press: 0, tuck: 0, tip: 0 }, RN.shape); return _face(ctx, s); };
    NK.fit = function (ctx) { const s = NK.state; s.breath = 0; s.tilt = 0; s.look = { x: 0, y: 0 }; RN.phase = 0; ctx.scale(RN.K, RN.K); ctx.translate(-RN.X0, -RN.Y0); return RN.K; };
  };
})();
