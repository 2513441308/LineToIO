"""生成 LineToIO 应用图标：两个流程节点和一条折线箭头。

产物：assets/icon.ico（多尺寸，嵌 exe 资源）、assets/icon.png（512，窗口图标源）。
只用 Pillow 标准绘图，4 倍超采样后缩放，边缘平滑。
"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "assets"
BRAND = (0x69, 0x65, 0xDB)
BRAND_DARK = (0x47, 0x41, 0xB9)
INK = "#FFFFFF"
DESTINATION = "#DAD8FF"
SCALE = 4


def draw_icon(size):
    full = size * SCALE
    unit = full / 100

    def coords(*values):
        return tuple(round(value * unit) for value in values)

    canvas = Image.new("RGBA", (full, full))
    draw = ImageDraw.Draw(canvas)
    for y in range(full):
        color = tuple(
            round(start + (end - start) * y / (full - 1))
            for start, end in zip(BRAND, BRAND_DARK)
        )
        draw.line((0, y, full - 1, y), fill=color)
    mask = Image.new("L", canvas.size)
    ImageDraw.Draw(mask).rounded_rectangle(
        coords(2, 2, 98, 98), radius=round(23 * unit), fill=255
    )
    canvas.putalpha(mask)

    stroke = round(6 * unit)
    # 空心起点、实心终点和折线在 16 像素下仍有不同的轮廓。
    draw.rounded_rectangle(
        coords(16, 22, 45, 44), radius=round(5 * unit), outline=INK, width=stroke
    )
    draw.line(coords(43, 33, 64, 33, 70, 39, 70, 52), fill=INK, width=stroke, joint="curve")
    draw.polygon(coords(61, 48, 79, 48, 70, 58), fill=INK)
    draw.rounded_rectangle(
        coords(55, 58, 85, 79), radius=round(5 * unit), fill=DESTINATION
    )
    return canvas.resize((size, size), Image.Resampling.LANCZOS)


def main():
    draw_icon(512).save(OUT / "icon.png")
    sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    draws = [draw_icon(s) for s in sizes]
    draws[0].save(
        OUT / "icon.ico",
        sizes=[(s, s) for s in sizes],
        append_images=draws[1:],
    )
    print("wrote assets/icon.png and assets/icon.ico")


if __name__ == "__main__":
    main()
