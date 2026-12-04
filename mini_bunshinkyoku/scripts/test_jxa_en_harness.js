// render_sub_pgm.py の JXA_EN_FLASH を、Mac の AppKit の代わりに偽物を差して node で走らせ、描いた内容を JSON で出す。
// 実際の Mac では動かしていない。引数の読み方・カードの枚数とファイル名・字の位置と色を確かめるためだけのもの。
//   node test_jxa_en_harness.js <script.js> <outDir> <cards("word\tpop" を改行で並べたもの)>
const fs = require('fs');
const vm = require('vm');
const [script, outDir, cards] = process.argv.slice(2);
const events = [];
let cur = null;
const widthOfText = (s, size) => Array.from(s).length * size * 0.55;  // 半角だけ（英語）なので1字 0.55 倍
const $ = Object.assign((o) => o, {
  NSProcessInfo: {processInfo: {arguments: {objectAtIndex: (i) => ['osascript', '-l', 'JavaScript', '-e', 'x', outDir, cards][i]}}},
  NSString: {stringWithString: (s) => ({
    sizeWithAttributes: (a) => ({width: widthOfText(s, a.NSFont.size)}),
    drawAtPointWithAttributes: (pt, a) => cur.draws.push({text: s, x: pt.x, y: pt.y, size: a.NSFont.size, color: a.NSColor}),
  })},
  NSFont: {boldSystemFontOfSize: (z) => ({size: z})},
  NSColor: {colorWithCalibratedRedGreenBlueAlpha: (r, g, b) => ({r, g, b}), blackColor: {setFill: 1}},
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
