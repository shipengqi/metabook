# 📖 MetaBook - 使用指南

本指南涵盖从初始配置到高级功能使用的所有内容。

---

## 📋 目录
1. [前置条件](#-前置条件)
2. [安装指南](#-安装指南)
3. [Android 设备配置](#-android-设备配置)
4. [连接设备](#-连接设备)
5. [功能介绍](#-功能介绍)
6. [启动镜像会话](#-启动镜像会话)
7. [脚本引擎](#-脚本引擎)
8. [常见问题排查](#-常见问题排查)

---

## 🛠 前置条件

使用 MetaBook 前，请确保具备以下条件：

- **Android 设备**：Android 5.0 或更高版本（摄像头模式需要 Android 12+，桌面模式需要 Android 11+）。
- **USB 数据线**：高质量数据线（避免使用仅充电线）。
- **电脑**：Windows、macOS 或 Linux。
- **Scrcpy 二进制文件**：应用可自动下载，也可自行提供。

---

## 🚀 安装指南

### 🪟 Windows
1. 从 [Releases](https://github.com/shipengqi/metabook/releases) 页面下载最新 `.exe` 或 `.msi` 安装包。
2. 运行安装程序或独立可执行文件。
3. **智能配置**：首次启动时，MetaBook 会检测是否已安装 `scrcpy`，若未安装则提供一键下载。
4. **scrcpy 自动更新**：启动时，MetaBook 会自动对比已安装的 scrcpy 版本与 GitHub 最新发布版本，若有新版本则弹出一键更新窗口。

### 🍎 macOS
1. 根据架构下载对应的 `.dmg` 文件（**Intel** 或 **Apple Silicon/M1/M2**）。
2. 将 **MetaBook** 图标拖入 **应用程序** 文件夹。
3. **安全提示**：由于应用未经 Apple 签名，可能需要：
   - 前往 **系统设置 > 隐私与安全性**。
   - 滚动至"安全性"部分，点击 **仍要打开**。

### 🐧 Linux
1. 下载 `.AppImage` 或 `.deb` 包。
2. **AppImage**：右键 -> 属性 -> 权限 -> **允许作为程序执行**，然后双击运行。
3. **依赖项**：如遇问题，请确保安装以下依赖：
   ```bash
   sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev
   ```

---

## 📱 Android 设备配置

需要在手机上启用 **开发者选项** 和 **USB 调试**，MetaBook 才能与设备通信。

### 1. 启用开发者选项
1. 在 Android 设备上打开 **设置**。
2. 进入 **关于手机**（通常在底部）。
3. 找到 **版本号**，快速连续点击 **7 次**。
4. 出现提示："您已进入开发者模式！"

### 2. 启用 USB 调试
1. 返回 **设置** 主菜单。
2. 进入 **系统 > 开发者选项**（或直接搜索）。
3. 打开 **USB 调试** 开关。
4. **鼠标/键盘注意事项**：如看到 **通过 USB 安装** 或 **USB 调试（安全设置）** 等选项，也请一并启用。

---

## 🌐 连接设备

### USB 连接（推荐）
1. 用 USB 线将手机连接至电脑。
2. 手机上会弹出提示："是否允许 USB 调试？"
3. 勾选 **始终允许此计算机** 并点击 **允许**。
4. 若设备未自动显示，点击 MetaBook 顶部栏的 **刷新** 按钮。

### 无线连接（Android 11+）
1. 确保手机和电脑连接至 **同一 Wi-Fi 网络**。
2. 在 **开发者选项** 中开启 **无线调试**。
3. 点击 **无线调试** 文字进入其设置页面。
4. 在 MetaBook 中，点击侧边栏的 **🌐 无线连接** 按钮。
5. 在手机上点击 **使用配对码配对设备**。
6. 将手机显示的 **IP 地址**、**端口** 和 **配对码** 输入 MetaBook。
7. 配对成功后，MetaBook 将记住该设备，下次可一键连接！

---

## 🎮 功能介绍

### ⌨️ HID 键盘与鼠标（OTG 模式）
MetaBook 支持高级硬件模拟（HID），带来低延迟体验。
- **HID 键盘**：模拟真实 USB 键盘，是解决波兰语重音、特殊字符及国际键盘布局问题的**唯一方式**。
- **HID 鼠标**：提供高精度原生光标感，消除标准镜像中的"双光标"或延迟问题。
- **纯 HID（无镜像）**：适合仅需用电脑控制手机的场景（如打长段文字或玩游戏时直接看手机屏幕）。

### 📹 专业摄像头模式（网络摄像头）
将手机变为专业硬件控制的网络摄像头。
1. 将 **采集源** 改为 **摄像头**。
2. **扫描镜头**：点击 **刷新镜头** 按钮，MetaBook 将即时扫描手机并在下拉列表中列出所有物理摄像头镜头、原生分辨率及变焦能力。
3. **选择摄像头**：从列表中选择所需镜头（如超广角、前置或后置主摄）。
4. **高级控制**：
   - **手电筒**：直接从 GUI 开关设备闪光灯。
   - **摄像头变焦**：调整动态变焦滑块（1.0x 至 5.0x）以完美构图。
   - **安全分辨率**：高像素镜头以原生 4:3 照片分辨率（如 `4080x3060`）启动时可能因硬件编码限制导致 scrcpy 崩溃。MetaBook 自动将所选分辨率映射为安全的 1080p 标准尺寸（`1920x1080`），确保不崩溃。
   - **帧率**：选择 **自动**（推荐）以使用设备原生采集帧率，或手动选择 **30 FPS**。
5. **OBS 集成**：打开 **OBS Studio**，添加"窗口采集"来源并选择 MetaBook 窗口，再通过 OBS 的 **虚拟摄像头** 在 Zoom、Teams 或 Discord 中使用手机摄像头。

### 🖥️ 桌面模式（虚拟显示器）
将 Android 设备变为副屏或虚拟显示器。
1. 将 **采集源** 改为 **桌面**。
2. **弹性显示**：开启 **弹性显示**，拖动或缩放电脑上的 scrcpy 窗口边框时，手机虚拟显示器的分辨率和宽高比将动态调整以完美适配窗口，无黑边。
3. **背景颜色**：输入十六进制值（如 `#2b2d42`）自定义窗口边框或黑边颜色，支持实时预览。
4. **保持活跃**：启用 **保持活跃** 以模拟活动，防止虚拟显示器在镜像期间关屏或休眠。

### 🖥 图形渲染器（渲染 API）
选择 scrcpy 使用的视频图形渲染器。

- **自动**：推荐默认值，由 scrcpy 自动选择最佳渲染器。
- **手动选择**：可选 Direct3D、OpenGL、OpenGL ES、Metal 或软件渲染。

渲染器选项具有**能力感知**特性：

- MetaBook 读取已安装 scrcpy 版本所声明的能力。
- MetaBook 按主机操作系统过滤选项。
- 不支持的选项自动隐藏（如 Metal 仅在 macOS 上显示）。

### 📂 文件传输与 APK 安装
- **安装应用**：将 `.apk` 文件从电脑拖放至 MetaBook 窗口任意位置即可安装。
- **传输文件**：将任意文件拖入窗口，自动推送至设备的 `/sdcard/Download/` 文件夹。

---

---

## 🪞 启动镜像会话

镜像功能将 Android 屏幕串流至电脑窗口，并开启所有高级功能（包括脚本引擎）所依赖的控制套接字。

### scrcpy 在 Android 端的工作原理

**无需**在手机上手动安装任何内容。启动镜像会话时，MetaBook 自动：

1. 通过 `adb` 将小型辅助二进制文件（`scrcpy-server.jar`）推送至设备。
2. 使用 `adb shell` 在后台启动该文件。
3. 服务端开启视频/音频/控制套接字，供电脑上的 scrcpy 连接。
4. 停止镜像时，服务端自动退出。

Android 端唯一的要求是**启用 USB 调试**（参见 [Android 设备配置](#-android-设备配置)）。

### 前置条件
- 设备已连接（USB 或无线）且在设备列表中可见。
- 电脑上已安装 scrcpy 二进制文件（缺失时 MetaBook 会提示）。
- Android 设备已启用 USB 调试。

### 操作步骤
1. 从左侧设备列表中选择设备。
2. 在 **控制面板** 中配置可选设置（码率、分辨率、音频编解码器等）。
3. 点击 **启动** 按钮。
4. 首次镜像某设备时，Android 可能弹出提示——点击 **允许**。
5. 出现显示设备屏幕的 scrcpy 窗口，可直接用鼠标和键盘操作。
6. 关闭 scrcpy 窗口或点击 MetaBook 中的 **停止** 即可结束镜像。

### 注意事项
- 控制套接字（用于脚本和 HID 输入）仅在**镜像会话运行期间**有效。
- 无线设备建立镜像可能比 USB 稍慢一到两秒。
- 若镜像窗口未打开，请查看下方 **常见问题排查** 部分。

---

## 🤖 脚本引擎

脚本引擎允许通过 Python 脚本在一台或多台 Android 设备上自动执行操作。脚本运行于电脑端，通过本地 RPC 连接与应用通信。

> **重要提示**：执行脚本前，需控制的每台设备都必须有**正在运行的镜像会话**。请先启动镜像（参见 [启动镜像会话](#-启动镜像会话)）。

### 配置

1. 将 `.py` 脚本文件放入电脑上的某个文件夹。
2. 打开 MetaBook 的 **脚本引擎** 面板。
3. 点击 **脚本目录** 旁的文件夹图标，选择该文件夹。
4. 脚本将出现在脚本列表中。

如需使用图像匹配、OCR 或 OSS 上传功能，请按需安装可选依赖：

```bash
# 图像匹配：screenshot()、find_image()、wait_image()
pip install opencv-python-headless numpy

# OCR 文字识别：find_text()、wait_text()
pip install "rapidocr>=3.9" onnxruntime

# OSS 截图上传：capture_burst() oss= 参数
pip install oss2
```

> **注意**：必须安装到脚本实际使用的 Python 环境中。如果报 `ModuleNotFoundError`，错误信息里会显示当前 Python 路径，直接用它来安装：
> ```bash
> /path/to/python -m pip install <package>
> ```

> **网络较慢或安装失败？** 可指定国内镜像源加速下载：
>
> ```bash
> pip install opencv-python-headless numpy oss2 -i https://pypi.tuna.tsinghua.edu.cn/simple
> pip install "rapidocr>=3.9" onnxruntime -i https://pypi.tuna.tsinghua.edu.cn/simple
> ```
>
> 其他可用镜像：
> - 阿里云：`https://mirrors.aliyun.com/pypi/simple`
> - 腾讯云：`https://mirrors.cloud.tencent.com/pypi/simple`
> - 华为云：`https://repo.huaweicloud.com/repository/pypi/simple`

### 运行脚本

1. 在 **脚本引擎** 面板中，选择一台或多台正在镜像的设备。
2. 从列表中选择要运行的脚本。
3. 点击 **运行**，输出（stdout/stderr）将实时显示在下方日志面板中。
4. 点击 **停止** 可随时终止正在运行的脚本。

### 编写脚本

每个脚本必须从 `device_api.py`（由启动器自动注入）中导入并调用 `setup()`：

```python
from device_api import setup, Device

def main():
    devices = setup()          # 连接所有选中的设备
    for dev in devices:
        dev.press("HOME")
        dev.sleep(1)
        dev.tap(540, 960)

if __name__ == "__main__":
    main()
```

### `device_api.py` — 方法参考

| 方法 | 说明 |
|--------|-------------|
| `tap(x, y)` | 点击像素坐标 `(x, y)` |
| `swipe(x1, y1, x2, y2, duration_ms=300)` | 从一点滑动到另一点 |
| `text(s)` | 输入一段文字 |
| `press(key)` | 按下硬件按键（见下方按键列表） |
| `screenshot()` | 截图——返回 OpenCV `numpy` 数组（需安装 `opencv-python-headless`） |
| `find_image(path, threshold=0.8)` | 在屏幕上查找模板图片——返回 `(cx, cy)` 或 `None` |
| `wait_image(path, timeout_s=10, threshold=0.8)` | 等待模板出现——返回坐标或超时时返回 `None` |
| `find_text(text, region=None, min_confidence=0.6)` | OCR 识别屏幕文字——返回 `(cx, cy)` 或 `None`（需安装 `rapidocr`） |
| `wait_text(text, timeout_s=10, region=None)` | 等待文字出现——返回坐标或超时时返回 `None` |
| `sleep(seconds)` | 暂停执行 |
| `disconnect()` | 释放设备控制套接字 |

**`press()` 支持的按键名称：**
`HOME`、`BACK`、`RECENT`、`POWER`、`VOLUME_UP`、`VOLUME_DOWN`、`ENTER`

### 多设备并发执行

使用 `ThreadPoolExecutor` 在多台设备上并发运行同一流程：

```python
from concurrent.futures import ThreadPoolExecutor
from device_api import setup, Device

def run_on_device(dev: Device):
    dev.press("HOME")
    dev.sleep(1)
    dev.swipe(540, 1500, 540, 500, duration_ms=400)

def main():
    devices = setup()
    with ThreadPoolExecutor(max_workers=len(devices)) as ex:
        list(ex.map(run_on_device, devices))

if __name__ == "__main__":
    main()
```

完整示例参见 `scripts/example.py`。

---

## 🔧 常见问题排查

- **找不到设备？**：尝试更换 USB 端口或数据线，确认"USB 调试"仍处于开启状态。
- **视频卡顿？**：降低 **码率**（8M-12M 通常最佳）或降低 **分辨率**。
- **ADB 错误？**：命令失败时，点击侧边栏的 **终止 ADB** 按钮，可在不关闭应用的情况下重置连接桥。
- **二进制文件错误？**：若应用提示找不到 scrcpy，请使用右上角的 **下载器** 重新下载。

---

*发现 Bug 或有建议？欢迎在 [GitHub](https://github.com/shipengqi/metabook/issues) 提交 Issue！*
