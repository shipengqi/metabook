# 📖 MetaBook v4 - User Guide

This guide provides everything you need to know to get started with MetaBook, from initial setup to advanced feature usage.

---

## 📋 Table of Contents
1. [Prerequisites](#-prerequisites)
2. [Installation Guide](#-installation-guide)
3. [Android Device Setup](#-android-device-setup)
4. [Connecting Your Device](#-connecting-your-device)
5. [Feature Guide](#-feature-guide)
6. [Starting a Mirror Session](#-starting-a-mirror-session)
7. [Script Engine](#-script-engine)
8. [Troubleshooting](#-troubleshooting)

---

## 🛠 Prerequisites

Before using MetaBook, ensure you have the following:

- **Android Device**: Running Android 5.0 or higher (Android 12+ required for Camera Mode, Android 11+ for Desktop Mode).
- **USB Cable**: A high-quality data cable (avoid charging-only cables).
- **PC**: Windows, macOS, or Linux.
- **Scrcpy Binaries**: The app can download these for you automatically, but you can also provide your own.

---

## 🚀 Installation Guide

### 🪟 Windows
1. Download the latest `.exe` or `.msi` from the [Releases](https://github.com/shipengqi/metabook/releases) page.
2. Run the installer or standalone executable.
3. **Smart Setup**: On the first launch, MetaBook will detect if you have `scrcpy` installed. If not, it will offer a one-click download.
4. **Automated Updates**: When launched, MetaBook v4 will automatically check your installed version against Genymobile's latest official release and prompt you with a beautiful one-click update modal if a new version is available.

### 🍎 macOS
1. Download the `.dmg` file matching your architecture (**Intel** or **Apple Silicon/M1/M2**).
2. Drag the **MetaBook** icon into your **Applications** folder.
3. **Security Note**: Since the app is not signed by Apple, you may need to:
   - Go to **System Settings > Privacy & Security**.
   - Scroll down to "Security" and click **Open Anyway**.

### 🐧 Linux
1. Download the `.AppImage` or `.deb` package.
2. **AppImage**: Right-click -> Properties -> Permissions -> **Allow executing file as program**. Double-click to run.
3. **Dependencies**: Ensure you have the following installed if you encounter issues:
   ```bash
   sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev
   ```

---

## 📱 Android Device Setup

You must enable **Developer Options** and **USB Debugging** on your phone for MetaBook to communicate with it.

### 1. Enable Developer Options
1. Open **Settings** on your Android device.
2. Go to **About Phone** (usually at the bottom).
3. Find the **Build Number** and tap it **7 times** rapidly.
4. You will see a toast message: "You are now a developer!"

### 2. Enable USB Debugging
1. Go back to the main **Settings** menu.
2. Go to **System > Developer Options** (or search for it).
3. Toggle ON **USB Debugging**.
4. **Important for Mice/Keyboards**: If you see options like **Install via USB** or **USB Debugging (Security Settings)**, enable them too.

---

## 🌐 Connecting Your Device

### USB Connection (Recommended)
1. Plug your phone into your PC via USB.
2. A prompt will appear on your phone: "Allow USB Debugging?".
3. Check **Always allow from this computer** and tap **Allow**.
4. In MetaBook, click the **Refresh** button in the header if the device doesn't appear automatically.

### Wireless Connection (Android 11+)
1. Ensure both your Phone and PC are on the **same Wi-Fi network**.
2. In **Developer Options**, toggle ON **Wireless Debugging**.
3. Tap on the **Wireless Debugging** text to enter its settings.
4. In MetaBook, click the **🌐 Wireless Connect** button in the sidebar.
5. Tap **Pair device with pairing code** on your phone.
6. Enter the **IP Address**, **Port**, and **Pairing Code** shown on your phone into MetaBook.
7. Once paired, MetaBook will remember your device for future one-click connections!

---

## 🎮 Feature Guide

### ⌨️ HID Keyboard & Mouse (OTG Mode)
MetaBook v4 features advanced hardware simulation (HID) for a lag-free experience.
- **HID Keyboard**: Simulates a real USB keyboard. This is the **only way** to fix issues with Polish accents, special characters, and international layouts.
- **HID Mouse**: Provides a high-precision, native cursor feel. Eliminates the "double cursor" or lag found in standard mirroring.
- **Pure HID (No Mirror)**: Perfect for when you only want to use your PC as a "controller" for your phone (e.g., typing long messages or playing games while looking at the phone screen).

### 📹 Pro Camera Mode (Webcam)
Turn your phone into a professional, hardware-controlled webcam.
1. Change **Capture Source** to **Camera**.
2. **Scan Lenses**: Click the **Refresh Lenses** button. MetaBook will instantly scan your phone and populate a spacious dropdown with all physical camera lenses, native resolutions, and zoom capabilities.
3. **Select Camera**: Select your desired lens (e.g., Ultra-Wide, Front, or Main Back) from the list.
4. **Advanced Controls**:
   - **Camera Torch**: Toggle your device's physical flashlight on or off directly from the GUI.
   - **Camera Zoom**: Adjust the dynamic zoom level slider (1.0x to 5.0x) to frame your feed perfectly.
   - **Failsafe Resolution**: Standard high-megapixel phone lenses can crash scrcpy if launched at their native 4:3 photo resolution (e.g., `4080x3060`) due to hardware video encoder limits. MetaBook automatically maps your selected resolution and defaults to a safe 1080p standard size (`1920x1080`), ensuring a crash-free experience.
   - **FPS**: Set to **Auto** (recommended) to let your device run at its native capture frame rate, or select **30 FPS**.
5. **OBS Integration**: Open **OBS Studio**, add a "Window Capture" source, and select the MetaBook window. Use OBS's **Virtual Camera** to use your phone in Zoom, Teams, or Discord.

### 🖥️ Desktop Mode (Virtual Display)
Turn your Android device into a secondary workspace or virtual monitor.
1. Change **Capture Source** to **Desktop**.
2. **Flex Display**: Toggle ON **Flex Display**. Dragging and resizing the scrcpy client window borders on your computer will dynamically scale the resolution and aspect ratio of your phone's virtual display on the fly to fit your window perfectly with no black bars.
3. **Background Color**: Customize the window borders or letterbox border colors by typing in a hex value (e.g., `#2b2d42`) with a live preview swatch.
4. **Keep Active**: Enable **Keep Active** to simulate activity and prevent the virtual display from turning off or sleeping during mirroring sessions.

### 🖥 Graphics Renderer (Render API)
You can choose which graphics renderer scrcpy should request for video display.

- **Auto**: Recommended default. Lets scrcpy choose the best renderer.
- **Manual Selection**: Options like Direct3D, OpenGL, OpenGL ES, Metal, or Software may appear.

Renderer choices are **capability-aware**:

- MetaBook reads what your installed scrcpy build advertises.
- MetaBook filters options by your host OS.
- Unsupported options are hidden automatically (e.g. Metal is only shown on macOS).

### 📂 File Transfers & APKs
- **Install Apps**: Just drag an `.apk` file from your PC and drop it anywhere into the MetaBook window.
- **Transfer Files**: Drag any file into the window to automatically push it to your device's `/sdcard/Download/` folder.

---

---

## 🪞 Starting a Mirror Session

Mirroring streams your Android screen to a window on your PC and opens the control socket that all advanced features (including the Script Engine) depend on.

### How scrcpy works on the Android side

You do **not** need to install anything on your phone manually. When you start a mirror session, MetaBook automatically:

1. Pushes a small helper binary (`scrcpy-server.jar`) to your device via `adb`.
2. Launches it in the background using `adb shell`.
3. The server opens a video/audio/control socket that scrcpy on your PC connects to.
4. When you stop mirroring, the server exits automatically.

The only requirement on the Android side is that **USB Debugging is enabled** (see [Android Device Setup](#-android-device-setup)).

### Prerequisites
- Device is connected (USB or wireless) and visible in the device list.
- scrcpy binaries are installed on your PC (MetaBook will prompt you if they are missing).
- USB Debugging is enabled on the Android device.

### Steps
1. Select your device from the device list on the left.
2. Configure any optional settings (bitrate, resolution, audio codec, etc.) in the **Control Panel**.
3. Click the **Start** button.
4. The first time you mirror a device, Android may show a prompt — **allow** it.
5. A scrcpy window will appear showing your device screen. You can interact with it directly from your PC using mouse and keyboard.
6. To stop mirroring, close the scrcpy window or click **Stop** in MetaBook.

### Notes
- The control socket (used for scripting and HID input) is only active **while a mirror session is running**.
- For wireless devices, mirroring may take a second or two longer to establish than USB.
- If the mirror window does not open, check the **Troubleshooting** section below.

---

## 🤖 Script Engine

The Script Engine lets you automate actions on one or more Android devices using Python scripts. Scripts run on your PC and communicate with the app over a local RPC connection.

> **Important:** Each device you want to control must have an **active mirror session** running before you execute a script. Start mirroring first (see [Starting a Mirror Session](#-starting-a-mirror-session)).

### Setup

1. Place your `.py` script files in a folder on your PC.
2. Open MetaBook's **Script Engine** panel.
3. Click the folder icon next to **Scripts Directory** and select that folder.
4. Your scripts will appear in the script list.

### Running a Script

1. In the **Script Engine** panel, select one or more devices that are currently mirroring.
2. Select the script you want to run from the list.
3. Click **Run**. Output (stdout/stderr) streams live into the log panel below.
4. Click **Stop** to terminate a running script at any time.

### Writing Scripts

Every script must import and call `setup()` from `device_api.py` (automatically injected by the launcher):

```python
from device_api import setup, Device

def main():
    devices = setup()          # connects to all selected devices
    for dev in devices:
        dev.press("HOME")
        dev.sleep(1)
        dev.tap(540, 960)

if __name__ == "__main__":
    main()
```

### `device_api.py` — Method Reference

| Method | Description |
|--------|-------------|
| `tap(x, y)` | Tap at pixel coordinates `(x, y)` |
| `swipe(x1, y1, x2, y2, duration_ms=300)` | Swipe from one point to another |
| `text(s)` | Type a string of text |
| `press(key)` | Press a hardware key (see keys below) |
| `screenshot()` | Take a screenshot — returns an OpenCV `numpy` array (requires `opencv-python-headless`) |
| `find_image(path, threshold=0.8)` | Find a template image on screen — returns `(cx, cy)` or `None` |
| `wait_image(path, timeout_s=10, threshold=0.8)` | Wait until a template appears — returns position or `None` on timeout |
| `sleep(seconds)` | Pause execution |
| `disconnect()` | Release the device's control socket |

**Supported key names for `press()`:**
`HOME`, `BACK`, `RECENT`, `POWER`, `VOLUME_UP`, `VOLUME_DOWN`, `ENTER`

### Multi-Device Parallel Execution

Use `ThreadPoolExecutor` to run the same flow on multiple devices concurrently:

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

See `scripts/example.py` for a full working example.

---

## 🔧 Troubleshooting

- **Device not found?**: Try a different USB port or cable. Ensure "USB Debugging" is still active.
- **Laggy video?**: Lower the **Bitrate** (8M-12M is usually perfect) or the **Resolution**.
- **ADB Error?**: If commands are failing, click the **Kill ADB** button in the sidebar. This resets the connection bridge without closing the app.
- **Binary Error?**: If the app says it cannot find scrcpy, use the **Downloader** in the top right corner.

---

*Found a bug or have a suggestion? Open an issue on [GitHub](https://github.com/shipengqi/metabook/issues)!*
