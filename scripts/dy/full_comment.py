"""
dy/full_comment.py — 抖音搜索直播间并评论脚本

流程：
  1. 启动抖音
  2. 点击搜索按钮，输入关键词（从后台任务获取）
  3. 在 tab 栏找到「直播」tab 并点击
  4. 点击第一个直播间进入
  5. 等待直播间加载
  6. 逐条发送所有评论（间隔时间从任务配置读取）
"""

from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device, flush_uploads
from lib.coords import get_coord
from lib.task import fetch_task, comment_sleep
from lib.oss import load_oss

TASK_NAME = "dy-qirui"


def run_on_device(dev: Device, keyword: str, phrases: list, comment_interval: float, oss=None):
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

    # 找「直播」tab
    w, h = dev._screen_size()
    tab_region = (0, int(h * 0.09), w, int(h * 0.17))
    fx, fy = get_coord(dev, "dy.search_tab_swipe_from")
    tx, ty = get_coord(dev, "dy.search_tab_swipe_to")
    dev.invalidate_cache()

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
        raise RuntimeError(f"[{serial}] 未找到「直播」tab")

    print(f"[{serial}] 点击「直播」tab {pos}", flush=True)
    dev.human_tap(*pos)
    dev._human_sleep(2.0)

    # 点击第一个直播间
    lx, ly = get_coord(dev, "dy.live_first_result")
    print(f"[{serial}] 点击第一个直播间 ({lx}, {ly})", flush=True)
    dev.human_tap(lx, ly)
    dev._human_sleep(4.0)

    # 逐条发送所有评论
    print(f"[{serial}] 开始发送 {len(phrases)} 条评论", flush=True)
    for i, phrase in enumerate(phrases, 1):
        cx, cy = get_coord(dev, "dy.comment_input")
        dev.human_tap(cx, cy)
        dev._human_sleep(1.0)
        dev.clear_and_text(phrase)
        dev._human_sleep(0.8)
        dev.press("ENTER")
        print(f"[{serial}] 评论 {i}/{len(phrases)}: {phrase}", flush=True)
        dev.capture_burst(label=f"comment_{i}", oss=oss, task_name=TASK_NAME)
        comment_sleep(comment_interval)

    print(f"[{serial}] 全部评论完成 ✓", flush=True)


def main():
    task = fetch_task(TASK_NAME)
    oss = load_oss()
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(
            lambda dev: run_on_device(
                dev, task["keyword"], task["phrases"], task["comment_interval"], oss
            ),
            devices,
        ))
    flush_uploads()
    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
