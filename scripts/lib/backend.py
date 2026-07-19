"""
lib/backend.py — Metabook 后台 API 客户端

用法：
    from lib.backend import BackendClient

    backend = BackendClient(
        url="http://your-server/api",
        api_key="your_api_key",
    )
    result = backend.get_live_task("daily_checkin")
    task    = result["task"]
    phrases = result["phrases"]
"""

import json
import time
import urllib.request
import urllib.error
import urllib.parse
from typing import Optional


class BackendClient:
    """HTTP client for the Metabook backend service. Uses stdlib only."""

    def __init__(self, url: str, api_key: str,
                 timeout: int = 30,
                 max_retries: int = 3,
                 retry_delay: float = 2.0):
        self._base_url = url.rstrip("/")
        self._api_key = api_key
        self._timeout = timeout
        self._max_retries = max_retries
        self._retry_delay = retry_delay

    def _request(self, method: str, path: str,
                 params: Optional[dict] = None,
                 body: Optional[dict] = None) -> dict:
        """Execute an HTTP request with retry on network errors. Returns parsed JSON."""
        url = self._base_url + path
        if params:
            url += "?" + urllib.parse.urlencode(params)
        data = json.dumps(body).encode() if body else None
        req = urllib.request.Request(
            url,
            data=data,
            headers={
                "Content-Type": "application/json",
                "Authorization": self._api_key,
            },
            method=method,
        )
        last_err = None
        for attempt in range(self._max_retries):
            try:
                with urllib.request.urlopen(req, timeout=self._timeout) as resp:
                    return json.loads(resp.read())
            except urllib.error.HTTPError as e:
                try:
                    return json.loads(e.read())
                except Exception:
                    raise RuntimeError(f"HTTP {e.code} {e.reason} on {method} {path}")
            except urllib.error.URLError as e:
                last_err = e
                if attempt < self._max_retries - 1:
                    time.sleep(self._retry_delay)
        raise RuntimeError(
            f"Network error on {method} {path} after {self._max_retries} attempts: {last_err}"
        )

    def _parse(self, body: dict) -> dict:
        """Normalize response into {success, data, error}."""
        return {
            "success": body.get("code") == 200,
            "data": body.get("data"),
            "error": body.get("message") or body.get("msg") or "",
        }

    def check_connection(self) -> bool:
        """Return True if the backend server is reachable and healthy."""
        try:
            body = self._request("GET", "/health")
            return body.get("status") == "ok" or body.get("code") == 200
        except RuntimeError:
            return False

    def get_config(self) -> Optional[dict]:
        """Fetch system configuration. Returns data dict or None on failure."""
        try:
            result = self._parse(self._request("GET", "/config"))
            return result["data"] if result["success"] else None
        except RuntimeError:
            return None

    def get_live_task(self, task_name: str) -> dict:
        """Fetch live task config and phrase list for the given task name.

        Returns {"task": {...}, "phrases": [...]} on success.
        Raises RuntimeError on failure.
        """
        body = self._request("GET", "/live/task", params={"name": task_name})
        result = self._parse(body)
        if not result["success"]:
            raise RuntimeError(f"get_live_task({task_name!r}) failed: {result['error']}")
        return {
            "task": result["data"].get("task", {}),
            "phrases": result["data"].get("phrases", []),
        }
