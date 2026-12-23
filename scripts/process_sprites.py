import os
from collections import deque
from PIL import Image, ImageFilter

SRC_DIR = r"d:\private_project\widget\sprites"
OUT_DIR = r"d:\private_project\widget\public\sprites"
ICON_PATH = r"d:\private_project\widget\app-icon.png"

CHARACTERS = [
    ("chiikawa", "chiikawa_santa_spritesheet.jpg"),
    ("hachiware", "hachiware_santa_spritesheet.jpg"),
    ("usagi", "usagi_santa_spritesheet.jpg"),
    ("shisa", "shisa_santa_spritesheet.jpg"),
    ("momonga", "momonga_santa_spritesheet.jpg"),
    ("kani", "kani_santa_spritesheet.jpg"),
    ("rakko", "rakko_santa_spritesheet.jpg"),
    ("rakko_parfait", "rakko_parfait_spritesheet.jpg"),
    ("usagi_rap", "usagi_rap_spritesheet.jpg"),
]

CELL_OUT = 256
COLS = 4
ROWS = 2


def is_bg_pixel(r: int, g: int, b: int) -> bool:
    # Near-white background threshold (stops cleanly at warm brown outlines)
    return r >= 236 and g >= 236 and b >= 236 and (max(r, g, b) - min(r, g, b)) <= 16


def remove_bg_floodfill(cell_img: Image.Image, seal_gaps: bool = False) -> Image.Image:
    rgba = cell_img.convert("RGBA")
    w, h = rgba.size
    px = rgba.load()

    if seal_gaps:
        # Precise two-stage closing for Momonga:
        # 1) Tiny micro-gap closing (r=4) seals 2-5px hand-drawn breaks under ears/temples
        #    without filling any concave background pockets around ears, beret, or tail.
        # 2) Larger cheek-whisker closing (r=15, erode=14) strictly inside the two cheek
        #    whisker zones seals the fluffy cheek fur while keeping the outer silhouette crisp.
        def is_blush(r: int, g: int, b: int) -> bool:
            return r >= 225 and 165 <= g <= 215 and 175 <= b <= 225 and (r - g) >= 20

        def close_dark_strokes(x0: int, y0: int, x1: int, y1: int, r_seal: int, er_r: int, barrier):
            offs = [
                (dx, dy)
                for dy in range(-r_seal, r_seal + 1)
                for dx in range(-r_seal, r_seal + 1)
                if dx * dx + dy * dy <= r_seal * r_seal
            ]
            er_offs = [
                (dx, dy)
                for dy in range(-er_r, er_r + 1)
                for dx in range(-er_r, er_r + 1)
                if dx * dx + dy * dy <= er_r * er_r
            ]
            zw, zh = x1 - x0 + 1, y1 - y0 + 1
            dil = [[False] * zw for _ in range(zh)]
            for y in range(y0, y1 + 1):
                for x in range(x0, x1 + 1):
                    r, g, b, _ = px[x, y]
                    if r < 140 and g < 120 and b < 115:
                        lx0, ly0 = x - x0, y - y0
                        for dx, dy in offs:
                            nx, ny = lx0 + dx, ly0 + dy
                            if 0 <= nx < zw and 0 <= ny < zh:
                                dil[ny][nx] = True
            for yy in range(zh):
                for xx in range(zw):
                    if dil[yy][xx]:
                        ok = True
                        for dx, dy in er_offs:
                            nx, ny = xx + dx, yy + dy
                            if nx < 0 or nx >= zw or ny < 0 or ny >= zh or not dil[ny][nx]:
                                ok = False
                                break
                        if ok:
                            barrier[y0 + yy][x0 + xx] = True

        blush_pts = []
        for y in range(int(h * 0.28), int(h * 0.74)):
            for x in range(w):
                r, g, b, _ = px[x, y]
                if is_blush(r, g, b):
                    blush_pts.append((x, y))

        if blush_pts:
            mid_x = (min(p[0] for p in blush_pts) + max(p[0] for p in blush_pts)) / 2.0
            left_b = [p for p in blush_pts if p[0] < mid_x]
            right_b = [p for p in blush_pts if p[0] >= mid_x]
            lx = sum(p[0] for p in left_b) // max(1, len(left_b))
            ly = sum(p[1] for p in left_b) // max(1, len(left_b))
            rx = sum(p[0] for p in right_b) // max(1, len(right_b))
            ry = sum(p[1] for p in right_b) // max(1, len(right_b))
        else:
            lx, ly, rx, ry = w // 3, h // 2, 2 * w // 3, h // 2

        barrier = [[False] * w for _ in range(h)]
        for y in range(h):
            for x in range(w):
                r, g, b, _ = px[x, y]
                if not is_bg_pixel(r, g, b):
                    barrier[y][x] = True

        close_dark_strokes(0, 0, w - 1, h - 1, 4, 4, barrier)
        zones = [
            (max(0, lx - 74), max(0, ly - 48), min(w - 1, lx - 8), min(h - 1, ly + 46)),
            (max(0, rx + 8),  max(0, ry - 48), min(w - 1, rx + 74), min(h - 1, ry + 46)),
        ]
        for x0, y0, x1, y1 in zones:
            close_dark_strokes(x0, y0, x1, y1, 15, 14, barrier)

        visited = [[False] * w for _ in range(h)]
        q = deque()
        for x in range(w):
            for y in (0, h - 1):
                if not visited[y][x] and not barrier[y][x]:
                    visited[y][x] = True
                    q.append((x, y))
        for y in range(h):
            for x in (0, w - 1):
                if not visited[y][x] and not barrier[y][x]:
                    visited[y][x] = True
                    q.append((x, y))

        while q:
            x, y = q.popleft()
            px[x, y] = (255, 255, 255, 0)
            for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if 0 <= nx < w and 0 <= ny < h and not visited[ny][nx] and not barrier[ny][nx]:
                    visited[ny][nx] = True
                    q.append((nx, ny))
    else:
        visited = [[False] * w for _ in range(h)]
        q = deque()

        # Seed from all 4 edges of the cell
        for x in range(w):
            for y in (0, h - 1):
                r, g, b, _ = px[x, y]
                if not visited[y][x] and is_bg_pixel(r, g, b):
                    visited[y][x] = True
                    q.append((x, y))
        for y in range(h):
            for x in (0, w - 1):
                r, g, b, _ = px[x, y]
                if not visited[y][x] and is_bg_pixel(r, g, b):
                    visited[y][x] = True
                    q.append((x, y))

        while q:
            x, y = q.popleft()
            px[x, y] = (255, 255, 255, 0)
            for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if 0 <= nx < w and 0 <= ny < h and not visited[ny][nx]:
                    r, g, b, _ = px[nx, ny]
                    if is_bg_pixel(r, g, b):
                        visited[ny][nx] = True
                        q.append((nx, ny))

    # Soften 1px anti-aliased bright fringe adjacent to transparent pixels
    fringe_updates = []
    for y in range(1, h - 1):
        for x in range(1, w - 1):
            r, g, b, a = px[x, y]
            if a == 0:
                continue
            # Check if adjacent to transparent pixel
            if (
                px[x - 1, y][3] == 0
                or px[x + 1, y][3] == 0
                or px[x, y - 1][3] == 0
                or px[x, y + 1][3] == 0
            ):
                lum = (r + g + b) / 3.0
                if lum > 210 and (max(r, g, b) - min(r, g, b)) < 25:
                    new_a = int(max(0, min(255, (245 - lum) * 6)))
                    fringe_updates.append((x, y, (r, g, b, new_a)))

    for x, y, val in fringe_updates:
        px[x, y] = val

    return rgba


