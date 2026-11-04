# 顶部 logo 居中及 API key 布局回归审查

> **后续变更提示（2026-11-04 晚）**：本记录中「固定 HTTPS」是当时的设计。此后
> `endpoint()` 已放宽为接受 http/https，`build.rs` 支持从仓库根 `.env` 自动加载
> `METABOOK_VALIDATE_URL`，并删除了输入框的格式说明提示。以下正文保留审查当时
> 的原貌；当前规范以 `README.md`、`api-spec.md`、`ADR-011` 和 `.env.example` 为准。

审查日期：2026-11-04。总体评分：**8/10**。结论：**Changes Required**。

本次居中修复符合要求，未发现布局改动引入的新阻塞。当前工作区仍有 API key 删除失败反馈被自动重验清除的问题，属于要求保留的管理功能，整体批准前应修复。

## 审查范围与证据

先阅读 implementation-notes.md 最新居中记录及历史交付，再检查当前源码、测试、CLAUDE.md、架构/API 契约和工作区差异。工作区包含完整用户密钥功能及多轮 UI 修改，不能将相对 HEAD 的全部差异视为本次新增修改。

核对 Header/index.css、状态组件、设置弹窗、App/provider、门控、管理 hook 和测试；检查 Rust 凭据服务/IPC/DTO、TS 客户端、安全错误映射、构建配置、CI 去密钥/扫描器、Rust/客户端契约测试和 E2E harness/页面对象/重启/清理流程。通过 CodeGraph 阅读当前源码和调用关系，对未展示的关键分支另行查看。

已查看参考截图 PixPin_2026-11-04_09-34-44.png，以及上游最终 1200px 英文缺失引擎、320px 英文缺失引擎截图；读取 scripts/check-header-layout.mjs 和最终 results.json。证据目录：/var/folders/z2/1fb89bzn3ll2f7h7z7w66wjc0000gn/T/metabook-header-layout-0S2D6K。

**本轮仅静态审查、读取既有图片/结果并写入本报告；没有运行产品、测试、构建、浏览器脚本或凭据库操作，没有修改产品实现。** 测试通过数量来自上游记录，不是本轮执行结果。

## 阻塞问题

### B1-R / P2：到期后的自动重验清除删除失败提示

- **责任角色**：frontend-developer。
- **位置**：src/hooks/useApiKeyValidation.ts:57–67、97–128；src/components/ApiKeySettingsModal.tsx:71、85–89、98。
- **问题**：删除失败在 catch 中调用 setError(safe)。finally 发现旧密钥到期，触发 perform('retry', undefined, true)。preserveFeedback 只保护 candidateError/notice，第 65 行仍对 retry 无条件 setError(null)。自动重验成功后没有独立删除失败反馈，弹窗也没有消费 remove() 返回的 false。
- **复现步骤**：配置有效密钥；第 23 小时确认删除并保持 IPC 在途；越过第 24 小时后凭据库返回 credential_store_delete_failed；允许随后当前密钥自动校验成功。最终密钥仍配置、门控恢复，删除失败提示消失。状态更新被 React 合并时，错误可能从未呈现。
- **影响**：用户主动删除失败却只看到密钥仍有效，缺少必要操作反馈。这不是本次布局修改引入，但当前代码仍存在，属于要求保留的 API key 管理范围。
- **修复方向**：区分 mutation 失败反馈与当前校验错误，或让自动重验完整保留删除失败说明；后台补验更新状态/门控时保留刚完成的操作错误，明确主动重试、新操作和关闭时的清除规则。保持旧凭据、串行化、去重、原到期期限及输入清空行为。
- **所需验证**：src/hooks/__tests__/useApiKeyValidation.test.tsx:179–192 已模拟这条时间线，但只检查次数和门控。补充补验成功后删除错误仍存在的断言，以及真实 hook + 设置弹窗测试：本地化失败说明可见、凭据仍配置、门控恢复且只补验一次。

