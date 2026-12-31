#!/usr/bin/env python3
"""Render Niceboat-style lower-third Japanese speaker + LIVE/BEEP badge + subtitle overlay to binary P6 PPM (1088x148).
Uses Pillow if available, or falls back to macOS built-in JXA AppKit (zero pip deps on M1 Mac)."""
import os
import json
import re
import subprocess
import sys

# macOS では最初から JXA で描く（M1 の python3 には Pillow が無いと分かっているので、毎回 import を試さない）。
ON_MAC = sys.platform == "darwin"

try:  # 中国語（簡体字・JIS 外の漢字・ハングル）の字を赤＋金縁で出す。判定は漫才ループの見張りと同じ。
    import manzai_guard as _guard
except Exception:  # noqa: BLE001 -- 見つからなくても字幕は出す（色が付かないだけ）
    _guard = None

# 中国語の字: 赤字に金縁。韓国語（ハングル）の字: 太極カラーの青字に紅縁。
# 一般英単語漏れ（stew 等）の字: 自由の女神の緑青ミントにロイヤルブルー縁。
# ロシア語（キリル文字）の字: アメジスト紫にクレムリンドーム金縁。
# キー合成（明るさ＝透明度）でも鮮やかに出るよう最大チャンネルを 255 にしてある。
ZH_FILL = (255, 48, 48)
ZH_EDGE = (255, 205, 64)
KO_FILL = (56, 152, 255)
KO_EDGE = (255, 68, 96)
EN_FILL = (104, 255, 198)
EN_EDGE = (36, 104, 255)
RU_FILL = (224, 124, 255)
RU_EDGE = (255, 210, 56)
ZH_STROKE = 2
ZH_MARK_ON, ZH_MARK_OFF = "\ue000", "\ue001"  # JXA（Mac の代替描画）に中国語（赤＋金縁）を渡す印
KO_MARK_ON, KO_MARK_OFF = "\ue002", "\ue003"  # JXA（Mac の代替描画）にハングル（青＋紅縁）を渡す印
EN_MARK_ON, EN_MARK_OFF = "\ue004", "\ue005"  # JXA（Mac の代替描画）に英単語漏れ（緑青ミント＋青縁）を渡す印
RU_MARK_ON, RU_MARK_OFF = "\ue006", "\ue007"  # JXA（Mac の代替描画）にロシア語キリル（紫＋金縁）を渡す印

CARD_W = 386
PAD = 12
CARD_H = 148


_SUB_MODEL_UD = re.compile(r"\bUD-", re.I)


def compact_sub_model(name: str) -> str:
    """C.B. の 'Qwen4-35B-A3B UD-Q4_K_XL' を字幕向けの 'Qwen4-35B-A3B Q4_K_XL' にする。"""
    s = " ".join((name or "").split())
    if not s:
        return ""
    # On-air names that must never appear on the card.
    if "デ量" in s or any(ord(ch) == 0x5173 for ch in s):
        return ""
    s = _SUB_MODEL_UD.sub("", s)
    return s[:42]


def subtitle_model_credit(speaker: str, model: str) -> str:
    """司会の専用出典と Mac / PC のモデル名を分ける。"""
    if speaker == "司会" and model == "KOKORO_FS01_CREDIT":
        return "VOICEVOX:満別花丸"
    if speaker == "司会" and model == "KOKORO_FS01_TSUMUGI":
        return "VOICEVOX:春日部つむぎ"
    if model == "GENESIS_VOICE":
        try:
            with open(os.path.expanduser("~/.local/share/nukumi-genesis/current/credit.txt"), encoding="utf-8") as f:
                return f.read(90).strip()
        except OSError:
            return "VOICEVOX"
    if (speaker or "").strip() not in ("Mac", "PC"):
        return ""
    return compact_sub_model(model)


def take_opt_flag(argv: list, name: str) -> tuple:
    """argv から `--name VALUE` を取り除き、(残りの argv, VALUE) を返す。"""
    out = []
    val = ""
    i = 0
    while i < len(argv):
        if argv[i] == name and i + 1 < len(argv):
            val = argv[i + 1]
            i += 2
            continue
        out.append(argv[i])
        i += 1
    return out, val


FONT_CANDIDATES = [
    "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
]


def split_subtitle_and_fact_note(subtitle: str) -> tuple[str, str]:
    if "\n" in subtitle:
        head, tail = subtitle.rsplit("\n", 1)
        t = tail.strip()
        if t.endswith("時点の実測値です") or t == "LLMあるある、数値の捏造です":
            return head.strip(), t
    return subtitle, ""


def zh_flags(s: str) -> list:
    if _guard is None:
        return [False] * len(s)
    try:
        return _guard.zh_flags(s)
    except Exception:  # noqa: BLE001
        return [False] * len(s)


def leak_tags(s: str) -> list:
    """文字ごとに `''`（通常）、`'zh'`（中国語: 赤＋金縁）、`'ko'`（ハングル: 青＋紅縁）、`'en'`（英単語漏れ: 緑青＋青縁）、`'ru'`（キリル文字: 紫＋金縁）を返す。"""
    zf = zh_flags(s)
    if _guard is None:
        return ["zh" if f else "" for f in zf]
    try:
        rf = _guard.ru_flags(s)
    except Exception:  # noqa: BLE001
        rf = [False] * len(s)
    try:
        kf = _guard.ko_flags(s) if any(zf) else [False] * len(s)
    except Exception:  # noqa: BLE001
        kf = [False] * len(s)
    try:
        ef = _guard.en_flags(s)
    except Exception:  # noqa: BLE001
        ef = [False] * len(s)
    return ["ru" if r else ("ko" if k else ("zh" if z else ("en" if e else ""))) for z, k, e, r in zip(zf, kf, ef, rf)]


def zh_runs(s: str) -> list:
    """s を (文字列, 中国語/ハングルか) の連続区間に分ける。"""
    flags = zh_flags(s)
    out: list = []
    for ch, f in zip(s, flags):
        if out and out[-1][1] == f:
            out[-1][0] += ch
        else:
            out.append([ch, f])
    return [(t, f) for t, f in out]


def leak_runs(s: str) -> list:
    """s を (文字列, '' | 'zh' | 'ko' | 'en' | 'ru') の連続区間に分ける。"""
    tags = leak_tags(s)
    out: list = []
    for ch, tag in zip(s, tags):
        if out and out[-1][1] == tag:
            out[-1][0] += ch
        else:
            out.append([ch, tag])
    return [(t, tag) for t, tag in out]


def mark_zh(s: str) -> str:
    """中国語の区間を ZH_MARK_ON/OFF、ハングルの区間を KO_MARK_ON/OFF、英単語漏れの区間を EN_MARK_ON/OFF、キリル文字の区間を RU_MARK_ON/OFF で囲む（JXA 用）。"""
    parts = []
    for t, tag in leak_runs(s):
        if tag == "ru":
            parts.append(f"{RU_MARK_ON}{t}{RU_MARK_OFF}")
        elif tag == "ko":
            parts.append(f"{KO_MARK_ON}{t}{KO_MARK_OFF}")
        elif tag == "zh":
            parts.append(f"{ZH_MARK_ON}{t}{ZH_MARK_OFF}")
        elif tag == "en":
            parts.append(f"{EN_MARK_ON}{t}{EN_MARK_OFF}")
        else:
            parts.append(t)
    return "".join(parts)


