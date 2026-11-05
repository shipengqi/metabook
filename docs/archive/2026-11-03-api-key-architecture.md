# Metabook 用户自供 API key 架构

> **历史文档 / Historical (2026-11-03)** — 本文件是当时的设计稿，**不是现行规范**。
> 现行规范见 [README](../../README.md)、[ADR-011](../adr/ADR-011-user-api-key.md)、
> [IPC surface](../ipc-surface.md) 与 [API key spec](../api-key-spec.md)。
> 正文保留原貌，其中的路径均相对仓库根目录；仅作为当时的设计记录保留。
> Not normative — kept as a record of the design at that point in time.

日期：2026-11-03。替换工作区上一轮性能优化设计；本轮仅设计当前功能，架构角色不实现业务代码。

> **后续实现状态（2026-11-04）**：本设计已落地。当前唯一配置变量是
> `METABOOK_VALIDATE_URL`；`VITE_VALIDATE_URL` / `VITE_API_KEY` 已从运行代码、
> CI 配置和 `.env.example` 中移除（仅保留一个公开无价值的回归 canary）。
> 与本文第 3 节的两点差异：① `src-tauri/build.rs` 现支持从仓库根 `.env`
> 自动加载该变量，本地 dev 无需手动 export，CI 的 `vars.METABOOK_VALIDATE_URL`
> 仍优先；② `endpoint()` 现同时接受 http/https，不再强制生产 HTTPS（HTTP
> 明文传输 key，由部署方承担传输安全）。详见 `README.md` 与 `ADR-011`。

## 1. 迁移前基线（历史快照，非当前状态）

项目为 React 19 / TypeScript / Vite 8 + Tauri 2 / Rust 桌面应用，支持 Windows、macOS、Linux（AppImage/NixOS）。没有项目内独立 HTTP 服务：“后端”是 Rust command/domain 层及外部校验服务。

- src/hooks/useApiKeyValidation.ts 读取 VITE_API_KEY、VITE_VALIDATE_URL，启动及每 24 小时校验；MultiDeviceProvider.tsx 持有 hook。MultiToolbar.tsx 的新增设备/进入群控和 ScriptPanel.tsx 的脚本启动使用 apiKeyValid 门控。
- commands/adb.rs::validate_api_key(api_key, url) 使用 GET 和 X-API-Key，将所有 2xx 判为有效，返回完整响应正文；hook 把正文或原始错误写入日志，存在泄露路径。
- .github/workflows/release.yml、pull_request.yml（build-check/e2e-windows）、flake-check.yml 注入 secrets.VITE_API_KEY；.env.example 和 README 要求构建前提供 key。
- src/services/tauriClient.{ts,real.ts,fake.ts} 是 IPC 边界。Rust AppResult<T>、{kind,message} 和 docs/ipc-surface.md 与契约测试联动。
- automation/configs/backend.json 的 key 属于用户脚本配置；当前 HTTP binding 只有通用 http，没有 README 所称的内建 fetch_task。应用 key 不自动导入该 JSON、不注入任意 Rhai HTTP 请求、不改变 OSS 凭据；文档明确两个作用域。

这是新功能，允许协调新增三个 command 并移除 validate_api_key 的前端参数，同步文档/客户端/测试。保留 ApiKeyOk 三字段和现有 AppError 14 种 kind。旧性能设计中“IPC 不变”的限制不适用于本轮功能；本轮仍需遵守 CLAUDE.md 的协调提交规则。保持其他 command、既有功能门控范围、设备生命周期、版本和 Vite rolldown/oxc 配置，禁止顺带重构。

## 2. 存储选择

使用操作系统凭据库：service=com.kb.metabook，account=user-api-key，每个系统用户一个应用 key。Windows Credential Manager、macOS Keychain、Linux Secret Service。密钥不写安装目录、可执行文件旁、resource_dir、AppImage/Nix store、localStorage 或普通 JSON。更新和重新安装可复用凭据项；删除功能删除该项，卸载是否清理由操作系统决定，用户指南说明。

新增 Rust keyring 3.x，更新 Cargo.lock；按 target 启用原生后端：windows-native / apple-native / Linux sync-secret-service + crypto-rust，default-features=false，并确认所锁定版本支持这些 feature。依赖的用途是跨平台安全持久化，不引入 npm 存储插件、数据库或自行加密方案，保持现有 release profile。

Linux/NixOS 需要用户会话 D-Bus 与已解锁 Secret Service（GNOME Keyring 或 KWallet 的 Secret Service 支持）。缺失、锁定或权限拒绝显示“无法访问系统凭据库，请解锁或启用后重试”，禁止静默降级为明文文件。本轮不增加临时会话 key 模式。

CredentialStore trait 只在 Rust domain 提供 read/write/delete；生产 KeyringStore，单测 MemoryCredentialStore。同步调用放入 spawn_blocking。NoEntry 是未配置，其他读取异常不能误报未配置。密钥类型不派生 Debug，不返回 key、尾四位、长度、指纹、凭据库路径或复制 API。请求头标记 sensitive；输入只在密码框、提交 IPC 和后端请求期间短暂存在。凭据库保护静态存储，运行时明文无法完全消除，不声称可以抵御同用户恶意进程或内存检查。

