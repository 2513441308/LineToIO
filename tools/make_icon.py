"""生成 LineToIO 应用图标：圆角方块 + 两个流程节点 + 连接箭头。

产物：assets/icon.ico（多尺寸，嵌 exe 资源）、assets/icon.png（512，窗口图标源）。
只用 Pillow 标准绘图，4 倍超采样后缩放，边缘平滑。
"""

import math
import os

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets")
BRAND = (0x69, 0x65, 0xDB)
BRAND_DARK = (0x44, 0x40, 0xBF)
WHITE = (255, 255, 255, 255)

S = 1024
SCALE = 4
FULL = S * SCALE


def draw_icon(size):
    canvas = Image.new("RGBA", (FULL, FULL), (0, 0, 0, 0))
    d = ImageDraw.Draw(canvas)
    u = FULL / 100.0

    # 背景：竖直渐变，顶亮底深。
    for i in range(FULL):
        t = i / FULL
        color = (
            int(BRAND[0] + (BRAND_DARK[0] - BRAND[0]) * t),
            int(BRAND[1] + (BRAND_DARK[1] - BRAND[1]) * t),
            int(BRAND[2] + (BRAND_DARK[2] - BRAND[2]) * t),
            255,
        )
        d.rectangle([0, i, FULL, i + 1], fill=color)
    mask = Image.new("L", (FULL, FULL), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        [0, 0, FULL - 1, FULL - 1], radius=22 * u, fill=255
    )
    canvas.putalpha(mask)

    lw = int(3.4 * u)
    # 两个节点沿对角线排开，中间留出完整箭头行程。
    n1 = [13 * u, 20 * u, 50 * u, 42 * u]
    n2 = [50 * u, 60 * u, 87 * u, 82 * u]
    for box in (n1, n2):
        d.rounded_rectangle(box, radius=6 * u, outline=WHITE, width=lw)

    # 起点在节点 1 的下边中点，终点落在节点 2 的上边中点：箭头正好接上，不压线。
    x1, y1 = (n1[0] + n1[2]) / 2, n1[3]
    x2, y2 = (n2[0] + n2[2]) / 2, n2[1]
    ang = math.atan2(y2 - y1, x2 - x1)
    head = 13 * u
    # 线体停在箭头底部，避免线头从箭头尖露出去。
    bx, by = x2 - head * 0.75 * math.cos(ang), y2 - head * 0.75 * math.sin(ang)
    d.line([x1, y1, bx, by], fill=WHITE, width=lw)
    spread = math.radians(148)
    d.polygon(
        [
            (x2, y2),
            (x2 + head * math.cos(ang + spread), y2 + head * math.sin(ang + spread)),
            (x2 + head * math.cos(ang - spread), y2 + head * math.sin(ang - spread)),
        ],
        fill=WHITE,
    )

    return canvas.resize((size, size), Image.LANCZOS)


def main():
    os.makedirs(OUT, exist_ok=True)
    draw_icon(512).save(os.path.join(OUT, "icon.png"), "PNG")
    sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    draws = [draw_icon(s) for s in sizes]
    draws[0].save(
        os.path.join(OUT, "icon.ico"),
        format="ICO",
        sizes=[(s, s) for s in sizes],
    )
    print("wrote assets/icon.png and assets/icon.ico")


if __name__ == "__main__":
    main()
