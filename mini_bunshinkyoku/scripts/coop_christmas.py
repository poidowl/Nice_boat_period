#!/usr/bin/env python3
"""coop_christmas: 漫才コーディングコンビが描いたクリスマス飾りをキャプチャ＆管理するモジュール。

- `christmas_ornament_mode(work)`: デフォルト ON（`CHRISTMAS_DECOR=0` または `<work>/christmas_decor.off` で OFF）。
- `pick_xmas_hint(recent_themes)`: バリエーション豊かなクリスマス飾りのお題の種を返す。
- `classify_ornament_theme(...)`: 作品からテーマキー（santa / tree / wreath / snowman 等）を判定する。
- `record_completed_ornament(work, piece, piece_num)`:
  作品完成時に `<work>/browser_src/frame.bin`（390x338 RGB24）をキャプチャして 96x84 の軽量 RGB24 に縮小し、
  `<work>/christmas_ornaments/manifest.json` へ保存する。
  **同じテーマが被った場合、新しい方を `tier="featured"`（目立つ主役枠）にし、古い方は `tier="mini"`
  （ちっこくして目立たない隅っこ枠）へ自動降格する。**
"""
from __future__ import annotations

import json
import os
import random
import re
import struct
import time
from pathlib import Path

FRAME_MAGIC = b"BSRC"
HEADER_BYTES = 32
CARD_W = 390
CARD_H = 338
RGB_BYTES = CARD_W * CARD_H * 3

THUMB_W = 96
THUMB_H = 84
MAX_FEATURED = 14
MAX_MINI = 24

# コンビに描かせるクリスマス飾りのお題（背景は暗め・くっきりシルエットで画面に貼って映えるモチーフ）
XMAS_ORNAMENT_HINTS: tuple[tuple[str, str], ...] = (
    ("tree", "glowing pixel-rich Christmas tree ornament covered in golden stars, crimson baubles, and twinkling tinsel on a dark night backdrop"),
    ("santa", "jolly Santa Claus ornament with fluffy white beard, rosy cheeks, red hat with pom-pom, and waving gloved hands on a dark midnight backdrop"),
    ("reindeer", "cute red-nosed reindeer ornament with golden antlers, festive scarf, and jingle-bell collar glowing against a dark winter sky"),
    ("wreath", "lush holly Christmas wreath ornament tied with a big scarlet satin bow, golden bells, and sparkling berries on a dark backdrop"),
    ("snowman", "cheerful snowman ornament wearing a red knitted scarf, carrot nose, and tilted top hat with gently falling sparkles"),
    ("bell", "twin gleaming golden Christmas bells ornament tied with a crimson ribbon and holly leaves chiming with musical sparkles"),
    ("gift", "stacked festive Christmas gift boxes ornament wrapped in ruby, emerald, and gold ribbons popping open with starlight"),
    ("stocking", "plush red Christmas stocking ornament stuffed with candy canes, tiny toys, and snowy white cuff trimming"),
    ("gingerbread", "happy gingerbread man ornament decorated with white icing zigzags, gumdrop buttons, and a mini Santa hat"),
    ("snowglobe", "magical glass Christmas snowglobe ornament containing a tiny glowing cabin and swirling blizzard inside"),
    ("candy_cane", "crossed peppermint candy canes ornament tied with a bright emerald bow and sparkling sugar crystals"),
    ("candle", "warm glowing Christmas pillar candle ornament surrounded by holly sprigs, golden wax drips, and a dancing flame"),
    ("star", "radiant golden Star of Bethlehem ornament with shimmering eight-point rays and orbiting fairy-light dust"),
    ("nutcracker", "colorful wooden Nutcracker soldier ornament in red-and-gold uniform with a bushy mustache and drum"),
    ("sleigh", "flying red Santa sleigh ornament overflowing with colorful presents and leaving a trail of golden stardust"),
    ("angel", "glowing golden Christmas angel ornament with feathered wings, halo, and a tiny silver trumpet"),
    ("cake", "festive Japanese strawberry Christmas shortcake ornament topped with whipped cream, bright berries, and a tiny Santa"),
    ("poinsettia", "vivid crimson poinsettia Christmas flower ornament with golden center buds and frosty green leaves"),
    ("snowflake", "intricate glowing ice-crystal snowflake ornament sparkling with cyan and silver facets"),
    ("hat", "cozy oversized red Santa hat ornament with plush snow-white fur trim and a bouncing pom-pom"),
)

