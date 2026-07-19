"""
lib/oss.py — 阿里云 OSS 上传客户端

load_oss() 从 configs/oss.json 读取配置，返回 OssClient 实例。

用法：
    from lib.oss import OssClient

    oss = OssClient(
        access_key_id="LTAI...",
        access_key_secret="...",
        bucket_name="my-bucket",
        endpoint="https://oss-cn-hangzhou.aliyuncs.com",
    )
    img = dev.grab(cache=False)
    key = oss.upload_task_screenshot(img, "daily_checkin", dev.serial, "step1")
    url = oss.presign(key, expires_s=86400)
"""

import json
import os
import re
import sys
import time
from typing import List, Optional

_CONFIG_PATH = os.path.join(os.path.dirname(__file__), "..", "configs", "oss.json")


def load_oss() -> "OssClient":
    """Load OssClient from configs/oss.json."""
    path = os.path.normpath(_CONFIG_PATH)
    with open(path, encoding="utf-8") as f:
        cfg = json.load(f)
    return OssClient(
        access_key_id=cfg["access_key_id"],
        access_key_secret=cfg["access_key_secret"],
        bucket_name=cfg["bucket_name"],
        endpoint=cfg["endpoint"],
    )

try:
    import cv2
    HAS_CV2 = True
except ImportError:
    HAS_CV2 = False

try:
    import oss2
    HAS_OSS2 = True
except ImportError:
    HAS_OSS2 = False


def _pip_hint(*packages: str) -> str:
    return f"{sys.executable} -m pip install {' '.join(packages)}"


class OssClient:
    """Aliyun OSS client for uploading screenshots and other files."""

    def __init__(self, access_key_id: str, access_key_secret: str,
                 bucket_name: str, endpoint: str):
        if not HAS_OSS2:
            raise ImportError(
                f"oss2 is required for OssClient.\n"
                f"Run: {_pip_hint('oss2')}"
            )
        auth = oss2.Auth(access_key_id, access_key_secret)
        self._bucket = oss2.Bucket(auth, endpoint, bucket_name)

    def upload_screenshot(self, img, key: str, quality: int = 90) -> str:
        """Encode a BGR numpy array as JPEG and upload to OSS. Returns the key."""
        if not HAS_CV2:
            raise ImportError(
                f"opencv-python-headless is required for upload_screenshot.\n"
                f"Run: {_pip_hint('opencv-python-headless', 'numpy')}"
            )
        ok, buf = cv2.imencode(".jpg", img, [cv2.IMWRITE_JPEG_QUALITY, quality])
        if not ok:
            raise RuntimeError("cv2.imencode failed to encode image as JPEG")
        self._bucket.put_object(key, buf.tobytes())
        return key

    def upload_bytes(self, data: bytes, key: str,
                     content_type: str = "application/octet-stream") -> str:
        """Upload raw bytes to OSS. Returns the key."""
        self._bucket.put_object(key, data, headers={"Content-Type": content_type})
        return key

    def presign(self, key: str, expires_s: int = 3600) -> str:
        """Return a presigned GET URL valid for expires_s seconds."""
        return self._bucket.sign_url("GET", key, expires_s)

    def delete(self, key: str) -> None:
        """Delete an object from OSS."""
        self._bucket.delete_object(key)

    def list_objects(self, prefix: str = "", max_keys: int = 100) -> List[str]:
        """List object keys under prefix. Returns absolute key strings."""
        return [
            obj.key
            for obj in oss2.ObjectIterator(self._bucket, prefix=prefix, max_keys=max_keys)
        ]

    def upload_task_screenshot(self, img, task_id: str, device_serial: str,
                               name: str, quality: int = 90) -> str:
        """Upload a screenshot with a structured key: {task_id}/{device_serial}/{name}_{ts}.jpg

        task_id:       script-defined identifier, e.g. "daily_checkin"
        device_serial: dev.serial
        name:          step label, e.g. "login_done"
        Returns the full OSS key.
        """
        safe_name = re.sub(r'[^\w]', '_', name)
        timestamp = time.strftime("%Y%m%d_%H%M%S")
        key = f"{task_id}/{device_serial}/{safe_name}_{timestamp}.jpg"
        return self.upload_screenshot(img, key, quality=quality)

    def list_task_screenshots(self, task_id: str,
                              device_serial: str = None,
                              max_keys: int = 1000) -> List[str]:
        """List all screenshot keys for a task, optionally filtered by device."""
        prefix = f"{task_id}/{device_serial}/" if device_serial else f"{task_id}/"
        return self.list_objects(prefix=prefix, max_keys=max_keys)
