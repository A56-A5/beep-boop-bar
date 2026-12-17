#!/usr/bin/env python3

from __future__ import annotations

import math
import os
import tempfile
from pathlib import Path


COLOR_HEX = {
    "green": "#4ed944",
    "idle": "#4ed944",
    "sleeping": "#4ed944",
    "done": "#4ed944",
    "yellow": "#ffd24a",
    "waiting": "#ffd24a",
    "coffee": "#ffd24a",
    "red": "#e14b4b",
    "working": "#e14b4b",
    "error": "#e14b4b",
    "thinking": "#e14b4b",
    "reading": "#e14b4b",
    "writing": "#e14b4b",
    "using-tool": "#e14b4b",
    "running-commands": "#e14b4b",
    "testing": "#e14b4b",
    "walking": "#e14b4b",
    "greeting": "#e14b4b",
    "dance": "#e14b4b",
    "buffering": "#e14b4b",
    "deploy": "#e14b4b",
}

# Pixel-art circle used by the original single-light assets. Kept as rects so
# a lone instance still looks like the hand-drawn traffic light.
_PIXEL_RECTS = (
    (5, 1, 6, 1),
    (3, 2, 10, 1),
    (2, 3, 12, 2),
    (1, 5, 14, 6),
    (2, 11, 12, 2),
    (3, 13, 10, 1),
    (5, 14, 6, 1),
    (5, 3, 6, 1),
    (4, 4, 8, 1),
    (3, 5, 10, 1),
    (3, 6, 10, 4),
    (3, 10, 10, 1),
    (4, 11, 8, 1),
    (5, 12, 6, 1),
    (5, 5, 6, 5),
    (6, 4, 1, 1),
)


def _document(inner: str) -> str:
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" '
        'viewBox="0 0 16 16">\n' + inner + "\n</svg>\n"
    )


def _pixel_circle(color: str) -> str:
    fill = COLOR_HEX[color]
    rects = "\n".join(
        f'  <rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{fill}"/>'
        for x, y, w, h in _PIXEL_RECTS
    )
    return _document(rects)


def _pie(colors: tuple[str, ...]) -> str:
    """One wedge per instance, starting at the top and going clockwise."""
    count = len(colors)
    center_x = center_y = 8.0
    radius = 7.0
    step = 360.0 / count
    gap = min(20.0, step * 0.22)
    half_gap = math.radians(gap / 2.0)
    span = step - gap

    wedges = []
    for index, color in enumerate(colors):
        start = math.radians(-90.0 + step * index) + half_gap
        end = math.radians(-90.0 + step * (index + 1)) - half_gap
        start_x = center_x + radius * math.cos(start)
        start_y = center_y + radius * math.sin(start)
        end_x = center_x + radius * math.cos(end)
        end_y = center_y + radius * math.sin(end)
        large_arc = 1 if span > 180.0 else 0
        path = (
            f"M {center_x:g} {center_y:g} "
            f"L {start_x:.4f} {start_y:.4f} "
            f"A {radius:g} {radius:g} 0 {large_arc} 1 {end_x:.4f} {end_y:.4f} Z"
        )
        wedges.append(f'  <path d="{path}" fill="{COLOR_HEX[color]}"/>')
    return _document("\n".join(wedges))


def render_svg(colors: tuple[str, ...]) -> str:
    if not colors:
        return _document("")
    if len(colors) == 1:
        return _pixel_circle(colors[0])
    return _pie(colors)


def write_svg(path: Path, colors: tuple[str, ...]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    content = render_svg(colors)
    handle_fd, temp_path = tempfile.mkstemp(prefix="indicator-", suffix=".svg", dir=path.parent)
    try:
        with os.fdopen(handle_fd, "w", encoding="utf-8") as handle:
            handle.write(content)
        os.replace(temp_path, path)
    finally:
        if os.path.exists(temp_path):
            os.unlink(temp_path)
