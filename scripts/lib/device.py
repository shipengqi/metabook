"""
lib/device.py — Metabook 设备控制核心库

提供 Device、HidKey、HidMouse 类和 setup() 函数。
脚本中导入：
    from lib.device import setup, Device, HidKey, HidMouse
"""

import argparse
import base64
import json
import os
import random
import re
import sys
import time
import urllib.request
import urllib.error
from concurrent.futures import ThreadPoolExecutor
from typing import List, Optional, Tuple

try:
    import cv2
    import numpy as np
    HAS_CV2 = True
except ImportError:
    HAS_CV2 = False

# RapidOCR engine — lazily initialized on first find_text() call
_ocr_engine = None

# Background thread pool for async OSS uploads (shared across all Device instances)
_upload_executor = ThreadPoolExecutor(max_workers=4, thread_name_prefix="oss_upload")
_upload_futures: list = []


def flush_uploads():
    """Wait for all pending background OSS uploads to complete.

    Call this at the end of a script to ensure no uploads are dropped before exit.
    """
    import concurrent.futures
    done = [f for f in _upload_futures if f.done()]
    for f in done:
        _upload_futures.remove(f)
    if _upload_futures:
        concurrent.futures.wait(_upload_futures)
        _upload_futures.clear()


def _upload_frame(oss, frame, task_name: str, serial: str, step: str, local_path: str = None):
    """Upload a single frame to OSS. Runs in background thread."""
    try:
        oss.upload_task_screenshot(frame, task_name, serial, step)
        if local_path and os.path.exists(local_path):
            os.remove(local_path)
    except Exception as e:
        print(f"[{serial}] OSS 上传失败 ({step}): {e}", flush=True)


def _get_ocr_engine():
    global _ocr_engine
    if _ocr_engine is None:
        try:
            from rapidocr import RapidOCR
            _ocr_engine = RapidOCR()
        except ImportError:
            raise ImportError(
                "RapidOCR is required for find_text/wait_text. "
                "Run: pip install 'rapidocr>=3.9' onnxruntime"
            )
    return _ocr_engine

# Global RPC port, set by setup()
_RPC_PORT: Optional[int] = None

# (x1, y1, x2, y2) in device absolute pixel coordinates
Region = Tuple[int, int, int, int]


