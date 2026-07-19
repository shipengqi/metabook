"""
test_basic.py — 基础功能测试脚本

测试：连接设备 → 按 HOME → 上滑 → 按 BACK
"""
from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device


def run_on_device(device: Device):
    print(f"[{device.serial}] 开始", flush=True)

    device.press("HOME")
    print(f"[{device.serial}] HOME 键 ✓", flush=True)
    device.sleep(1)

    device.swipe(540, 1500, 540, 500, duration_ms=400)
    print(f"[{device.serial}] 上滑 ✓", flush=True)
    device.sleep(1)

    device.press("BACK")
    print(f"[{device.serial}] BACK 键 ✓", flush=True)

    print(f"[{device.serial}] 完成", flush=True)


def main():
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(run_on_device, devices))
    print("所有设备执行完成", flush=True)


if __name__ == "__main__":
    main()
