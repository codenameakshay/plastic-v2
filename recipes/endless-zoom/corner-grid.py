#!/usr/bin/env python3
"""Normalized [0..1] grid overlay + hole coverage & extRect calculator for endless-zoom.

Usage:
  # Read normalized [0..1, 0..1] coordinates on a canvas-matched crop:
  python3 corner-grid.py photo.jpg --canvas 1080x1920 --out grid.png
  python3 corner-grid.py photo.jpg --canvas 1080x1920 --zoom 0.25,0.35,0.75,0.85 --out fine.png
  python3 corner-grid.py photo.jpg --canvas 1080x1920 --corners x0,y0,x1,y1,x2,y2,x3,y3 --out quad.png

  # Compute exact aspect-locked extRect for a child photo inside its host's hole,
  # or check coverage (prints "too tight" + smallest covering crop when it falls short):
  python3 corner-grid.py child.jpg --canvas 1080x1920 --hole ellipse:0.5,0.5,0.22,0.12 --check-coverage
  python3 corner-grid.py child.jpg --canvas 1080x1920 --hole polygon:0.1,0.2,0.9,0.2,0.9,0.7,0.1,0.7 --center 0.5,0.5 --check-coverage
  python3 corner-grid.py child.jpg --canvas 1080x1920 --hole superellipse:0.52,0.48,0.39,0.28,2.8 --ext-rect -0.36,-0.12,1.72,1.24 --check-coverage
"""
import argparse
import json
import math
import sys
from pathlib import Path

try:
    from PIL import Image, ImageDraw, ImageFont, ImageOps
except ImportError:
    print("Pillow is required: python3 -m pip install pillow", file=sys.stderr)
    sys.exit(2)


def cover_crop(img: Image.Image, target_w: int, target_h: int, center=(0.5, 0.5)) -> Image.Image:
    sw, sh = img.size
    target_ar = target_w / target_h
    src_ar = sw / sh
    if src_ar > target_ar:
        rw = sh * target_ar
        rh = sh
    else:
        rw = sw
        rh = sw / target_ar
    cx = max(rw * 0.5, min(sw - rw * 0.5, center[0] * sw))
    cy = max(rh * 0.5, min(sh - rh * 0.5, center[1] * sh))
    left = int(round(cx - rw * 0.5))
    top = int(round(cy - rh * 0.5))
    return img.crop((left, top, left + int(round(rw)), top + int(round(rh))))


def parse_hole(spec: str) -> dict:
    s = spec.strip()
    if s.startswith("{"):
        return json.loads(s)
    kind, rest = s.split(":", 1)
    vals = [float(v) for v in rest.split(",")]
    kind = kind.strip().lower()
    if kind == "ellipse":
        if len(vals) != 4:
            raise ValueError("ellipse expects cx,cy,rx,ry")
        return {"type": "ellipse", "cx": vals[0], "cy": vals[1], "rx": vals[2], "ry": vals[3]}
    if kind == "superellipse":
        if len(vals) not in (4, 5):
            raise ValueError("superellipse expects cx,cy,rx,ry[,power]")
        return {"type": "superellipse", "cx": vals[0], "cy": vals[1], "rx": vals[2], "ry": vals[3], "power": vals[4] if len(vals) == 5 else 2.8}
    if kind == "polygon":
        if len(vals) < 6 or len(vals) % 2 != 0:
            raise ValueError("polygon expects even list of x,y pairs (>= 3 points)")
        return {"type": "polygon", "points": [[vals[i], vals[i + 1]] for i in range(0, len(vals), 2)]}
    raise ValueError(f"unknown hole type: {kind}")


def pt_in_poly(px, py, pts):
    inside = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if ((yi > py) != (yj > py)) and (px < ((xj - xi) * (py - yi)) / (yj - yi or 1e-9) + xi):
            inside = not inside
        j = i
    return inside


def inscribed_rest(hole: dict, margin: float):
    t = hole["type"]
    if t == "ellipse":
        cx, cy, rx, ry = hole["cx"], hole["cy"], hole["rx"], hole["ry"]
        r = min(0.48, max(0.03, (1.0 / math.sqrt(1.0 / (rx * rx) + 1.0 / (ry * ry))) * margin))
        return cx, cy, r, cx - rx, cx + rx, cy - ry, cy + ry
    if t == "superellipse":
        cx, cy, rx, ry = hole["cx"], hole["cy"], hole["rx"], hole["ry"]
        p = hole.get("power", 2.8)
        r = min(0.48, max(0.03, ((rx ** (-p) + ry ** (-p)) ** (-1.0 / p)) * margin))
        return cx, cy, r, cx - rx, cx + rx, cy - ry, cy + ry
    pts = hole["points"]
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    cx, cy = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
    lo, hi = 0.01, 0.49
    for _ in range(28):
        mid = 0.5 * (lo + hi)
        if all(pt_in_poly(cx + dx, cy + dy, pts) for dx in (-mid, mid) for dy in (-mid, mid)):
            lo = mid
        else:
            hi = mid
    r = min(0.48, max(0.03, lo * margin))
    return cx, cy, r, x0, x1, y0, y1


