"""
dy/search.py — 抖音搜索脚本

流程：
  1. 启动抖音
  2. 等待首页加载
  3. 点击搜索按钮
  4. 输入搜索关键词并确认
  5. 向左滑动搜索结果 tab 栏
  6. 点击「直播」tab
"""

from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device
from lib.coords import get_coord
from lib.task import fetch_task

TASK_NAME = "dy_search"

# ── 脚本逻辑 ─────────────────────────────────────────────────────────────────


def run_on_device(dev: Device, keyword: str):
    serial = dev.serial
    print(f"[{serial}] 启动抖音", flush=True)

    dev.start_app("com.ss.android.ugc.aweme")
    dev._human_sleep(3.0)  # 等待首页加载

    # 按设备型号/分辨率查坐标，自动适配不同机型
    search_x, search_y = get_coord(dev, "dy.search_btn")
    print(f"[{serial}] 点击搜索按钮 ({search_x}, {search_y})", flush=True)
    dev.human_tap(search_x, search_y)
    dev._human_sleep(1.5)  # 等待搜索框弹出

    print(f"[{serial}] 输入搜索词：{keyword}", flush=True)
    dev.clear_and_text(keyword)
    dev._human_sleep(0.8)

    print(f"[{serial}] 确认搜索", flush=True)
    dev.press("ENTER")
    dev._human_sleep(3.0)  # 等待搜索结果页加载完成

    # 在 tab 栏里找「直播」，没找到就左滑再找，最多滑 5 次
    w, h = dev._screen_size()
    tab_region = (0, int(h * 0.09), w, int(h * 0.17))
    fx, fy = get_coord(dev, "dy.search_tab_swipe_from")
    tx, ty = get_coord(dev, "dy.search_tab_swipe_to")
    dev.invalidate_cache()  # 确保使用搜索结果页的新截图

    pos = None
    for _ in range(5):
        pos = dev.find_text("直播", region=tab_region)
        if pos:
            break
        print(f"[{serial}] 未找到「直播」tab，左滑一次", flush=True)
        dev.swipe(fx, fy, tx, ty, duration_ms=300)
        dev._human_sleep(1.5)
        dev.invalidate_cache()

    if pos is None:
        raise RuntimeError(f"[{serial}] 多次滑动后仍未找到「直播」tab")

    print(f"[{serial}] 点击「直播」tab {pos}", flush=True)
    dev.human_tap(*pos)
    dev._human_sleep(1.5)

    print(f"[{serial}] 搜索直播完成 ✓", flush=True)


def main():
    task = fetch_task(TASK_NAME)
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(lambda dev: run_on_device(dev, task["keyword"]), devices))
    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
