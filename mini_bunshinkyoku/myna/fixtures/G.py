from pathlib import Path

from PIL import Image


def draw_flag(unit: int = 30) -> Image.Image:
    """Draw a 16-by-10 flag with a blue cross on a yellow field."""
    width, height = 16 * unit, 10 * unit
    blue, yellow = "#006AA7", "#FECC00"
    field = Image.new("RGB", (width, height), yellow)
    field.paste(blue, (4 * unit, 0, 9 * unit, height))
    field.paste(blue, (0, 2 * unit, width, 8 * unit))
    return field


if __name__ == "__main__":
    draw_flag().save(Path(__file__).with_name("flag.png"))