未发现本次顶部布局、两行入口或呼吸效果造成新的密钥泄露、API 契约变化、门控绕过或控件失效。

## 建议问题

### A1：为管理入口关联当前状态描述

- **位置**：src/components/Header.tsx:43–50；src/components/ApiKeyStatusText.tsx:15–17。
- **观察**：固定 aria-label 保持名称稳定，但覆盖子文本参与命名，聚焦入口时没有显式关联当前状态；aria-live 主要负责变化播报。
- **建议**：为顶部状态提供唯一 id，按钮通过 aria-describedby 关联；弹窗状态使用不同 id，补可访问描述断言。

### A2：语言选中后恢复入口焦点

- **位置**：src/components/Header.tsx:151–188；src/components/__tests__/Header.test.tsx:94–112。
- **观察**：Escape 已恢复焦点；选择语言只关闭菜单，当前聚焦选项会被卸载，键盘测试没有检查选择后的焦点。
- **建议**：选择后恢复至语言按钮并补焦点断言，便于继续键盘操作。

### A3：布局回归补充展开层和原生环境

- **位置**：scripts/check-header-layout.mjs:23–28、50–75、85–105。
- **观察**：可复现脚本已解决旧检查遗漏中心的问题，覆盖双语/双模式/十种状态；SSR fixture 没有 hydration/回调，菜单始终关闭，没有实际 App 容器、系统缩放或 WebView 字体差异。按钮中心命中不等于完整按钮可点击。
- **建议**：后续补语言菜单展开边界/键盘验证、原生 1200px 最小窗口字体/缩放烟测；可检查按钮边缘命中、动画时长和 reduce 下静态光圈。现有 Chrome 证据不能替代原生验收。

### A4：未配置缓存无法发现外部新增凭据

- **位置**：src/hooks/useApiKeyValidation.ts:85–95；src-tauri/src/domain/api_key.rs:368–373、413–437。
- **观察**：初始化后 get_status 返回缓存；只有 initial.configured 为 true 才调用读取实际凭据的 validate。初始未配置时从外部新增项，手动/聚焦重试仍未配置，直到重启或 UI 保存。
- **建议**：通过保证无密钥零 HTTP 的 validate_api_key 刷新存在性，或明确外部变更支持只覆盖已有项的修改/删除，并补新增项测试。

### A5：历史文档与 E2E 启动提示同步

- **位置**：docs/adr/ADR-010-e2e-with-tauri-driver.md:66–83；docs/adr/ADR-011-user-api-key.md:69–73；e2e/wdio.conf.ts:47–61。
- **观察**：旧 ADR 仍描述 apiKeyValid || isE2E() 绕过，新 ADR 仍写前端迁移待办。WDIO 已仅接受 debug，注释仍写 release 回退，缺二进制时提示的 --no-bundle 命令默认构建 release。
- **建议**：标记旧 ADR 被替代，更新迁移完成状态和 debug-only 说明，错误提示使用带 --debug 的构建命令。

## 需求与实现核对

