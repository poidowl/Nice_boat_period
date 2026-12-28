"""フィンランド国旗を描き、このファイルと同じ場所に保存する。"""
from pathlib import Path

from PIL import Image


def finland(unit: int = 30) -> Image.Image:
    """横 18 単位、縦 11 単位の国旗を返す。"""
    blue = "#002F6C"
    flag = Image.new("RGB", (18 * unit, 11 * unit), "white")
    flag.paste(blue, (5 * unit, 0, 8 * unit, flag.height))
    flag.paste(blue, (0, 4 * unit, flag.width, 7 * unit))
    return flag


if __name__ == "__main__":
    finland().save(Path(__file__).with_name("flag.png"))
