"""スウェーデン国旗を描き、スクリプトと同じ場所に保存する。"""

from pathlib import Path

from PIL import Image


def draw_flag(unit: int = 30) -> Image.Image:
    """縦横の比は 10 対 16。unit は 1 目盛りのピクセル数。"""
    width, height = 16 * unit, 10 * unit
    flag = Image.new("RGB", (width, height), "#006AA7")
    gold = "#FECC00"
    flag.paste(gold, (5 * unit, 0, 7 * unit, height))
    flag.paste(gold, (0, 4 * unit, width, 6 * unit))
    return flag


if __name__ == "__main__":
    draw_flag().save(Path(__file__).with_name("flag.png"))
