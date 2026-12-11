"""Draws the pictures in the README from the CSV files the readme_data example writes.

    cargo run --release --example readme_data -- carta 2026-12-14 data
    python scripts/readme_images.py data carta docs/img

The second argument is the unzipped CARTA feed; only its shapes.txt is read, for the grey street
network behind the map. Needs Pillow.
"""

import csv
import math
import sys
from collections import defaultdict
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

BACKGROUND = (22, 23, 27)
PANEL = (32, 33, 38)
LINE = (58, 60, 67)
TEXT = (230, 230, 230)
MUTED = (154, 156, 163)
DIM = (92, 94, 101)
ORANGE = (230, 159, 0)
BLUE = (63, 155, 208)
GREEN = (0, 158, 115)
RED = (229, 96, 58)

# Plan 0 is the one with a buffer, plan 1 the fastest on paper with no buffer.
PLAN_COLOUR = {0: BLUE, 1: ORANGE}
PLAN_NAME = {0: "planned with a 2 min buffer", 1: "fastest on paper, no buffer"}

FONTS = Path("/usr/share/fonts/opentype/inter")
S = 2


def font(weight, size):
    for path in (FONTS / f"Inter-{weight}.otf", Path(f"Inter-{weight}.otf")):
        if path.exists():
            return ImageFont.truetype(str(path), round(size * S))
    return ImageFont.load_default(round(size * S))


def hexc(rgb):
    return "#%02x%02x%02x" % rgb


def canvas(w, h):
    img = Image.new("RGB", (w * S, h * S), BACKGROUND)
    return img, ImageDraw.Draw(img)


def save(img, w, h, path):
    img.resize((w, h), Image.Resampling.LANCZOS).save(path, optimize=True)


def read(path):
    with open(path, newline="", encoding="utf-8-sig") as f:
        return list(csv.DictReader(f))


def clock(t):
    return f"{t // 3600}:{t % 3600 // 60:02d}"


# ---------------------------------------------------------------------------------------------
# The map
# ---------------------------------------------------------------------------------------------


def legs_of(plans):
    legs = defaultdict(list)
    meta = {}
    for r in plans:
        p, l = int(r["plan"]), int(r["leg"])
        legs[(p, l)].append((float(r["lat"]), float(r["lon"])))
        meta[(p, l)] = (r["kind"], r["route"])
    return legs, meta


