"""
test_hid.py — 测试 HID 键盘和鼠标输入

运行方式（由 Metabook app 启动）：
  直接在 app 里选择此脚本运行即可

测试内容：
  1. HID 键盘：输入 "hello"
  2. HID 键盘：按 Enter
  3. HID 键盘：Ctrl+A（全选）
  4. HID 鼠标：右移再下移
  5. HID 鼠标：左键单击
"""

import time
from device_api import setup, HidKey, HidMouse


def run_on_device(dev):
    serial = dev.serial
    print(f"[{serial}] 开始 HID 测试")

    # ── 1. 打开记事本或任意文本输入框 ──
    # 先按 HOME 回到桌面，再等一下
    dev.press("HOME")
    time.sleep(1)

    # ── 2. 键盘：输入 "hello" ──
    print(f"[{serial}] 键盘：输入 hello")
    for key in [HidKey.H, HidKey.E, HidKey.L, HidKey.L, HidKey.O]:
        dev.hid_key([key])
        time.sleep(0.05)

    # ── 3. 键盘：按 Enter ──
    print(f"[{serial}] 键盘：Enter")
    dev.hid_key([HidKey.ENTER])
    time.sleep(0.2)

    # ── 4. 键盘：Ctrl+A（全选） ──
    print(f"[{serial}] 键盘：Ctrl+A")
    dev.hid_key([HidKey.A], modifiers=HidKey.MOD_LCTRL)
    time.sleep(0.2)

    # ── 5. 键盘：Delete ──
    print(f"[{serial}] 键盘：Delete")
    dev.hid_key([HidKey.DELETE])
    time.sleep(0.2)

    # ── 6. 鼠标：右移 200px（分 4 步，每步 50） ──
    print(f"[{serial}] 鼠标：右移 200px")
    for _ in range(4):
        dev.hid_mouse(dx=50)
        time.sleep(0.02)

    # ── 7. 鼠标：下移 100px ──
    print(f"[{serial}] 鼠标：下移 100px")
    for _ in range(2):
        dev.hid_mouse(dy=50)
        time.sleep(0.02)

    # ── 8. 鼠标：左键单击 ──
    print(f"[{serial}] 鼠标：左键单击")
    dev.hid_mouse(buttons=HidMouse.LEFT)
    time.sleep(0.05)
    dev.hid_mouse(buttons=0)
    time.sleep(0.2)

    # ── 9. 鼠标：滚轮向下 ──
    print(f"[{serial}] 鼠标：滚轮向下")
    dev.hid_mouse(wheel=-30)
    time.sleep(0.2)

    print(f"[{serial}] HID 测试完成 ✓")


def main():
    from concurrent.futures import ThreadPoolExecutor
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(run_on_device, devices))


if __name__ == "__main__":
    main()
