"""スウェーデンの国旗を描く。実行には Python と Pillow が必要。"""

from pathlib import Path

from PIL import Image


def draw_flag(unit: int = 30) -> Image.Image:
    """横 16 単位、縦 10 単位。unit は 1 単位あたりのピクセル数。"""
    if unit < 1:
        raise ValueError("unit は正の整数を指定してください")
    width, height = 16 * unit, 10 * unit
    flag = Image.new("RGB", (width, height), "#006AA7")
    yellow = "#FECC00"
    flag.paste(yellow, (5 * unit, 0, 7 * unit, height))
    flag.paste(yellow, (0, 4 * unit, width, 6 * unit))
    return flag


if __name__ == "__main__":
    draw_flag().save(Path(__file__).with_name("flag.png"))