| 要求 | 判断与依据 |
| --- | --- |
| 查明偏移并正确居中 | 原左侧 flex-1 独占剩余空间，品牌按内容排到右侧。index.css:11–62 使用等宽左右轨道和 15.5rem 中心轨道，左右内容宽度不再影响品牌组合中心；低于 1200px 品牌独占居中行。 |
| 紧凑两行入口 | Header.tsx:43–50 保留单个原生按钮、上下两行和整块点击，按内容占宽。 |
| 顶部唯一常驻提示 | Header 为唯一常驻未配置提示，App 没有重复横幅；工具栏/脚本保留 title 禁用原因；引导与设置互斥挂载。 |
| 整按钮橙色呼吸/reduce | index.css:65–90 的 ::after 环绕整个按钮，4 秒 ease-in-out，仅变化 opacity，pointer-events:none；reduce 下保留静态边缘。仅 unconfigured 启用。 |
| 语言/主题合理排列与操作 | 768px 起主题/模式/语言不内部换行，1200px 起全部同排；1200–1343px 仅收起装饰性主题字样，全部色板/按钮/回调保留。新增选中状态、名称、Escape 行为。 |
| 用户密钥管理/存储 | 单 provider/hook，空的新值密码输入，提交结束/关闭/卸载清空；Rust 原生 keyring 经 spawn_blocking，候选先验证后保存，失败保留旧值。删除反馈存在 B1-R。 |
| 后端校验/IPC/保密 | 四命令检查 main 窗口，validate 不接收前端 key/URL；DTO 不返回密钥。固定 HTTPS、禁重定向、超时、sensitive 头、忽略正文和固定安全错误保留。 |
| 打包去固定密钥 | CI 改用公开 METABOOK_VALIDATE_URL，移除旧 secret 注入；VITE_API_KEY 仅为公开 canary，scanner 覆盖 dist/maps/二进制；E2E 覆盖经 cfg(debug_assertions) 隔离。 |
| 门控/到期重验 | apiKeyValid 仅来自未过期 valid，E2E 绕过移除。新增设备/群控/脚本门控保留，无 key 仍可停止任务、安装和选择路径。调度依据已提交状态，失败 mutation 不推迟原期限。 |

## 测试覆盖评估

- **Header**：当前 7 个用例包含双语十类状态、唯一入口、整块点击、Enter/Space、主题/模式回调、真实语言切换、Escape/焦点恢复、无 key 安装/路径和下载期间入口可用。jsdom 不提供几何证据。
- **浏览器脚本**：15 宽度 × 2 语言 × 2 模式 × 3 引擎状态 × 10 密钥状态，共 1800 组，量测品牌组合与版本所在行中心、区域碰撞、按钮中心命中、控件同行。上游记录最大中心误差 0.0078125px，无溢出/重叠/中心遮挡；读取的最终 JSON/截图支持修复。动画及 reduce 检查存在，展开菜单/原生环境未覆盖。
- **App/设置/hook**：覆盖首次引导/延后、单处提示、门控恢复、停止任务、遮罩/清空、候选失败保留旧 key、删除确认/成功、未知异常本地化、StrictMode/卸载竞态、聚焦节流及到期串行化。B1-R 时间线缺错误反馈断言，弹窗缺相应失败反馈集成用例。日志导出检查把 hook 日志交给 fake saveReport，没有验证完整真实报告导出。
- **Rust/契约/安全**：覆盖无密钥零请求、格式/URL、HTTP 状态/反射正文保密、网络/超时、读写删除错误、替换事务、重启 unchecked、24 小时过期、保存/删除竞争、外部修改、DTO/错误/窗口和产物扫描器。native smoke 为隔离 opt-in 测试；E2E spec 使用真实 IPC/Windows 凭据库、断言进程 PID 变化并清理，静态审查和类型检查不能证明实际通过。

上游本次记录 npm run lint、npm test（11 files / 113 tests）、npm run build、git diff --check 和浏览器布局检查通过，本轮未重跑。历史 Rust 140 项、macOS release/canary/隔离 Keychain 属于此前阶段；全仓 fmt 与严格 Clippy 的既有失败没有改判为通过。

真实 HTTPS 地址/服务语义仍未确认；Windows 凭据库 E2E、macOS 原生 UI/授权/应用重启、Linux Secret Service 三态仍待平台验证。这些已披露限制不另增为此次布局修复的阻塞，也不能据此宣称完整发布验收通过。

## 最终总结

顶部品牌组合已以整个栏为中心，紧凑入口、唯一提示、橙色呼吸及语言/主题操作保留，当前源码和上游浏览器证据支持布局修复。整体结论为 Changes Required：需修复删除失败反馈被自动重验清除的问题并补充回归断言。本轮为静态审查，不证明未执行的原生平台测试通过。
