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
- **电脑**：Windows（当前仅发布 Windows 版本）。
- **Scrcpy 二进制文件**：已随安装包内置，版本由 CI 固定，无需手动下载或更新。
---

## API key 配置与管理

首次使用时，引导提供 **管理 API key** 和 **稍后配置**。稍后配置后，主界面会持续提示；也可随时从顶部 **管理 API key** 打开设置。

1. 粘贴自己的密钥，点击 **校验**（或在输入框按 Enter）。校验结果会以绿色/红色文字显示在校验按钮旁边。
2. 校验通过后，**保存** 按钮才可用；点击保存后才会写入系统凭据库。保存时可能弹出凭据库授权提示，请允许访问。保存成功后立即关闭弹窗；失败则留在弹窗内提示。
3. 成功后可新增设备、进入群控和运行脚本。未配置或当前校验失败时，这些新操作禁用，已运行任务继续。

修改时输入框为空，不会读回旧密钥。候选 key 仅校验、不落库；校验失败或保存失败会保留原密钥。校验失败、保存结束、取消或关闭都会清空输入。若改动输入框内容，之前的校验结果会立即作废，需要重新校验。**重新校验** 使用已保存密钥，网络或服务异常时可稍后重试，无需立即换 key。设置弹窗不再提供删除按钮；如确需清除，请从操作系统凭据管理器删除对应条目（`com.kb.metabook` / `user-api-key`）后重启应用。

应用不再在打包时嵌入固定密钥。密钥按当前系统用户保存在 Windows 凭据管理器、macOS 钥匙串或 Linux Secret Service 中，不保存在安装目录、localStorage、AppImage 或 Nix store。应用更新或重新安装可复用该项，卸载不保证删除。

Linux/NixOS 必须有用户会话 D-Bus 和已解锁的 Secret Service（GNOME Keyring 或支持 Secret Service 的 KWallet）。NixOS 可按桌面环境启用对应服务并配置 PAM/会话解锁；仅安装客户端库不足以提供凭据库。遇到存储访问提示时，请解锁、启用服务或允许授权后重试，应用不会降级成明文文件。若提示校验服务配置错误，请联系应用发布方提供已配置可信校验地址的构建（地址由发布方在打包时通过 METABOOK_VALIDATE_URL 注入，用户端无需也不能自行配置）。

应用校验 key、脚本 backend.json 的服务配置和 OSS 上传凭据各自独立，不会互相自动导入。

## 🚀 安装指南

