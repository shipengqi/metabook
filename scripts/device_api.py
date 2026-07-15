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

    def disconnect(self):
        """Release the control socket connection."""
        _invoke("disconnect_control", device=self.serial)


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
