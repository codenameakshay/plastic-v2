#!/usr/bin/env python3
"""Paints the app icon: an editing remote with a jog wheel and a strip of clips.
Needs icon_kit.py on PYTHONPATH. Writes AppIcon.icon next to the app's sources."""
import pathlib
from icon_kit import *

CX, CY, R = 512, 634, 292
ridges = "".join(
    f'<rect x="{CX-7}" y="{CY-R+6}" width="14" height="44" rx="7" transform="rotate({a} {CX} {CY})" fill="#0D1420" opacity=".55"/>'
    f'<rect x="{CX+7}" y="{CY-R+8}" width="3" height="40" rx="1.5" transform="rotate({a} {CX} {CY})" fill="#fff" opacity=".16"/>'
    for a in range(0, 360, 6))
wheel = svg(
    f'<circle cx="{CX}" cy="{CY}" r="{R}" fill="url(#rim)" filter="url(#rimfx)"/>{ridges}'
    f'<circle cx="{CX}" cy="{CY}" r="{R-62}" fill="url(#face)" filter="url(#facefx)"/>'
    f'<path d="M {CX-168} {CY-52} A 176 176 0 0 1 {CX+60} {CY-166}" fill="none" stroke="#fff" stroke-width="26" stroke-linecap="round" opacity=".5" filter="url(#soft)"/>',
    lin("rim", (0, "#4B5A73"), (.5, "#263043"), (1, "#141B28"))
    + rad("face", .5, .28, .85, (0, "#46546C"), (.55, "#232D3F"), (1, "#121925"))
    + fx("rimfx", inner=[(0, 10, 8, "#C9DBFF", .75), (0, -18, 20, "#000814", .7)], drop=[(0, 8, 8, "#0A1D4A", .5), (0, 34, 38, "#0A1D4A", .55)])
    + fx("facefx", inner=[(0, 12, 14, "#9DBBF5", .5), (0, -20, 26, "#000510", .7)], drop=[(0, 6, 10, "#000", .6)])
    + blur("soft", 12))
play = svg(
    f'<path d="M {CX-52} {CY-62} L {CX+76} {CY+16} Q {CX+92} {CY+26} {CX+76} {CY+36} L {CX-52} {CY+114} Q {CX-72} {CY+124} {CX-72} {CY+100} L {CX-72} {CY-48} Q {CX-72} {CY-72} {CX-52} {CY-62} Z" transform="translate(4 -44) translate({CX} {CY}) scale(1.35) translate({-CX} {-CY})" fill="url(#go)" filter="url(#gofx)"/>',
    lin("go", (0, "#E4EFFF"), (1, "#7FAEFF"))
    + fx("gofx", inner=[(0, 8, 6, "#fff", .9), (0, -12, 14, "#2F62D6", .7)], drop=[(0, 0, 26, "#6FA3FF", .75), (0, 6, 8, "#000", .5)]))
# Tinted drops colour and keeps brightness, so the dark wheel needs a lighter twin there.
light = wheel
for old, new in {"#4B5A73": "#D5DBE6", "#263043": "#9AA3B4", "#141B28": "#747D8F", "#46546C": "#8C95A6", "#232D3F": "#666F81", "#121925": "#4C5465"}.items():
    light = light.replace(old, new)
X0, Y0, W, H = 176, 128, 672, 168
clips = [(0, 210, "#4AA3FF", "#1D6FD0"), (222, 118, "#C77BEE", "#8C35BE"), (352, 236, "#42D3A4", "#17805F"), (600, 60, "#FF8AA5", "#C2395E")]
body = "".join(f'<rect x="{X0+6+x}" y="{Y0+38}" width="{w}" height="92" rx="20" fill="url(#c{i})" filter="url(#clip)"/>' for i, (x, w, *_ ) in enumerate(clips))
wave = "".join(f'<rect x="{X0+374+i*17}" y="{Y0+84-h/2}" width="8" height="{h}" rx="4" fill="#E9FFF7" opacity=".85"/>' for i, h in enumerate([18, 34, 52, 30, 60, 44, 22, 50, 36, 16, 40, 26]))
display = svg(
    f'<defs><clipPath id="slot"><rect x="{X0}" y="{Y0}" width="{W}" height="{H}" rx="52"/></clipPath></defs>'
    f'<rect x="{X0}" y="{Y0}" width="{W}" height="{H}" rx="52" fill="url(#screen)" filter="url(#screenfx)"/><g clip-path="url(#slot)">{body}{wave}</g>'
    f'<rect x="503" y="{Y0+16}" width="18" height="{H-32}" rx="9" fill="#fff" filter="url(#headfx)"/>'
    f'<path d="M {X0+44} {Y0+20} H {X0+W-150}" stroke="#fff" stroke-width="8" stroke-linecap="round" opacity=".28" filter="url(#soft2)"/>',
    lin("screen", (0, "#070B14"), (1, "#18233A"))
    + "".join(lin(f"c{i}", (0, t), (1, b)) for i, (_, _, t, b) in enumerate(clips))
    + fx("clip", inner=[(0, 6, 5, "#fff", .55), (0, -8, 10, "#001030", .45)], drop=[(0, 4, 5, "#000", .6)])
    + fx("screenfx", inner=[(0, 16, 16, "#000", .85)], drop=[(0, 4, 2, "#D5E5FF", .8)])
    + fx("headfx", drop=[(0, 0, 14, "#CFE1FF", .95), (0, 3, 4, "#000", .5)]) + blur("soft2", 5))
clouds = '<circle cx="110" cy="900" r="300" fill="#7A6BFF" opacity=".55"/><circle cx="930" cy="820" r="280" fill="#2FB7E8" opacity=".5"/>'
dark = '<circle cx="110" cy="900" r="300" fill="#2B2470" opacity=".5"/><circle cx="930" cy="820" r="280" fill="#0C4A6B" opacity=".45"/>'
out = pathlib.Path(__file__).resolve().parent.parent / "PlasticRemote" / "Resources" / "AppIcon.icon"
bundle(str(out), spec("fill", ramp("#A8C8FF", "#3E72DB"), ramp("#1B2233", "#080A10")), [
    group(layer("play", "play.png"), shadow=0, kind="none", specular=False),
    group(layer("wheel", "wheel.png", tinted="wheel-tinted.png", glass=True), shadow=.6),
    group(layer("display", "display.png"), shadow=0, kind="none", specular=False),
    group(layer("tile", "tile.png", dark="tile-dark.png", hide_tinted=True), shadow=0, kind="none", specular=False),
], {"play.png": play, "wheel.png": wheel, "wheel-tinted.png": light, "display.png": display,
    "tile.png": tile("#A8C8FF", "#3E72DB", "#EAF3FF", "#123A92", clouds),
    "tile-dark.png": tile("#1B2233", "#080A10", "#4A6FB8", "#000000", dark)})