_THEME_KEYWORDS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("sleigh", ("santa sleigh", "santa's sleigh", "サンタソリ", "サンタのソリ", "サンタのそり")),
    ("hat", ("santa hat", "santa's hat", "サンタ帽")),
    ("santa", ("santa", "サンタ", "claus", "クロース")),
    ("reindeer", ("reindeer", "rudolph", "トナカイ", "ルドルフ", "馴鹿")),
    ("tree", ("tree", "ツリー", "もみの木", "モミの木", "christmas tree", "xmas tree")),
    ("wreath", ("wreath", "リース", "holly", "ヒイラギ", "柊")),
    ("snowman", ("snowman", "雪だるま", "雪ダルマ", "ゆきだるま")),
    ("bell", ("bell", "ベル", "鐘", "ジングル")),
    ("gift", ("gift", "present", "プレゼント", "ギフト", "贈り物", "箱")),
    ("stocking", ("stocking", "sock", "靴下", "くつした", "ソックス")),
    ("gingerbread", ("gingerbread", "ジンジャー", "クッキー", "cookie")),
    ("snowglobe", ("snowglobe", "snow globe", "スノードーム")),
    ("candy_cane", ("candy cane", "candycane", "キャンディケイン", "キャンディ", "ステッキ")),
    ("candle", ("candle", "キャンドル", "ろうそく", "ロウソク")),
    ("star", ("star", "星", "スター", "bethlehem")),
    ("nutcracker", ("nutcracker", "くるみ割り", "クルミ割り")),
    ("sleigh", ("sleigh", "ソリ", "そり", "橇")),
    ("angel", ("angel", "天使", "エンジェル")),
    ("cake", ("cake", "ケーキ", "shortcake", "ショートケーキ", "ブッシュ")),
    ("poinsettia", ("poinsettia", "ポインセチア")),
    ("snowflake", ("snowflake", "結晶", "雪の結晶", "crystal")),
    ("hat", ("hat", "帽子", "ぼうし", "キャップ")),
)


def christmas_ornament_mode(work) -> bool:
    """クリスマス飾り企画モードが有効か（`CHRISTMAS_DECOR=0` または `<work>/christmas_decor.off` で OFF）。"""
    env_v = os.environ.get("CHRISTMAS_DECOR", "1").strip().lower()
    if env_v in ("0", "off", "false", "no"):
        return False
    if work and (Path(work) / "christmas_decor.off").exists():
        return False
    return True


def ornaments_dir(work) -> Path:
    return Path(work) / "christmas_ornaments"


def manifest_path(work) -> Path:
    return ornaments_dir(work) / "manifest.json"


def classify_ornament_theme(theme: str = "", goal: str = "", title_ja: str = "", subject: str = "") -> str:
    """作品の題名・ゴールから正規化テーマキーを返す（同じテーマ被り判定用）。"""
    blob = " ".join(s for s in (title_ja, subject, theme, goal) if s).lower()
    for field in (theme, title_ja, subject, goal):
        value = (field or "").lower()
        for key, words in _THEME_KEYWORDS:
            for w in words:
                if w.isascii():
                    if re.search(r"(?<![a-z])" + re.escape(w) + r"s?(?![a-z])", value):
                        return key
                elif w in value:
                    return key
    # キーワード表に無い独自モチーフは英数字スラッグ先頭語をキーにする
    ascii_words = re.findall(r"[a-z]{3,}", blob)
    stop = {"christmas", "xmas", "ornament", "festive", "holiday", "glowing", "cute", "the", "and", "with", "for"}
    for w in ascii_words:
        if w not in stop:
            return w[:20]
    jp = re.sub(r"[^ぁ-んァ-ヶ一-龥]+", "", title_ja or theme or "")
    if jp:
        return jp[:8]
    return "ornament"


