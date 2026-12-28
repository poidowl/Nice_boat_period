"""Draw the Swedish flag in 16 by 10 units."""
from pathlib import Path

from PIL import Image


def draw_flag(unit=30):
    flag = Image.new("RGB", (16 * unit, 10 * unit), "#006aa7")
    yellow = "#fecc00"
    flag.paste(yellow, (5 * unit, 0, 7 * unit, flag.height))
    flag.paste(yellow, (0, 4 * unit, flag.width, 6 * unit))
    return flag


if __name__ == "__main__":
    draw_flag().save(Path(__file__).with_suffix(".png"))
