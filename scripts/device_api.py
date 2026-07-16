"""
device_api.py — Metabook 群控脚本 API

用法：
    from device_api import setup, Device
    devices = setup()          # 从命令行参数获取设备列表并连接
    dev = devices[0]
    dev.tap(500, 300)
    pos = dev.find_image("templates/btn.png")
    if pos:
        dev.tap(*pos)
"""

import argparse
import base64
import json
import sys
import time
import urllib.request
import urllib.error
from concurrent.futures import ThreadPoolExecutor
from typing import Optional, Tuple, List

try:
    import cv2
    import numpy as np
    HAS_CV2 = True
except ImportError:
    HAS_CV2 = False

# Global RPC port, set by setup()
_RPC_PORT: Optional[int] = None


def _invoke(command: str, **kwargs) -> any:
    """Call a Tauri command via the local HTTP RPC server."""
    if _RPC_PORT is None:
        raise RuntimeError("device_api not initialized. Call setup() first.")
    payload = json.dumps({"command": command, "args": kwargs}).encode()
    req = urllib.request.Request(
        f"http://127.0.0.1:{_RPC_PORT}/invoke",
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            result = json.loads(resp.read())
            if "error" in result:
                raise RuntimeError(f"[{command}] {result['error']}")
            return result.get("data")
    except urllib.error.URLError as e:
        raise RuntimeError(f"RPC connection failed: {e}")


class Device:
    """Controls a single Android device via scrcpy control socket."""

    def __init__(self, serial: str):
        self.serial = serial
        self._connect()

    def _connect(self):
        _invoke("connect_control", device=self.serial)

    def tap(self, x: int, y: int):
        """Tap at (x, y) in device pixel coordinates."""
        _invoke("send_touch", device=self.serial, x=x, y=y)

    def swipe(self, x1: int, y1: int, x2: int, y2: int, duration_ms: int = 300):
        """Swipe from (x1,y1) to (x2,y2)."""
        _invoke("send_swipe", device=self.serial,
                x1=x1, y1=y1, x2=x2, y2=y2, duration_ms=duration_ms)

    def text(self, s: str):
        """Input text string."""
        _invoke("send_text", device=self.serial, text=s)

    def press(self, key: str):
        """Press a key: HOME, BACK, RECENT, POWER, VOLUME_UP, VOLUME_DOWN, ENTER."""
        _invoke("send_key", device=self.serial, keycode=key.upper())

    def screenshot(self) -> "np.ndarray":
        """Take a screenshot and return as OpenCV BGR image (numpy array)."""
        if not HAS_CV2:
            raise ImportError("opencv-python-headless and numpy are required for screenshot(). "
                              "Run: pip install opencv-python-headless numpy")
        png_b64 = _invoke("screencap_device", device=self.serial, customPath=None)
        if png_b64 is None:
            raise RuntimeError(f"screencap_device returned None for {self.serial}")
        # png_b64 is a list of ints (Vec<u8> from Rust) or base64 string
        if isinstance(png_b64, list):
            png_bytes = bytes(png_b64)
        else:
            png_bytes = base64.b64decode(png_b64)
        arr = np.frombuffer(png_bytes, dtype=np.uint8)
        img = cv2.imdecode(arr, cv2.IMREAD_COLOR)
        if img is None:
            raise RuntimeError(f"Failed to decode screenshot for {self.serial}")
        return img

    def find_image(self, template_path: str, threshold: float = 0.8) -> Optional[Tuple[int, int]]:
        """
        Find a template image on screen.
        Returns (cx, cy) center of best match, or None if not found.
        """
        if not HAS_CV2:
            raise ImportError("opencv-python-headless required")
        tmpl = cv2.imread(template_path)
        if tmpl is None:
            raise FileNotFoundError(f"Template not found: {template_path}")
        frame = self.screenshot()
        res = cv2.matchTemplate(frame, tmpl, cv2.TM_CCOEFF_NORMED)
        _, max_val, _, max_loc = cv2.minMaxLoc(res)
        if max_val >= threshold:
            h, w = tmpl.shape[:2]
            return (max_loc[0] + w // 2, max_loc[1] + h // 2)
        return None

    def wait_image(self, template_path: str, timeout_s: float = 10.0,
                   threshold: float = 0.8, interval_s: float = 1.0) -> Optional[Tuple[int, int]]:
        """Wait until template appears on screen. Returns position or None on timeout."""
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            pos = self.find_image(template_path, threshold)
            if pos:
                return pos
            time.sleep(interval_s)
        return None

    def sleep(self, seconds: float):
        """Sleep for given seconds."""
        time.sleep(seconds)

    def hid_key(self, keys: List[int], modifiers: int = 0, action: str = "press"):
        """Send a USB HID keyboard report. Phone sees it as a real USB keyboard.

        keys: list of USB HID usage codes (up to 6 simultaneous keys)
        modifiers: bitmask — use HidKey.MOD_* constants
        action: "press" (down+up), "down", or "up"

        Common usage codes: HidKey.A..HidKey.Z, HidKey.ENTER, HidKey.ESC, etc.
        """
        _invoke("hid_key", device=self.serial, keys=keys, modifiers=modifiers, action=action)

    def hid_mouse(self, dx: int = 0, dy: int = 0, buttons: int = 0,
                  wheel: int = 0, hscroll: int = 0):
        """Send a USB HID mouse report. Phone sees it as a real USB mouse.

        dx/dy: relative movement (-127..127)
        buttons: bitmask — HidMouse.LEFT, RIGHT, MIDDLE
        wheel: vertical scroll (-127..127, positive = scroll up)
        hscroll: horizontal scroll (-127..127)
        """
        _invoke("hid_mouse", device=self.serial, dx=dx, dy=dy,
                buttons=buttons, wheel=wheel, hscroll=hscroll)

    def disconnect(self):
        """Release the control socket connection."""
        _invoke("disconnect_control", device=self.serial)


class HidKey:
    """USB HID keyboard usage codes and modifier bitmasks."""
    # Modifier bitmasks
    MOD_LCTRL  = 0x01
    MOD_LSHIFT = 0x02
    MOD_LALT   = 0x04
    MOD_LGUI   = 0x08
    MOD_RCTRL  = 0x10
    MOD_RSHIFT = 0x20
    MOD_RALT   = 0x40
    MOD_RGUI   = 0x80

    # Letters (A=0x04 .. Z=0x1D)
    A, B, C, D, E, F, G, H, I, J, K, L, M = range(0x04, 0x11)
    N, O, P, Q, R, S, T, U, V, W, X, Y, Z = range(0x11, 0x1E)

    # Numbers (1..9=0x1E..0x26, 0=0x27)
    N1, N2, N3, N4, N5, N6, N7, N8, N9 = range(0x1E, 0x27)
    N0 = 0x27

    # Common keys
    ENTER     = 0x28
    ESC       = 0x29
    BACKSPACE = 0x2A
    TAB       = 0x2B
    SPACE     = 0x2C
    MINUS     = 0x2D
    EQUALS    = 0x2E
    LBRACKET  = 0x2F
    RBRACKET  = 0x30
    BACKSLASH = 0x31
    SEMICOLON = 0x33
    QUOTE     = 0x34
    GRAVE     = 0x35
    COMMA     = 0x36
    DOT       = 0x37
    SLASH     = 0x38
    CAPSLOCK  = 0x39

    # Function keys
    F1  = 0x3A; F2  = 0x3B; F3  = 0x3C; F4  = 0x3D
    F5  = 0x3E; F6  = 0x3F; F7  = 0x40; F8  = 0x41
    F9  = 0x42; F10 = 0x43; F11 = 0x44; F12 = 0x45

    # Navigation
    INSERT   = 0x49; HOME     = 0x4A; PAGEUP   = 0x4B
    DELETE   = 0x4C; END      = 0x4D; PAGEDOWN = 0x4E
    RIGHT    = 0x4F; LEFT     = 0x50; DOWN     = 0x51; UP = 0x52


class HidMouse:
    """USB HID mouse button bitmasks."""
    LEFT   = 0x01
    RIGHT  = 0x02
    MIDDLE = 0x04
    X1     = 0x08
    X2     = 0x10


def setup() -> List[Device]:
    """
    Parse --devices and --rpc-port from sys.argv, initialize RPC, and
    return a list of Device instances (connected in parallel).
    """
    global _RPC_PORT
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--devices", required=True,
                        help="Comma-separated device serials")
    parser.add_argument("--rpc-port", required=True, type=int,
                        help="Local RPC port for Tauri communication")
    parser.add_argument("--device-api", default=None,
                        help="(ignored, used by launcher)")
    args, _ = parser.parse_known_args()

    _RPC_PORT = args.rpc_port
    serials = [s.strip() for s in args.devices.split(",") if s.strip()]

    print(f"[device_api] Connecting to {len(serials)} device(s): {serials}", flush=True)

    with ThreadPoolExecutor(max_workers=len(serials)) as ex:
        devices = list(ex.map(Device, serials))

    print(f"[device_api] All devices connected.", flush=True)
    return devices