def _break_point(buf: str, max_chars: int) -> int:
    # 伏字の ■ の並びは途中で切らない（長い言葉のぶんだけ並ぶので、行の幅に収まる限り一塊にする）。
    if buf.endswith("■"):
        i = len(buf)
        while i > 0 and buf[i - 1] == "■":
            i -= 1
        if i > 0:
            return i
        return len(buf)
    sp = buf.rfind(" ")
    if sp >= max_chars // 2:
        return sp + 1
    if buf and buf[-1].isascii() and buf[-1].isalpha():
        i = len(buf)
        while i > 0 and buf[i - 1].isascii() and buf[i - 1].isalpha():
            i -= 1
        if i >= max_chars // 2:
            return i
    return len(buf)


def wrap_jp(text: str, max_chars: int = 14, max_rows: int = 4) -> list[str]:
    lines = []
    buf = ""
    for ch in text:
        if ch == "\n":
            lines.append(buf.rstrip())
            buf = ""
            continue
        buf += ch
        if len(buf) >= max_chars:
            cut = _break_point(buf, max_chars)
            lines.append(buf[:cut].rstrip())
            buf = buf[cut:].lstrip()
    if buf.strip() or not lines:
        lines.append(buf.strip())
    return lines[:max_rows]


EN_Y = 100
FLASH_SUB_MIN = 24
FLASH_SUB_MAX = 48
FLASH_SUB_MAX_WITH_EN = 36
FLASH_SUB_MAX_W = CARD_W - 2 * PAD - 16


def flash_sub_size_pillow(font_path: str, text: str, english: str) -> int:
    from PIL import ImageFont

    size = FLASH_SUB_MAX_WITH_EN if english else FLASH_SUB_MAX
    while size > FLASH_SUB_MIN and ImageFont.truetype(font_path, size).getlength(text) > FLASH_SUB_MAX_W:
        size -= 2
    return size


def fit_latin(draw, text: str, font, max_w: int) -> str:
    if draw.textlength(text, font=font) <= max_w:
        return text
    cut = text
    while cut and draw.textlength(cut + "…", font=font) > max_w:
        cut = cut[:-1]
    return cut.rstrip() + "…"


def speaker_rgb(speaker: str) -> tuple:
    """話者の名前の色（BEEP の金はここでは扱わない）。司会は薄紫、Mac は暖かい銀、ぬくみは鮭色、PC などはシアン。
    JXA 側の spkRgb と同じ値にしておくこと。"""
    if "司会" in speaker or speaker == "着替えぬくみ":
        return (196, 181, 253)
    if speaker.strip() == "Mac":
        return (232, 222, 204)
    if "ぬくみ" in speaker:
        return (255, 158, 150)
    return (155, 231, 255)