def street_map(plans, feed, out, w=1280, h=720, name="map.png", banner_mode=False):
    legs, meta = legs_of(plans)
    pts = [pt for v in legs.values() for pt in v]
    lat0 = sum(p[0] for p in pts) / len(pts)
    kx = math.cos(math.radians(lat0))
    lats, lons = [p[0] for p in pts], [p[1] for p in pts]
    pad = 0.18
    span_lon = (max(lons) - min(lons)) * kx
    span_lat = max(lats) - min(lats)
    # Fit the plans in the frame with some room around them, keeping the aspect.
    frame_w, frame_h = (w * 0.62, h * 0.86) if not banner_mode else (w * 0.42, h * 0.8)
    scale = min(frame_w / (span_lon * (1 + 2 * pad)), frame_h / (span_lat * (1 + 2 * pad)))
    cx_lon, cy_lat = (max(lons) + min(lons)) / 2, (max(lats) + min(lats)) / 2
    ox = w * (0.36 if not banner_mode else 0.74)
    oy = h * 0.5

    def xy(lat, lon):
        return ((ox + (lon - cx_lon) * kx * scale) * S, (oy - (lat - cy_lat) * scale) * S)

    img, d = canvas(w, h)
    shapes = defaultdict(list)
    with open(feed / "shapes.txt", newline="", encoding="utf-8-sig") as f:
        for r in csv.DictReader(f):
            shapes[r["shape_id"]].append((int(r["shape_pt_sequence"]), float(r["shape_pt_lat"]), float(r["shape_pt_lon"])))
    for pts_ in shapes.values():
        pts_.sort()
        d.line([xy(a, b) for _, a, b in pts_], fill=(44, 46, 52), width=round(2 * S))

    # The plans, the no-buffer one first so the shared route 10 shows both side by side.
    for p in (1, 0):
        colour = PLAN_COLOUR[p]
        shift = (4 if p == 0 else -4) * S
        for (pp, l), line in sorted(legs.items()):
            if pp != p:
                continue
            kind, _ = meta[(pp, l)]
            seq = [(x + shift, y - shift) for x, y in (xy(*q) for q in line)]
            if kind == "walk":
                # Dotted: one dot every few pixels along the walk.
                for (x0, y0), (x1, y1) in zip(seq, seq[1:]):
                    n = max(1, int(math.hypot(x1 - x0, y1 - y0) / (9 * S)))
                    for k in range(n + 1):
                        x, y = x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n
                        r = 2.6 * S
                        d.ellipse((x - r, y - r, x + r, y + r), fill=colour)
            else:
                d.line(seq, fill=colour, width=round(5 * S), joint="curve")

    # Origin, destination and the change stop of each plan.
    first = legs[(0, 0)][0]
    last = legs[(0, max(l for p, l in legs if p == 0))][-1]
    for (lat, lon), label in [(first, "start, 10:00"), (last, "Dodson & Bragg")]:
        x, y = xy(lat, lon)
        r = 9 * S
        d.ellipse((x - r, y - r, x + r, y + r), fill=TEXT, outline=BACKGROUND, width=3 * S)
        if not banner_mode:
            d.text((x + 14 * S, y), label, font=font("Medium", 16), fill=TEXT, anchor="lm")

    if not banner_mode:
        changes = {0: ("Willow & Oak", "13 min to spare on paper", "made in 1,999 of 2,000 runs"),
                   1: ("Market & Courthouse", "1.6 min to spare on paper", "made in 1,190 of 2,000 runs")}
        for p, (stop, slack, made) in changes.items():
            rides = [l for (pp, l), m in meta.items() if pp == p and m[0] == "ride"]
            where = legs[(p, rides[-1])][0]
            x, y = xy(*where)
            r = 11 * S
            d.ellipse((x - r, y - r, x + r, y + r), outline=PLAN_COLOUR[p], width=4 * S, fill=BACKGROUND)
            # The downtown change sits near the left edge, so its label goes above the loop.
            tx, ty = (x + 22 * S, y) if p == 0 else (x - 14 * S, y - 96 * S)
            d.text((tx, ty - 22 * S), f"change at {stop}", font=font("Medium", 16), fill=TEXT, anchor="lm")
            d.text((tx, ty), slack, font=font("Regular", 14), fill=MUTED, anchor="lm")
            d.text((tx, ty + 20 * S), made, font=font("Medium", 14), fill=PLAN_COLOUR[p], anchor="lm")

        # Legend on the right.
        lx, ly = 900, 120
        d.text((lx * S, ly * S), "Two plans, both arriving 10:44 on paper", font=font("Bold", 19), fill=TEXT, anchor="lt")
        ly += 44
        routes = {}
        for p in (0, 1):
            routes[p] = " then ".join(m[1] for (pp, l), m in sorted(meta.items()) if pp == p and m[0] == "ride")
        for p in (1, 0):
            d.line((lx * S, (ly + 10) * S, (lx + 34) * S, (ly + 10) * S), fill=PLAN_COLOUR[p], width=5 * S)
            d.text(((lx + 46) * S, ly * S), PLAN_NAME[p], font=font("Medium", 16), fill=TEXT, anchor="lt")
            d.text(((lx + 46) * S, (ly + 24) * S), f"route {routes[p]}", font=font("Regular", 14), fill=MUTED, anchor="lt")
            ly += 66
        for k in range(4):
            x = lx + 4 + k * 9
            d.ellipse(((x - 2.6) * S, (ly + 10 - 2.6) * S, (x + 2.6) * S, (ly + 10 + 2.6) * S), fill=MUTED)
        d.text(((lx + 46) * S, (ly + 10) * S), "walking", font=font("Regular", 14), fill=MUTED, anchor="lm")
        ly += 34
        d.line((lx * S, (ly + 10) * S, (lx + 34) * S, (ly + 10) * S), fill=(60, 62, 68), width=3 * S)
        d.text(((lx + 46) * S, (ly + 10) * S), "other CARTA routes", font=font("Regular", 14), fill=MUTED, anchor="lm")
        ly += 50
        for line in ["Both end on the same route 10 bus.", "One meets it downtown with 1.6 min", "to spare. The other waits for it", "further out, with 13."]:
            d.text((lx * S, ly * S), line, font=font("Regular", 15), fill=MUTED, anchor="lt")
            ly += 22
    return img, d


def map_png(plans, feed, out):
    w, h = 1280, 720
    img, _ = street_map(plans, feed, out, w, h)
    save(img, w, h, out / "map.png")


# ---------------------------------------------------------------------------------------------
# 2,000 rides
# ---------------------------------------------------------------------------------------------


