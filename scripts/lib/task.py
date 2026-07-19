"""
lib/task.py — 任务配置加载器

从 configs/backend.json 读取后台连接信息，调用 BackendClient.get_live_task()
获取任务配置，统一供各脚本使用。

用法：
    from lib.task import fetch_task, comment_sleep

    task = fetch_task("dy_search")
    keyword  = task["keyword"]
    phrases  = task["phrases"]
    interval = task["comment_interval"]
"""

import json
import os
import random
import time

from lib.backend import BackendClient

_CONFIG_PATH = os.path.join(os.path.dirname(__file__), "..", "configs", "backend.json")


def load_backend() -> BackendClient:
    """Load BackendClient from configs/backend.json."""
    path = os.path.normpath(_CONFIG_PATH)
    with open(path, encoding="utf-8") as f:
        cfg = json.load(f)
    return BackendClient(
        url=cfg["url"],
        api_key=cfg["api_key"],
        timeout=cfg.get("timeout", 30),
        max_retries=cfg.get("max_retries", 3),
        retry_delay=cfg.get("retry_delay", 2.0),
    )


def fetch_task(task_name: str) -> dict:
    """Fetch task config from backend.

    Returns:
        {
            "keyword":          str,   # task.search_keyword, fallback to task.room_id
            "phrases":          [str], # list of comment strings
            "comment_count":    int,   # max comments (0 = no limit)
            "comment_interval": float, # seconds between comments (0 = random)
            "task":             dict,  # full raw task dict
        }

    Raises RuntimeError if backend is unreachable or task has no keyword.
    """
    client = load_backend()
    result = client.get_live_task(task_name)
    task = result["task"]

    keyword = task.get("search_keyword") or task.get("room_id") or ""
    if not keyword:
        raise RuntimeError(
            f"Task '{task_name}' has no search_keyword or room_id"
        )

    print(f"[task] {task_name}: keyword={keyword!r} phrases={len(result['phrases'])} "
          f"interval={task.get('comment_interval', 0)}s", flush=True)

    return {
        "keyword":          keyword,
        "phrases":          result["phrases"],
        "comment_count":    task.get("comment_count", 0),
        "comment_interval": float(task.get("comment_interval", 0)),
        "task":             task,
    }


def comment_sleep(interval: float):
    """Sleep between comments with jitter.

    interval == 0: random 2–5 s
    interval  > 0: interval ± 20% jitter (min 0.5 s)
    """
    if interval <= 0:
        time.sleep(random.uniform(2.0, 5.0))
    else:
        jitter = interval * random.uniform(-0.2, 0.2)
        time.sleep(max(0.5, interval + jitter))