def render_with_pillow(speaker: str, subtitle: str, state: str, out_ppm: str, english: str = "", big: bool = False, model: str = "") -> bool:
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return False

    font_path = next((p for p in FONT_CANDIDATES if os.path.exists(p)), None)
    if not font_path:
        return False

    main_sub, fact_note = split_subtitle_and_fact_note(subtitle)
    has_note = bool(fact_note)

    spk_font = ImageFont.truetype(font_path, 21 if has_note else 22)
    badge_font = ImageFont.truetype(font_path, 14 if has_note else 15)
    sub_size = flash_sub_size_pillow(font_path, main_sub, english) if big else 24
    sub_font = ImageFont.truetype(font_path, sub_size)
    note_font = ImageFont.truetype(font_path, 20)

    img = Image.new("RGB", (CARD_W, CARD_H), (0, 0, 0))
    draw = ImageDraw.Draw(img)

    is_beep = state == "BEEP"
    spk_col = (255, 196, 61) if is_beep else speaker_rgb(speaker)
    def center_x(width: int) -> int:
        return max(PAD, (CARD_W - width) // 2)

    top_y = 10 if has_note else 14
    spk_w = int(draw.textlength(speaker, font=spk_font))
    badge_txt = "BEEP" if is_beep else "LIVE"
    badge_fg = (252, 211, 77) if is_beep else (125, 211, 252)
    badge_border = (245, 158, 11) if is_beep else (56, 189, 248)
    credit = subtitle_model_credit(speaker, model)
    model_font = ImageFont.truetype(font_path, 13) if credit else None
    model_col = (148, 163, 184)
    credit_w = int(draw.textlength(credit, font=model_font)) if credit else 0
    header_w = spk_w + 14 + 66 + ((8 + credit_w) if credit else 0)
    hx = center_x(header_w)
    draw.text((hx, top_y), speaker, font=spk_font, fill=spk_col)
    bx = hx + spk_w + 14
    draw.rounded_rectangle([bx, top_y + 1, bx + 66, top_y + 25], radius=12, fill=(18, 26, 40), outline=badge_border, width=2)
    draw.text((bx + 13, top_y + 4), badge_txt, font=badge_font, fill=badge_fg)
    if credit:
        mx = bx + 66 + 8
        max_w = CARD_W - PAD - mx
        if max_w > 24:
            credit = fit_latin(draw, credit, model_font, max_w)
            draw.text((mx, top_y + 6), credit, font=model_font, fill=model_col)

    wrapped = wrap_jp(main_sub, 14, 1 if big else (3 if has_note else 4))
    base_y = 44 if big else 46
    row_step = 25
    box_h = 26
    for row_idx, line in enumerate(wrapped):
        y = base_y + row_idx * row_step
        # 伏字は何文字の ■ でも一塊の金色の箱（文字数はヒューズ側で伏せた字の数）。
        chunks = []  # (text, is_mask)
        last = 0
        for m in re.finditer(r"■+", line):
            if m.start() > last:
                chunks.append((line[last:m.start()], False))
            chunks.append((m.group(), True))
            last = m.end()
        if last < len(line):
            chunks.append((line[last:], False))
        if not chunks:
            chunks.append(("", False))
        # 中国語の字は赤＋金縁、ハングルの字は太極青＋紅縁（縁の分、幅を少し足す）。
        line_tags = leak_tags(line)
        part_runs = []
        off = 0
        for part, is_mask in chunks:
            if is_mask:
                part_runs.append(None)
                off += len(part)
                continue
            runs, k = [], off
            for ch in part:
                tag = line_tags[k]
                k += 1
                if runs and runs[-1][1] == tag:
                    runs[-1] = (runs[-1][0] + ch, tag)
                else:
                    runs.append((ch, tag))
            part_runs.append(runs)
            off += len(part)
        def run_w(t, tag):
            return int(draw.textlength(t, font=sub_font)) + (2 * ZH_STROKE if tag else 0)
        widths = []
        for (part, is_mask), runs in zip(chunks, part_runs):
            if is_mask:
                widths.append(int(draw.textlength(part, font=sub_font)) + 16)
            else:
                widths.extend(run_w(t, tag) for t, tag in runs)
        x = center_x(sum(widths))
        for (part, is_mask), runs in zip(chunks, part_runs):
            if is_mask:
                mw = int(draw.textlength(part, font=sub_font))
                draw.rounded_rectangle([x + 2, y + 2, x + mw + 14, y + box_h], radius=6, fill=(28, 24, 16), outline=(251, 191, 36), width=2)
                draw.text((x + 8, y), part, font=sub_font, fill=(251, 191, 36))
                x += mw + 16
                continue
            for t, tag in runs:
                if tag == "ru":
                    draw.text((x + ZH_STROKE, y), t, font=sub_font, fill=RU_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=RU_EDGE)
                elif tag == "ko":
                    draw.text((x + ZH_STROKE, y), t, font=sub_font, fill=KO_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=KO_EDGE)
                elif tag == "zh":
                    draw.text((x + ZH_STROKE, y), t, font=sub_font, fill=ZH_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=ZH_EDGE)
                elif tag == "en":
                    draw.text((x + ZH_STROKE, y), t, font=sub_font, fill=EN_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=EN_EDGE)
                else:
                    draw.text((x, y), t, font=sub_font, fill=(248, 250, 252))
                x += run_w(t, tag)

    if english:
        en_font = ImageFont.truetype(font_path, 16)
        en_text = fit_latin(draw, english, en_font, CARD_W - 2 * PAD)
        draw.text((center_x(int(draw.textlength(en_text, font=en_font))), EN_Y), en_text, font=en_font, fill=(203, 213, 225))

    if has_note:
        is_measured = fact_note.endswith("時点の実測値です")
        note_col = (110, 231, 183) if is_measured else (253, 186, 116)
        note_text = f"※{fact_note}"
        draw.text((center_x(int(draw.textlength(note_text, font=note_font))), 124), note_text, font=note_font, fill=note_col)

    with open(out_ppm, "wb") as f:
        f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
        f.write(img.tobytes())
    return True


def render_macos_pngs(cards: list) -> None:
    """Draw the same card in one AppKit process for an entire batch."""
    jxa = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const cards = JSON.parse(ObjC.unwrap(args.objectAtIndex(5)));
function drawCard(card) {
const [spk, sub, note, st, out, en, isBig, model] = card;
const W = 386, H = 148;
const hasNote = (note && note.length > 0);
const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
  null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSColor.blackColor.setFill;
$.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
const isBeep = (st === 'BEEP');
const spkFont = $.NSFont.boldSystemFontOfSize(hasNote ? 21 : 22);
const subPlain = sub.replace(/[\uE000-\uE007]/g, '');
const subSize = isBig ? fitFlashSize(subPlain, (en && en.length > 0) ? 36 : 48) : 24;
const subFont = $.NSFont.boldSystemFontOfSize(subSize);
const noteFont = $.NSFont.boldSystemFontOfSize(20);
// 話者の名前の色（render_with_pillow の speaker_rgb と同じ。BEEP の金は別）
function spkRgb(s) {
  if (s.indexOf('司会') >= 0 || s === '着替えぬくみ') return [0.77, 0.71, 0.99];
  if (s.trim() === 'Mac') return [0.91, 0.87, 0.80];
  if (s.indexOf('ぬくみ') >= 0) return [1.0, 0.62, 0.59];
  return [0.61, 0.91, 1.0];
}
const spkC = spkRgb(spk);
const spkCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.77, 0.24, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(spkC[0], spkC[1], spkC[2], 1.0);
const subCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.99, 0.88, 0.45, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.97, 0.98, 0.99, 1.0);
const badgeLabel = isBeep ? '  [BEEP]' : '  [LIVE]';
const d1 = $({'NSFont': spkFont, 'NSColor': spkCol});
function widthOf(s, attrs) { return $.NSString.stringWithString(s).sizeWithAttributes(attrs).width; }
function cx(w) { return Math.max(12, (W - w) / 2); }
function fitFlashSize(s, cap) {
  for (let z = cap; z > 24; z -= 2) {
    if (widthOf(s, $({'NSFont': $.NSFont.boldSystemFontOfSize(z)})) <= W - 24 - 16) return z;
  }
  return 24;
}
const headerY = hasNote ? 114 : 108;
const mFont = $.NSFont.systemFontOfSize(13);
const mCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.58, 0.64, 0.72, 1.0);
const dM = $({'NSFont': mFont, 'NSColor': mCol});
let mTxt = '';
if (model && model.length > 0 && (spk === 'Mac' || spk === 'PC' || model.indexOf('VOICEVOX:') === 0)) {
  mTxt = model.replace(/\bUD-/gi, '');
  if (mTxt.indexOf('デ量') >= 0) mTxt = '';
}
const mGap = (mTxt && mTxt.length > 0) ? 8 : 0;
const headerW = widthOf(spk + badgeLabel, d1) + mGap + (mTxt ? widthOf(mTxt, dM) : 0);
const headerX = cx(headerW);
$.NSString.stringWithString(spk + badgeLabel).drawAtPointWithAttributes($.NSMakePoint(headerX, headerY), d1);
if (mTxt && mTxt.length > 0) {
  const mX = headerX + widthOf(spk + badgeLabel, d1) + 8;
  $.NSString.stringWithString(mTxt).drawAtPointWithAttributes($.NSMakePoint(mX, headerY + 4), dM);
}
const d2 = $({'NSFont': subFont, 'NSColor': subCol});
// 中国語の区間（\uE000…\uE001）は赤字に金縁、ハングルの区間（\uE002…\uE003）は太極青字に紅縁、英単語漏れ（\uE004…\uE005）は自由の女神ミントに青縁、ロシア語キリル（\uE006…\uE007）は紫字に金縁。
const dGold = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.80, 0.25, 1.0)});
const dRed = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.19, 0.19, 1.0)});
const dKoEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.27, 0.38, 1.0)});
const dKoBlue = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.22, 0.60, 1.0, 1.0)});
const dEnEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.14, 0.41, 1.0, 1.0)});
const dEnMint = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.41, 1.0, 0.78, 1.0)});
const dRuEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.82, 0.22, 1.0)});
const dRuLilac = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.88, 0.49, 1.0, 1.0)});
function runsOf(ln) {
  const out = [];
  let cur = '';
  let tag = '';
  Array.from(ln).forEach((ch) => {
    if (ch === '\uE000') { if (cur) out.push([cur, tag]); cur = ''; tag = 'zh'; }
    else if (ch === '\uE002') { if (cur) out.push([cur, tag]); cur = ''; tag = 'ko'; }
    else if (ch === '\uE004') { if (cur) out.push([cur, tag]); cur = ''; tag = 'en'; }
    else if (ch === '\uE006') { if (cur) out.push([cur, tag]); cur = ''; tag = 'ru'; }
    else if (ch === '\uE001' || ch === '\uE003' || ch === '\uE005' || ch === '\uE007') { if (cur) out.push([cur, tag]); cur = ''; tag = ''; }
    else { cur += ch; }
  });
  if (cur) out.push([cur, tag]);
  return out;
}
sub.split('\n').forEach((ln, i) => {
  const y = isBig ? H - 44 - 1.2 * subSize : 74 - 25 * i;
  const runs = runsOf(ln);
  let total = 0;
  runs.forEach((r) => { total += widthOf(r[0], d2) + (r[1] ? 4 : 0); });
  let x = cx(total);
  runs.forEach((r) => {
    const str = $.NSString.stringWithString(r[0]);
    if (r[1]) {
      const edgeAttr = (r[1] === 'ru') ? dRuEdge : ((r[1] === 'ko') ? dKoEdge : ((r[1] === 'en') ? dEnEdge : dGold));
      const fillAttr = (r[1] === 'ru') ? dRuLilac : ((r[1] === 'ko') ? dKoBlue : ((r[1] === 'en') ? dEnMint : dRed));
      [[-2, 0], [2, 0], [0, -2], [0, 2], [-2, -2], [2, 2], [-2, 2], [2, -2]].forEach((o) => {
        str.drawAtPointWithAttributes($.NSMakePoint(x + 2 + o[0], y + o[1]), edgeAttr);
      });
      str.drawAtPointWithAttributes($.NSMakePoint(x + 2, y), fillAttr);
    } else {
      str.drawAtPointWithAttributes($.NSMakePoint(x, y), d2);
    }
    x += widthOf(r[0], d2) + (r[1] ? 4 : 0);
  });
});
if (en && en.length > 0) {
  const enFont = $.NSFont.systemFontOfSize(16);
  const enCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.8, 0.84, 0.88, 1.0);
  const d4 = $({'NSFont': enFont, 'NSColor': enCol});
  $.NSString.stringWithString(en).drawAtPointWithAttributes($.NSMakePoint(cx(widthOf(en, d4)), H - 100 - 20), d4);
}
if (hasNote) {
  const isMeas = (note.indexOf('時点の実測値です') >= 0);
  const noteCol = isMeas
    ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.43, 0.91, 0.72, 1.0)
    : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.99, 0.73, 0.45, 1.0);
  const d3 = $({'NSFont': noteFont, 'NSColor': noteCol});
  $.NSString.stringWithString('※' + note).drawAtPointWithAttributes($.NSMakePoint(cx(widthOf('※' + note, d3)), 10), d3);
}
$.NSGraphicsContext.restoreGraphicsState;
const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
png.writeToFileAtomically(out, true);
}
cards.forEach(drawCard);
"""
    def build(marked: bool) -> list:
        payload = []
        for speaker, subtitle, state, png, english, big, model in cards:
            main_sub, fact_note = split_subtitle_and_fact_note(subtitle)
            rows = wrap_jp(main_sub, 14, 1 if big else (3 if fact_note else 4))
            sub = "\n".join(mark_zh(r) if marked else r for r in rows)
            en = english if len(english) <= 40 else english[:39].rstrip() + "…"
            payload.append([speaker, sub, fact_note, state, png, en, big, subtitle_model_credit(speaker, model)])
        return payload

    marked = build(True)
    try:
        subprocess.run(["osascript", "-l", "JavaScript", "-e", jxa, json.dumps(marked, ensure_ascii=False)], check=True)
    except subprocess.CalledProcessError:
        plain = build(False)
        if plain == marked:
            raise
        subprocess.run(["osascript", "-l", "JavaScript", "-e", jxa, json.dumps(plain, ensure_ascii=False)], check=True)


def render_with_macos_jxa(speaker: str, subtitle: str, state: str, out_ppm: str, english: str = "", big: bool = False, model: str = "") -> bool:
    if sys.platform != "darwin":
        return False
    png_tmp = out_ppm + ".tmp.png"
    render_macos_pngs([(speaker, subtitle, state, png_tmp, english, big, model)])
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", png_tmp, "-f", "image2", "-vcodec", "ppm", out_ppm], check=True)
    if os.path.exists(png_tmp):
        os.remove(png_tmp)
    return True


def run_self_test() -> None:
    import tempfile

    m_head, m_note = split_subtitle_and_fact_note("CPU負荷は14.2%なのだ。\n2026年12月2日10時29分時点の実測値です")
    assert m_head == "CPU負荷は14.2%なのだ。" and m_note == "2026年12月2日10時29分時点の実測値です"
    f_head, f_note = split_subtitle_and_fact_note("待機電力は0.01Wぞ！\nLLMあるある、数値の捏造です")
    assert f_head == "待機電力は0.01Wぞ！" and f_note == "LLMあるある、数値の捏造です"
    assert compact_sub_model("Qwen4-35B-A3B UD-Q4_K_XL") == "Qwen4-35B-A3B Q4_K_XL"
    assert compact_sub_model("Qwen4-35B-A3B UD-Q3_K_XL") == "Qwen4-35B-A3B Q3_K_XL"
    assert subtitle_model_credit("Mac", "Qwen4-35B-A3B UD-Q3_K_XL") == "Qwen4-35B-A3B Q3_K_XL"
    assert subtitle_model_credit("PC", "Qwen4-35B-A3B UD-Q4_K_XL") == "Qwen4-35B-A3B Q4_K_XL"
    assert subtitle_model_credit("司会", "Qwen4-35B-A3B UD-Q4_K_XL") == ""
    assert compact_sub_model("デ量") == ""
    left, flag = take_opt_flag(["a", "--model", "Qwen4-35B-A3B UD-Q3_K_XL", "b"], "--model")
    assert left == ["a", "b"] and flag == "Qwen4-35B-A3B UD-Q3_K_XL"

    with tempfile.TemporaryDirectory(prefix="render_sub_selftest_") as td:
        for idx, sub in enumerate(
            [
                "CPU負荷は14.2%なのだ。\n2026年12月2日10時29分時点の実測値です",
                "ワシの■■■で待機電力は0.01Wや！\nLLMあるある、数値の捏造です",
            ]
        ):
            out = os.path.join(td, f"t_{idx}.ppm")
            if not (render_with_pillow("ロボアンカ", sub, "LIVE", out) or render_with_macos_jxa("ロボアンカ", sub, "LIVE", out)):
                with open(out, "wb") as f:
                    f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
                    f.write(bytes(CARD_W * CARD_H * 3))
            data = open(out, "rb").read()
            assert data.startswith(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
            assert len(data) > CARD_W * CARD_H * 3

        short = os.path.join(td, "short.ppm")
        if render_with_pillow("ロボアンカ", "あ", "LIVE", short):
            from PIL import Image
            im = Image.open(short)
            px = im.load()
            xs = [x for y in range(46, 80) for x in range(im.width) if px[x, y][0] > 200]
            assert xs and min(xs) > 80 and max(xs) < CARD_W - 80, (min(xs, default=-1), max(xs, default=-1))

        mac_ppm = os.path.join(td, "mac_model.ppm")
        if render_with_pillow("Mac", "せやな、それは冷蔵庫やで", "LIVE", mac_ppm, model="Qwen4-35B-A3B UD-Q3_K_XL"):
            raw = open(mac_ppm, "rb").read()
            assert b"P6" in raw[:16]
            assert len(raw) > CARD_W * CARD_H * 3
        pc_ppm = os.path.join(td, "pc_model.ppm")
        if render_with_pillow("PC", "ちゃうちゃう、それは電子レンジや", "LIVE", pc_ppm, model="Qwen4-35B-A3B UD-Q4_K_XL"):
            raw = open(pc_ppm, "rb").read()
            assert len(raw) > CARD_W * CARD_H * 3
        mc_ppm = os.path.join(td, "mc_nmodel.ppm")
        if render_with_pillow("司会", "ほな次いくで", "LIVE", mc_ppm, model="Qwen4-35B-A3B UD-Q4_K_XL"):
            # 司会のカードにはモデル名を出さない
            raw = open(mc_ppm, "rb").read()
            assert len(raw) > CARD_W * CARD_H * 3

        flash_dir = os.path.join(td, "flash")
        render_flash(flash_dir, "ロボアンカ", "LIVE", "", "Match one begins, with a long English tail that must be cut", ["まず、", "次は電力なのだ。"])
        for i in range(2):
            data = open(os.path.join(flash_dir, f"{i:04d}.ppm"), "rb").read()
            assert data.startswith(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))

        big_ppm = os.path.join(td, "big.ppm")
        if render_with_pillow("ロボアンカ", "あいうえおかき", "LIVE", big_ppm, big=True):
            from PIL import Image
            im = Image.open(big_ppm)
            px = im.load()
            ys = [y for y in range(30, 112) for x in range(im.width) if px[x, y][0] > 240 and px[x, y][1] > 240]
            assert ys and max(ys) - min(ys) >= 30, (min(ys, default=-1), max(ys, default=-1))

    # 中国語の字は赤＋金縁、日本語の字は白のまま。
    assert mark_zh("ワシ这个やで") == f"ワシ{ZH_MARK_ON}这个{ZH_MARK_OFF}やで" or _guard is None
    with tempfile.TemporaryDirectory(prefix="render_sub_zh_") as td:
        zh_ppm = os.path.join(td, "zh.ppm")
        if _guard is not None and render_with_pillow("丸三つ", "ワシ这个ええやろ", "LIVE", zh_ppm, big=True):
            from PIL import Image
            im = Image.open(zh_ppm).convert("RGB")
            px = im.load()
            red = gold = white = 0
            for y in range(30, 112):
                for x in range(im.width):
                    r, g, b = px[x, y]
                    if r > 220 and g < 90 and b < 90:
                        red += 1
                    elif r > 220 and 170 < g < 230 and b < 110:
                        gold += 1
                    elif min(r, g, b) > 235:
                        white += 1
            assert red > 150 and gold > 100 and white > 150, (red, gold, white)

    latin = wrap_jp("Hello wrapping world again", 14, 4)
    assert all(len(line) <= 14 for line in latin), latin
    assert "wrapping" in " ".join(latin).split(), latin
    print("RENDER_SUB_PGM_SELF_TEST_OK")


def render_card(speaker: str, subtitle: str, state: str, out_ppm: str, english: str = "", big: bool = False, model: str = "") -> None:
    # Mac は JXA が先（Pillow は JXA が失敗したときだけ試す）。Mac 以外（箱・テスト）は Pillow だけ。
    ok = False
    if ON_MAC:
        try:
            ok = render_with_macos_jxa(speaker, subtitle, state, out_ppm, english, big, model)
        except (subprocess.CalledProcessError, OSError):
            ok = False
        if not ok:
            ok = render_with_pillow(speaker, subtitle, state, out_ppm, english, big, model)
    else:
        ok = render_with_pillow(speaker, subtitle, state, out_ppm, english, big, model)
    if not ok:
        with open(out_ppm, "wb") as f:
            f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
            f.write(bytes(CARD_W * CARD_H * 3))


def render_flash(out_dir: str, speaker: str, state: str, note: str, english: str, phrases: list[str], model: str = "") -> None:
    os.makedirs(out_dir, exist_ok=True)
    # Live specimens carry attribution in the display text. Rust splits it
    # into 10-character flashes. Keep the credit on every frame, including
    # the last held frame, without touching speech or the sample clock.
    label = "".join("".join(phrases).split())
    suffix = "LuxJapaneseSpeechCorpus©Lami/CCBY4.0"
    if not note and label.endswith(suffix):
        title = label[:-len(suffix)]
        if title in ("原音", "再合成・十枠", "再合成・三枠", "再合成・一枠"):
            speaker = "Lux  /  Lami (2025)"
            english = "Lux Japanese Speech Corpus / CC BY 4.0"
            phrases = [title if title != "原音" else "原音・音量調整"] * len(phrases)
    subtitles = [f"{phrase}\n{note}" if note else phrase for phrase in phrases]
    if ON_MAC and subtitles:
        # Same card painter as the static path, but like the existing hold
        # and English flash renderers: a single AppKit + FFmpeg pair.
        cards = [(speaker, sub, state, os.path.join(out_dir, f"{i:04d}.png"), english, True, model)
                 for i, sub in enumerate(subtitles)]
        try:
            render_macos_pngs(cards)
            subprocess.run(hold_ppm_command(out_dir), check=True)
            if all(os.path.isfile(os.path.join(out_dir, f"{i:04d}.ppm")) for i in range(len(cards))):
                return
        except (subprocess.CalledProcessError, OSError):
            pass
        finally:
            for card in cards:
                try:
                    os.remove(card[3])
                except OSError:
                    pass
        # Do not restart AppKit per phrase after a failed batch.
        for i, sub in enumerate(subtitles):
            out = os.path.join(out_dir, f"{i:04d}.ppm")
            if not render_with_pillow(speaker, sub, state, out, english, True, model):
                with open(out, "wb") as f:
                    f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
                    f.write(bytes(CARD_W * CARD_H * 3))
        return
    for i, sub in enumerate(subtitles):
        render_card(speaker, sub, state, os.path.join(out_dir, f"{i:04d}.ppm"), english, big=True, model=model)


# --- 中国語の字を鳴らしたフレーズ以降を、台詞が終わるまで残して1文字ずつ出す（--hold） ---------------
HOLD_Y = 44            # 字幕の1行目の位置（flash の大きい字幕と同じ）
HOLD_BOTTOM = CARD_H - 2   # 字の下端がここを越えない
HOLD_SUB_MIN = 22      # 行が増えるとここまで字を小さくする（通常の字幕の下限 24 より少し小さい）


def _hold_layout(draw, font_path: str, text: str, flags: list):
    """全文を先に1度だけ折り返して決める（字の位置は途中で動かない）。(字の大きさ, 行ごとの字の番号, 行の高さ)。"""
    from PIL import ImageFont

    best = None
    for size in range(FLASH_SUB_MAX, HOLD_SUB_MIN - 1, -2):
        font = ImageFont.truetype(font_path, size)
        widths = [int(draw.textlength(ch, font=font)) + (2 * ZH_STROKE if f else 0) for ch, f in zip(text, flags)]
        rows, cur, cur_w = [], [], 0
        for i, w in enumerate(widths):
            if cur and cur_w + w > FLASH_SUB_MAX_W:
                rows.append(cur)
                cur, cur_w = [], 0
            cur.append(i)
            cur_w += w
        if cur:
            rows.append(cur)
        step = size + 1
        best = (size, rows, step, widths)
        if len(rows) <= _hold_max_rows(size):
            break
    return best


def _hold_max_rows(size: int) -> int:
    """この大きさの字が、下の端で切れずに縦に並べられる行数。"""
    return max(1, (HOLD_BOTTOM - HOLD_Y - int(size * 1.3) - 2 * ZH_STROKE) // (size + 1) + 1)


def render_hold_pillow(out_dir: str, speaker: str, state: str, text: str, counts: list, model: str = "") -> bool:
    """text の先頭 n 文字ぶん（n は counts の各値）を出したカードを 0000.ppm から順に書く。

    赤＋金縁は render_with_pillow と同じ。文字の位置は全文の折り返しで固定で、行の左端に揃えて
    右へ伸ばす（1文字ずつ出しても字が横に動かない）。Pillow が無いときは False（呼ぶ側は今までの字幕に戻す）。
    """
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return False
    font_path = next((p for p in FONT_CANDIDATES if os.path.exists(p)), None)
    if not font_path or not text:
        return False
    os.makedirs(out_dir, exist_ok=True)
    base_ppm = os.path.join(out_dir, "base.ppm")
    if not render_with_pillow(speaker, "", state, base_ppm, "", True, model):  # 話者の行とバッジはいつもの描き方のまま
        return False
    base = Image.open(base_ppm).convert("RGB")
    os.remove(base_ppm)

    tags = leak_tags(text)
    flags = [bool(t) for t in tags]
    scratch = ImageDraw.Draw(base)
    size, rows, step, widths = _hold_layout(scratch, font_path, text, flags)
    font = ImageFont.truetype(font_path, size)
    row_of = {}
    for r, idxs in enumerate(rows):
        for i in idxs:
            row_of[i] = r
    # 行の左端は全行そろえる（いちばん長い行で中央寄せ）。1行だけなら普通の字幕と同じ中央寄せ。
    block_x = max(PAD, (CARD_W - max(sum(widths[i] for i in idxs) for idxs in rows)) // 2)
    row_x = [block_x] * len(rows)
    max_rows = _hold_max_rows(size)
    for n_idx, n in enumerate(counts):
        n = max(0, min(int(n), len(text)))
        img = base.copy()
        draw = ImageDraw.Draw(img)
        last_row = row_of[n - 1] if n else 0
        first_row = max(0, last_row - max_rows + 1)  # 行が入りきらない長さのときだけ古い行から外す
        for r in range(first_row, last_row + 1):
            x = row_x[r]
            y = HOLD_Y + (r - first_row) * step
            for i in rows[r]:
                if i >= n:
                    break
                ch = text[i]
                if tags[i] == "ru":
                    draw.text((x + ZH_STROKE, y), ch, font=font, fill=RU_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=RU_EDGE)
                elif tags[i] == "ko":
                    draw.text((x + ZH_STROKE, y), ch, font=font, fill=KO_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=KO_EDGE)
                elif tags[i] == "zh":
                    draw.text((x + ZH_STROKE, y), ch, font=font, fill=ZH_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=ZH_EDGE)
                elif tags[i] == "en":
                    draw.text((x + ZH_STROKE, y), ch, font=font, fill=EN_FILL,
                              stroke_width=ZH_STROKE, stroke_fill=EN_EDGE)
                else:
                    draw.text((x, y), ch, font=font, fill=(248, 250, 252))
                x += widths[i]
        with open(os.path.join(out_dir, f"{n_idx:04d}.ppm"), "wb") as f:
            f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
            f.write(img.tobytes())
    return True


# --- macOS（JXA）で同じ「1文字ずつ増やす字幕」を描く。M1 はこちらを通る（実機では未確認） -------------------
# 1回の osascript で全ステップの PNG を書く（カードごとに osascript を起こさない）。引数:
#   spk state markedText outDir counts("4,5,6,...")   markedText は中国語の区間を \uE000 … \uE001 で囲んだ全文。
JXA_HOLD = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const spk    = ObjC.unwrap(args.objectAtIndex(5));
const st     = ObjC.unwrap(args.objectAtIndex(6));
const marked = ObjC.unwrap(args.objectAtIndex(7));
const outDir = ObjC.unwrap(args.objectAtIndex(8));
const counts = ObjC.unwrap(args.objectAtIndex(9)).split(',').map((v) => parseInt(v, 10));
const model = (args.count > 10) ? ObjC.unwrap(args.objectAtIndex(10)) : '';
const W = 386, H = 148, PAD = 12, STROKE = 2;
const HOLD_Y = 44, HOLD_BOTTOM = H - 2, SUB_MAX = 48, SUB_MIN = 22, MAX_W = W - 2 * PAD - 16;
// 全文を字ごとに分ける（赤い字かどうかの印つき）
const chars = [];
(function () {
  let tag = '';
  Array.from(marked).forEach((ch) => {
    if (ch === '\uE000') { tag = 'zh'; }
    else if (ch === '\uE002') { tag = 'ko'; }
    else if (ch === '\uE004') { tag = 'en'; }
    else if (ch === '\uE006') { tag = 'ru'; }
    else if (ch === '\uE001' || ch === '\uE003' || ch === '\uE005' || ch === '\uE007') { tag = ''; }
    else { chars.push({ch: ch, tag: tag, red: tag !== '', str: $.NSString.stringWithString(ch)}); }
  });
})();
function widthOf(s, attrs) { return $.NSString.stringWithString(s).sizeWithAttributes(attrs).width; }
function cx(w) { return Math.max(PAD, (W - w) / 2); }
function maxRowsFor(size) {
  return Math.max(1, Math.floor((HOLD_BOTTOM - HOLD_Y - Math.floor(size * 1.3) - 2 * STROKE) / (size + 1)) + 1);
}
// 全文を先に1度だけ折り返す（字の位置は途中で動かない）。入る最大の大きさを選ぶ。
let size = SUB_MAX, rows = [], widths = [];
for (let z = SUB_MAX; z >= SUB_MIN; z -= 2) {
  const a = $({'NSFont': $.NSFont.boldSystemFontOfSize(z)});
  size = z;
  widths = chars.map((c) => Math.ceil(widthOf(c.ch, a)) + (c.red ? 2 * STROKE : 0));
  rows = [];
  let cur = [], curW = 0;
  widths.forEach((w, i) => {
    if (cur.length > 0 && curW + w > MAX_W) { rows.push(cur); cur = []; curW = 0; }
    cur.push(i); curW += w;
  });
  if (cur.length > 0) rows.push(cur);
  if (rows.length <= maxRowsFor(z)) break;
}
const step = size + 1;
const maxRows = maxRowsFor(size);
const rowOf = {};
rows.forEach((idxs, r) => idxs.forEach((i) => { rowOf[i] = r; }));
let widest = 0;
rows.forEach((idxs) => { let t = 0; idxs.forEach((i) => { t += widths[i]; }); widest = Math.max(widest, t); });
const blockX = cx(widest);  // 全行の左端をそろえる（1行だけなら普通の字幕と同じ中央寄せ）
// 色・フォントは render_with_macos_jxa と同じ
const isBeep = (st === 'BEEP');
const spkFont = $.NSFont.boldSystemFontOfSize(22);
// 話者の名前の色（render_with_pillow の speaker_rgb と同じ。BEEP の金は別）
function spkRgb(s) {
  if (s.indexOf('司会') >= 0 || s === '着替えぬくみ') return [0.77, 0.71, 0.99];
  if (s.trim() === 'Mac') return [0.91, 0.87, 0.80];
  if (s.indexOf('ぬくみ') >= 0) return [1.0, 0.62, 0.59];
  return [0.61, 0.91, 1.0];
}
const spkC = spkRgb(spk);
const spkCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.77, 0.24, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(spkC[0], spkC[1], spkC[2], 1.0);
const subCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.99, 0.88, 0.45, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.97, 0.98, 0.99, 1.0);
const badgeLabel = isBeep ? '  [BEEP]' : '  [LIVE]';
const d1 = $({'NSFont': spkFont, 'NSColor': spkCol});
const subFont = $.NSFont.boldSystemFontOfSize(size);
const d2 = $({'NSFont': subFont, 'NSColor': subCol});
const dGold = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.80, 0.25, 1.0)});
const dRed = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.19, 0.19, 1.0)});
const dKoEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.27, 0.38, 1.0)});
const dKoBlue = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.22, 0.60, 1.0, 1.0)});
const dEnEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.14, 0.41, 1.0, 1.0)});
const dEnMint = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.41, 1.0, 0.78, 1.0)});
const dRuEdge = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.82, 0.22, 1.0)});
const dRuLilac = $({'NSFont': subFont, 'NSColor': $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.88, 0.49, 1.0, 1.0)});
const mFont = $.NSFont.systemFontOfSize(13);
const mCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.58, 0.64, 0.72, 1.0);
const dM = $({'NSFont': mFont, 'NSColor': mCol});
let mTxt = '';
if (model && model.length > 0 && (spk === 'Mac' || spk === 'PC' || model.indexOf('VOICEVOX:') === 0)) {
  mTxt = model.replace(/\bUD-/gi, '');
  if (mTxt.indexOf('デ量') >= 0) mTxt = '';
}
const mGap = (mTxt && mTxt.length > 0) ? 8 : 0;
const headerW = widthOf(spk + badgeLabel, d1) + mGap + (mTxt ? widthOf(mTxt, dM) : 0);
const headerStr = $.NSString.stringWithString(spk + badgeLabel);
const headerX = cx(headerW);
const GOLD_OFFSETS = [[-2, 0], [2, 0], [0, -2], [0, 2], [-2, -2], [2, 2], [-2, 2], [2, -2]];
function pad4(n) { return ('0000' + n).slice(-4); }
counts.forEach((cnt, stepIdx) => {
  const n = Math.max(0, Math.min(cnt, chars.length));
  const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
    null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
  );
  $.NSGraphicsContext.saveGraphicsState;
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
  $.NSColor.blackColor.setFill;
  $.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
  headerStr.drawAtPointWithAttributes($.NSMakePoint(headerX, 108), d1);
  if (mTxt && mTxt.length > 0) {
    const mX = headerX + widthOf(spk + badgeLabel, d1) + 8;
    $.NSString.stringWithString(mTxt).drawAtPointWithAttributes($.NSMakePoint(mX, 112), dM);
  }
  const lastRow = n > 0 ? rowOf[n - 1] : 0;
  const firstRow = Math.max(0, lastRow - maxRows + 1);  // 入りきらない長さのときだけ古い行から外す
  for (let r = firstRow; r <= lastRow; r++) {
    const y = H - (HOLD_Y + (r - firstRow) * step) - 1.2 * size;
    let x = blockX;
    for (let k = 0; k < rows[r].length; k++) {
      const i = rows[r][k];
      if (i >= n) break;
      const c = chars[i];
      if (c.red) {
        const edgeAttr = (c.tag === 'ru') ? dRuEdge : ((c.tag === 'ko') ? dKoEdge : ((c.tag === 'en') ? dEnEdge : dGold));
        const fillAttr = (c.tag === 'ru') ? dRuLilac : ((c.tag === 'ko') ? dKoBlue : ((c.tag === 'en') ? dEnMint : dRed));
        GOLD_OFFSETS.forEach((o) => { c.str.drawAtPointWithAttributes($.NSMakePoint(x + STROKE + o[0], y + o[1]), edgeAttr); });
        c.str.drawAtPointWithAttributes($.NSMakePoint(x + STROKE, y), fillAttr);
      } else {
        c.str.drawAtPointWithAttributes($.NSMakePoint(x, y), d2);
      }
      x += widths[i];
    }
  }
  $.NSGraphicsContext.restoreGraphicsState;
  const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
  png.writeToFileAtomically(outDir + '/' + pad4(stepIdx) + '.png', true);
});
"""


