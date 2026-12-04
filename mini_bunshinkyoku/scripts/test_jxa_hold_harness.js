// render_sub_pgm.py の JXA_HOLD を、Mac の AppKit の代わりに偽物を差して node で走らせ、描いた内容を JSON で出す。
// 実際の Mac では動かしていない。折り返し・位置・ステップ数・ファイル名・引数の読み方を確かめるためだけのもの。
//   node test_jxa_hold_harness.js <script.js> <speaker> <state> <markedText> <outDir> <counts>
const fs = require('fs');
const vm = require('vm');
const [script, speaker, state, marked, outDir, counts] = process.argv.slice(2);
const events = [];      // 1ステップ=1要素: {file, draws:[{text,x,y,size,color}]}
let cur = null;
function widthOfText(s, size) {
  let w = 0;
  for (const ch of Array.from(s)) w += ch.charCodeAt(0) < 0x80 ? size * 0.55 : size;  // 全角は字の大きさ、半角は約半分
  return w;
}
const colorOf = (r, g, b) => ({r, g, b});
const $ = Object.assign((o) => o, {
  NSProcessInfo: {processInfo: {arguments: {objectAtIndex: (i) => ['osascript', '-l', 'JavaScript', '-e', 'x', speaker, state, marked, outDir, counts][i]}}},
  NSString: {stringWithString: (s) => ({
    sizeWithAttributes: (a) => ({width: widthOfText(s, a.NSFont.size)}),
    drawAtPointWithAttributes: (pt, a) => cur.draws.push({text: s, x: pt.x, y: pt.y, size: a.NSFont.size, color: a.NSColor}),
  })},
  NSFont: {boldSystemFontOfSize: (z) => ({size: z}), systemFontOfSize: (z) => ({size: z})},
  NSColor: {colorWithCalibratedRedGreenBlueAlpha: colorOf, blackColor: {setFill: 1}},
  NSBezierPath: {fillRect: () => {}},
  NSMakeRect: (x, y, w, h) => ({x, y, w, h}),
  NSMakePoint: (x, y) => ({x, y}),
  NSCalibratedRGBColorSpace: 1,
  NSBitmapImageFileTypePNG: 4,
  NSDictionary: {dictionary: {}},
  NSBitmapImageRep: {alloc: {initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel: (...a) => {
    cur = {file: null, draws: [], size: [a[1], a[2]]};
    events.push(cur);
    const mine = cur;
    return {representationUsingTypeProperties: () => ({writeToFileAtomically: (path) => { mine.file = path; }})};
  }}},
  NSGraphicsContext: {saveGraphicsState: 1, restoreGraphicsState: 1, setCurrentContext: () => {}, graphicsContextWithBitmapImageRep: () => ({})},
});
const ObjC = {import: () => {}, unwrap: (x) => x};
vm.runInNewContext(fs.readFileSync(script, 'utf8'), {$, ObjC, Math, Array, parseInt, Object});
process.stdout.write(JSON.stringify(events));