## 3. 可信校验地址与网络

将非敏感 URL 从 VITE_VALIDATE_URL 迁移为 Rust 编译配置 METABOOK_VALIDATE_URL。src-tauri/build.rs 添加 rerun-if-env-changed 并传给 Rust 编译期配置；CI 使用 vars.METABOOK_VALIDATE_URL，不再消费 API key secret。用户 UI 不增加地址管理，后端不接受前端传入任意 URL。**（实现补充：build.rs 另加 `rerun-if-changed=../.env`，在本地未 export 时从仓库根 `.env` 读取，CI 的显式 export 优先，因此本地 dev 无需手动导出。）**

固定完整地址、无 userinfo/query/fragment、禁止控制字符和反斜杠、必须有 host；禁止任何重定向，连接 5 秒、请求总超时 10 秒，HTTPS 保留系统 TLS 验证。保留 GET、X-API-Key、2xx 成功约定；401/403 是无效 key，429/5xx/3xx/其他非 2xx 是服务异常。忽略正文，不读取、不返回、不记录；网络错误不使用 reqwest 原始字符串。没有 key 时零网络请求。**（实现补充：协议从「仅 HTTPS」放宽为 http/https 均可；HTTP 会明文传输 X-API-Key，仅限可信网络，由部署方承担传输安全。）**

真实服务联调和发布需部署方提供非敏感完整地址并确认 GET、X-API-Key、2xx/401/403 约定。实现及模拟服务验证可先完成；缺失/不安全 URL 返回配置错误，不能编造地址或声称真实服务已验收。**（实现补充：CI 现通过 `vars.METABOOK_VALIDATE_URL` 在构建步骤注入，不再是 secret 引用。）**

## 4. 模块和文件