def hold_jxa_command(out_dir: str, speaker: str, state: str, text: str, counts: list, model: str = "") -> list:
    """osascript 1回ぶんのコマンド（全ステップの PNG を out_dir/0000.png … に書く）。"""
    return ["osascript", "-l", "JavaScript", "-e", JXA_HOLD, speaker, state, mark_zh(text), out_dir,
            ",".join(str(int(n)) for n in counts), subtitle_model_credit(speaker, model)]


def hold_ppm_command(out_dir: str) -> list:
    """全 PNG を1回の ffmpeg で PPM に変える（カードごとに ffmpeg を起こさない）。"""
    return ["ffmpeg", "-y", "-loglevel", "error", "-start_number", "0", "-i", os.path.join(out_dir, "%04d.png"),
            "-f", "image2", "-start_number", "0", "-vcodec", "ppm", os.path.join(out_dir, "%04d.ppm")]


def render_hold_jxa(out_dir: str, speaker: str, state: str, text: str, counts: list, run=subprocess.run, model: str = "") -> bool:
    """macOS 用。osascript 1回 + ffmpeg 1回で 0000.ppm … を作る。失敗したら False（呼ぶ側は今までの字幕に戻す）。"""
    if not ON_MAC or not text or not counts:
        return False
    os.makedirs(out_dir, exist_ok=True)
    try:
        run(hold_jxa_command(out_dir, speaker, state, text, counts, model), check=True)
        run(hold_ppm_command(out_dir), check=True)
    except (subprocess.CalledProcessError, OSError):
        return False
    ok = all(os.path.exists(os.path.join(out_dir, f"{i:04d}.ppm")) for i in range(len(counts)))
    for i in range(len(counts)):
        try:
            os.remove(os.path.join(out_dir, f"{i:04d}.png"))
        except OSError:
            pass
    return ok