def load_manifest(work) -> dict:
    p = manifest_path(work)
    if not p.is_file():
        return {"version": 1, "items": []}
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, dict) and isinstance(d.get("items"), list):
            return d
    except (OSError, ValueError):
        pass
    return {"version": 1, "items": []}


def recent_ornament_themes(work) -> list[str]:
    m = load_manifest(work)
    return [str(it.get("theme") or "") for it in m.get("items", []) if it.get("tier") == "featured"]


def pick_xmas_hint(work=None, rng=None) -> str:
    """まだ飾られていないテーマを優先しつつ、クリスマス飾りのお題の種を返す。"""
    r = rng if rng is not None else random
    used = set(recent_ornament_themes(work)) if work else set()
    fresh = [desc for key, desc in XMAS_ORNAMENT_HINTS if key not in used]
    pool = fresh if fresh else [desc for _, desc in XMAS_ORNAMENT_HINTS]
    return r.choice(pool)


def xmas_prompt_addendum() -> str:
    """漫才コーディングコンビにクリスマス飾りを描かせるためのプロンプト追記。"""
    return (
        "\nCHRISTMAS ORNAMENT SPECIAL: Every finished artwork you code is hung right onto the live broadcast screen "
        "as a handmade Christmas decoration! Design a bold, unmistakable Christmas ornament or festive holiday icon "
        "(Santa, reindeer, Christmas tree, holly wreath, snowman, golden bells, gift stack, stocking, gingerbread, "
        "snowglobe, candy cane, candle, Nutcracker, sleigh, angel, Christmas cake, etc.) with vivid festive colors "
        "on a clean dark night backdrop so it pops when hung around the screen edges!"
    )


