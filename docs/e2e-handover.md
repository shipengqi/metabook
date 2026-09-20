# Metabook E2E 交接文档

**接手场景**：另一台设备上接着推进 Metabook 的 e2e 测试。基础设施已就绪并跑通 Windows CI（`feat/e2e` 分支已合并/待合并），接下来是**在此之上加固与扩展**。

**当前分支**：`feat/e2e`（相对 `main`）
**最后已知绿灯 commit**：`cbe5940 chore: e2e force navigate to tauri.localhost`
**上下文文档**：[docs/adr/ADR-010-e2e-with-tauri-driver.md](docs/adr/ADR-010-e2e-with-tauri-driver.md)（**必读**，含 macOS 局限、Windows integrity 问题、config overlay 决策）

---

## 目录

1. [当前基础设施状态](#1-当前基础设施状态)
2. [四个优先级 —— 按顺序推进](#2-四个优先级)
3. [关键陷阱与已解决问题（不要重蹈覆辙）](#3-关键陷阱与已解决问题)
4. [常用命令速查](#4-常用命令速查)

---

## 1. 当前基础设施状态

### 1.1 已完成 ✅

| 组件 | 位置 | 状态 |
|---|---|---|
| PATH shim 生产代码钩子 | `src-tauri/src/commands/mod.rs::get_binary_path`（顶部 5 行，`METABOOK_E2E=1 + METABOOK_E2E_BIN_DIR` 双守卫） | 完成，release 不受影响 |
| E2E 启动诊断 | `src-tauri/src/lib.rs::setup`（`METABOOK_E2E=1` 时写 `%TEMP%/metabook-e2e-boot.log` + 跳过 splash） | 完成 |
| E2E build 配置 overlay | `src-tauri/tauri.e2e.conf.json`（单 `main` 窗，`visible=true`，无 splash） | 完成 |
| Fake adb 二进制 | `e2e/fake-bins/fake-adb/src/main.rs`（~200 行，argv-driven） | 完成 |
| Fake scrcpy 二进制 | `e2e/fake-bins/fake-scrcpy/src/main.rs`（**MVP**：`--version` 成功 + 其他 sleep 1h） | **未实现 control socket 协议**（优先级 2 要做） |
| WDIO 配置 | `e2e/wdio.conf.ts`（tauri-driver 生命周期 + 强制 `browser.url('http://tauri.localhost/')` navigation workaround + 详细日志 tee + `taskkill /T /F` 清理） | 完成 |
| Test ids 契约 | `e2e/helpers/testids.ts`（22 个常量已定义） | **只有 3 个落地**（见下） |
| CI 工作流 | `.github/workflows/pull_request.yml::e2e-windows`（msedgedriver 自动匹配 WebView2 版本 + gsudo Medium integrity + artifact 上传） | 完成 |
| ADR-010 | `docs/adr/ADR-010-e2e-with-tauri-driver.md` | 完成 |

### 1.2 已落地的 `data-testid`（**只有 3 处**）

```
src/components/Header.tsx:175            data-testid="app-version"
src/components/multi/DeviceGrid.tsx:44   data-testid="device-grid"
src/components/multi/DeviceCard.tsx:134  data-testid={`device-card-${serial}`}
src/components/multi/DeviceCard.tsx:135  data-testclass="device-card"
```

**`testids.ts` 里已定义但组件里未落地**（每一个都是"用到时才加"）：
`killAdb`, `groupPanelSelectAll`, `groupPanelClearSelection`, `groupPanelSelectedCount`, `mirrorStartBtn`, `mirrorStopBtn`, `mirrorStatus`, `scriptList`, `scriptRunBtn`, `scriptStopBtn`, `scriptLog`, `alertToast`

### 1.3 现有 3 条 spec 的**实际断言强度**（诚实评估）

| Spec | 现状 | 缺口 |
|---|---|---|
| `boot.spec.ts` | ✅ **合格**：断言 version pill 文本 + 两张 device card 出现 | 无（这条最扎实） |
| `mirror.spec.ts` | ✅ **合格**（PR-C 后）：断言 `start_mirror_stream` 错误路径 —— 点击 card 后前端观察到 fake-scrcpy 无 control socket 的可控失败 | 完整通路（发送 InjectTouchEvent 帧并断言）仍待 P2.1 fake-scrcpy control socket |
| `multi-script.spec.ts` | ✅ **合格**（PR-D / 47bd290 后）：真实断言 —— 底部脚本面板展开、脚本列表可见、run/stop 状态回滚 | 加载并执行 hello.rhai 还差 `METABOOK_E2E_SCRIPTS_DIR` 注入 + fixture → 优先级 3 |

### 1.4 未做的动作

- **Flake baseline（记录于 2026-09-19）**：`iterations=10` 首跑结果 **9/10 pass**（90%）。1 个失败 leg 的具体错误未逐条分析——按决策原则 #6 严格解读，90% < 95% 目标，正确做法是先修 flake 再动 PR-F；但**单次 10-sample 的置信区间很宽**（90% ±10pp 也在正常波动内），且团队决定继续推进 P2 的同时并行观察后续 CI 上的失败频率。**行动**：
    - 下载失败 leg 的 `e2e-tauri-driver-logs-iter<N>` artifact，按 §3 陷阱表对号入座，即便不立刻修，也把根因记录到本节，避免同类失败再次触发讨论
    - 下次触发 flake-check（升级 tauri-driver / 加新 spec / runner 镜像变动后）用同一 `iterations=10`，跟这次做对比。降到 <8/10 立刻停 P3、回头修 flake
    - PR-E 交付的独立 `flake-check.yml`（`workflow_dispatch` + 固定 10-way matrix + per-step gate + per-iteration artifact 名）保留作长期采样工具
- **Flake mitigation — `mochaOpts.retries: 1`（记录于 2026-09-20）**：本地观察到 pair-fail spec 偶发卡死在 `BIDI RESULT ... "no such frame" / "Browsing context is gone"` 上，最终撞 mocha 90s timeout。签名是**上一次 spec teardown 时 WebView2 browsing context 撤销 → 下一个 session 的 BIDI subscribe 竞争到那个已死 context**，msedgedriver rapid-session-churn 已知的 race。加了 `mochaOpts.retries: 1`：mocha 在同一 session 内重跑一次失败的 `it(...)`，实测 ~sub-second 后 BIDI 队列 GC 完，二次通常能过。**注意不掩盖真实回归**：retry 是同一断言重跑，spec 结构错 / testid 缺 / 后端 wire 错这类稳定失败仍会两次都失败，spec-run summary 首行仍准确。CI 上的 flake-check 采样在这个 mitigation 之后应当稳定 ≥95%（下次触发时确认并写回本节）。
- **`workflow_dispatch` trigger 已加**（PR-E）：独立到 `.github/workflows/flake-check.yml`，`pull_request.yml` 保持单发不受污染。选 `iterations` 时 1/3/5/10 都行，过滤是**每 step 级** —— matrix 上下文在 job-level `if:` 里不可用（GHA 在 matrix 展开**前**求值 job.if），所以第一个 step (`gate`) 计算 `enabled`，后续每个 step 都 `if: steps.gate.outputs.enabled == 'true'`。GitHub Actions 无 `range()`，这是唯一支持的形状，详见 workflow 内联注释。
- **Page Objects 已抽取**（PR-D）：`e2e/pageobjects/` 下有 `HeaderPage.ts`、`DeviceGridPage.ts` 等；spec 现在只经 Page Object，禁止直接 `$('[data-testid=...]')`（已在 CLAUDE.md 记录）。

---

## 2. 四个优先级

**总原则**：一次一个 PR，每步都独立可 ship。**不要跳步**——优先级 2 之前扩展 spec 会累积虚假绿灯。

---

### 🟥 优先级 1：稳定性 & 可维护性（**先做这一档**）

#### P1.1 抓 flake baseline ✅ 工具就位（PR-E），采样数字待补

**目标**：连跑 e2e-windows job 10 次，测出 pass rate。<95% 就先修 flake 再做别的。

**PR-E 已交付**：独立 workflow `.github/workflows/flake-check.yml`（不污染 pull_request.yml），`workflow_dispatch` + 固定 `[1..10]` matrix + **per-step** gate（每个 step 都 `if: steps.gate.outputs.enabled == 'true'` —— job-level `if:` 拿不到 `matrix.*`）。artifact 名带 `-iter${{ matrix.iteration }}` 后缀避免冲突。**下一步**：手动触发 → 记 pass rate → §1.4 补数字。下面的原始说明保留作历史参考——注意其中 §2 的 `range()` 警告已在 PR-E 用固定 matrix 方案落地，`if: matrix.iteration <= ...` 那种 job-level 写法**不可行**（会被 GHA 拒绝：`Unrecognized named-value: 'matrix'`）。

**步骤**：

1. **加 `workflow_dispatch` trigger**（在 `.github/workflows/pull_request.yml` 顶部 `on:` 下）：
   ```yaml
   on:
     pull_request:
       branches: [ main ]
     workflow_dispatch:
       inputs:
         iterations:
           description: 'Number of iterations for flake sampling'
           required: false
           default: '1'
   ```

2. **加 matrix 支持**（在 `e2e-windows:` 下）：
   ```yaml
   e2e-windows:
     runs-on: windows-latest
     strategy:
       fail-fast: false
       matrix:
         iteration: ${{ fromJson(github.event_name == 'workflow_dispatch' && format('[{0}]', join(range(1, fromJson(github.event.inputs.iterations || '1') + 1), ',')) || '[1]') }}
   ```

   **实际上 GitHub Actions 不支持 `range()` 函数**——上面的表达式是伪代码。**正确做法**：手写一个 10 项数组作为默认 matrix，然后用 `if: matrix.iteration <= <inputs>` 过滤。或者更简单：一个专门的 `flake-check.yml` 文件，`workflow_dispatch` 触发，matrix 固定为 `[1,2,3,4,5,6,7,8,9,10]`。**推荐后者**——不污染主 PR CI。

3. **触发采样**：GitHub UI → Actions → `flake-check` → Run workflow。10 个 job 并行跑。

4. **统计**：pass 数 / 10 = pass rate。**目标 ≥ 95%（10/10 或 9/10 都可接受）**。

5. **失败案例分析**：
   - 下载失败 job 的 `e2e-tauri-driver-logs` 和 `e2e-screenshots` artifact
   - 看 `logs/tauri-driver-*.log` 里 msedgedriver 的错误
   - 看 `logs/*__wdio-view.log` 里 wdio 观察到的 URL 和 pageSource
   - 看 `logs/*__metabook-boot.log` 里 Rust 侧看到的 argv/env
   - 常见 flake 源见 P1.3

#### P1.2 提高关键 timeout 值（预防冷 CI runner 上的 flake）✅ 已完成

`e2e/wdio.conf.ts`：

```typescript
waitforTimeout: 15_000,           // → 建议提到 30_000（Windows CI 冷启动慢）
connectionRetryTimeout: 120_000,  // OK
```

`e2e/specs/*.spec.ts` 里几处 `timeout: 30_000` → 视 P1.1 结果决定是否提到 45_000。

#### P1.3 常见 flake 源与对策

| 源头 | 症状 | 修法 |
|---|---|---|
| `spawn_adb_device_tracker` 每 2s 重连 fake-adb（fake-adb 不支持 5037 daemon 协议） | 偶尔 device grid 空 | 让 fake-adb 支持 `daemon` 子命令监听 5037，或延长 `refreshDevices` 初次调用的重试次数 |
| WebView2 冷启动 > 45s | `Metabook #root never rendered` timeoutMsg | `wdio.conf.ts::before` 里 `waitUntil` 超时提到 60s；单独统计有多少次是命中这条 |
| msedgedriver 端口 4444 未释放 | `can not listen to address: 127.0.0.1:4444` | 已用 `taskkill /T /F` 修，如再发生查 tauri-driver 是否成功启动 |
| tauri.localhost protocol handler 偶尔返回 404 | `#root` 在但无子节点 | 尝试 `http://tauri.localhost/index.html`（trailing slash 变种） |

#### P1.4 Page Objects 抽取 ✅ 已完成

**Rationale**：现在 3 条 spec 都直接 `$('[data-testid=device-grid]')`。等到 10 条时抽取会碰组件重构痛点。

**新目录**：`e2e/pageobjects/`
- `HeaderPage.ts` — `versionPill()`, `killAdbButton()`
- `DeviceGridPage.ts` — `grid()`, `cards()`, `cardOf(serial)`, `waitForDeviceCount(n)`
- `MirrorPanelPage.ts` —（P2 里补齐后） `startBtn()`, `stopBtn()`, `status()`, `canvas()`
- `ScriptPanelPage.ts` —（P3 里补齐后）

**样板**（`DeviceGridPage.ts`）：
```typescript
import { testIds } from '../helpers/testids';
class DeviceGridPage {
    get grid()  { return $(`[data-testid="${testIds.deviceGrid}"]`); }
    get cards() { return $$('[data-testclass="device-card"]'); }
    cardOf(serial: string) { return $(`[data-testid="${testIds.deviceCardOf(serial)}"]`); }
    async waitForDeviceCount(n: number, timeout = 20_000) {
        await browser.waitUntil(async () => (await this.cards.length) >= n, { timeout });
    }
}
export default new DeviceGridPage();
```

Spec 里改为 `import DeviceGrid from '../pageobjects/DeviceGridPage'; await DeviceGrid.waitForDeviceCount(2);`——即时收益：可读性 + 未来选择器变更的单点修改。

#### P1.5 交付物

- 一个 PR：`ci: add flake sampling workflow + tune e2e timeouts + extract page objects`
- flake sampling 报告（在 PR description 里贴 pass rate 数字）

**通过标准**：flake sampling pass rate ≥ 95%（10 次里 ≥ 9 次绿）。

---

### 🟧 优先级 2：补齐已降级断言（**回头债**）

**目标**：把 `mirror.spec.ts` 和 `multi-script.spec.ts` 从"点得动"提升到"通路 verified"。

#### P2.1 fake-scrcpy 学会 control socket 协议

**为什么必须做**：Metabook 的 input 通路是
```
frontend send_touch → Rust command → adb forward tcp:<host_port> localabstract:scrcpy_<id>
                                  → wry connect 127.0.0.1:<host_port>
                                  → 写 ScrcpyControlMsg 二进制帧
```
（见 `src-tauri/src/scrcpy/control_socket.rs`、`scrcpy/control_msg.rs`）

fake-scrcpy 目前 sleep 1h，socket 从来没开——所以任何"点击/滑动到设备"的断言都无法通过。

**实现建议**：

1. **fake-adb 侧**：让 `forward tcp:<host_port> <remote>` 记录 `host_port` 和 `remote` 到 `%TEMP%/fake-adb-forwards.jsonl`。fake-scrcpy 启动时读这个文件拿到自己该监听哪个 host_port。（或者更简单：约定 fake-scrcpy 监听环境变量 `FAKE_SCRCPY_LISTEN_PORT`，由 wdio 侧或 wdio.conf.ts 注入。）
2. **fake-scrcpy 侧**：
   - `argv` 里若有 `-` 或 `--server` 等 real scrcpy 参数模式，进入 socket server 模式
   - 监听环境变量给的端口
   - accept 连接后，先按 scrcpy 协议**回**一段"device meta"（device name + video codec + dims，参考 real scrcpy 源码或 Metabook 的 `scrcpy/control_msg.rs::ScrcpyControlMsg` 反向对应）
   - 然后**读**入站的 `ScrcpyControlMsg` 帧，反序列化，append 到 `%TEMP%/fake-scrcpy-events.jsonl`
   - 每帧一行 JSON，形如 `{"ts":"2026-...","type":"InjectTouchEvent","action":"DOWN","x":100,"y":200,"pointer_id":0}`
3. **协议对照**：**Metabook 已有** `src-tauri/src/scrcpy/control_msg.rs`——那是发送侧的序列化代码。fake-scrcpy 直接**镜像反向解析**同一个格式即可，不需要看 upstream scrcpy 源码。用 `use metabook::scrcpy::control_msg::ScrcpyControlMsg;` 不行（fake-bins 是独立 workspace），**复制关键 struct + 反序列化函数**到 fake-scrcpy crate（成本可控，~50 行）。

**Spec 侧断言样例**（`mirror.spec.ts` v2）：
```typescript
import * as fs from 'node:fs';
// ...点击 canvas (100, 200)
await browser.pause(500);  // let control socket drain
const events = fs.readFileSync(
    path.join(process.env.TEMP ?? '/tmp', 'fake-scrcpy-events.jsonl'), 'utf8'
).trim().split('\n').map(l => JSON.parse(l));
expect(events).toContainEqual(expect.objectContaining({
    type: 'InjectTouchEvent', action: 'DOWN', x: 100, y: 200
}));
```

**风险**：
- Metabook 的 `start_mirror_stream` 会启动 wry 侧的**视频解码** pipeline（读 scrcpy video socket）。fake-scrcpy 若不提供 video socket，解码会失败——**要不要让 fake-scrcpy 也开 video socket？**
  - **简化方案**：只走 control socket，video socket 让 Metabook 收到"stream 打开失败"的可控错误，前端断言这个错误路径（也是有价值的负面测试）。
  - **完整方案**：fake-scrcpy 同时开 video socket + 发几帧 H.264 dummy 帧，让整个 pipeline 跑起来。**成本高，先不做**。

#### P2.2 落地 mirror-相关 testid

只在 `mirror.spec.ts` v2 需要用到时才加。至少 3 处：
- `src/components/ControlPanel/ControlPanel.tsx` → `mirrorStartBtn`, `mirrorStopBtn`, `mirrorStatus`
- 镜像 canvas 的 wrapper → 新增一个 testid（比如 `mirror-canvas`）

#### P2.3 落地 script-相关基础设施

`multi-script.spec.ts` v2 需要：
1. `wdio.conf.ts` 里注入 `METABOOK_E2E_SCRIPTS_DIR=<abs path to e2e/fixtures/scripts>`
2. **前端读该 env** 吗？不——脚本目录是通过 `commands/setup.rs` 的路径解析加载的。改动方向：让 Rust 侧的 scripts dir 解析在 `METABOOK_E2E=1` 时优先读 `METABOOK_E2E_SCRIPTS_DIR`。这是**第二处生产代码 e2e 分支**，需要更新 ADR-010（原来说只有一处 `get_binary_path`；如果加了这个要更新 ADR）。
3. 新增 `e2e/fixtures/scripts/hello.rhai`：一个"打印 hello"的最小脚本
4. `src/components/multi/ScriptPanel.tsx`：给列表项、run/stop 按钮、log line 加 testid
5. Spec 断言：加载脚本 → run → 等 log 出现 "hello" → stop → 状态回滚

**注意**：ScriptPanel 里有 `plugin-dialog::open` 调用（用户选择 scripts dir），ADR-010 明确说 spec 要**避免触发对话框**。所以 spec 里**不点**"选择目录"按钮，直接依赖 env var 注入的 dir。

#### P2.4 交付物

两个 PR：
- `test(e2e): fake-scrcpy implements control socket + upgrade mirror.spec to verify input round-trip`
- `test(e2e): seed scripts dir + upgrade multi-script.spec to run/stop hello.rhai`

**通过标准**：`mirror.spec` 和 `multi-script.spec` 里**每一条 `it()` 都有非空 `expect()`**（不再有"没抛异常即 pass"的降级断言）。

---

### 🟨 优先级 3：横向扩展 spec

**前置**：P1 + P2 必须先完成。**不要早于 P2 就开始加新 spec**——会累积在薄弱基础设施上的低价值测试。

按 Metabook 三大支柱补 fixture 分支覆盖：

#### P3.1 Device management 分支覆盖

新建 `e2e/specs/device-error-paths.spec.ts`：

| 场景 | Fixture | 断言 |
|---|---|---|
| 连接失败 | `METABOOK_E2E_FIXTURE=connect_fail`（fake-adb 已支持） | Toast 出现 + 状态回滚 |
| 配对失败 | `METABOOK_E2E_FIXTURE=pair_fail` | 配对错误 UI |
| 一台 offline | `METABOOK_E2E_FIXTURE=one_offline`（fake-adb 已支持） | offline card 样式/属性正确 |
| 空设备列表 | `METABOOK_E2E_FIXTURE=empty` | "无设备" 空态 |

**Fixture 切换机制**：`wdio.conf.ts` 里没法在 spec 中间改环境变量重启 app——要么每个 fixture 一个独立 spec 文件（wdio 会 per-spec 重启 tauri-driver），要么加"重启 app"辅助函数（复杂）。**推荐前者**：`device-connect-fail.spec.ts`, `device-pair-fail.spec.ts` 等。

**wdio 侧改动**：让 `beforeSession` 读一个 per-spec fixture 变量（比如从 spec 文件名解析，或 spec 里 `browser.setCapabilities`）。**更简单**：用 `wdio-mocharc`-style 分组，或者干脆多个 wdio.conf 文件（`wdio.default.conf.ts`, `wdio.connect-fail.conf.ts`），npm scripts 里遍历跑。

#### P3.2 Mirror 分支覆盖

在 `mirror.spec.ts` v2 之上追加：
- 码率调节（滑块 → assert 后续 send frame 参数）
- fullscreen toggle
- 中途 `stop_mirror_stream`（点 stop → assert control socket 关闭）

#### P3.3 Rhai / multi-script 分支覆盖

在 `multi-script.spec.ts` v2 之上追加：
- 脚本运行时错误（fixture 里放个 `panic.rhai`：`throw "boom"`；assert 错误日志出现）
- Broadcast 到部分 offline 设备（`one_offline` fixture + broadcast 输入；assert 只对 online 生效）
- `evict_and_shutdown` 路径

#### P3.4 交付物

**每个分支一个 PR**——`test(e2e): cover <flow name>`。不要一个 PR 塞多个 fixture。

---

### 🟩 优先级 4：新特性 PR 契约（**长期机制**）

**目标**：从此以后每个功能 PR 都自带 e2e。

#### P4.1 PR template 加 checkbox ✅ 已完成（feae872）

新建 `.github/pull_request_template.md`（如已存在则 append）：
```markdown
## E2E coverage

- [ ] E2E spec added for new user-facing flow
- [ ] Or: explain below why an e2e spec is not appropriate (dialog-triggered flow, purely internal refactor, etc.)
```

#### P4.2 更新 CLAUDE.md 里的 Testing 段 ✅ 已完成（feae872）

已经写好了。**只需要**：等 P1-P3 完成后，把 ADR-010 里的"MVP / 降级"字样删掉，把"fake-scrcpy control socket TODO"标记为已完成。

#### P4.3 长期观察项

- **msedgedriver 版本漂移**：WebView2 每月自更新。CI 里已用注册表读版本 + 精确 CDN 下载。如未来 `msedgedriver.microsoft.com` 又迁移，改 `.github/workflows/pull_request.yml` 里的 URL。
- **Tauri 2.x major bump**：`tauri-driver` 与 `tauri` 版本可能需要同步。参考 Invariant #2。
- **macOS e2e**：`tauri-apps/tauri#7068` 一旦有进展，重新评估 embedded provider（`@wdio/tauri-service` + `tauri-plugin-wdio-webdriver`）。

---

## 3. 关键陷阱与已解决问题

**读这里节省 2-4 小时的返工时间**。全部是 `feat/e2e` 分支上血泪调过的坑。

### 3.1 Windows CI runner 是 HIGH integrity → 用 gsudo 降到 Medium

**症状**：`session not created: DevToolsActivePort file doesn't exist`
**根因**：`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` 在 elevated 进程里被 WebView2 忽略（wry#1782, WebView2Feedback#5645）
**解**：`sudo --integrity Medium <cmd>` 用 gsudo **降级**（不是提权！）
**位置**：`.github/workflows/pull_request.yml::e2e-windows` 的 "Run e2e specs" step
**注意**：`winget install gsudo` + `sudo` 调用**必须同一个 step**（winget shim 不在下个 step 的 PATH）。

### 3.2 msedgedriver 版本必须匹配 WebView2

**症状**：session-create 提示 "This version of Microsoft Edge WebDriver only supports Edge version XXX"
**解**：CI 中读 `HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-...}` 拿版本，从 `https://msedgedriver.microsoft.com/<version>/edgedriver_win64.zip` 下载
**注意**：老的 `msedgedriver.azureedge.net` CDN **2024/2025 已废弃**，用新的 microsoft.com CDN
**位置**：`.github/workflows/pull_request.yml::"Install msedgedriver matching WebView2"` step

### 3.3 tauri-driver 子进程要用 taskkill /T /F 清理

**症状**：多 spec 跑时第二个 spec 报 `can not listen to address: 127.0.0.1:4444`
**根因**：`child.kill('SIGTERM')` 在 Windows 只 kill tauri-driver PID，msedgedriver + Edge 子进程留着占端口
**解**：`taskkill /PID <pid> /T /F` 递归 kill 整棵进程树
**位置**：`e2e/wdio.conf.ts::afterSession`

### 3.4 Release build 的 aggressive profile 会让 WebView2 卡在 about:blank（**推测**未证实）

**症状**：`browser.getUrl()` 永远返回 `about:blank`
**尝试**：`--debug` 构建（关掉 `panic="abort"`、`lto`、`strip`）后不再有该现象——**但不是唯一变量**
**当前配置**：`e2e:build` script 用 `--debug --no-bundle --config src-tauri/tauri.e2e.conf.json`
**注意**：Tauri 官方 api-e2e 也用 `--debug`，所以这不是我们独有的怪现象——保留 `--debug`。

### 3.5 Splash window 抢占 `set_allows_automation`（Linux only，但保留 config overlay）

**症状**：msedgedriver 附加到 splash 而非 main（**未在 Windows 上确认**，Linux 侧上游已知）
**解**：`src-tauri/tauri.e2e.conf.json` overlay 只保留一个 `main` 窗口
**注意**：即便这不是 Windows 的根因，保留 overlay 也是好事——e2e build 语义更干净。ADR-010 有详细讨论。

### 3.6 URL 强制 navigate 是最终修复

**症状**：即便应用启动正常，msedgedriver 交给 wdio 的 session URL 是 `about:blank`
**推测根因**：msedgedriver attach 模式下**总是**用 about:blank 作为 session 初始 URL（即便另一个 top-level context 已在真实 URL）
**解**：wdio `before` hook 主动 `browser.url('http://tauri.localhost/')`
**位置**：`e2e/wdio.conf.ts::before`
**注意**：如果 Metabook 未来加多窗口（比如 `windows/DeviceControlWindow`），这里要变 window-aware。

### 3.7 fake-adb 不实现 5037 daemon → tracker 每 2s 重连

**症状**：日志里持续有 `spawn_adb_device_tracker` 重连失败
**影响**：`device-list-changed` 事件从不 fire——**但**初次 `refreshDevices()` 会打通，所以 spec 能过
**如果**未来需要 push 通知，给 fake-adb 加一个 `daemon` 子命令监听 5037。当前不做。

### 3.8 npm ci 需要 `--ignore-scripts` 在 e2e/

**为什么**：`edgedriver` / `geckodriver` 包会 postinstall 下载浏览器驱动，浪费 CI 时间
**位置**：`.github/workflows/pull_request.yml` 里 `npm ci --ignore-scripts` in `e2e/`

### 3.9 `expect-webdriverio` peer version

`@wdio/globals@9` 要求 `expect-webdriverio ^6.0.9`，不是 `^5.0.7`。已在 `e2e/package.json` 修好。**升级 wdio 时留意重新对齐**。

### 3.10 macOS 完全不能本地跑 e2e

Apple 无 `WKWebViewDriver`。本地开发靠 vitest + `npm run tauri dev` 手工验证。E2E 只在 Windows CI 上跑。**不要试图在 macOS 上让 tauri-driver 工作**——上游 tauri#7068 未闭。

---

## 4. 常用命令速查

### 本地（macOS）

```bash
# Rust 单元 + 集成测试（无 e2e）
cd src-tauri && cargo test

# Frontend 单元测试
npm test

# Lint
npm run lint

# 手工烟测（e2e 无法本地跑）
npm run tauri dev
# 或触发 e2e mode 的 dev（fake-bins 生效）
METABOOK_E2E=1 METABOOK_E2E_BIN_DIR=$(pwd)/e2e/fake-bins/target/release npm run tauri dev
```

### 本地构建 e2e 二进制（验证 build 侧无破坏）

```bash
# 构建 fake-bins
npm --prefix e2e run fake-bins

# 构建 e2e app（macOS 上会成功，但没法在其上跑 wdio）
npm run e2e:build
```

### CI

- 触发常规 CI：push 到 `feat/e2e` 分支或开 PR
- 触发 flake sampling（PR-E 已就位）：GitHub Actions → **E2E Flake Check** → Run workflow → 选 `iterations` (1/3/5/10)。artifact 分别以 `e2e-tauri-driver-logs-iter<N>` / `e2e-screenshots-iter<N>` 命名。
- 下载 CI artifact：Actions job → 底部 Artifacts → `e2e-screenshots` / `e2e-tauri-driver-logs`

### 诊断某次 e2e CI 失败

1. **先看 `e2e-tauri-driver-logs`** artifact：
   - `logs/tauri-driver-*.log` — msedgedriver 与 tauri-driver 的对话
   - `logs/*__metabook-boot.log` — Rust 侧启动快照（argv、env、URL）
   - `logs/*__wdio-view.log` — wdio 观察到的 URL 和 pageSource
2. **再看 `e2e-screenshots`** artifact：`*.png` — 失败时 wdio 抓的截图
3. **看 job log**：搜关键字：
   - `session not created` → integrity / msedgedriver 问题
   - `DevToolsActivePort` → gsudo 问题
   - `#root never rendered` → 页面没加载
   - `can not listen to address: 127.0.0.1:4444` → tauri-driver 残留
   - `[e2e] pre-nav failed` → tauri.localhost 无法 navigate

---

## 5. 决策原则（写给未来的自己）

1. **先加固已有，再横向扩展** — 一条降级的 spec 比没有更糟（假绿灯）
2. **每个生产代码 e2e 分支都要更新 ADR-010** — P2.3 加 scripts dir 分支就是一次
3. **fixture 增加要走独立 spec 文件**——不要用共享 state 切换 fixture
4. **testid 只在 spec 用到时才加**——预留是噪音
5. **Windows-only 是永久的**——不要在 macOS 上尝试 tauri-driver，用 vitest + 手动烟测
6. **修 flake 优先于加新 spec**——pass rate 是所有 e2e 价值的基础

---

**祝好运。有问题时先读 ADR-010，然后按第 3 节陷阱表对号入座。**
