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
        # Build binary mask of non-bg pixels, dilate to seal whisker/fur gaps,
        # flood-fill exterior on the dilated mask, then restore exterior.
        mask = Image.new("L", (w, h), 0)
        mpx = mask.load()
        for y in range(h):
            for x in range(w):
                r, g, b, _ = px[x, y]
                if not is_bg_pixel(r, g, b):
                    mpx[x, y] = 255
        # Seal gaps up to ~16px wide (Momonga's fluffy cheek whiskers)
        sealed = mask.filter(ImageFilter.MaxFilter(19))
        spx = sealed.load()

        # Flood-fill outside the sealed silhouette
        ext = [[False] * w for _ in range(h)]
        q = deque()
        for x in range(w):
            for y in (0, h - 1):
                if not ext[y][x] and spx[x, y] == 0:
                    ext[y][x] = True
                    q.append((x, y))
        for y in range(h):
            for x in (0, w - 1):
                if not ext[y][x] and spx[x, y] == 0:
                    ext[y][x] = True
                    q.append((x, y))
        while q:
            x, y = q.popleft()
            for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if 0 <= nx < w and 0 <= ny < h and not ext[ny][nx] and spx[nx, ny] == 0:
                    ext[ny][nx] = True
                    q.append((nx, ny))

        # Interior = not ext, then erode back by 9px so we don't keep a white halo,
        # while still keeping the filled face/body completely opaque!
        interior = Image.new("L", (w, h), 255)
        ipx = interior.load()
        for y in range(h):
            for x in range(w):
                if ext[y][x]:
                    ipx[x, y] = 0
        interior = interior.filter(ImageFilter.MinFilter(19))
        ipx = interior.load()

        # Final background = pixels that are bg AND outside the eroded interior
        visited = [[False] * w for _ in range(h)]
        q = deque()
        for y in range(h):
            for x in range(w):
                if ipx[x, y] == 0:
                    r, g, b, _ = px[x, y]
                    if is_bg_pixel(r, g, b):
                        visited[y][x] = True
                        px[x, y] = (255, 255, 255, 0)
                        q.append((x, y))
        # Also trim remaining bg pockets touching the erased area that aren't sealed inside the face
        while q:
            x, y = q.popleft()
            for nx, ny in ((x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)):
                if 0 <= nx < w and 0 <= ny < h and not visited[ny][nx] and ipx[nx, ny] == 0:
                    r, g, b, _ = px[nx, ny]
                    if is_bg_pixel(r, g, b):
                        visited[ny][nx] = True
                        px[nx, ny] = (255, 255, 255, 0)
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