def bad(message):
    print(message, file=sys.stderr)
    sys.exit(2)


def parse_canvas(spec: str):
    try:
        w, h = (int(v) for v in spec.lower().split("x"))
    except ValueError:
        w = h = 0
    if w < 1 or h < 1:
        bad(f"--canvas expects WxH, e.g. 1080x1920, not {spec!r}")
    return w, h


def parse_numbers(name: str, spec: str, count: int):
    try:
        vals = [float(v) for v in spec.split(",")]
    except ValueError:
        vals = []
    if len(vals) != count:
        bad(f"{name} expects {count} comma-separated numbers, not {spec!r}")
    return vals


def check_coverage(img_size, canvas_w: int, canvas_h: int, hole: dict, margin: float, center=(0.5, 0.5), ext_rect=None):
    sw, sh = img_size
    rest_ar = canvas_w / canvas_h
    cx, cy, r, x0, x1, y0, y1 = inscribed_rest(hole, margin)
    # Needed rectangle in the child's rest-crop normalized coordinates [0..1, 0..1]:
    need_x0 = (x0 - (cx - r)) / (2.0 * r)
    need_x1 = (x1 - (cx - r)) / (2.0 * r)
    need_y0 = (y0 - (cy - r)) / (2.0 * r)
    need_y1 = (y1 - (cy - r)) / (2.0 * r)
    need_w = need_x1 - need_x0
    need_h = need_y1 - need_y0
    need_ar = (need_w * canvas_w) / (need_h * canvas_h)

    # Available uncropped image extent relative to the largest rest crop centered at `center`:
    if sw / sh > rest_ar:
        rw, rh = sh * rest_ar, sh
    else:
        rw, rh = sw, sw / rest_ar
    rcx = max(rw * 0.5, min(sw - rw * 0.5, center[0] * sw))
    rcy = max(rh * 0.5, min(sh - rh * 0.5, center[1] * sh))
    rx0, ry0 = rcx - rw * 0.5, rcy - rh * 0.5
    nat_ext = [-rx0 / rw, -ry0 / rh, sw / rw, sh / rh]

    have = ext_rect if ext_rect is not None else nat_ext
    hx0, hy0, hx1, hy1 = have[0], have[1], have[0] + have[2], have[1] + have[3]
    ok = (hx0 <= need_x0 + 0.005) and (hx1 >= need_x1 - 0.005) and (hy0 <= need_y0 + 0.005) and (hy1 >= need_y1 - 0.005)

    # Smallest rest-crop zoom (Z >= 1) inside this photo whose real pixels cover the entire hole:
    need_z_l = (0.5 - need_x0) / max(1e-6, rcx / rw) if need_x0 < 0 else 1.0
    need_z_r = (need_x1 - 0.5) / max(1e-6, (sw - rcx) / rw) if need_x1 > 1.0 else 1.0
    need_z_t = (0.5 - need_y0) / max(1e-6, rcy / rh) if need_y0 < 0 else 1.0
    need_z_b = (need_y1 - 0.5) / max(1e-6, (sh - rcy) / rh) if need_y1 > 1.0 else 1.0
    min_zoom = max(1.0, need_z_l, need_z_r, need_z_t, need_z_b)

    print(f"Canvas: {canvas_w}x{canvas_h} | Image: {sw}x{sh} (AR={sw/sh:.3f}) | Rest crop center: ({center[0]:.3f},{center[1]:.3f})")
    print(f"Host hole inscribed rest: cx={cx:.4f} cy={cy:.4f} r={r:.4f} zoom={1/(2*r):.2f}x (margin={margin:.3f})")
    print(f"Need in child rest coords: [{need_x0:.4f}, {need_y0:.4f} .. {need_x1:.4f}, {need_y1:.4f}] (size {need_w:.3f}x{need_h:.3f}, hole AR={need_ar:.3f})")
    print(f"Have extRect:              [{hx0:.4f}, {hy0:.4f} .. {hx1:.4f}, {hy1:.4f}] (extRect={[round(v,5) for v in have]})")
    if ok:
        print("Coverage: OK")
        return True
    else:
        print("Coverage: too tight")
        small_rw = int(round(rw / min_zoom))
        small_rh = int(round(rh / min_zoom))
        if small_rw >= 320 and small_rh >= 320:
            s_ext = [
                round(0.5 - min_zoom * (rcx / rw), 5),
                round(0.5 - min_zoom * (rcy / rh), 5),
                round(min_zoom * (sw / rw), 5),
                round(min_zoom * (sh / rh), 5),
            ]
            print(f"Smallest crop inside this photo that covers the hole: {small_rw}x{small_rh} (rest zoom {min_zoom:.2f}x around center {center[0]:.3f},{center[1]:.3f})")
            print(f"Corresponding extRect (real pixels, zero pad): {s_ext}")
        else:
            print("Smallest covering crop would be too small (<320 px); use a wider/taller original photo.")
        return False