def render_hold(out_dir: str, speaker: str, state: str, text: str, counts: list, model: str = "") -> bool:
    """1文字ずつ増やす字幕。Mac は JXA（Pillow は JXA が失敗したときだけ）、それ以外は Pillow。"""
    if ON_MAC:
        return render_hold_jxa(out_dir, speaker, state, text, counts, model=model) or render_hold_pillow(out_dir, speaker, state, text, counts, model)
    return render_hold_pillow(out_dir, speaker, state, text, counts, model)


# --- 英語フラッシュ字幕（画面の上の真ん中、--enflash）。kai の web/fcap.js の見た目を移したもの -------------
# 英語の台詞を一語ずつ大きく出す。字の色は #eef3ea、アンカーの1字（語の頭から35%）だけ #ffe680 で、その字を箱の真ん中に置く。
# 長い語は箱に収まるまで縮める。出た瞬間は0.9倍（pop）。暗い板は Rust 側が敷くので、ここは黒地に字だけ（黒=透明）。
# 1回の呼び出しで全カードを書く。引数: out_dir  word1 pop1  word2 pop2 ...（pop は 0 / 1）
EN_W, EN_H = 396, 92          # 舞台の縦長の窓（幅405）に収まる大きさ。kai は 480x116 で字 74px
EN_SIZE = 60
EN_POP_SCALE = 0.9
EN_FG, EN_ORP_FG = (238, 243, 234), (255, 230, 128)