def process_sheet(name: str, filename: str):
    src_path = os.path.join(SRC_DIR, filename)
    img = Image.open(src_path).convert("RGB")
    w, h = img.size
    cell_w = w // COLS
    cell_h = h // ROWS

    # Extract and remove background for all 8 cells
    cells = []
    max_dim = 1
    for row in range(ROWS):
        for col in range(COLS):
            box = (col * cell_w, row * cell_h, (col + 1) * cell_w, (row + 1) * cell_h)
            cell = img.crop(box)
            cleaned = remove_bg_floodfill(cell, seal_gaps=(name == "momonga"))
            bbox = cleaned.getbbox()
            if bbox:
                cropped = cleaned.crop(bbox)
                max_dim = max(max_dim, cropped.width, cropped.height)
                cells.append((row, col, cropped))
            else:
                cells.append((row, col, cleaned))

    # Scale uniformly per character so character size stays consistent across all 8 frames
    pad = 16
    target_inner = CELL_OUT - pad * 2
    scale = target_inner / float(max_dim)

    sheet = Image.new("RGBA", (CELL_OUT * COLS, CELL_OUT * ROWS), (0, 0, 0, 0))
    for row, col, cropped in cells:
        nw = max(1, int(round(cropped.width * scale)))
        nh = max(1, int(round(cropped.height * scale)))
        resized = cropped.resize((nw, nh), Image.Resampling.LANCZOS)

        # Center horizontally, bottom-align vertically (with pad) for crisp ground contact
        ox = col * CELL_OUT + (CELL_OUT - nw) // 2
        oy = row * CELL_OUT + (CELL_OUT - pad - nh)
        sheet.alpha_composite(resized, (ox, oy))

    os.makedirs(OUT_DIR, exist_ok=True)
    out_path = os.path.join(OUT_DIR, f"{name}.png")
    sheet.save(out_path, "PNG")
    print(f"Saved {out_path} ({sheet.size})")

    # Save Chiikawa's happy jump frame (row 1, col 2) as app icon (512x512)
    if name == "chiikawa":
        for row, col, cropped in cells:
            if row == 1 and col == 2:
                icon = Image.new("RGBA", (512, 512), (0, 0, 0, 0))
                iscale = 440.0 / max(cropped.width, cropped.height)
                iw = int(round(cropped.width * iscale))
                ih = int(round(cropped.height * iscale))
                icrop = cropped.resize((iw, ih), Image.Resampling.LANCZOS)
                icon.alpha_composite(icrop, ((512 - iw) // 2, (512 - ih) // 2))
                icon.save(ICON_PATH, "PNG")
                print(f"Saved app icon: {ICON_PATH}")


if __name__ == "__main__":
    for name, fname in CHARACTERS:
        process_sheet(name, fname)
