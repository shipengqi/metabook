"""
dy/debug_tap.py — 诊断点击位置

运行后在截图上标记计算出的点位，保存到 dy/assets/debug_tap.png
用于确认比例坐标是否正确
"""

from lib.device import setup, Device

# 和 search.py 里相同的比例
TAP_X_RATIO = 0.96
TAP_Y_RATIO = 0.04


def run_on_device(dev: Device):
    try:
        import cv2
        import numpy as np
    except ImportError:
        print("需要 opencv: pip install opencv-python-headless numpy")
        return

    import os
    frame = dev.grab(cache=False)
    h, w = frame.shape[:2]

    tap_x = int(w * TAP_X_RATIO)
    tap_y = int(h * TAP_Y_RATIO)
    print(f"[{dev.serial}] 屏幕尺寸: {w}x{h}")
    print(f"[{dev.serial}] 计算点位: ({tap_x}, {tap_y})")

    # 画红圈标记
    out = frame.copy()
    cv2.circle(out, (tap_x, tap_y), 20, (0, 0, 255), 3)
    cv2.drawMarker(out, (tap_x, tap_y), (0, 0, 255), cv2.MARKER_CROSS, 30, 2)

    save_path = os.path.join(os.path.dirname(__file__), "assets", "debug_tap.png")
    cv2.imwrite(save_path, out)
    print(f"[{dev.serial}] 已保存到: {save_path}")


def main():
    devices = setup()
    for dev in devices:
        run_on_device(dev)


if __name__ == "__main__":
    main()