def _invoke(rpc_cmd: str, **kwargs) -> any:
    """Call a Tauri command via the local HTTP RPC server."""
    if _RPC_PORT is None:
        raise RuntimeError("device_api not initialized. Call setup() first.")
    payload = json.dumps({"command": rpc_cmd, "args": kwargs}).encode()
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
        self._cached_screen: Optional["np.ndarray"] = None
        self._cached_size: Optional[Tuple[int, int]] = None
        self._connect()

    def _connect(self):
        _invoke("connect_control", device=self.serial)

    # ── Low-level primitives (exact, no randomization) ────────────────────────

    def tap(self, x: int, y: int):
        """Tap at (x, y) in device pixel coordinates."""
        _invoke("send_touch", device=self.serial, x=x, y=y)

    def swipe(self, x1: int, y1: int, x2: int, y2: int, duration_ms: int = 300):
        """Swipe from (x1,y1) to (x2,y2)."""
        _invoke("send_swipe", device=self.serial,
                x1=x1, y1=y1, x2=x2, y2=y2, duration_ms=duration_ms)

    def text(self, s: str):
        """Input text string.

        Pure ASCII goes through InjectText (scrcpy protocol).
        Any non-ASCII (e.g. Chinese) is written to the device clipboard via
        SetClipboard, then pasted with HID Ctrl+V — no ADB involved.
        """
        if s.isascii():
            _invoke("send_text", device=self.serial, text=s)
        else:
            # Write to clipboard
            _invoke("set_clipboard", device=self.serial, text=s)
            time.sleep(0.15)
            # HID Ctrl+V  (modifier=0x01 LCtrl, key=0x19 V)
            _invoke("hid_key", device=self.serial,
                    keys=[0x19], modifiers=0x01, action="press")

    def clear_and_text(self, s: str):
        """Clear the current input field content, then type s.

        Uses HID Ctrl+A to select all, then Delete to clear,
        then delegates to text() for the actual input.
        """
        # Ctrl+A (select all)
        _invoke("hid_key", device=self.serial,
                keys=[0x04], modifiers=0x01, action="press")
        time.sleep(0.1)
        # Delete key (0x2A = Backspace in HID, removes selected text)
        _invoke("hid_key", device=self.serial,
                keys=[0x2A], modifiers=0x00, action="press")
        time.sleep(0.1)
        self.text(s)

    def press(self, key: str):
        """Press a key: HOME, BACK, RECENT, POWER, VOLUME_UP, VOLUME_DOWN, ENTER."""
        _invoke("send_key", device=self.serial, keycode=key.upper())

    def sleep(self, seconds: float):
        """Sleep for given seconds (exact)."""
        time.sleep(seconds)

    def hid_key(self, keys: List[int], modifiers: int = 0, action: str = "press"):
        """Send a USB HID keyboard report. Phone sees it as a real USB keyboard.

        keys: list of USB HID usage codes (up to 6 simultaneous keys)
        modifiers: bitmask — use HidKey.MOD_* constants
        action: "press" (down+up), "down", or "up"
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

    def shell(self, command: str) -> str:
        """Run an adb shell command on the device. Returns stdout as string.

        Raises RuntimeError if the command exits non-zero or cannot be executed.
        Append '2>&1' to the command to capture stderr alongside stdout.
        """
        result = _invoke("adb_shell", device=self.serial, command=command)
        if not result.get("success"):
            msg = result.get("output") or result.get("message") or "unknown error"
            raise RuntimeError(f"adb shell [{command}] failed: {msg}")
        return result.get("output", "")

    def start_app(self, package: str, activity: str = None):
        """Launch an app by package name and optional activity.

        package:  e.g. "com.tencent.mm"
        activity: e.g. ".ui.LauncherUI" or "com.tencent.mm/.ui.LauncherUI"
                  If None, launches the main LAUNCHER activity via monkey.
        """
        if activity:
            component = activity if "/" in activity else f"{package}/{activity}"
            self.shell(f"am start -n {component}")
        else:
            self.shell(f"monkey -p {package} -c android.intent.category.LAUNCHER 1")

    def current_app(self) -> str:
        """Return the package name of the currently focused app.

        Returns an empty string if detection fails.
        """
        try:
            out = self.shell("dumpsys window | grep mCurrentFocus")
            m = re.search(r'(\S+)/\S+}', out)
            if m:
                return m.group(1)
            out2 = self.shell("dumpsys activity activities | grep mResumedActivity")
            m2 = re.search(r'A=(\S+)', out2)
            return m2.group(1) if m2 else ""
        except RuntimeError:
            return ""

    # ── Private helpers ───────────────────────────────────────────────────────

    def _require_cv2(self):
        if not HAS_CV2:
            raise ImportError(
                f"opencv-python-headless and numpy are required for image/color operations.\n"
                f"Run: {sys.executable} -m pip install opencv-python-headless numpy"
            )

    def _get_roi(self, frame: "np.ndarray",
                 region: Optional[Region]) -> Tuple["np.ndarray", int, int]:
        """Crop frame to region (bounds-clamped). Returns (roi_bgr, x1, y1)."""
        if region is None:
            return frame, 0, 0
        h, w = frame.shape[:2]
        x1, y1, x2, y2 = region
        x1 = max(0, min(x1, w))
        y1 = max(0, min(y1, h))
        x2 = max(x1, min(x2, w))
        y2 = max(y1, min(y2, h))
        return frame[y1:y2, x1:x2], x1, y1

    def _jitter(self, value: int, radius: int) -> int:
        """Add a uniform random offset in [-radius, +radius] to a coordinate."""
        if radius <= 0:
            return value
        return value + random.randint(-radius, radius)

    def _rand_duration(self, base_ms: int, variance: float = 0.2) -> int:
        """Return base_ms randomized by ±variance fraction."""
        delta = int(base_ms * variance)
        return base_ms + random.randint(-delta, delta)

    def _human_sleep(self, seconds: float, variance: float = 0.15):
        """Sleep with ±variance relative jitter to avoid fixed-interval patterns."""
        actual = seconds * random.uniform(1.0 - variance, 1.0 + variance)
        time.sleep(max(0.0, actual))

    def _screen_size(self) -> Tuple[int, int]:
        """Return (width, height), derived from the first screenshot and then cached."""
        if self._cached_size is None:
            frame = self.grab(cache=False)
            self._cached_size = (frame.shape[1], frame.shape[0])
        return self._cached_size

    # ── Screenshot and cache ──────────────────────────────────────────────────

    def screenshot(self) -> "np.ndarray":
        """Take a screenshot and return as OpenCV BGR image (numpy array)."""
        self._require_cv2()
        png_b64 = _invoke("screencap_device", device=self.serial, customPath=None)
        if png_b64 is None:
            raise RuntimeError(f"screencap_device returned None for {self.serial}")
        if isinstance(png_b64, list):
            png_bytes = bytes(png_b64)
        else:
            png_bytes = base64.b64decode(png_b64)
        arr = np.frombuffer(png_bytes, dtype=np.uint8)
        img = cv2.imdecode(arr, cv2.IMREAD_COLOR)
        if img is None:
            raise RuntimeError(f"Failed to decode screenshot for {self.serial}")
        return img

    def grab(self, cache: bool = True) -> "np.ndarray":
        """Return the current screen as a BGR numpy array.

        cache=True  — reuse the last captured frame when available (faster).
        cache=False — always capture a fresh screenshot and update the cache.
        """
        if cache and self._cached_screen is not None:
            return self._cached_screen
        frame = self.screenshot()
        self._cached_screen = frame
        self._cached_size = (frame.shape[1], frame.shape[0])
        return frame

    def invalidate_cache(self):
        """Discard the cached screenshot so the next grab() takes a fresh one."""
        self._cached_screen = None

    def capture_burst(self, label: str = "", count: int = 3,
                      min_interval: float = 0.10, max_interval: float = 0.25,
                      save_dir: str = None,
                      oss=None, task_name: str = "burst",
                      jpeg_quality: int = 50,
                      upload_max_width: int = 480) -> List[str]:
        """Take `count` screenshots in quick succession with random delays between frames.

        Saves JPEG files to save_dir (default: scripts/screenshots/).
        If oss (OssClient) is provided, each frame is uploaded asynchronously in the
        background — capture_burst returns immediately without waiting for uploads.
        upload_max_width: resize frame to this width before uploading (0 = no resize).
        Call flush_uploads() at the end of the script to ensure all uploads finish.
        Returns list of saved local file paths.
        """
        self._require_cv2()
        if save_dir is None:
            save_dir = os.path.join(os.path.dirname(__file__), "..", "screenshots")
        os.makedirs(save_dir, exist_ok=True)
        ts = int(time.time() * 1000)
        safe_serial = self.serial.replace(":", "_").replace(".", "_")
        safe_label = ("_" + label[:20].replace("/", "_").replace(" ", "_")) if label else ""
        paths = []
        for j in range(count):
            if j > 0:
                time.sleep(random.uniform(min_interval, max_interval))
            frame = self.screenshot()
            filename = f"{safe_serial}_{ts}{safe_label}_{j + 1}.jpg"
            path = os.path.join(save_dir, filename)
            cv2.imwrite(path, frame, [cv2.IMWRITE_JPEG_QUALITY, jpeg_quality])
            paths.append(path)
            if oss is not None:
                step = f"{label}_{j + 1}" if label else str(j + 1)
                serial = self.serial
                upload_frame = frame.copy()
                if upload_max_width > 0:
                    h, w = upload_frame.shape[:2]
                    if w > upload_max_width:
                        scale = upload_max_width / w
                        upload_frame = cv2.resize(
                            upload_frame,
                            (upload_max_width, int(h * scale)),
                            interpolation=cv2.INTER_AREA,
                        )
                future = _upload_executor.submit(
                    _upload_frame, oss, upload_frame, task_name, serial, step, path
                )
                _upload_futures.append(future)
        print(f"[{self.serial}] 连拍 {count} 张 → {os.path.abspath(save_dir)}", flush=True)
        return paths

    # ── Color operations ──────────────────────────────────────────────────────

    def get_pixel(self, x: int, y: int,
                  screen: Optional["np.ndarray"] = None) -> Tuple[int, int, int]:
        """Return the (r, g, b) color at device coordinate (x, y)."""
        self._require_cv2()
        frame = screen if screen is not None else self.grab()
        h, w = frame.shape[:2]
        if not (0 <= x < w and 0 <= y < h):
            raise IndexError(f"Coordinate ({x}, {y}) out of bounds ({w}x{h})")
        b, g, r = frame[y, x]
        return int(r), int(g), int(b)

    def compare_color(self, x: int, y: int, r: int, g: int, b: int,
                      tolerance: int = 10,
                      screen: Optional["np.ndarray"] = None) -> bool:
        """Return True if the pixel at (x, y) matches (r, g, b) within Chebyshev tolerance."""
        pr, pg, pb = self.get_pixel(x, y, screen)
        return max(abs(pr - r), abs(pg - g), abs(pb - b)) <= tolerance

    def find_color(self, r: int, g: int, b: int,
                   tolerance: int = 10,
                   region: Optional[Region] = None,
                   screen: Optional["np.ndarray"] = None) -> Optional[Tuple[int, int]]:
        """Find the first pixel matching (r, g, b) within Chebyshev tolerance.

        Returns absolute device coordinates (x, y), or None if not found.
        """
        self._require_cv2()
        frame = screen if screen is not None else self.grab()
        roi, x1, y1 = self._get_roi(frame, region)
        if roi.size == 0:
            return None
        rgb = roi[:, :, ::-1].astype(np.int16)
        target = np.array([r, g, b], dtype=np.int16)
        mask = np.all(np.abs(rgb - target) <= tolerance, axis=-1)
        ys, xs = np.where(mask)
        if len(xs) == 0:
            return None
        return int(xs[0]) + x1, int(ys[0]) + y1

    def find_colors(self, r: int, g: int, b: int,
                    tolerance: int = 10,
                    region: Optional[Region] = None,
                    screen: Optional["np.ndarray"] = None) -> List[Tuple[int, int]]:
        """Find all pixels matching (r, g, b). Returns list of absolute device coords."""
        self._require_cv2()
        frame = screen if screen is not None else self.grab()
        roi, x1, y1 = self._get_roi(frame, region)
        if roi.size == 0:
            return []
        rgb = roi[:, :, ::-1].astype(np.int16)
        target = np.array([r, g, b], dtype=np.int16)
        mask = np.all(np.abs(rgb - target) <= tolerance, axis=-1)
        ys, xs = np.where(mask)
        return [(int(x) + x1, int(y) + y1) for x, y in zip(xs, ys)]

    def wait_color(self, r: int, g: int, b: int,
                   timeout_s: float = 10.0,
                   tolerance: int = 10,
                   interval_s: float = 0.5,
                   region: Optional[Region] = None) -> Optional[Tuple[int, int]]:
        """Poll until a pixel matching (r, g, b) appears, or timeout_s elapses."""
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            self.invalidate_cache()
            pos = self.find_color(r, g, b, tolerance=tolerance, region=region)
            if pos:
                return pos
            time.sleep(interval_s)
        return None

    # ── Image matching ────────────────────────────────────────────────────────

    def find_image(self, template_path: str, threshold: float = 0.8,
                   *, region: Optional[Region] = None,
                   screen: Optional["np.ndarray"] = None,
                   mask_dark: bool = False,
                   mask_threshold: int = 30,
                   debug: bool = False) -> Optional[Tuple[int, int]]:
        """Find a template image on screen. Returns (cx, cy) or None.

        If the template PNG has an alpha channel, it is used automatically as
        the match mask (transparent pixels are ignored).

        mask_dark: fallback for non-alpha templates — ignore near-black pixels
                   (useful when the template was captured on a dark background).
        debug: print match score and position to stdout.
        """
        self._require_cv2()
        tmpl_raw = cv2.imread(template_path, cv2.IMREAD_UNCHANGED)
        if tmpl_raw is None:
            raise FileNotFoundError(f"Template not found: {template_path}")

        mask = None
        if tmpl_raw.ndim == 3 and tmpl_raw.shape[2] == 4:
            bgr, alpha = tmpl_raw[:, :, :3], tmpl_raw[:, :, 3]
            mask = np.where(alpha > 0, np.uint8(255), np.uint8(0))
            tmpl = bgr
        else:
            tmpl = tmpl_raw
            if mask_dark:
                bright = np.any(tmpl.astype(np.int16) > mask_threshold, axis=-1)
                mask = np.where(bright, np.uint8(255), np.uint8(0))

        frame = screen if screen is not None else self.grab()
        roi, x1, y1 = self._get_roi(frame, region)
        if roi.size == 0:
            return None

        h, w = tmpl.shape[:2]
        rh, rw = roi.shape[:2]
        if rh < h or rw < w:
            if debug:
                print(f"[find_image] template ({w}x{h}) larger than roi ({rw}x{rh}), skipping", flush=True)
            return None

        if mask is not None:
            # TM_CCORR_NORMED is the only method OpenCV supports with a mask
            # score close to 1.0 = best match
            res = cv2.matchTemplate(roi, tmpl, cv2.TM_CCORR_NORMED, mask=mask)
            _, max_val, _, max_loc = cv2.minMaxLoc(res)
            score, loc, matched = max_val, max_loc, max_val >= threshold
        else:
            res = cv2.matchTemplate(roi, tmpl, cv2.TM_CCOEFF_NORMED)
            _, max_val, _, max_loc = cv2.minMaxLoc(res)
            score, loc, matched = max_val, max_loc, max_val >= threshold

        abs_x = loc[0] + x1 + w // 2
        abs_y = loc[1] + y1 + h // 2

        if debug:
            method = "CCORR+mask" if mask is not None else "CCOEFF"
            print(f"[find_image] {method} score={score:.4f} pos=({abs_x},{abs_y}) "
                  f"matched={matched} template={os.path.basename(template_path)}", flush=True)

        return (abs_x, abs_y) if matched else None

    def wait_image(self, template_path: str, timeout_s: float = 10.0,
                   threshold: float = 0.8, interval_s: float = 1.0,
                   *, region: Optional[Region] = None,
                   mask_dark: bool = False,
                   mask_threshold: int = 30,
                   debug: bool = False) -> Optional[Tuple[int, int]]:
        """Wait until template appears on screen. Returns position or None on timeout."""
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            self.invalidate_cache()
            pos = self.find_image(template_path, threshold, region=region,
                                  mask_dark=mask_dark, mask_threshold=mask_threshold,
                                  debug=debug)
            if pos:
                return pos
            time.sleep(interval_s)
        return None

    # ── Human-like gestures ───────────────────────────────────────────────────

    def human_tap(self, x: int, y: int, jitter: int = 3):
        """Tap with a small random coordinate offset to simulate finger imprecision."""
        self.tap(self._jitter(x, jitter), self._jitter(y, jitter))

    def long_press(self, x: int, y: int, duration_ms: int = 1000, jitter: int = 2):
        """Long-press by swiping in place with a randomized hold duration."""
        tx = self._jitter(x, jitter)
        ty = self._jitter(y, jitter)
        self.swipe(tx, ty, tx, ty, duration_ms=self._rand_duration(duration_ms))

    def double_tap(self, x: int, y: int, interval_ms: int = 120, jitter: int = 3):
        """Double-tap with slight coordinate variation between the two taps."""
        self.tap(self._jitter(x, jitter), self._jitter(y, jitter))
        time.sleep(self._rand_duration(interval_ms) / 1000.0)
        self.tap(self._jitter(x, jitter), self._jitter(y, jitter))

    def scroll_up(self, distance: int = 500,
                  cx: Optional[int] = None, cy: Optional[int] = None,
                  duration_ms: int = 400, jitter: int = 10):
        """Scroll up (swipe finger upward) by distance pixels."""
        w, h = self._screen_size()
        sx = self._jitter(cx if cx is not None else w // 2, jitter)
        sy = self._jitter(cy if cy is not None else h // 2, jitter)
        self.swipe(sx, sy, self._jitter(sx, jitter), sy - distance,
                   duration_ms=self._rand_duration(duration_ms))

    def scroll_down(self, distance: int = 500,
                    cx: Optional[int] = None, cy: Optional[int] = None,
                    duration_ms: int = 400, jitter: int = 10):
        """Scroll down (swipe finger downward) by distance pixels."""
        w, h = self._screen_size()
        sx = self._jitter(cx if cx is not None else w // 2, jitter)
        sy = self._jitter(cy if cy is not None else h // 2, jitter)
        self.swipe(sx, sy, self._jitter(sx, jitter), sy + distance,
                   duration_ms=self._rand_duration(duration_ms))

    def scroll_left(self, distance: int = 500,
                    cx: Optional[int] = None, cy: Optional[int] = None,
                    duration_ms: int = 400, jitter: int = 10):
        """Scroll left (swipe finger leftward) by distance pixels."""
        w, h = self._screen_size()
        sx = self._jitter(cx if cx is not None else w // 2, jitter)
        sy = self._jitter(cy if cy is not None else h // 2, jitter)
        self.swipe(sx, sy, sx - distance, self._jitter(sy, jitter),
                   duration_ms=self._rand_duration(duration_ms))

    def scroll_right(self, distance: int = 500,
                     cx: Optional[int] = None, cy: Optional[int] = None,
                     duration_ms: int = 400, jitter: int = 10):
        """Scroll right (swipe finger rightward) by distance pixels."""
        w, h = self._screen_size()
        sx = self._jitter(cx if cx is not None else w // 2, jitter)
        sy = self._jitter(cy if cy is not None else h // 2, jitter)
        self.swipe(sx, sy, sx + distance, self._jitter(sy, jitter),
                   duration_ms=self._rand_duration(duration_ms))

    # ── Convenience one-shot methods ──────────────────────────────────────────

    def tap_image(self, template_path: str, threshold: float = 0.8,
                  region: Optional[Region] = None,
                  screen: Optional["np.ndarray"] = None,
                  jitter: int = 3,
                  mask_dark: bool = False,
                  mask_threshold: int = 30,
                  debug: bool = False) -> bool:
        """Find template image and tap its center. Returns True if found and tapped."""
        pos = self.find_image(template_path, threshold, region=region, screen=screen,
                              mask_dark=mask_dark, mask_threshold=mask_threshold,
                              debug=debug)
        if pos:
            self.human_tap(*pos, jitter=jitter)
            return True
        return False

    def tap_color(self, r: int, g: int, b: int,
                  tolerance: int = 10,
                  region: Optional[Region] = None,
                  screen: Optional["np.ndarray"] = None,
                  jitter: int = 3) -> bool:
        """Find first matching color pixel and tap it. Returns True if found and tapped."""
        pos = self.find_color(r, g, b, tolerance=tolerance, region=region, screen=screen)
        if pos:
            self.human_tap(*pos, jitter=jitter)
            return True
        return False

    # ── OCR-based text detection ───────────────────────────────────────────────

    def find_text(self, text: str,
                  region: Optional[Region] = None,
                  min_confidence: float = 0.7,
                  screen: Optional["np.ndarray"] = None) -> Optional[Tuple[int, int]]:
        """Find a UI text label on screen using OCR. Returns center (x, y) or None.

        Far more robust than template matching for text on varying backgrounds.
        Requires: pip install 'rapidocr>=3.9' onnxruntime
        """
        self._require_cv2()
        engine = _get_ocr_engine()

        frame = screen if screen is not None else self.grab()
        roi, x1, y1 = self._get_roi(frame, region)
        if roi.size == 0:
            return None

        output = engine(roi, use_cls=False)
        if hasattr(output, 'boxes'):
            boxes = output.boxes if output.boxes is not None else []
            txts = output.txts if output.txts is not None else []
            scores = output.scores if output.scores is not None else []
            result = list(zip(boxes, txts, scores))
        else:
            result, _ = output
            result = result or []

        for item in result:
            bbox, recognized, confidence = item
            if text in recognized and confidence >= min_confidence:
                xs = [pt[0] for pt in bbox]
                ys = [pt[1] for pt in bbox]
                cx = int((min(xs) + max(xs)) / 2) + x1
                cy = int((min(ys) + max(ys)) / 2) + y1
                return cx, cy

        return None

    def wait_text(self, text: str,
                  timeout_s: float = 10.0,
                  interval_s: float = 1.0,
                  region: Optional[Region] = None,
                  min_confidence: float = 0.7) -> Optional[Tuple[int, int]]:
        """Poll until text appears on screen. Returns center (x, y) or None on timeout."""
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            self.invalidate_cache()
            pos = self.find_text(text, region=region, min_confidence=min_confidence)
            if pos:
                return pos
            time.sleep(interval_s)
        return None


class HidKey:
    """USB HID keyboard usage codes and modifier bitmasks."""
    MOD_LCTRL  = 0x01
    MOD_LSHIFT = 0x02
    MOD_LALT   = 0x04
    MOD_LGUI   = 0x08
    MOD_RCTRL  = 0x10
    MOD_RSHIFT = 0x20
    MOD_RALT   = 0x40
    MOD_RGUI   = 0x80

    A, B, C, D, E, F, G, H, I, J, K, L, M = range(0x04, 0x11)
    N, O, P, Q, R, S, T, U, V, W, X, Y, Z = range(0x11, 0x1E)

    N1, N2, N3, N4, N5, N6, N7, N8, N9 = range(0x1E, 0x27)
    N0 = 0x27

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

    F1  = 0x3A; F2  = 0x3B; F3  = 0x3C; F4  = 0x3D
    F5  = 0x3E; F6  = 0x3F; F7  = 0x40; F8  = 0x41
    F9  = 0x42; F10 = 0x43; F11 = 0x44; F12 = 0x45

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
    """Parse --devices and --rpc-port from sys.argv and return connected Device list."""
    global _RPC_PORT
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--devices", required=True)
    parser.add_argument("--rpc-port", required=True, type=int)
    parser.add_argument("--device-api", default=None)
    args, _ = parser.parse_known_args()

    _RPC_PORT = args.rpc_port
    serials = [s.strip() for s in args.devices.split(",") if s.strip()]

    print(f"[device] Connecting to {len(serials)} device(s): {serials}", flush=True)
    with ThreadPoolExecutor(max_workers=len(serials)) as ex:
        devices = list(ex.map(Device, serials))
    print(f"[device] All devices connected.", flush=True)
    return devices