def load_font(size: int):
    for candidate in (
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Supplemental/Menlo.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
    ):
        try:
            return ImageFont.truetype(candidate, size)
        except OSError:
            pass
    return ImageFont.load_default()


def main():
    ap = argparse.ArgumentParser(description="Overlay a normalized [0..1] grid on an image and check hole coverage / extRect.")
    ap.add_argument("image", help="Path to source image")
    ap.add_argument("--out", "-o", help="Output PNG/JPG path (optional when only running --check-coverage)")
    ap.add_argument("--canvas", help="Optional WxH (e.g. 1080x1920) to match rest crop")
    ap.add_argument("--center", default="0.5,0.5", help="Normalized rest-crop center cx,cy (default 0.5,0.5)")
    ap.add_argument("--steps", type=int, default=10, help="Major grid divisions (default 10)")
    ap.add_argument("--max-side", type=int, default=1600, help="Resize longest side for viewing (default 1600)")
    ap.add_argument("--zoom", help="Optional normalized region x0,y0,x1,y1 to magnify for fine corner picking")
    ap.add_argument("--corners", help="Optional TL,TR,BR,BL as x0,y0,x1,y1,x2,y2,x3,y3 to preview a quad")
    ap.add_argument("--hole", help="Host hole spec: JSON or ellipse:cx,cy,rx,ry | superellipse:cx,cy,rx,ry,p | polygon:x0,y0,...")
    ap.add_argument("--margin", type=float, default=0.94, help="inscribeMargin for hole rest crop (default 0.94, max 0.999)")
    ap.add_argument("--ext-rect", help="Optional child extRect x,y,w,h in rest-crop coords to verify")
    ap.add_argument("--check-coverage", action="store_true", help="Check whether this image covers --hole (prints 'too tight' if not)")
    args = ap.parse_args()

    center = tuple(parse_numbers("--center", args.center, 2))
    if args.steps < 1:
        bad("--steps must be 1 or more")
    if args.out and Path(args.out).resolve() == Path(args.image).resolve():
        bad("--out is the source image; choose another file so the photo is not overwritten")
    img_raw = ImageOps.exif_transpose(Image.open(args.image))

    if args.check_coverage or args.hole:
        if not args.canvas or not args.hole:
            print("--check-coverage requires both --canvas WxH and --hole ...", file=sys.stderr)
            sys.exit(2)
        cw, ch = parse_canvas(args.canvas)
        try:
            hole = parse_hole(args.hole)
        except ValueError as e:
            bad(f"--hole: {e}")
        if hole.get("type") != "polygon" and min(hole.get("rx", 0), hole.get("ry", 0)) <= 0:
            bad("--hole: rx and ry must be above 0")
        ext = parse_numbers("--ext-rect", args.ext_rect, 4) if args.ext_rect else None
        ok = check_coverage(img_raw.size, cw, ch, hole, min(0.999, max(0.80, args.margin)), center=center, ext_rect=ext)
        if not args.out:
            sys.exit(0 if ok else 1)

    if not args.out:
        print("--out is required unless only using --check-coverage", file=sys.stderr)
        sys.exit(2)

    img = img_raw.convert("RGBA")
    if args.canvas:
        img = cover_crop(img, *parse_canvas(args.canvas), center=center)

    x_lo, y_lo, x_hi, y_hi = 0.0, 0.0, 1.0, 1.0
    if args.zoom:
        x_lo, y_lo, x_hi, y_hi = parse_numbers("--zoom", args.zoom, 4)
        if not (0 <= x_lo < x_hi <= 1 and 0 <= y_lo < y_hi <= 1):
            bad("--zoom expects x0,y0,x1,y1 inside 0..1 with x0 < x1 and y0 < y1")
        sw, sh = img.size
        img = img.crop((
            int(round(x_lo * sw)),
            int(round(y_lo * sh)),
            int(round(x_hi * sw)),
            int(round(y_hi * sh)),
        ))

    scale = min(1.0, args.max_side / max(img.size))
    if scale < 1.0:
        img = img.resize((int(round(img.width * scale)), int(round(img.height * scale))), Image.Resampling.LANCZOS)

    overlay = Image.new("RGBA", img.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)
    w, h = img.size
    font = load_font(max(14, int(min(w, h) * 0.022)))
    small_font = load_font(max(11, int(min(w, h) * 0.015)))

    def to_px(nx, ny):
        return ((nx - x_lo) / (x_hi - x_lo) * w, (ny - y_lo) / (y_hi - y_lo) * h)

    minor_n = args.steps * 2
    for i in range(minor_n + 1):
        v = i / minor_n
        if x_lo <= v <= x_hi:
            px, _ = to_px(v, y_lo)
            draw.line([(px, 0), (px, h)], fill=(0, 255, 220, 175) if i % 2 == 0 else (255, 255, 255, 70), width=2 if i % 2 == 0 else 1)
        if y_lo <= v <= y_hi:
            _, py = to_px(x_lo, v)
            draw.line([(0, py), (w, py)], fill=(0, 255, 220, 175) if i % 2 == 0 else (255, 255, 255, 70), width=2 if i % 2 == 0 else 1)

    for i in range(args.steps + 1):
        v = i / args.steps
        label = f"{v:.1f}" if args.steps == 10 else f"{v:.2f}"
        if x_lo <= v <= x_hi:
            px, _ = to_px(v, y_lo)
            tx = max(4, min(w - 42, px - 14))
            draw.rectangle([tx - 3, 4, tx + 34, 4 + font.size + 6], fill=(0, 0, 0, 185))
            draw.text((tx, 6), label, fill=(0, 255, 220, 255), font=font)
            draw.rectangle([tx - 3, h - font.size - 10, tx + 34, h - 4], fill=(0, 0, 0, 185))
            draw.text((tx, h - font.size - 8), label, fill=(0, 255, 220, 255), font=font)
        if y_lo <= v <= y_hi:
            _, py = to_px(x_lo, v)
            ty = max(4, min(h - font.size - 10, py - font.size // 2))
            draw.rectangle([4, ty - 2, 42, ty + font.size + 4], fill=(0, 0, 0, 185))
            draw.text((7, ty), label, fill=(255, 220, 80, 255), font=font)
            draw.rectangle([w - 44, ty - 2, w - 4, ty + font.size + 4], fill=(0, 0, 0, 185))
            draw.text((w - 41, ty), label, fill=(255, 220, 80, 255), font=font)

    if args.zoom:
        step = 0.05 if (x_hi - x_lo) <= 0.4 else 0.1
        kx = int(round(x_lo / step))
        while kx * step <= x_hi + 1e-6:
            nx = round(kx * step, 4)
            ky = int(round(y_lo / step))
            while ky * step <= y_hi + 1e-6:
                ny = round(ky * step, 4)
                px, py = to_px(nx, ny)
                if 36 < px < w - 50 and 24 < py < h - 24:
                    txt = f"{nx:.2f},{ny:.2f}"
                    draw.rectangle([px + 4, py + 4, px + 4 + len(txt) * (small_font.size * 0.62) + 4, py + small_font.size + 8], fill=(0, 0, 0, 150))
                    draw.text((px + 6, py + 5), txt, fill=(255, 255, 255, 220), font=small_font)
                ky += 1
            kx += 1

    if args.corners:
        vals = parse_numbers("--corners", args.corners, 8)
        pts = [to_px(vals[i], vals[i + 1]) for i in range(0, 8, 2)]
        draw.polygon(pts, fill=(255, 64, 129, 55), outline=(255, 64, 129, 255))
        draw.line(pts + [pts[0]], fill=(255, 64, 129, 255), width=4)
        for name, (px, py) in zip(("TL", "TR", "BR", "BL"), pts):
            draw.ellipse([px - 8, py - 8, px + 8, py + 8], fill=(255, 64, 129, 255), outline=(255, 255, 255, 255), width=2)
            draw.text((px + 10, py - 10), name, fill=(255, 255, 255, 255), font=font)

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    result = Image.alpha_composite(img, overlay)
    if out_path.suffix.lower() in (".jpg", ".jpeg"):
        result = result.convert("RGB")
    result.save(out_path, quality=92)
    print(f"wrote {out_path} ({result.width}x{result.height})")


if __name__ == "__main__":
    main()
