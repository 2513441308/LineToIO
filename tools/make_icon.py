"""绘制 LineToIO 盘龙环图标，输出窗口 PNG 和 Windows 多尺寸 ICO。"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "assets"
BRAND = "#5043C6"
INK = "#FFFFFF"


def draw_icon(size):
    # 以 100 为设计宽度，先放大绘制，再缩小平滑边缘。
    full = max(size * 4, 800)
    unit = full / 100
    canvas = Image.new("RGBA", (full, full))
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle((0, 0, full - 1, full - 1), radius=23 * unit, fill=BRAND)

    def coords(*values):
        return tuple(round(value * unit) for value in values)

    def shape(*commands, fill=INK):
        """两项为直线终点，六项为三次贝塞尔曲线的两个控制点和终点。"""
        points = []
        for command in commands:
            if len(command) == 2:
                points.append(command)
                continue
            x, y = points[-1]
            x1, y1, x2, y2, end_x, end_y = command
            for step in range(1, 41):
                t = step / 40
                s = 1 - t
                points.append((
                    s**3 * x + 3*s*s*t * x1 + 3*s*t*t * x2 + t**3 * end_x,
                    s**3 * y + 3*s*s*t * y1 + 3*s*t*t * y2 + t**3 * end_y,
                ))
        draw.polygon([coords(x, y) for x, y in points], fill=fill)

    small = size <= 24
    # 小尺寸加粗 I 的横画，放大龙眼，拉开龙吻与环尾的间隙。
    bar = 10 if small else 9
    draw.rounded_rectangle(coords(12, 23, 36, 23 + bar), radius=round(2 * unit), fill=INK)
    draw.rounded_rectangle(coords(18, 27, 30, 73), radius=round(unit), fill=INK)
    draw.rounded_rectangle(coords(12, 77 - bar, 36, 77), radius=round(2 * unit), fill=INK)

    gap = 3 if small else 0
    shape(
        (84, 33), (79, 25, 71, 21, 61, 21), (47, 21, 39, 33, 39, 50),
        (39, 68, 48, 79, 63, 79), (81, 79, 90, 64, 88, 44 + gap),
        (76, 48 + gap), (76, 60, 72, 68, 63, 68), (55, 68, 51, 61, 51, 50),
        (51, 40, 55, 32, 63, 32), (68, 32), (74, 39), (82, 41),
        (89, 36), (89, 30),
    )
    if small:
        shape((58, 28), (52, 12), (72, 24), (72, 30))
        shape((69, 27), (80, 31), (73, 34), fill=BRAND)
    else:
        shape((58, 28), (53, 14), (72, 24), (72, 30))
        shape((70, 28), (78, 31), (73, 33), fill=BRAND)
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
