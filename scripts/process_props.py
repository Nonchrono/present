import os
from collections import deque
from PIL import Image

BRAIN_DIR = r"C:\Users\admin\.gemini\antigravity\brain\6c061ace-475c-40a0-b90f-eb6efa9d8d95"
TREE_SRC = os.path.join(BRAIN_DIR, "kawaii_christmas_tree_prop_1797924554636.jpg")
GIFTS_SRC = os.path.join(BRAIN_DIR, "christmas_gift_boxes_sheet_1797924556867.jpg")
OUT_DIR = r"d:\private_project\widget\public\props"


def is_bg(r: int, g: int, b: int) -> bool:
    return r >= 236 and g >= 236 and b >= 236 and (max(r, g, b) - min(r, g, b)) <= 18


def remove_bg(img: Image.Image) -> Image.Image:
    rgba = img.convert("RGBA")
    w, h = rgba.size
    px = rgba.load()
    visited = [[False] * w for _ in range(h)]
    q = deque()

    for x in range(w):
        for y in (0, h - 1):
            r, g, b, _ = px[x, y]
            if not visited[y][x] and is_bg(r, g, b):
                visited[y][x] = True
                q.append((x, y))
    for y in range(h):
        for x in (0, w - 1):
            r, g, b, _ = px[x, y]
            if not visited[y][x] and is_bg(r, g, b):
                visited[y][x] = True
                q.append((x, y))

    while q:
        x, y = q.popleft()
        px[x, y] = (255, 255, 255, 0)
        for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
            if 0 <= nx < w and 0 <= ny < h and not visited[ny][nx]:
                r, g, b, _ = px[nx, ny]
                if is_bg(r, g, b):
                    visited[ny][nx] = True
                    q.append((nx, ny))

    # Soften 1px bright anti-aliased fringe
    updates = []
    for y in range(1, h - 1):
        for x in range(1, w - 1):
            r, g, b, a = px[x, y]
            if a == 0:
                continue
            if (
                px[x - 1, y][3] == 0
                or px[x + 1, y][3] == 0
                or px[x, y - 1][3] == 0
                or px[x, y + 1][3] == 0
            ):
                lum = (r + g + b) / 3.0
                if lum > 215 and (max(r, g, b) - min(r, g, b)) < 25:
                    new_a = int(max(0, min(255, (245 - lum) * 6)))
                    updates.append((x, y, (r, g, b, new_a)))
    for x, y, val in updates:
        px[x, y] = val

    bbox = rgba.getbbox()
    return rgba.crop(bbox) if bbox else rgba


def main():
    os.makedirs(OUT_DIR, exist_ok=True)

    # Process Christmas Tree (max height 512px)
    tree = remove_bg(Image.open(TREE_SRC).convert("RGB"))
    scale = 512.0 / max(tree.width, tree.height)
    tree = tree.resize(
        (int(round(tree.width * scale)), int(round(tree.height * scale))),
        Image.Resampling.LANCZOS,
    )
    tree_out = os.path.join(OUT_DIR, "tree.png")
    tree.save(tree_out, "PNG")
    print(f"Saved {tree_out} ({tree.size})")

    # Process 3 Gift Boxes (1 row x 3 columns)
    gifts_sheet = Image.open(GIFTS_SRC).convert("RGB")
    gw, gh = gifts_sheet.size
    col_w = gw // 3
    for i in range(3):
        cell = gifts_sheet.crop((i * col_w, 0, (i + 1) * col_w, gh))
        gift = remove_bg(cell)
        gscale = 256.0 / max(gift.width, gift.height)
        gift = gift.resize(
            (int(round(gift.width * gscale)), int(round(gift.height * gscale))),
            Image.Resampling.LANCZOS,
        )
        out_path = os.path.join(OUT_DIR, f"gift_{i + 1}.png")
        gift.save(out_path, "PNG")
        print(f"Saved {out_path} ({gift.size})")


if __name__ == "__main__":
    main()
