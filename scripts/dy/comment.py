"""
dy/comment.py — 抖音评论脚本

假设已进入直播间，逐条发送后台任务配置的所有评论。

流程：
  1. 从后台获取任务配置（phrases + comment_interval）
  2. 逐条点击评论输入框、输入、发送
  3. 每条间隔 comment_interval 秒（0 则随机 2-5s）
"""

from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device
from lib.coords import get_coord
from lib.task import fetch_task, comment_sleep

TASK_NAME = "dy_comment"


def run_on_device(dev: Device, phrases: list, comment_interval: float):
    serial = dev.serial
    print(f"[{serial}] 开始发送 {len(phrases)} 条评论", flush=True)

    for i, phrase in enumerate(phrases, 1):
        cx, cy = get_coord(dev, "dy.comment_input")
        dev.human_tap(cx, cy)
        dev._human_sleep(1.0)
        dev.clear_and_text(phrase)
        dev._human_sleep(0.8)
        dev.press("ENTER")
        print(f"[{serial}] 评论 {i}/{len(phrases)}: {phrase}", flush=True)
        comment_sleep(comment_interval)

    print(f"[{serial}] 全部评论完成 ✓", flush=True)


def main():
    task = fetch_task(TASK_NAME)
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(
            lambda dev: run_on_device(dev, task["phrases"], task["comment_interval"]),
            devices,
        ))
    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
