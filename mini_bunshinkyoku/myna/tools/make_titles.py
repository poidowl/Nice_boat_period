#!/usr/bin/env python3
"""Typeset fixed captions only, never model output. Regeneration is optional.
Use Noto Sans CJK JP Bold (SIL OFL), JP face 0. No font at run time.
The output is antialiased raster artwork, not a loadable font.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
from functools import lru_cache
import os
FONT = os.environ.get("MYNA_TITLE_FONT","/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc")
ROOT = Path(__file__).resolve().parents[1]
OPS = ["Watching", "Shape", "Color", "Attach", "Position", "Rotate", "Light", "Camera", "Update", "Draw", "Transform", "Line", "Effect"]
NAMES = ["Wait", *OPS[1:]]
# Inset English artwork and separate, short Japanese flash cards.
# Text is never taken from the live editor.
LABELS = {
    50: ("Glass Myna", 24), 51: ("My next guess", 21), 52: ("Actual move", 18),
    53: ("Last move", 20), 54: ("Pick", 18), 55: ("HIT", 22), 56: ("MISS", 22),
    57: ("Learning from code", 18), 59: ("By frequency", 18),
    61: ("Hits", 18), 64: ("Last moves", 18), 65: ("No picks", 17), 68: ("GENESIS", 15),
    69: ("Mac", 19), 70: ("PC", 19), 71: ("DEMO", 17),
    74: ("Based on order", 18), 76: ("No clear pick", 18),
    78: ("Reading code", 18), 80: ("Step by step", 24), 81: ("Split guesses", 18),
    82: ("Artist", 17), 83: ("Seen", 15), 84: ("Order wins", 18), 85: ("Count wins", 18),
    90: ("By count", 18), 91: ("Take complete", 18), 94: ("times", 17),
    99: ("Moves", 18),
    111: ("Flag Lab", 24), 112: ("Which color goes first?", 26),
    113: ("Top left", 19), 114: ("Larger area", 19), 115: ("Blue first in all three", 22),
    116: ("Three drafts, one flag", 18), 117: ("Both rules fit", 23),
    118: ("A wider cross. Colors reversed.", 23), 119: ("Which rule will hold?", 21),
    120: ("Yellow corner, blue majority", 18), 121: ("First move", 18),
    122: ("Yellow came first", 27), 123: ("Rules left", 18),
    124: ("Start in the top left", 21), 126: ("Try another flag", 26),
    127: ("Reference", 18), 128: ("Myna", 18), 129: ("Base", 18),
    130: ("Vertical", 17), 131: ("Across", 17),
    132: ("Both picture and steps match", 20), 133: ("Reverse the order", 25),
    134: ("Vertical first", 18), 135: ("Across first", 18),
    136: ("Same image, different steps", 22),
    137: ("Where does the rule fail?", 24), 138: ("No horizontal bar", 21),
    139: ("No fit", 25), 140: ("This rule needs a cross", 20),
    141: ("LLM replay", 17), 142: ("Sweden", 18), 143: ("Test flag", 18),
    144: ("Finland", 18), 145: ("France", 18), 147: ("Drawing the two bars", 20),
    148: ("Still checking", 20), 152: ("Both miss", 18),
    156: ("Reading colors and edges", 18), 159: ("Sequence seen", 18),
    161: ("Code", 16), 162: ("%",17), 163: ("Includes calls too fast to show",16),
    190: ("Learning from a miss", 24), 191: ("An exception in the code", 23),
    192: ("then what?", 19), 193: ("Before", 17), 194: ("After", 17),
    195: ("Pick", 16), 196: ("Real", 16), 197: ("Pick", 16),
    198: ("First time seeing this move here", 18), 199: ("Updated the counts", 19),
    202: ("What if we skip a step?", 24), 203: ("As learned", 19), 204: ("Skip position", 19),
    205: ("Skip color", 19), 206: ("Skip rotation", 19), 207: ("Skip transform", 18),
    208: ("Same part, same steps", 17),
    210: ("Watching the code",22), 211: ("Pattern spotted",23), 212: ("moves seen",18),
    213: ("Looking for a pattern",19), 214: ("Draft rejected",26), 215: ("New draft",26), 216: ("Interrupted",26),
    217: ("moves undone",18), 218: ("Restored the previous rules",21), 219: ("Live guesses stay on the record",19),
    220: ("The new part moved",20), 221: ("The whole assembly moved",20),
    222: ("This take only",17), 223: ("With memory",17),
    224: ("Memory helped",26), 225: ("Memory misled me",26),
    226: ("Actual move",19), 228: ("This take only",18),
}
FLASH = {
    300:"描く順番を観察中", 301:"繰り返す手順を見つけた", 302:"予告の成績はそのまま残す",
    303:"没案で覚えた手順を取り消す", 304:"書き直す前の記憶に戻す", 305:"中断した手順は覚えない",
    306:"過去を覚えていたから当たった", 307:"前の記憶が裏目に出た",
    308:"今回だけなら、どう読んだ？", 309:"同じ一手を記憶あり・なしで比較",
    310:"予告が外れたところを再生", 311:"手順に例外があった", 312:"この続きは初めて見た",
    313:"今の一手を表に加えた", 314:"動いたのは今つけた部品", 315:"動いたのは部品をつけた本体",
    316:"覚えた手順で目をつける", 317:"右だけ、色をつけずに試す", 318:"右だけ、位置決めを抜いてみる",
    319:"右だけ、回転を抜いてみる", 320:"右だけ、座標変換を抜いてみる",
    321:"観察した手順を再演", 322:"ここまでの手順を覚えた",
    323:"最初に塗るのは何色？", 324:"３作とも青。どちらの規則も合う",
    325:"色を逆にして十字を太くする", 326:"左上は黄色、広いのは青",
    327:"黄色から塗り始めた", 328:"左上の色を下地にする",
    329:"フィンランドの旗で試す", 330:"下地、縦の帯、横の帯",
    331:"描く順番を逆にしたら？", 332:"手順が違っても同じ絵になる",
    333:"フランスの旗に挑戦", 334:"横の帯がない。十字の旗が条件",
    335:"実際の一手を見よう", 336:"出現回数だけなら別の予想",
    337:"描き方の候補が絞れた", 338:"初稿と絵も手順も一致",
    339:"手順をひとつずつ比べる", 340:"手順に使える規則を探す",
}
JAPANESE = ["観察中", "形を作る", "色を選ぶ", "組み込む", "位置決め", "回転", "照明", "カメラ", "更新処理", "描き込む", "座標変換", "線を引く", "画面効果"]
for base,prefix in [(350,"次は"),(370,"的中！　"),(390,"外れ。実際は"),(410,"今の一手は"),(430,"再演　"),(450,"正解は")]:
    for i,action in enumerate(JAPANESE): FLASH[base+i] = prefix+action
for key,text in FLASH.items(): LABELS[key] = text,21
for i, text in enumerate(["", "new THREE.Mesh", "Material / fillStyle", ".add", ".position", ".rotation", "new …Light", "camera.lookAt", "function update", ".fill / .stroke", ".scale", ".lineTo / .arc", "STAGE.glow"]):
    if i: LABELS[170+i] = text,18
for i,str_ in enumerate(OPS):
    LABELS[i] = (str_, 42)
    LABELS[13+i] = (str_, 22)
    LABELS[26+i] = (NAMES[i], 19)
for i,s in enumerate("0123456789/"): LABELS[100+i] = (s,19)
@lru_cache(None)
def font(size):return ImageFont.truetype(FONT,size,index=0)
def raster(s,size):
    f=font(size)
    a,b,c,d = f.getbbox(s, anchor="lt")
    img=Image.new("L",(c-a,d-b))
    ImageDraw.Draw(img).text((-a,-b),s,font=f,fill=255,anchor="lt")
    return img
def code(im):
    # RLE, one printable character per run. 8 coverage levels and lengths 1..10.
    out=[]; prev=-1; run=0
    for v in im.getdata() if not hasattr(im,'get_flattened_data') else im.get_flattened_data():
        n=round(v*7/255)
        if n!=prev or run==10:
            if run>0: out.append(chr(40+prev*10+run-1))
            run=0
        prev=n; run+=1
    out.append(chr(40+prev*10+run-1))
    return ''.join(out).replace('\\','\\\\')
def main():
    src=['/// Broadcast titles generated by tools/make_titles.py. English titles and Japanese flash captions, Noto Sans CJK JP.',
      'namespace myna.titles;', '',
      'pub struct Ink { pub w: u64, pub h: u64, pub runs: str }',
      'pub fn get(id: u64) -> Ink {']
    for i,(s,z) in sorted(LABELS.items()):
        w = 386
        if i <= 12: w = 232
        elif i <= 25: w = 167
        elif i <= 38: w = 62
        elif i in (113,114): w = 120
        elif 129 <= i <= 131: w = 80
        elif 171 <= i <= 182: w = 175
        elif i in (210,211,214,215,216): w = 239
        elif i in (222,223): w = 178
        while raster(s,z).width > w and z > (12 if i == 36 else 14): z -= 1
        im=raster(s,z)
        assert im.width <= w and im.height <= 46, (i,s,im.size)
        if i in FLASH: assert im.height <= 26 and z >= 19, (i,s,z)
        elif not s.isascii() and '…' not in s: raise ValueError((i,s))
        src.append(f'    // {s}')
        src.append(f'    if id == {i}u64 {{ return Ink {{ w: {im.width}u64, h: {im.height}u64, runs: "{code(im)}" }} }}')
    src.append('    Ink { w: 0u64, h: 0u64, runs: "" }\n}\n')
    (ROOT/'src/titles.blood').write_text('\n'.join(src),encoding='utf8')
if __name__=='__main__':main()