def en_orp_index(word: str) -> int:
    """アンカーにする字の位置（kai: floor((len-1)*.35)）。"""
    return min(len(word) - 1, max(0, int((len(word) - 1) * 0.35)))


def en_fit_size(width_of, word: str, pop: bool) -> int:
    """箱に収まる字の大きさ。width_of(text, size) は字の幅。kai の fcap.js と同じ縮め方（全体が W-36、アンカーから左右が W/2-18）。"""
    size = EN_SIZE
    full = width_of(word, size)
    if full > EN_W - 36:
        size = int(size * (EN_W - 36) / full)
    o = en_orp_index(word)
    pre, cw = (width_of(word[:o], size) if o else 0), width_of(word[o], size)
    half = max(pre + cw / 2, width_of(word, size) - pre - cw / 2)
    room = EN_W / 2 - 18
    if half > room:
        size = int(size * room / half)
    return max(14, int(size * (EN_POP_SCALE if pop else 1.0)))


def render_en_flash_pillow(out_dir: str, cards: list) -> bool:
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return False
    font_path = next((p for p in FONT_CANDIDATES if os.path.exists(p)), None)
    if not font_path:
        return False
    os.makedirs(out_dir, exist_ok=True)
    fonts = {}

    def font(z):
        if z not in fonts:
            fonts[z] = ImageFont.truetype(font_path, z)
        return fonts[z]

    probe = ImageDraw.Draw(Image.new("RGB", (4, 4)))
    width_of = lambda t, z: probe.textlength(t, font=font(z))  # noqa: E731
    for i, (word, pop) in enumerate(cards):
        img = Image.new("RGB", (EN_W, EN_H), (0, 0, 0))
        d = ImageDraw.Draw(img)
        z = en_fit_size(width_of, word, pop)
        o = en_orp_index(word)
        pre, cw = (width_of(word[:o], z) if o else 0), width_of(word[o], z)
        x = EN_W / 2 - pre - cw / 2
        y = EN_H / 2
        d.text((x, y), word[:o], font=font(z), fill=EN_FG, anchor="lm")
        d.text((x + pre, y), word[o], font=font(z), fill=EN_ORP_FG, anchor="lm")
        d.text((x + pre + cw, y), word[o + 1:], font=font(z), fill=EN_FG, anchor="lm")
        with open(os.path.join(out_dir, f"{i:04d}.ppm"), "wb") as f:
            f.write(f"P6\n{EN_W} {EN_H}\n255\n".encode("ascii"))
            f.write(img.tobytes())
    return True