def rides_gif(outcomes, out):
    """Each run of each plan drops into its arrival minute, blue if every change was made."""
    by_plan = defaultdict(list)
    for r in outcomes:
        by_plan[int(r["plan"])].append((int(r["arrive"]), int(r["misses"])))
    n = len(by_plan[0])
    lo, hi = 10 * 3600 + 40 * 60, 11 * 3600 + 32 * 60
    w, h = 1280, 760
    left, right = 70, 40
    lanes = {0: (100, 340), 1: (420, 660)}  # top and bottom of each lane in pixels
    minutes = (hi - lo) // 60
    colw = (w - left - right) / minutes
    # Six dots across each minute keeps the tallest stack (340 runs) inside its lane.
    across = 6
    per_col = colw / across
    dot = per_col * 0.42

    def frame(k):
        img, d = canvas(w, h)
        for p, (top, bottom) in lanes.items():
            colour = PLAN_COLOUR[p]
            d.text((left * S, (top - 46) * S), PLAN_NAME[p], font=font("Bold", 18), fill=colour, anchor="lt")
            shown = by_plan[p][:k]
            made = sum(1 for _, m in shown if m == 0)
            if shown:
                d.text(((w - right) * S, (top - 46) * S), f"{made:,} of {len(shown):,} runs went as planned",
                       font=font("Medium", 16), fill=TEXT, anchor="rt")
            d.line((left * S, bottom * S, (w - right) * S, bottom * S), fill=LINE, width=S)
            # Stack dots per minute; each column holds several dots side by side.
            cols = defaultdict(int)
            for arrive, misses in shown:
                m = min(max((arrive - lo) // 60, 0), minutes - 1)
                i = cols[m]
                cols[m] += 1
                cx = left + m * colw + per_col / 2 + (i % across) * per_col
                cy = bottom - per_col / 2 - 1 - (i // across) * per_col
                assert cy > top - 30, "a stack ran out of its lane"
                fill = colour if misses == 0 else RED
                d.ellipse(((cx - dot) * S, (cy - dot) * S, (cx + dot) * S, (cy + dot) * S), fill=fill)
            if p == 1 and k > n // 4:
                x = left + ((11 * 3600 + 22 * 60) - lo) / 60 * colw
                d.text((x * S, (bottom - 150) * S), "missed the change at Courthouse,", font=font("Medium", 15), fill=RED, anchor="ms")
                d.text((x * S, (bottom - 130) * S), "waited for the next route 10", font=font("Regular", 15), fill=MUTED, anchor="ms")
            sched = 10 * 3600 + 44 * 60
            x = left + (sched - lo) / 60 * colw
            d.polygon([(x * S, (bottom + 4) * S), ((x - 7) * S, (bottom + 16) * S), ((x + 7) * S, (bottom + 16) * S)], fill=TEXT)
        for m in range(0, minutes + 1, 10):
            x = left + m * colw
            d.text((x * S, (lanes[1][1] + 24) * S), clock(lo + m * 60), font=font("Regular", 14), fill=MUTED, anchor="mt")
        d.text((left * S, (h - 22) * S), "Each dot is one simulated run, stacked at its arrival minute. Red: a bus was missed and the rider replanned from the printed timetable.",
               font=font("Regular", 14), fill=MUTED, anchor="lm")
        d.text(((w - right) * S, (h - 22) * S), "triangle: 10:44 on paper", font=font("Regular", 14), fill=MUTED, anchor="rm")
        return img.resize((w, h), Image.Resampling.LANCZOS)

    counts = [round(n * (k / 40) ** 1.6) for k in range(1, 41)]
    counts = sorted(set(max(1, c) for c in counts)) + [n]
    frames = [frame(k) for k in counts]
    durations = [90] * len(frames)
    durations[-1] = 4000
    sample = frames[:: max(1, len(frames) // 8)] + [frames[-1]]
    sheet = Image.new("RGB", (w, h * len(sample)))
    for i, f in enumerate(sample):
        sheet.paste(f, (0, h * i))
    palette = sheet.quantize(colors=64, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    pal = [f.quantize(palette=palette, dither=Image.Dither.NONE) for f in frames]
    pal[0].save(out / "rides.gif", save_all=True, append_images=pal[1:], duration=durations, loop=0, optimize=True, disposal=1)


# ---------------------------------------------------------------------------------------------
# Charts
# ---------------------------------------------------------------------------------------------


def survey(changes, out):
    """How often a change was made, by how much slack it had on paper."""
    bins = [(-(10**9), 59, "under 1 min"), (60, 119, "1 to 2 min"), (120, 179, "2 to 3 min"),
            (180, 299, "3 to 5 min"), (300, 599, "5 to 10 min"), (600, 10**9, "10 min or more")]
    rows = []
    for lo, hi, name in bins:
        xs = [c for c in changes if lo <= int(c["slack"]) <= hi]
        reached = sum(int(c["reached"]) for c in xs)
        made = sum(int(c["made"]) for c in xs)
        rows.append((name, len(xs), made / reached))
    w, h = 1280, 460
    img, d = canvas(w, h)
    base, top = 370, 110
    bw, gap = 150, 50
    x0 = (w - (6 * bw + 5 * gap)) / 2
    for i, (name, count, rate) in enumerate(rows):
        x = x0 + i * (bw + gap)
        d.rectangle((x * S, top * S, (x + bw) * S, base * S), fill=PANEL)
        hh = (base - top) * rate
        colour = RED if rate < 0.7 else ORANGE if rate < 0.9 else BLUE
        d.rounded_rectangle((x * S, (base - hh) * S, (x + bw) * S, base * S), radius=4 * S, fill=colour)
        d.rectangle((x * S, (base - 6) * S, (x + bw) * S, base * S), fill=colour)
        d.text(((x + bw / 2) * S, (base - hh - 12) * S), f"{rate:.0%}", font=font("Bold", 24), fill=TEXT, anchor="mb")
        d.text(((x + bw / 2) * S, (base + 14) * S), name, font=font("Medium", 16), fill=TEXT, anchor="mt")
        d.text(((x + bw / 2) * S, (base + 38) * S), f"{count} changes", font=font("Regular", 14), fill=MUTED, anchor="mt")
    d.text((x0 * S, 28 * S), "Changes made, by minutes to spare on paper", font=font("Bold", 19), fill=TEXT, anchor="lt")
    d.text(((w - x0) * S, 30 * S), "400 random trips on CARTA, 1,000 runs each", font=font("Regular", 15), fill=MUTED, anchor="rt")
    save(img, w, h, out / "survey.png")


def lateness(rows, out):
    """The delay model: how late buses leave timepoints, with the usual on-time window shaded."""
    bins = sorted((int(r["from_secs"]), int(r["count"])) for r in rows)
    total = sum(c for _, c in bins)
    lo, hi = -60, 15 * 60
    w, h = 1280, 420
    img, d = canvas(w, h)
    left, right, base, top = 70, 40, 340, 70

    def x(s):
        return left + (w - left - right) * (s - lo) / (hi - lo)

    window = sum(c for b, c in bins if -60 <= b < 300)
    d.rectangle((x(-60) * S, top * S, x(300) * S, base * S), fill=(30, 40, 46))
    d.text(((x(-60) + 10) * S, (top + 8) * S), f"1 min early to 5 late: {window / total:.0%}", font=font("Medium", 15), fill=BLUE, anchor="lt")
    # The on-time bin is two and a half times the next one, so it is drawn cut, with its share
    # written beside it, and the rest of the bars are scaled to the second tallest.
    peak = max(c for b, c in bins if lo <= b < hi and b > 0)
    for b, c in bins:
        if not lo <= b < hi:
            continue
        hh = (base - top - 90) * c / peak if b else base - top - 36
        colour = BLUE if b < 300 else ORANGE if b < 600 else RED
        d.rectangle((x(b) * S + S, (base - hh) * S, x(b + 15) * S - S, base * S), fill=colour)
    zero = next(c for b, c in bins if b == 0)
    cut = base - (base - top - 90) - 22
    for k in (0, 7):
        d.line(((x(0) - 2) * S, (cut + k + 4) * S, (x(15) + 2) * S, (cut + k - 4) * S), fill=(30, 40, 46), width=3 * S)
    d.text(((x(15) + 8) * S, (top + 40) * S), f"{zero / total:.0%} leave within 15 s of time, because an early bus waits at the timepoint", font=font("Regular", 14), fill=MUTED, anchor="lm")
    d.line((left * S, base * S, (w - right) * S, base * S), fill=LINE, width=S)
    for m in range(-1, 16):
        if m % 1 == 0 and (m in (-1, 0) or m % 5 == 0):
            d.text((x(m * 60) * S, (base + 12) * S), f"{m} min" if m else "on time", font=font("Regular", 14), fill=MUTED, anchor="mt")
    d.text((left * S, 28 * S), "How late buses leave timepoints, in the delay model", font=font("Bold", 19), fill=TEXT, anchor="lt")
    d.text(((w - right) * S, 30 * S), "every timepoint departure on 2026-12-14, 200 runs", font=font("Regular", 15), fill=MUTED, anchor="rt")
    save(img, w, h, out / "lateness.png")


def banner(plans, feed, out):
    w, h = 1280, 360
    img, d = street_map(plans, feed, out, w, h, banner_mode=True)
    d.rectangle((0, 0, 640 * S, h * S), fill=BACKGROUND)
    d.text((48 * S, 96 * S), "missed it", font=font("Bold", 64), fill=TEXT)
    d.rectangle((50 * S, 182 * S, 130 * S, 185 * S), fill=ORANGE)
    for i, line in enumerate(["Trip planners assume the bus is on time.", "This one rides your plan 2,000 times."]):
        d.text((50 * S, (196 + 34 * i) * S), line, font=font("Regular", 25), fill=MUTED)
    save(img, w, h, out / "banner.png")


def numbers(out):
    """Each figure is printed by a command in the README."""
    cells = [
        ("60%", "of runs make a 1.6 min change", "the fastest plan on paper"),
        ("52%", "of under-a-minute changes made", "400 random trips, 1,000 runs each"),
        ("2.7 min", "earlier, nine times in ten", "median gain when a buffer wins"),
        ("88 µs", "to route from one stop to all", "39,104 connections, one core"),
    ]
    w, h, cw = 1280, 150, 320
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">',
        f'<rect width="{w}" height="{h}" rx="10" fill="{hexc(BACKGROUND)}"/>',
        '<g font-family="Inter, Segoe UI, Helvetica, Arial, sans-serif" text-anchor="middle">',
    ]
    for i, (big, line1, line2) in enumerate(cells):
        x = cw * i + cw // 2
        if i:
            parts.append(f'<line x1="{cw * i}" y1="30" x2="{cw * i}" y2="{h - 30}" stroke="#34363d"/>')
        parts.append(f'<text x="{x}" y="66" font-size="40" font-weight="700" fill="{hexc(ORANGE)}">{big}</text>')
        parts.append(f'<text x="{x}" y="98" font-size="17" fill="{hexc(TEXT)}">{line1}</text>')
        parts.append(f'<text x="{x}" y="122" font-size="15" fill="{hexc(MUTED)}">{line2}</text>')
    parts.append("</g></svg>\n")
    (out / "numbers.svg").write_text("\n".join(parts))


def pipeline(out):
    boxes = [
        ("GTFS feed", ["stops, trips and", "117,713 stop times", "into flat arrays"]),
        ("Timetable", ["one day, as 39,104", "connections sorted", "by departure"]),
        ("Route", ["Connection Scan,", "fewest buses, for", "each buffer"]),
        ("Delays", ["every bus's real times", "drawn from a seed,", "2,000 times over"]),
        ("Ride", ["follow the plan; on a", "miss, replan from the", "printed schedule"]),
        ("Rank", ["by the time you", "arrive nine times", "out of ten"]),
    ]
    w, h, bw, gap = 1280, 250, 180, 36
    x0 = (w - (6 * bw + 5 * gap)) // 2
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">',
        '<defs><marker id="head" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto">'
        f'<path d="M0,0 L10,5 L0,10 z" fill="{hexc(MUTED)}"/></marker></defs>',
        f'<rect width="{w}" height="{h}" rx="10" fill="#202126"/>',
        f'<g font-family="Inter, Segoe UI, Helvetica, Arial, sans-serif" fill="{hexc(TEXT)}" text-anchor="middle">',
        f'<text x="{w // 2}" y="36" font-size="15" fill="{hexc(MUTED)}">riding the two plans on the map 2,000 times each takes 24 ms</text>',
    ]
    for i, (title, lines) in enumerate(boxes):
        bx = x0 + i * (bw + gap)
        stroke = hexc(ORANGE) if title in ("Route", "Ride") else "#3a3c43"
        parts.append(f'<rect x="{bx}" y="66" width="{bw}" height="150" rx="8" fill="#2a2b31" stroke="{stroke}"/>')
        parts.append(f'<text x="{bx + bw // 2}" y="100" font-size="17" font-weight="600">{title}</text>')
        for k, line in enumerate(lines):
            parts.append(f'<text x="{bx + bw // 2}" y="{134 + 20 * k}" font-size="13" fill="{hexc(MUTED)}">{line}</text>')
        if i:
            parts.append(f'<line x1="{bx - gap + 4}" y1="141" x2="{bx - 4}" y2="141" stroke="{hexc(MUTED)}" stroke-width="1.5" marker-end="url(#head)"/>')
    parts.append("</g></svg>\n")
    (out / "pipeline.svg").write_text("\n".join(parts))


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    data, feed, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    plans = read(data / "plans.csv")
    banner(plans, feed, out)
    numbers(out)
    pipeline(out)
    map_png(plans, feed, out)
    survey(read(data / "changes.csv"), out)
    lateness(read(data / "lateness.csv"), out)
    rides_gif(read(data / "outcomes.csv"), out)


if __name__ == "__main__":
    main()