### 🪟 Windows（当前唯一发布平台）
1. 从 [Releases](https://github.com/shipengqi/metabook/releases) 页面下载最新 `.exe` 或 `.msi` 安装包。
2. 运行安装程序或独立可执行文件。
3. **开箱即用**：`scrcpy` 已随安装包内置，首次启动即可使用，无需下载、更新或手动配置。

> MetaBook 目前仅发布 Windows 版本，macOS / Linux 尚未发布。
>
> 开发者在本地运行 `npm run tauri dev` 时没有内置资源目录，需要自行准备与代码钉死版本一致的 `scrcpy`。具体步骤见 `README.md` 的 *Local development: scrcpy version* 一节。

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

> **安装 APK 失败？** 若提示 `INSTALL_FAILED_USER_RESTRICTED`，需在手机上开启 **设置 → 开发者选项 → USB 安装**，然后在弹出的确认框中点击允许。

### 🖥 ADB Shell

MetaBook 提供两种 ADB Shell 入口，用途不同，需要注意区分：

#### 工具栏 ADB Shell（批量设备命令）

工具栏的 **ADB Shell** 按钮可向选中设备批量执行 shell 命令。输入框只需填写 `shell` 命令本身，无需加 `adb -s <设备> shell` 前缀。

实际执行：`adb -s <设备> shell <你输入的命令>`

**适用场景**：在设备 Android 系统内部执行命令，例如模拟点击、查看包名、启动 Activity 等。

**常用命令示例：**

| 命令 | 说明 |
|------|------|
| `input tap 540 1200` | 点击坐标 (540, 1200) |
| `input swipe 540 1200 540 600 300` | 从 (540,1200) 滑动到 (540,600)，耗时 300ms |
| `input text hello` | 输入纯 ASCII 文本（中文请用脚本引擎） |
| `input keyevent 4` | 发送返回键 |
| `input keyevent 3` | 发送 Home 键 |
| `input keyevent 187` | 发送最近任务键 |
| `wm size` | 查看屏幕分辨率 |
| `dumpsys battery` | 查看电池状态 |
| `am start -n com.example/.MainActivity` | 启动应用 Activity |
| `am force-stop com.example` | 强制停止应用 |
| `pm list packages` | 列出所有已安装包名 |
| `getprop ro.product.model` | 查看设备型号 |

#### 系统日志面板 ADB Shell（宿主机终端）

底部面板"系统日志"标签页内的命令输入框，在**宿主机（电脑）**上执行 adb 命令，相当于直接在电脑终端输入命令。

实际执行：`adb <你输入的完整命令>`

**适用场景**：执行需要在电脑端运行的 adb 命令，例如查看端口转发规则、连接/断开设备、查看已连接设备列表等。

**常用命令示例：**

| 命令 | 说明 |
|------|------|
| `adb devices` | 查看已连接设备列表 |
| `adb -s <设备> forward --list` | 查看指定设备的端口转发规则 |
| `adb connect <ip:port>` | 通过网络连接设备 |
| `adb -s <设备> tcpip 5555` | 切换设备到无线调试模式 |

> **注意**：两者不可混用。在系统日志 Shell 中输入 `input tap 100 200` 不会生效（因为 `input` 是设备内部命令）；在工具栏 ADB Shell 中输入 `adb forward --list` 会报错（因为设备内部没有 `adb` 程序）。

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

脚本引擎允许通过 Rhai 脚本在一台或多台 Android 设备上自动执行操作。Rhai 解释器已内置于 MetaBook，**无需安装任何额外工具**（不需要 Python、Node.js 或其他 runtime）。

> **重要提示**：执行脚本前，需控制的每台设备都必须有**正在运行的镜像会话**。请先启动镜像（参见 [启动镜像会话](#-启动镜像会话)）。

### 配置

1. 将 `.rhai` 脚本文件放入电脑上的某个文件夹（可使用随附的 `automation/` 目录作为起点）。
2. 打开 MetaBook 的 **脚本引擎** 面板。
3. 点击文件夹图标，选择脚本所在目录。
4. 脚本将出现在脚本列表中。

### 运行脚本

1. 在 **脚本引擎** 面板中，选择一台或多台正在镜像的设备。
2. 从列表中选择要运行的脚本（`.rhai` 文件）。
3. 点击 **运行**，日志实时显示在下方面板中。
4. 点击 **停止** 可随时终止正在运行的脚本。

选中多台设备时，每台设备会并发独立执行同一脚本，无需额外编写并发代码。

### 编写脚本

脚本语法接近 JavaScript，直接调用内置函数操作设备：

```rhai
// 示例任务数据；需要远端数据时，由脚本使用通用 HTTP 接口自行获取
let task = #{ keyword: "示例", phrases: ["你好"], comment_interval: 3.0 };

// 启动 App
start_app("com.ss.android.ugc.aweme");
sleep(3.0);

// 点击、输入、按键
tap(coord("dy.search_btn"));
type_text(task.keyword);
press("ENTER");
sleep(2.0);

// 条件判断和循环
for phrase in task.phrases {
    tap(coord("dy.comment_input"));
    clear_and_type(phrase);
    press("ENTER");
    comment_sleep(task.comment_interval);
}
```

### 内置函数参考

| 函数 | 说明 |
|------|------|
| `api_key()` | 读取客户端已保存并验证的 API Key（系统钥匙串，只读；未配置时抛错） |
| `client_id()` | 返回本机稳定客户端 ID（系统凭据库持久化，用于 livesrv Key 绑定，非密钥） |
| `device_serial()` | 返回当前设备序列号 |
| `scripts_dir()` | 返回当前脚本目录的绝对路径 |
| `sleep(seconds)` | 暂停执行（期间响应「停止」） |
| `now_ms()` | 返回 Unix 时间戳（毫秒），用于按实际时间触发心跳 |
| `rand_float()` | 返回 `[0.0, 1.0)` 随机数 |
| `start_app(package)` | 启动 App，如 `"com.ss.android.ugc.aweme"` |
| `shell(cmd)` | 执行 `adb shell` 命令，返回 stdout 字符串 |
| `screen_size()` | 返回 `[width, height]` |
| `load_json(path)` | 读取 JSON 文件，返回 Map / Array（脚本自己管理配置） |
| `coord(key)` | 返回 `[x, y]`，按设备分辨率 / 型号自动适配 |
| `scroll_up(dist)` | 从屏幕中心向上滑动 `dist` 像素（参数必填） |
| `scroll_down(dist)` | 从屏幕中心向下滑动 `dist` 像素（参数必填） |
| `tap(x, y)` / `tap([x, y])` / `tap(coord_key)` | 点击，三种重载 |
| `human_tap(x, y)` / `human_tap([x, y])` | 带 ±3px 随机抖动的点击 |
| `swipe(...)` | 滑动：支持 `(x1,y1,x2,y2)`、`(…, ms)`、`(from_key,to_key)`、`([x1,y1],[x2,y2])` 等 6 种重载 |
| `press(key)` | 按硬件键（见下方） |
| `type_text(s)` | 输入文字（中文自动走剪贴板粘贴） |
| `clear_and_type(s)` | 全选清空后输入 |
| `screenshot_save(label)` | 截图保存 PNG 到 `screenshots/`，返回文件路径 |
| `capture_burst(label)` | 连拍 3 张 JPEG 存本地，返回路径数组；**不上传** |
| `capture_burst(label, options)` | 同上，但帧数 / 质量 / 缩放 / 间隔 / 超时由脚本指定 |
| `http(method, url, body, headers)` | 发起 HTTP 请求，返回 `#{ status, body }` |
| `oss_safe_key(s)` | 把任意字符串转成 URL / 签名安全的 key 段 |
| `oss_upload_file(cfg, key, path, content_type)` | 用脚本自带凭证直传 OSS，返回访问 URL |
| `oss_upload_via_livesrv(backend_url, prefix, filename, path, content_type)` | 用已保存的 API Key 向 livesrv 换签名 URL 后直传，OSS 路径按用户隔离，返回公开 URL |
| `print(msg)` | 输出日志到面板（Rhai 内置，非本引擎注册） |

`comment_sleep(interval)` **不是内置函数**——它是 `automation/examples/comment_stop_repro.rhai` 里用 `fn` 自定义的脚本函数。策略性的等待 / 重试逻辑请在脚本里自己实现，引擎只提供基础能力。

### 凭证、客户端身份与时间（新增能力）

这几个函数由脚本**显式调用**，引擎不代读业务配置、也不写凭据：

| 函数 | 语义 |
|------|------|
| `api_key()` | 只读：返回设置弹窗保存并校验过的 API Key（系统钥匙串）。未配置或读取失败会直接抛错；没有写入重载，脚本无法覆盖已保存的 Key。 |
| `client_id()` | 返回本机稳定客户端 ID（`mb-` 前缀，系统凭据库持久化）。**不是手机序列号**；同一客户端控制的多台手机共用它，livesrv 用它校验 Key 绑定。 |
| `device_serial()` | 返回当前**手机**的序列号，用作任务请求的 `device_id`；与 `client_id()` 是两套身份。 |
| `now_ms()` | 返回毫秒 Unix 时间戳，用于按真实经过时间触发心跳、超时等，不依赖循环次数。 |

访问 livesrv 任务接口请通过脚本侧的 **Livesrv SDK**（`automation/lib/livesrv.rhai`），不要在脚本里手拼认证 header。它**不是引擎内置函数**：引擎只提供通用 `import` 解析与 `http()` / `api_key()` / `client_id()` 能力；SDK 模块从当前 scripts 目录的 `lib/` 加载，负责拼接端点并附加 `Authorization` / `X-Client-Id`，而 body、重试与错误处理仍由脚本决定。配置文件里只放后端 URL：

```rhai
import "lib/livesrv" as livesrv;

let cfg = load_json(`${scripts_dir()}/configs/backend.json`); // 只含 url
let nonce = rand_float() * 1000000000.0;
let claim_body = #{
    device_id: device_serial(),
    idempotency_key: `dy-comment-${device_serial()}-${nonce}`,
    claim_mode: "repeating",
    type: "comment"
};
let resp = livesrv::expect(livesrv::claim(cfg, claim_body), "claim comment task failed");
```

SDK 还导出 `heartbeat(cfg, claim_id, body)`、`complete(cfg, claim_id, body)`、`fail(cfg, claim_id, body)`：它们原样返回 `#{ status, body }`，只上报、不抛错，由脚本自行重试或打印。`expect(resp, label)` 仅用于 claim：非 200 时抛出 `<label>: status …, body …`，调用方提供的 `label` 决定错误文本。

后台把 Key 绑定到 `client_id()`：设置弹窗里「校验」是只读检查，不会绑定；点「保存」才绑定本机，并停用该客户端原来的 Key。未绑定的 Key 不能领取任务。

`capture_burst` 的可选参数（未提供的字段沿用默认值：3 帧、质量 50、不缩放、帧间隔 100~250ms、单次截图超时 3s）：

```rhai
let shots = capture_burst("comment", #{
    count: 2,                  // 1..=20
    quality: 70,               // 1..=100
    max_width: 480,            // 0 = 保持原分辨率
    min_interval_ms: 100,
    max_interval_ms: 250,
    screencap_timeout_ms: 3000
});
```

返回值始终是本地 JPEG 路径数组；参数不合法会在调用时直接报错，不会静默降级。

### OSS 上传（推荐：经 livesrv 签发 URL）

任务截图推荐走 `oss_upload_via_livesrv(backend_url, prefix, filename, path, content_type)`：它用客户端已保存的 API Key 调用 `POST /api/oss/upload-url`，服务端按 Key 归属用户写入 `u/<user_id>/` 前缀并签发 15 分钟有效的 PUT URL；脚本再把本地文件 PUT 到 OSS，返回**去掉签名参数后的公开 URL**，可直接作为任务的 `screenshot_url` 上报。

```rhai
let cfg = load_json(`${scripts_dir()}/configs/backend.json`);
let shots = capture_burst("comment_1");
// prefix 由脚本自己决定；任务领取响应里通常带 task_id，可作为稳定的分组键。
let url = oss_upload_via_livesrv(
    cfg.url,
    `comment/task_42/${oss_safe_key(device_serial())}`,
    `comment_42_1_1.jpg`,
    shots[0],
    "image/jpeg",
);
```

脚本只提供相对 `prefix` 和 `filename`，不能传 `user_id` 越界；服务端还会校验图片类型与大小（默认上限 20 MiB）。

### OSS 上传（脚本自带凭证，兼容方式）

引擎仍提供底层能力，不代读任何配置文件。`capture_burst()` 只保存本地 JPEG，不会自动上传；上传与否、上传到哪、用什么凭证，全部由脚本决定。凭证、bucket、endpoint 由脚本自己给出（字面量，或用 `load_json` 读自己的配置文件）：

```rhai
// 1) 凭证由脚本提供。可以把配置放在自己的文件里，用 load_json 读出后直接传入：
//    let cfg = load_json(`${scripts_dir()}/configs/oss.json`);
//    也可以直接写字面量：
let cfg = #{
    access_key_id: "...",
    access_key_secret: "...",
    bucket_name: "my-bucket",
    endpoint: "https://oss-cn-beijing.aliyuncs.com"
};

// 2) 只截图：返回本地 JPEG 路径数组（默认 3 张），文件保留在本地
let paths = capture_burst("step");

// 3) 逐张上传；key 完全由脚本决定，batch 用来避免多次运行互相覆盖
let urls = [];
let batch = "20261107_01";
let prefix = `my_task/${oss_safe_key(device_serial())}/${batch}`;

for i in 0..paths.len() {
    let key = `${prefix}/frame_${i + 1}.jpg`;
    try {
        let url = oss_upload_file(cfg, key, paths[i], "image/jpeg");
        urls.push(url);
        print(`[${i + 1}] ${url}`);
    } catch (err) {
        // 单张失败不影响其余帧
        print(`[${i + 1}] 上传失败: ${err}`);
    }
}

print(`完成 ${urls.len()}/${paths.len()} 张`);
```

几个约定：

- 访问 livesrv 的任务接口时，脚本用 `api_key()` 取客户端设置里已保存的 Key，不要在 `configs/backend.json` 里再放一份明文；Key 只在系统钥匙串中保存一份。
- 后台把 Key 绑定到 `client_id()` 返回的**本机客户端 ID**（不是手机序列号）；同一客户端控制的多台手机共用这把 Key，请求里统一带 `X-Client-Id: client_id()`。
- `client_id()` 与 API Key 一样存放在系统凭据库；卸载时删除应用数据不会让 ID 变化，除非主动清除系统凭据项。
- 管理员创建 Key 时不用填客户端 ID：在设置弹窗里点「校验」只做只读检查，不会绑定；点「保存」时才会把 Key 绑定到本机（其它机器再用会被服务端拒绝并记录日志）。本机换 Key 时旧 Key 会被停用，不能继续使用；未绑定的 Key 不能领取任务。

- `capture_burst()` 返回的是**本地绝对路径数组**，文件不会再被删除，所以可以先拿全部路径、之后任意时刻再上传。
- `oss_upload_via_livesrv()` 返回的公开 URL 已去掉签名参数，可直接写入任务 `screenshot_url`；底层 PUT 仍按服务端返回的 `Content-Type`/`Content-Length` 签名，文件本地大小必须与申请 URL 时一致。
- `oss_upload_file()` 是**同步**的：返回 URL 即上传完成；失败会抛错，用 `try/catch` 决定是否中断整段脚本。这条路径不经过 livesrv，**不按用户隔离**，仅适合脚本自己管理凭证的场景。
- `key` 只允许 `[A-Za-z0-9._/-~]`。含中文、空格或 `?` 等字符会直接报错——否则 URL 会被 percent-encode 而签名里的 CanonicalizedResource 不会，阿里云返回 403。请先用 `oss_safe_key()` 处理每一段。
- **key 的唯一性由脚本保证**：OSS 同名 key 是覆盖写。示例里的 `batch` 请换成任务 ID / 序号等自己的标识。

**`press()` 支持的按键名称：**
`HOME`、`BACK`、`RECENT`、`POWER`、`VOLUME_UP`、`VOLUME_DOWN`、`ENTER`

### 坐标配置

坐标定义在脚本目录下的 `configs/ui_coords.json`，使用屏幕比例（0.0–1.0）存储，自动适配不同分辨率：

```json
{
  "default": {
    "dy.search_btn": [0.93, 0.075],
    "dy.comment_input": [0.223, 0.952]
  }
}
```

可按设备型号或分辨率（如 `"1080x2280"`）添加独立配置覆盖默认值。

### 后台任务配置

可在 `configs/backend.json` 中维护自有脚本的服务配置（参考 `configs/backend.json.example`），由脚本自行读取和使用通用 HTTP 接口。当前没有内建的任务获取函数。应用设置中的 API key 仅用于应用校验，不会自动写入此文件或注入脚本 HTTP 请求；脚本必须显式带 `Authorization: api_key()` 与 `X-Client-Id: client_id()`（校验端点则用 `X-API-Key`，任务接口也接受裸 `Authorization`）。OSS 凭据也是独立配置。

---

## 🔧 常见问题排查

- **找不到设备？**：尝试更换 USB 端口或数据线，确认"USB 调试"仍处于开启状态。
- **视频卡顿？**：降低 **码率**（8M-12M 通常最佳）或降低 **分辨率**。
- **ADB 错误？**：命令失败时，点击侧边栏的 **终止 ADB** 按钮，可在不关闭应用的情况下重置连接桥。
- **二进制文件错误？**：若应用提示找不到 scrcpy，请使用右上角的 **下载器** 重新下载。

---

*发现 Bug 或有建议？欢迎在 [GitHub](https://github.com/shipengqi/metabook/issues) 提交 Issue！*
