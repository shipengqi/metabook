"""
test_all_ops.py — 全操作覆盖测试脚本

覆盖范围：
  1. 系统按键（HOME / BACK / RECENT / VOLUME）
  2. 触摸点击（tap）
  3. 触摸滑动（swipe）
  4. 文字输入（send_text）
  5. HID 键盘（字母、数字、功能键、修饰键组合）
  6. HID 鼠标（移动、左键、右键、滚轮）
  7. 截图（screenshot，需要 opencv）

运行方式：在 Metabook app 脚本面板选择此文件运行。
每步操作后打印 ✓ 或 ✗，方便逐项确认。
"""

import time
from concurrent.futures import ThreadPoolExecutor
from lib.device import setup, Device, HidKey, HidMouse


def check(label: str, fn):
    """执行一步操作，捕获异常并打印结果。"""
    try:
        fn()
        print(f"  ✓ {label}", flush=True)
        return True
    except Exception as e:
        print(f"  ✗ {label} — {e}", flush=True)
        return False


def run_on_device(dev: Device):
    serial = dev.serial
    print(f"\n{'='*50}", flush=True)
    print(f"[{serial}] 开始全量测试", flush=True)
    print(f"{'='*50}", flush=True)

    # ── 1. 系统按键 ──────────────────────────────────
    print(f"\n[{serial}] § 1. 系统按键", flush=True)
    check("HOME",        lambda: dev.press("HOME"))
    dev.sleep(0.8)
    check("VOLUME_UP",   lambda: dev.press("VOLUME_UP"))
    dev.sleep(0.3)
    check("VOLUME_DOWN", lambda: dev.press("VOLUME_DOWN"))
    dev.sleep(0.3)
    check("RECENT",      lambda: dev.press("RECENT"))
    dev.sleep(0.8)
    check("BACK",        lambda: dev.press("BACK"))
    dev.sleep(0.5)
    check("HOME (回桌面)", lambda: dev.press("HOME"))
    dev.sleep(1)

    # ── 2. 触摸点击 ──────────────────────────────────
    print(f"\n[{serial}] § 2. 触摸点击 (tap)", flush=True)
    check("tap 屏幕中心",  lambda: dev.tap(600, 1335))
    dev.sleep(0.5)
    check("tap 左上角",   lambda: dev.tap(100, 200))
    dev.sleep(0.5)
    check("tap 右下角",   lambda: dev.tap(1100, 2400))
    dev.sleep(0.5)

    # ── 3. 触摸滑动 ──────────────────────────────────
    print(f"\n[{serial}] § 3. 触摸滑动 (swipe)", flush=True)
    check("HOME (回桌面)", lambda: dev.press("HOME"))
    dev.sleep(0.8)
    check("上滑（回桌面手势）", lambda: dev.swipe(600, 2000, 600, 400, duration_ms=400))
    dev.sleep(0.8)
    check("下滑（下拉通知栏）", lambda: dev.swipe(600, 100, 600, 1000, duration_ms=400))
    dev.sleep(0.5)
    check("BACK 关闭通知栏",   lambda: dev.press("BACK"))
    dev.sleep(0.5)
    check("左滑",  lambda: dev.swipe(900, 1335, 200, 1335, duration_ms=300))
    dev.sleep(0.5)
    check("右滑",  lambda: dev.swipe(200, 1335, 900, 1335, duration_ms=300))
    dev.sleep(0.5)

    # ── 4. send_text ──────────────────────────────────
    print(f"\n[{serial}] § 4. send_text（adb 注入，对比用）", flush=True)
    check("send_text 'hello'", lambda: dev.text("hello"))
    dev.sleep(0.3)
    check("DELETE 清除",       lambda: dev.press("BACK"))
    dev.sleep(0.3)

    # ── 5. HID 键盘 ──────────────────────────────────
    print(f"\n[{serial}] § 5. HID 键盘", flush=True)
    check("HOME (回桌面)", lambda: dev.press("HOME"))
    dev.sleep(0.8)
    check("下滑打开搜索框", lambda: dev.swipe(600, 400, 600, 1000, duration_ms=300))
    dev.sleep(1.5)

    check("hid_key A",     lambda: dev.hid_key([HidKey.A]))
    dev.sleep(0.1)
    check("hid_key Z",     lambda: dev.hid_key([HidKey.Z]))
    dev.sleep(0.1)
    check("hid_key 1",     lambda: dev.hid_key([HidKey.N1]))
    dev.sleep(0.1)
    check("hid_key 0",     lambda: dev.hid_key([HidKey.N0]))
    dev.sleep(0.1)
    check("hid_key ENTER",     lambda: dev.hid_key([HidKey.ENTER]))
    dev.sleep(0.1)
    check("hid_key BACKSPACE", lambda: dev.hid_key([HidKey.BACKSPACE]))
    dev.sleep(0.1)
    check("hid_key ESC",       lambda: dev.hid_key([HidKey.ESC]))
    dev.sleep(0.1)
    check("hid_key TAB",       lambda: dev.hid_key([HidKey.TAB]))
    dev.sleep(0.1)
    check("hid_key SPACE",     lambda: dev.hid_key([HidKey.SPACE]))
    dev.sleep(0.1)
    check("Shift+A（大写 A）",  lambda: dev.hid_key([HidKey.A], modifiers=HidKey.MOD_LSHIFT))
    dev.sleep(0.1)
    check("Ctrl+A（全选）",     lambda: dev.hid_key([HidKey.A], modifiers=HidKey.MOD_LCTRL))
    dev.sleep(0.1)
    check("Ctrl+C（复制）",     lambda: dev.hid_key([HidKey.C], modifiers=HidKey.MOD_LCTRL))
    dev.sleep(0.1)
    check("Ctrl+V（粘贴）",     lambda: dev.hid_key([HidKey.V], modifiers=HidKey.MOD_LCTRL))
    dev.sleep(0.1)
    check("hid_key A+B 同时",  lambda: dev.hid_key([HidKey.A, HidKey.B]))
    dev.sleep(0.1)
    check("hid_key SHIFT down", lambda: dev.hid_key([], modifiers=HidKey.MOD_LSHIFT, action="down"))
    dev.sleep(0.05)
    check("hid_key A（Shift 按住）", lambda: dev.hid_key([HidKey.A]))
    dev.sleep(0.05)
    check("hid_key SHIFT up",   lambda: dev.hid_key([], modifiers=HidKey.MOD_LSHIFT, action="up"))
    dev.sleep(0.1)

    # ── 6. HID 鼠标 ──────────────────────────────────
    print(f"\n[{serial}] § 6. HID 鼠标", flush=True)
    check("HOME (回桌面)", lambda: dev.press("HOME"))
    dev.sleep(0.8)
    check("鼠标右移 100px",  lambda: [dev.hid_mouse(dx=50) or time.sleep(0.02) for _ in range(2)])
    check("鼠标下移 100px",  lambda: [dev.hid_mouse(dy=50) or time.sleep(0.02) for _ in range(2)])
    check("鼠标左移 100px",  lambda: [dev.hid_mouse(dx=-50) or time.sleep(0.02) for _ in range(2)])
    check("鼠标上移 100px",  lambda: [dev.hid_mouse(dy=-50) or time.sleep(0.02) for _ in range(2)])
    check("左键按下",  lambda: dev.hid_mouse(buttons=HidMouse.LEFT))
    dev.sleep(0.05)
    check("左键松开",  lambda: dev.hid_mouse(buttons=0))
    dev.sleep(0.2)
    check("右键单击",  lambda: (dev.hid_mouse(buttons=HidMouse.RIGHT), dev.sleep(0.05), dev.hid_mouse(buttons=0)))
    dev.sleep(0.2)
    check("滚轮向下",  lambda: dev.hid_mouse(wheel=-30))
    dev.sleep(0.2)
    check("滚轮向上",  lambda: dev.hid_mouse(wheel=30))
    dev.sleep(0.2)

    # ── 7. 截图 ──────────────────────────────────────
    print(f"\n[{serial}] § 7. 截图 (screenshot)", flush=True)
    try:
        img = dev.screenshot()
        h, w = img.shape[:2]
        print(f"  ✓ screenshot — {w}x{h} px", flush=True)
    except ImportError:
        print("  - screenshot 跳过（未安装 opencv-python-headless）", flush=True)
    except Exception as e:
        print(f"  ✗ screenshot — {e}", flush=True)

    print(f"\n[{serial}] 全量测试完成", flush=True)


def main():
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(run_on_device, devices))
    print("\n所有设备测试完成", flush=True)


if __name__ == "__main__":
    main()
