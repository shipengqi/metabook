"""
lib/coords.py — UI 坐标配置加载器

配置文件：scripts/configs/ui_coords.json

查找优先级（从高到低）：
  1. 设备型号（ro.product.model），例如 "OPPO Find X6 Pro"
  2. 分辨率，例如 "1200x2670"
  3. "default"

用法：
    from lib.coords import get_coord

    x, y = get_coord(dev, "dy.search_btn")
    dev.human_tap(x, y)
"""

import json
import os
import re
from typing import Tuple, TYPE_CHECKING

if TYPE_CHECKING:
    from lib.device import Device

_COORDS_PATH = os.path.join(os.path.dirname(__file__), "..", "configs", "ui_coords.json")

_cache: dict = {}


def _load() -> dict:
    global _cache
    if not _cache:
        path = os.path.normpath(_COORDS_PATH)
        with open(path, encoding="utf-8") as f:
            _cache = json.load(f)
    return _cache


def _get_model(dev: "Device") -> str:
    try:
        return dev.shell("getprop ro.product.model").strip()
    except Exception:
        return ""


def _get_resolution(dev: "Device") -> str:
    w, h = dev._screen_size()
    return f"{w}x{h}"


def get_coord(dev: "Device", key: str) -> Tuple[int, int]:
    """Return absolute (x, y) for the given UI element key on this device.

    Looks up the ratio from ui_coords.json using model → resolution → default,
    then multiplies by screen size to get pixel coordinates.
    """
    coords = _load()
    w, h = dev._screen_size()

    model = _get_model(dev)
    resolution = f"{w}x{h}"

    # Priority: model > resolution > default
    section = (
        coords.get(model)
        or coords.get(resolution)
        or coords.get("default")
        or {}
    )

    if key not in section:
        # Also try default as fallback when model/resolution section exists but key is missing
        section = coords.get("default", {})

    if key not in section:
        raise KeyError(
            f"Coordinate key '{key}' not found for model='{model}' "
            f"resolution='{resolution}' and no default entry exists. "
            f"Add it to configs/ui_coords.json."
        )

    rx, ry = section[key]
    return int(w * rx), int(h * ry)


def reload():
    """Force reload of the coords config from disk (useful during development)."""
    global _cache
    _cache = {}
    _load()