# macOS（JXA）。M1 はこちらを通る。render_hold_jxa と同じく osascript 1回 + ffmpeg 1回。引数: outDir cards（"word\tpop" を改行で並べたもの）
JXA_EN_FLASH = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const outDir = ObjC.unwrap(args.objectAtIndex(5));
const cards = ObjC.unwrap(args.objectAtIndex(6)).split('\n').map((l) => l.split('\t'));
const W = %(W)d, H = %(H)d, SIZE0 = %(SIZE)d, POP = %(POP)s;
const FG = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(238 / 255, 243 / 255, 234 / 255, 1.0);
const ORP = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 230 / 255, 128 / 255, 1.0);
function attrs(size, col) { return $({'NSFont': $.NSFont.boldSystemFontOfSize(size), 'NSColor': col}); }
function widthOf(s, size) { return s.length === 0 ? 0 : $.NSString.stringWithString(s).sizeWithAttributes(attrs(size, FG)).width; }
function heightOf(s, size) { const h = $.NSString.stringWithString(s).sizeWithAttributes(attrs(size, FG)).height; return h > 0 ? h : size * 1.2; }
function pad4(n) { return ('0000' + n).slice(-4); }
cards.forEach((c, idx) => {
  const word = c[0], pop = (c[1] === '1');
  const o = Math.min(word.length - 1, Math.max(0, Math.floor((word.length - 1) * 0.35)));
  let size = SIZE0;
  const full = widthOf(word, size);
  if (full > W - 36) { size = Math.floor(size * (W - 36) / full); }
  const pre0 = widthOf(word.slice(0, o), size), cw0 = widthOf(word.charAt(o), size);
  const half = Math.max(pre0 + cw0 / 2, widthOf(word, size) - pre0 - cw0 / 2);
  if (half > W / 2 - 18) { size = Math.floor(size * (W / 2 - 18) / half); }
  size = Math.max(14, Math.floor(size * (pop ? POP : 1.0)));
  const pre = widthOf(word.slice(0, o), size), cw = widthOf(word.charAt(o), size);
  const x = W / 2 - pre - cw / 2;
  const y = (H - heightOf(word, size)) / 2;
  const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
    null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
  );
  $.NSGraphicsContext.saveGraphicsState;
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
  $.NSColor.blackColor.setFill;
  $.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
  if (o > 0) { $.NSString.stringWithString(word.slice(0, o)).drawAtPointWithAttributes($.NSMakePoint(x, y), attrs(size, FG)); }
  $.NSString.stringWithString(word.charAt(o)).drawAtPointWithAttributes($.NSMakePoint(x + pre, y), attrs(size, ORP));
  if (word.length > o + 1) { $.NSString.stringWithString(word.slice(o + 1)).drawAtPointWithAttributes($.NSMakePoint(x + pre + cw, y), attrs(size, FG)); }
  $.NSGraphicsContext.restoreGraphicsState;
  const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
  png.writeToFileAtomically(outDir + '/' + pad4(idx) + '.png', true);
});
""" % {"W": EN_W, "H": EN_H, "SIZE": EN_SIZE, "POP": repr(EN_POP_SCALE)}


def en_flash_jxa_command(out_dir: str, cards: list) -> list:
    spec = "\n".join(f"{w}\t{1 if pop else 0}" for w, pop in cards)
    return ["osascript", "-l", "JavaScript", "-e", JXA_EN_FLASH, out_dir, spec]


def render_en_flash_jxa(out_dir: str, cards: list, run=subprocess.run) -> bool:
    if not ON_MAC or not cards:
        return False
    os.makedirs(out_dir, exist_ok=True)
    try:
        run(en_flash_jxa_command(out_dir, cards), check=True)
        run(hold_ppm_command(out_dir), check=True)
    except (subprocess.CalledProcessError, OSError):
        return False
    ok = all(os.path.exists(os.path.join(out_dir, f"{i:04d}.ppm")) for i in range(len(cards)))
    for i in range(len(cards)):
        try:
            os.remove(os.path.join(out_dir, f"{i:04d}.png"))
        except OSError:
            pass
    return ok


def render_en_flash(out_dir: str, cards: list) -> bool:
    """Mac は JXA が先（Pillow は JXA が失敗したときだけ）。それ以外は Pillow。どちらも駄目なら False（英語なしで流す）。"""
    cards = [(w, bool(p)) for w, p in cards if w]
    if not cards:
        return False
    if ON_MAC:
        return render_en_flash_jxa(out_dir, cards) or render_en_flash_pillow(out_dir, cards)
    return render_en_flash_pillow(out_dir, cards)



def main() -> None:
    argv, model = take_opt_flag(sys.argv, "--model")
    if len(argv) > 1 and argv[1] == "--self-test":
        run_self_test()
        return
    if len(argv) > 1 and argv[1] == "--hold":
        # --hold <out_dir> <speaker> <state> <text> <n1> <n2> ...  （Pillow が無ければ exit 3）
        ok = render_hold(argv[2], argv[3], argv[4], argv[5], [int(a) for a in argv[6:]], model)
        sys.exit(0 if ok else 3)
    if len(argv) > 1 and argv[1] == "--enflash":
        # --enflash <out_dir> <word1> <pop1> <word2> <pop2> ...  （描けなければ exit 3）
        rest = argv[3:]
        ok = render_en_flash(argv[2], [(rest[i], rest[i + 1] == "1") for i in range(0, len(rest) - 1, 2)])
        sys.exit(0 if ok else 3)
    if len(argv) > 1 and argv[1] == "--flash":
        render_flash(argv[2], argv[3], argv[4], argv[5], argv[6], argv[7:], model)
        return
    speaker = argv[1] if len(argv) > 1 else "ぬくみ"
    subtitle = argv[2] if len(argv) > 2 else ""
    state = argv[3] if len(argv) > 3 else "LIVE"
    out_ppm = argv[4] if len(argv) > 4 else "/tmp/sub.ppm"
    render_card(speaker, subtitle, state, out_ppm, model=model)


if __name__ == "__main__":
    main()
