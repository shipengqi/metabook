"""
dy/follow.py — 抖音搜索用户并关注脚本

流程：
  1. 启动抖音
  2. 点击搜索按钮
  3. 输入搜索关键词并确认
  4. 在 tab 栏里找「用户」tab（没找到就左滑再找）
  5. 点击「用户」tab
"""

from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device
from lib.coords import get_coord
from lib.task import fetch_task

TASK_NAME = "dy_follow"

# ── 脚本逻辑 ─────────────────────────────────────────────────────────────────


def run_on_device(dev: Device, keyword: str):
    serial = dev.serial
    print(f"[{serial}] 启动抖音", flush=True)

    dev.start_app("com.ss.android.ugc.aweme")
    dev._human_sleep(3.0)

    search_x, search_y = get_coord(dev, "dy.search_btn")
    print(f"[{serial}] 点击搜索按钮 ({search_x}, {search_y})", flush=True)
    dev.human_tap(search_x, search_y)
    dev._human_sleep(1.5)

    print(f"[{serial}] 输入搜索词：{keyword}", flush=True)
    dev.clear_and_text(keyword)
    dev._human_sleep(0.8)

    print(f"[{serial}] 确认搜索", flush=True)
    dev.press("ENTER")
    dev._human_sleep(3.0)

    w, h = dev._screen_size()
    tab_region = (0, int(h * 0.09), w, int(h * 0.17))
    fx, fy = get_coord(dev, "dy.search_tab_swipe_from")
    tx, ty = get_coord(dev, "dy.search_tab_swipe_to")
    dev.invalidate_cache()  # 确保使用搜索结果页的新截图

    pos = None
    for _ in range(5):
        pos = dev.find_text("用户", region=tab_region)
        if pos:
            break
        print(f"[{serial}] 未找到「用户」tab，左滑一次", flush=True)
        dev.swipe(fx, fy, tx, ty, duration_ms=300)
        dev._human_sleep(1.5)
        dev.invalidate_cache()

    if pos is None:
        raise RuntimeError(f"[{serial}] 多次滑动后仍未找到「用户」tab")

    print(f"[{serial}] 点击「用户」tab {pos}", flush=True)
    dev.human_tap(*pos)
    dev._human_sleep(1.5)

    print(f"[{serial}] 进入用户搜索结果 ✓", flush=True)


def main():
    task = fetch_task(TASK_NAME)
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(lambda dev: run_on_device(dev, task["keyword"]), devices))
    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
