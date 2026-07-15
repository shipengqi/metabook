"""
example.py — 示例脚本

演示：在所有选中的设备上并发执行同一个自动化流程。
"""
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from device_api import setup, Device


def run_on_device(device: Device):
    print(f"[{device.serial}] 开始执行", flush=True)

    # 示例：截图并查找模板图片
    # pos = device.find_image("templates/start_btn.png", threshold=0.85)
    # if pos:
    #     print(f"[{device.serial}] 找到按钮，点击 {pos}", flush=True)
    #     device.tap(*pos)
    #     device.sleep(2)

    # 示例：直接操作
    device.press("HOME")
    device.sleep(1)

    # 示例：滑动
    # device.swipe(540, 1500, 540, 500, duration_ms=500)

    print(f"[{device.serial}] 执行完成", flush=True)


def main():
    devices = setup()

    # 并发在所有设备上执行
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(run_on_device, devices))

    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
