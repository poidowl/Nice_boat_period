from pathlib import Path

from PIL import Image


def draw_flag():
    width, height = 420, 300
    red = "#C8102E"
    flag = Image.new("RGB", (width, height), "#F2E5CB")
    flag.paste(red, (165, 0, 220, height))
    flag.paste(red, (0, 90, width, 200))
    return flag


if __name__ == "__main__":
    draw_flag().save(Path(__file__).with_name("flag.png"))