def read_browser_frame_rgb(work) -> tuple[int, int, bytes] | None:
    """`<work>/browser_src/frame.bin`（V1/V2 BSRC 形式）から最新フレームの `(w, h, rgb24)` を読む。"""
    p = Path(work) / "browser_src" / "frame.bin"
    if not p.is_file():
        return None
    try:
        data = p.read_bytes()
    except OSError:
        return None
    if len(data) < HEADER_BYTES:
        return None
    magic, ver, gen, w, h, _ts_ms = struct.unpack_from("<4sIQIIQ", data, 0)
    if magic != FRAME_MAGIC or ver not in (1, 2) or w <= 0 or h <= 0:
        return None
    plane_bytes = w * h * 3
    slot_idx = (gen & 1) if ver == 2 else 0
    off = HEADER_BYTES + slot_idx * plane_bytes
    if off + plane_bytes > len(data):
        # Fallback to slot 0 if v1-sized file
        off = HEADER_BYTES
        if off + plane_bytes > len(data):
            return None
    rgb = data[off : off + plane_bytes]
    # 真っ黒（未描画）フレームは飾らない
    sample_step = max(3, (len(rgb) // 300) * 3)
    if max(rgb[::sample_step], default=0) < 12:
        return None
    return w, h, rgb


def downsample_rgb(rgb: bytes, src_w: int, src_h: int, dst_w: int = THUMB_W, dst_h: int = THUMB_H) -> bytes:
    """ゼロ外部依存のボックス平均（エリアサンプリング）で RGB24 を縮小する。"""
    if src_w == dst_w and src_h == dst_h and len(rgb) == dst_w * dst_h * 3:
        return rgb
    out = bytearray(dst_w * dst_h * 3)
    mv = memoryview(rgb)
    # 2x2 サブサンプリング（エリア平均）で高速かつギザギザを抑えて縮小
    for dy in range(dst_h):
        sy0 = (dy * src_h) // dst_h
        sy1 = min(src_h - 1, ((dy + 1) * src_h - 1) // dst_h)
        sya = sy0
        syb = (sy0 + sy1) // 2
        row_a = sya * src_w * 3
        row_b = syb * src_w * 3
        dst_row = dy * dst_w * 3
        for dx in range(dst_w):
            sx0 = (dx * src_w) // dst_w
            sx1 = min(src_w - 1, ((dx + 1) * src_w - 1) // dst_w)
            sxa = sx0 * 3
            sxb = ((sx0 + sx1) // 2) * 3
            ia, ib = row_a + sxa, row_a + sxb
            ic, id_ = row_b + sxa, row_b + sxb
            di = dst_row + dx * 3
            out[di] = (mv[ia] + mv[ib] + mv[ic] + mv[id_]) >> 2
            out[di + 1] = (mv[ia + 1] + mv[ib + 1] + mv[ic + 1] + mv[id_ + 1]) >> 2
            out[di + 2] = (mv[ia + 2] + mv[ib + 2] + mv[ic + 2] + mv[id_ + 2]) >> 2
    return bytes(out)


def record_completed_ornament(work, piece: dict, piece_num: int) -> dict | None:
    """完成した作品の最新ブラウザ絵をキャプチャし、オーナメント倉庫へ追加する。

    - 同じ `theme` の既存 `featured` があれば、古い方を `tier="mini"`（目立たない隅へちっこく移動）に降格し、
      新しい方を `tier="featured"` として飾る。
    """
    if not work or not christmas_ornament_mode(work):
        return None
    frame = read_browser_frame_rgb(work)
    if frame is None:
        return None
    src_w, src_h, rgb = frame
    thumb = downsample_rgb(rgb, src_w, src_h, THUMB_W, THUMB_H)

    theme = classify_ornament_theme(
        theme=str(piece.get("theme") or ""),
        goal=str(piece.get("goal") or ""),
        title_ja=str(piece.get("title_ja") or ""),
        subject=str(piece.get("subject") or ""),
    )
    label = (str(piece.get("title_ja") or piece.get("theme") or theme)).strip()[:28]

    odir = ornaments_dir(work)
    try:
        odir.mkdir(parents=True, exist_ok=True)
    except OSError:
        return None

    ts = int(time.time())
    safe_theme = re.sub(r"[^a-z0-9_]+", "_", theme.lower()).strip("_") or "orn"
    fname = f"orn_{piece_num:04d}_{ts}_{safe_theme[:16]}.rgb"
    fpath = odir / fname
    tmp_rgb = odir / f".{fname}.tmp"
    try:
        tmp_rgb.write_bytes(thumb)
        os.replace(tmp_rgb, fpath)
    except OSError:
        return None

    man = load_manifest(work)
    items: list[dict] = [dict(x) for x in man.get("items", []) if isinstance(x, dict) and x.get("file")]

    # テーマが被ったら、古い featured を mini（ちっこく目立たない場所）へ降格！
    demoted = 0
    for it in items:
        if it.get("tier") == "featured" and it.get("theme") == theme:
            it["tier"] = "mini"
            demoted += 1

    new_item = {
        "id": f"{piece_num:04d}_{ts}",
        "theme": theme,
        "label": label,
        "file": fname,
        "w": THUMB_W,
        "h": THUMB_H,
        "tier": "featured",
        "ts": ts,
    }
    items.append(new_item)

    # featured が上限を超えたら、一番古い featured を mini へ移す
    featured_idxs = [i for i, it in enumerate(items) if it.get("tier") == "featured"]
    while len(featured_idxs) > MAX_FEATURED:
        oldest_idx = featured_idxs.pop(0)
        items[oldest_idx]["tier"] = "mini"

    # mini が上限を超えたら、一番古い mini を間引いてディスクも掃除
    mini_idxs = [i for i, it in enumerate(items) if it.get("tier") == "mini"]
    drop_indices: set[int] = set()
    while len(mini_idxs) > MAX_MINI:
        drop_indices.add(mini_idxs.pop(0))
    if drop_indices:
        kept: list[dict] = []
        for idx, it in enumerate(items):
            if idx in drop_indices:
                try:
                    (odir / str(it.get("file") or "")).unlink(missing_ok=True)
                except OSError:
                    pass
            else:
                kept.append(it)
        items = kept

    man_out = {"version": 1, "updated_ts": ts, "items": items}
    mp = manifest_path(work)
    tmp_m = odir / ".manifest.json.tmp"
    try:
        tmp_m.write_text(json.dumps(man_out, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp_m, mp)
    except OSError:
        return None
    return {"item": new_item, "demoted": demoted, "featured_count": sum(1 for x in items if x.get("tier") == "featured"),
            "mini_count": sum(1 for x in items if x.get("tier") == "mini")}