| 文件 | 职责 |
|---|---|
| src-tauri/src/domain/api_key.rs（新增） | CredentialStore、KeyringStore、ApiKeyService、校验客户端和内存状态 |
| src-tauri/src/domain/mod.rs | 导出新 domain |
| src-tauri/src/commands/api_key.rs（新增） | 四个薄 IPC 适配器 |
| src-tauri/src/commands/{mod,wire,adb}.rs | 导出/新增 DTO/移走旧校验 |
| src-tauri/src/lib.rs | 管理服务、注册 command |
| src-tauri/{build.rs,Cargo.toml}、src-tauri/Cargo.lock | 公共 URL 配置、平台 keyring 依赖 |
| src-tauri/tests/api_key_flow.rs（新增） | 状态、持久化、网络、保密性和竞争测试 |
| src/hooks/useApiKeyValidation.ts | 唯一状态/管理动作 hook，删除构建 key 常量 |
| src/contexts/MultiDevice{Context,Provider}.tsx | apiKey 管理状态及既有 apiKeyValid |
| src/components/ApiKeySettingsModal.tsx（新增） | 密码表单、保存并校验、重新校验、删除 |
| src/components/{Header,OnboardingModal}.tsx、src/App.tsx | 常驻管理入口、引导步骤、挂载和模态顺序 |
| src/components/multi/{MultiToolbar,ScriptPanel}.tsx | 禁用原因及配置入口 |
| src/services/tauriClient.{ts,real.ts,fake.ts} | 四个 API 方法和 DTO |
| src/i18n/locales/{zh-CN,en}.ts | 所有新增交互、状态、日志本地化 |
| src/hooks/__tests__/useApiKeyValidation.test.tsx、src/components/__tests__/ApiKeySettingsModal.test.tsx（新增） | hook/交互/保密性验证 |
| e2e/helpers/apiKeyServer.ts、e2e/pageobjects/ApiKeySettingsPage.ts、e2e/specs/api-key.spec.ts（新增） | 模拟服务、页面对象、真实 IPC 流程 |
| scripts/check-api-key-bundle.mjs（新增） | 构建 key 注入回归检查 |
| docs/ipc-surface.md、docs/adr/ADR-011-user-api-key.md（新增 ADR） | 协调 IPC 改动、存储和信任边界决策 |
| README.md、GUIDE.md、docs/e2e.md、.env.example、.github/workflows/*.yml | 用户说明、测试说明和构建去密钥 |

ApiKeyService 是凭据和校验的唯一所有者。command 只检查调用窗口为 main、取得 state、调用 domain 方法并返回 DTO；splashscreen/device-* 调用拒绝，使用注入 WebviewWindow 标签检查，不扩大现有窗口 capabilities。

状态只在内存保存 configured、validation、lastValidatedAt、revision。启动读取凭据：有 key 为 unchecked，重新验证前不能算 valid；不持久化有效布尔值。有效结果最长 24 小时，过期状态转 unchecked。初始化失败支持再次读取重试。validate 每次读取当前凭据，聚焦节流重验以反映系统凭据库外部修改/删除。

专用 tokio 异步 Mutex 串行化保存、删除、校验；独立短锁用于状态快照，不持有 parking_lot/std Mutex 跨 await。先校验候选，再写凭据库，写成功才发布 valid 新状态和递增 revision。候选无效、网络失败、写入失败保留原 key/状态；不得先删除旧值。删除成功/NoEntry 清空内存状态；删除失败保留原值。重验当前 key 的失败则取消当前 valid 状态。明确区分候选错误和现用密钥错误。

## 5. 交互

| 场景 | 行为 |
|---|---|
| 首次使用/未配置 | scrcpy 引导增加 API key 步骤及稍后配置；关闭后主界面持续提示并可打开设置。两个模态不叠加。既有 key 依赖入口禁用；下载/设置/其余已有操作保留 |
| 重启有 key | 显示已配置、正在校验；输入框始终为空；成功后启用门控 |
| 输入/保存 | 始终 type=password，可粘贴，autocomplete=off、spellCheck=false；不提供显示明文/复制旧值开关。Enter 保存并校验，期间禁止重复提交/关闭/删除 |
| 修改 | 已配置状态 + 空的新 key 输入；成功才替换。候选失败单独提示，原有效 key 和门控保持；取消不改配置 |
| 当前 key 401/403 | 显示无效或已撤销，提供修改/重新校验；禁用既有入口，不中断已运行脚本/镜像 |
| 网络/超时/服务异常 | 区分网络与服务，保留凭据，提供重新校验；不要求无意义更换 key；当前结果无效则禁用，重试成功恢复 |
| 存储/URL 异常 | 安全本地化修复提示及重试，不能误报 key 无效；保存失败不关表单、不提示成功 |
| 删除 | 复用 ThemedModal 确认；成功立即进入未配置并禁用；失败保留状态 |

输入在任意提交结束（成功/无效/异常）、取消、关闭、卸载时清空；失败后重新粘贴。表单独立组件，复用主题和 lucide 图标；所有可见文案与 API 日志经过 i18n。标签关联错误、aria-live 状态、焦点进入输入框、关闭恢复入口焦点，非提交状态 Escape 可关闭。

hook 只持有元数据，key 由弹窗短暂持有、作为动作参数传递。单一 provider，稳定 callback，清理 timer/focus listener，请求序号忽略卸载/过期结果，成功保存后立刻用返回 state 更新门控。apiKeyValid 仅来自当前未过期 valid；移除 || isE2E() 的 key 门控绕过，保留 scriptsDir 等其他 E2E 行为。

## 6. 验证与风险

- 删除 VITE_API_KEY 所有运行代码、示例和 CI 注入。只允许公共 URL 进入产物。禁止日志记录 IPC 参数、请求头、keyring 值、输入、响应正文和原始网络错误；API 日志只记录本地化固定状态/HTTP 数字，通用日志导出也不含 key。
- Rust 使用内存存储和可控模拟服务，验证未配置零请求、用户输入成为请求头、200/204/401/403/429/500/302、超时/连接失败、URL 约束、读写删除异常、替换失败保留旧值、删除幂等、重启 unchecked、24 小时过期及保存/旧校验竞争。恶意服务反射 key 的正文不能进入 DTO/日志。
- Vitest 覆盖首次使用/延后、遮罩和清空、保存/修改/删除、候选错误不影响旧状态、当前 key 失败门控、重复提交、卸载/竞态、网络/存储错误。检查可见 DOM、localStorage、日志、导出不含测试 key。
- E2E 必须通过真实 IPC + 实际 Windows Credential Manager。debug 构建且 METABOOK_E2E 存在时，仅开放 loopback 模拟 URL 与隔离凭据服务命名空间；新覆盖分支以 cfg(debug_assertions) 隔离，release 忽略，不能跳过验证或从环境读取 key。finally 清理测试凭据。旧设备/脚本 spec 通过 UI 配置模拟服务有效 key；新 spec 验证进程重启、修改、删除、401、断网。WDIO 对输入 key 的动作禁记录请求参数，禁止采集密码 value，不记录服务请求头，失败产物不含 key。
- backend 新增产物检查脚本：无敏感配置构建；另以无价值 canary 作为 VITE_API_KEY 环境值运行 npm build/Tauri build，扫描 dist（含 sourcemap）和可执行文件没有 canary。失败只报告路径，不打印匹配内容。检查 release 忽略新增 E2E 覆盖变量。
- 两名开发者执行 npm run lint、npm test、npm run build、cargo fmt --check、cargo test、cargo clippy -- -D warnings、平台可用 Tauri build；Windows CI npm run e2e。macOS 无 WKWebViewDriver，手动实际 Keychain/重启烟测；Linux 手动已解锁/缺失/锁定 Secret Service。无法执行项及真实服务 BLOCKED 项记录，不能以 fake 客户端代表完整验证。

## 7. 代理边界

backend-developer：Rust、构建去密钥/公共 URL、.env.example、IPC 目录/ADR、产物检查和 Rust 测试。frontend-developer：依赖后端契约交付，负责 UI/hook/client/i18n、用户文档、前端测试与 E2E harness/spec。各自承担验证；不存在独立 tester/devops/design 实施代理，不给 reviewer/planner 建任务。CI 去注入由后端修改，E2E 运行 harness 由前端修改，避免共享文件写入冲突。
