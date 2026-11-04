# 本地 Git 提交检查（2026-11-04）

按用户要求将尚未提交的用户 API key 功能、Rust 系统凭据库与可信端点校验、IPC 契约/客户端、CI 去固定密钥、门控与到期重验、顶部提示和居中布局、相关测试与文档作为同一协调提交。提交范围为 65 个文件，明确排除 multiclaw.config.ts（代理编排配置变更）和 arch-review.md（上一轮性能架构审查）；保留这两项工作区改动。

逐项检查文件范围、关键差异和最新审查记录；对提交范围执行常见私钥/API token/GitHub token/AWS access key 模式检查，无命中。测试密钥与构建 canary 为代码中的公开无价值 fixtures，.env.example 只包含空的非敏感校验地址配置。实际 .env、构建产物、浏览器临时证据和系统凭据不在提交清单中。

本次补充验证：

| 命令/证据 | 结果 |
| --- | --- |
| git diff --check | exit 0。 |
| ./e2e/node_modules/.bin/tsc -p e2e/tsconfig.json | exit 0。 |
| node --test scripts/check-api-key-bundle.test.mjs | exit 0，1 test passed。 |
| node scripts/check-api-key-bundle.mjs dist | exit 0，无 canary 命中。 |
| node --experimental-strip-types --test e2e/helpers/apiKeyServer.test.mjs | exit 0，2 tests passed；仅本机模拟 HTTP 与隔离 namespace 拒绝测试，没有操作生产凭据。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml | exit 0，140 tests passed；原生凭据库测试及既有 ignored 项未执行。日志 /private/tmp/metabook-precommit-rust.log。 |
| 此前最终前端与布局结果 | 本会话实际执行 npm run lint、npm test（113 passed）、npm run build 及 1800 组浏览器检查，详见下节；此后产品实现未变。 |

审查状态如实保留：code-review.md 的最新结论为 Changes Required；顶部布局没有新阻塞，B1-R 指出的删除失败提示可能被到期自动重验清除仍未修复。本次任务只检查并提交现有代码，没有扩展业务修复或将本地提交宣称为整体审批/发布验收通过。真实服务、原生平台 E2E 和此前严格 fmt/Clippy 限制保持下方记录。

提交信息采用 feat(api-key)!，明确标注 validate_api_key 移除前端 apiKey/url 参数的协调契约变更，同时描述系统凭据库、到期重验、紧凑入口及品牌居中。只创建本地 Git 提交，不推送。

---

# 顶部 logo 居中修复与布局审查（2026-11-04，本次接续）

已检查当前工作区、CLAUDE.md、CodeGraph 的 Header → App 调用路径、既有交付记录及用户截图 /Users/C5406922/Library/Application Support/PixPin/Temp/PixPin_2026-11-04_09-34-44.png。此前紧凑两行入口、唯一未配置提示、整按钮橙色光圈、减少动态效果支持和用户密钥功能均已存在；本次接续尚未完成的品牌居中修复，没有重做 API key 功能。

**原因及复现证据：** Header 的四个 flex 子项中，主题/模式/语言容器独占 flex-1 的剩余空间，品牌和引擎区域按内容占宽。左侧宽度与右侧宽度不相等，品牌由普通文档流推到右侧。此前检查仅断言不溢出与控件同排，遗漏了中心位置。在改动前运行新增浏览器几何回归，确认失败：1200px 中文、引擎就绪时品牌容器中心偏右 320.43px；切换语言或引擎状态也会改变偏移。英文副标题较长、右侧安装控件增加都是影响因素，等宽左右轨道消除了这些因素对品牌中心的影响。

本次文件清单与改动：

- src/components/Header.tsx：将 API key 与主题/模式/语言组合为左侧区域，品牌与版本为中心区域，引擎为右侧区域。保留入口文案、两行布局、状态和呼吸条件。补充主题/模式的可访问名称及选中状态、语言展开状态与 Escape 关闭并恢复焦点、路径按钮的可访问名称。
- src/index.css：桌面宽度 ≥1200px 使用等宽左右 minmax(0, 1fr) 轨道，中心宽度 15.5rem；没有绝对定位或覆盖交互区域。1200–1343px 收起装饰性“主题”字样，保留图标、全部色板和可访问名称，API key/主题/模式/语言全部同排；≥1344px 恢复该字样。<1200px 品牌独占居中行，≥768px 控件组不内部换行，更窄宽度按完整控件组响应式排列。英文副标题在固定品牌宽度内均衡分行，品牌和版本保持居中。既有橙色呼吸样式及 reduced-motion 规则原样保留。
- src/components/__tests__/Header.test.tsx：保留既有状态/唯一提示/整块点击/Enter/Space/主题/语言切换测试；新增语言菜单的键盘选择、Escape 与焦点恢复，以及未配置 API key 时安装和路径操作可用、下载期间路径与管理入口可用。新增键盘测试最初选中了第一项 English；补齐 Tab 到中文项并断言焦点后，全量通过。
- scripts/check-header-layout.mjs：新增可重复运行的真实浏览器回归，无新增依赖。Vite SSR 渲染真实 Header/I18nProvider，加载最新 dist CSS，通过独立临时 Chrome 配置和 CDP 检查布局。支持 CHROME_BIN 指定其他平台的 Chrome/Chromium 路径；运行前需 npm run build。检查品牌容器及品牌/版本内容中心、区域碰撞、所有按钮中心的点击命中、同排排列、API key 状态动画和 reduced-motion。输出几何 JSON 与截图，退出时清理此次 Chrome 配置。
- implementation-notes.md：本次结果与审查记录；下方保留历史交付事实。

最终验证：

| 命令/检查 | 结果 |
| --- | --- |
| npm run lint | exit 0，TypeScript 无错误。 |
| npm test | exit 0，11 files / 113 tests passed，包括 API key 设置、门控、安全性和到期重验回归。 |
| npm run build | exit 0，1900 modules，生产 CSS 与 JS 构建成功。 |
| git diff --check | exit 0，无空白错误。 |
| node scripts/check-header-layout.mjs（独立 headless Chrome） | exit 0，1800 组：320、480、767、768、900、1024、1199、1200、1279、1280、1343、1344、1440、1600、1920px × 中英文 × 浅色/深色 × 引擎就绪/缺失/下载中 × 10 种 API key 状态。中心误差最大 0.0078125px，无横向溢出、区域重叠或按钮中心遮挡；≥768px 主题/模式/语言同排，≥1200px API key 也同排。 |
| 动画检查 | 未配置 animationName=api-key-breathe；unchecked/valid/invalid/network_error/service_error/config_error/checking/storage/unknown 均为 none；模拟 prefers-reduced-motion: reduce 后未配置 animationName=none。 |
| 截图审查 | 已查看 1200px 中文就绪、1200px 英文缺失、1344px 英文就绪、320px 英文缺失的完整顶部栏截图，确认居中及有序排列。 |

最终浏览器证据目录：/var/folders/z2/1fb89bzn3ll2f7h7z7w66wjc0000gn/T/metabook-header-layout-0S2D6K（results.json 与宽度/语言/引擎状态命名的 PNG）。例如 1200-zh-CN-true.png、1200-en-false.png。修复前失败证据在同级 metabook-header-layout-90MvGJ/results.json。均为临时调试/验证产物，不包含用户密钥或个人浏览器配置。

审查结论：此次布局以整个顶部栏为居中基准，品牌/版本内容也独立量测；各侧内容不能改变中心轨道。生产 CSS 不使用 data-testid 选择器。所有原生按钮和既有回调保留，键盘顺序与控件顺序一致。没有修改 hook、IPC/客户端契约、Rust、凭据库存储、后端用户密钥校验、打包去固定密钥、功能门控或到期重验修复；没有新增依赖。

验证范围是 Chrome 中真实 Header 的布局、命中检查与 Vitest 交互回归。本次未运行原生 Tauri/WKWebView GUI、系统凭据库授权/重启或 Windows IPC E2E；此前真实校验 URL 联调和跨平台凭据库验收限制仍保留，浏览器 fixture 不替代这些检查。缺失 ui-design.md 不影响本次用户明确指定的布局修复范围，没有创建额外设计文档。

---

# 顶部紧凑布局与橙色呼吸提示交付（2026-11-04）

已检查截图 /Users/C5406922/Library/Application Support/PixPin/Temp/PixPin_2026-11-04_09-30-26.png。语言切换换行的原因是 API key 按钮固定 9rem，占用较宽；主题区域、品牌区域、引擎状态区域三个 flex-1 均分剩余宽度，主题容器内 flex-wrap 提前把语言组放到下一行。截图是局部裁剪，无法单凭截图得出完整窗口的 CSS 宽度，因此用多个实际浏览器视口覆盖布局验证。

此次修改：

- src/components/Header.tsx：API key 入口改为内容宽度，缩小水平/垂直留白，保留两行文字与整块点击；品牌与引擎区域改为按内容占宽，主题区域获得剩余空间。减小控件间距，语言按钮文字禁止内部换行。桌面控件组保留完整宽度，空间不足时由 Header 整体换行；小窗口保留响应式排列。仅显示状态确认为 unconfigured 时添加呼吸样式，忙碌、存储错误、未知错误和其他校验状态均不启用。
- src/index.css：新增按钮外围伪元素，橙色边缘和柔和阴影，4 秒 ease-in-out 呼吸；只改变光圈 opacity（0.3–0.8），不改变文字、尺寸或布局。prefers-reduced-motion: reduce 下 animation: none，保留静态柔和橙色边缘。伪元素 pointer-events: none，不影响点击或焦点。
- src/components/__tests__/Header.test.tsx：中英文各状态断言呼吸样式只在未配置时存在，验证状态转换、整块入口点击与 Enter/Space。补充实际语言切换到中文的交互；使用真实 I18nProvider 避免无 provider fallback 的 setLocale 空操作。
- implementation-notes.md：本次记录，保留此前交付事实。

验证结果：

| 命令/检查 | 本次最终结果 |
| --- | --- |
| npm run lint | exit 0。 |
| npm test | exit 0：11 files / 111 tests passed，包括设置/门控/保密性和此前 B1 调度回归。初次新增语言切换断言因 smoke fixture 未挂 I18nProvider 失败，修正 fixture 后全量通过。 |
| npm run build | exit 0：1900 modules，Vite build 成功，包含新动画和响应式样式。 |
| git diff --check | exit 0。 |
| node /private/tmp/metabook-header-verification/render.mjs | exit 0：通过 Vite SSR 生成真实 Header 的中英文和状态组合，加载 dist 实际 CSS；本地 HMR WebSocket 受到沙盒 EPERM 限制，但静态渲染成功，不依赖 HMR。 |
| node /private/tmp/metabook-header-verification/check.mjs（隔离 headless Chrome） | exit 0：320、480、768、900、1024、1280、1440px × 中英文 × 引擎已安装/未安装，共 28 组无横向溢出；768px 及以上主题/模式/语言控件同排。中文 API key 按钮约 92.31px，英文约 115.05px，均小于原 144px。 |
| Chrome 状态与减少动态效果检查 | unconfigured 的 animationName=api-key-breathe；valid/invalid/network_error/service_error/config_error 均为 none；系统 reduced-motion 模拟后为 none。 |
| Chrome 截图检查 | 已生成并查看 /private/tmp/metabook-header-verification/header.png，确认紧凑按钮、橙色边缘和同排语言控件。 |

临时 browser fixture/check.mjs/results.json/header.png 位于 /private/tmp/metabook-header-verification，使用独立临时 Chrome profile，无测试或生产密钥，不接触个人浏览器配置和凭据。初始布局浏览器检查发现 768px 未安装引擎时溢出，采用整体换行和内容边界后，最终 28 组均通过。截图来自真实组件的静态 React 渲染与生产 CSS，交互来自 Vitest；这不是完整应用 Tauri 原生 GUI/IPC 验收。

此次没有修改 API key hook、IPC、Rust、系统凭据库存储、构建去密钥或 B1 到期重验修复。真实服务 URL 联调、Windows 凭据库 E2E、macOS 原生 UI/授权/应用重启和 Linux Secret Service 状态仍按此前限制待验收。本次浏览器布局与动画证据不替代这些平台检查。

---

# 顶部两行 API Key 入口交付（2026-11-04）

已读取用户截图 /Users/C5406922/Library/Application Support/PixPin/Temp/PixPin_2026-11-04_09-20-14.png，确认独立管理按钮与横向状态文字挤占主题控件空间。按已确认方案，将两者合成同一个两行原生 button：上方“管理 API Key”，下方小号状态。未配置为“尚未配置”，使用柔和橙色（浅色模式采用较深橙色保证可读性）；成功为“已验证”；等待/校验中/无效/网络/服务/配置/凭据库/未知错误均采用安全的简短本地化文字。详细状态及错误指引仍保留在原设置弹窗。

按钮固定宽度为 9rem，两行垂直排列；状态行点击同样打开原配置弹窗。保留 api-key-manage/api-key-status testid 和 data-state 契约，添加稳定的可访问名称、dialog 提示与键盘焦点样式。主题控件容器允许换行，颜色组、模式组与语言组禁止收缩，避免主题标签被压成竖排。主界面仍只有这一处常驻未配置提示，其他原门控和禁用原因保持不变。

修改文件：

- src/components/Header.tsx：两行入口与主题控件布局。
- src/components/ApiKeyStatusText.tsx：可选 compact 显示，保留弹窗详细显示。
- src/i18n/locales/en.ts、src/i18n/locales/zh-CN.ts：简短双语状态与管理入口文案。
- src/components/__tests__/Header.test.tsx：中英文十类状态、唯一状态归属、状态行点击、Enter/Space 及主题/模式/语言控件验证。
- src/components/__tests__/ApiKeyApp.test.tsx：更新 compact 文案断言，通过真实 App 弹窗挂载验证状态行点击与配置后门控恢复。
- src/components/__tests__/ApiKeySettingsModal.test.tsx：首次引导管理文案断言使用 locale 定义。
- implementation-notes.md：本次记录。

实际验证：

| 命令 | 结果 |
| --- | --- |
| npm test -- src/components/__tests__/Header.test.tsx src/components/__tests__/ApiKeyApp.test.tsx | exit 0：2 files / 12 tests passed。 |
| npm run lint | exit 0。 |
| npm test | 最终 exit 0：11 files / 111 tests passed，包含 B1 调度回归；首次全量运行发现旧测试硬编码 Manage API key 大小写，改为 locale 文案后通过。 |
| npm run build | exit 0：1900 modules，Vite build 成功。 |
| git diff --check | exit 0。 |

本次未修改 hook、IPC、Rust、凭据库存储、构建去密钥及 B1 调度实现。布局验证限于代码结构与构建出的样式，交互与状态验证来自 React DOM 测试；当前无浏览器/原生 GUI 自动化工具，未采集新界面截图，也未运行 Windows E2E 或 macOS 原生 UI 烟测。此前真实 HTTPS 服务联调和其他平台验收限制继续保留，不能将本次 DOM 测试视为完整原生平台验收。

---

# 未配置提示收敛交付（2026-11-04）

已读取用户截图 /Users/C5406922/Library/Application Support/PixPin/Temp/PixPin_2026-11-04_09-16-20.png，并通过代码索引核对四处来源：Header 状态、Header 下方配置说明、群控工具栏、脚本面板。

本次将主界面的 API key 常驻提示集中到 Header 的状态和“管理 API key”按钮。删除另外三处说明/提示/重复管理按钮，保留首次引导与设置弹窗内的必要说明。新增设备、群控和脚本运行的禁用条件不变，仍通过按钮或其包裹元素的 title 显示具体原因；停止正在运行的脚本及其他已有权限不变。Header 设置入口继续打开原密码设置弹窗，保存成功立即恢复已有门控。

修改文件：

- src/App.tsx：删除 Header 下方重复说明与入口，移除随之不再使用的 i18n 引用。
- src/components/multi/MultiToolbar.tsx：删除常驻 API key 提示与重复管理入口，保留门控/原因。
- src/components/multi/ScriptPanel.tsx：删除常驻 API key 提示与重复管理入口，保留运行/停止权限及禁用原因。
- src/components/__tests__/ApiKeyApp.test.tsx：原 App 集成 fixture 改为挂载真实 MultiToolbar/ScriptPanel；更新延后提示断言，新增中英文“一处提示/一处入口”、原门控与提示原因、配置后恢复、无 key 时仍能停止脚本用例。
- implementation-notes.md：本次记录，保留此前交付/审查事实。

实际验证：

| 命令 | 本次结果 |
| --- | --- |
| npm test -- src/components/__tests__/ApiKeyApp.test.tsx | 最终 exit 0：7 tests passed。初次有 2 个断言错误地将 title 期望在禁用 button 上，核对既有 ToolbarButton 的 hover span 后修正测试；未改变原 tooltip 实现。 |
| npm run lint | exit 0。 |
| npm test | exit 0：11 files / 108 tests passed，包含此前 B1 假时钟回归。 |
| npm run build | exit 0，1900 modules，Vite build 成功。 |
| git diff --check | exit 0。 |

本次只调整显示层和相应测试，未修改 API key 管理 hook、客户端、Rust、凭据库、构建配置或此前 B1 修复。更新后的主界面通过 React DOM 集成测试验证，没有重新运行原生 GUI 截图/Windows E2E；原有真实服务 URL、macOS UI/应用重启、Windows 凭据库 E2E 和 Linux Secret Service 平台验收限制仍按此前记录保留，不把本次 UI 测试描述为完整平台流程通过。

---

# B1 修复交付（2026-11-03）

本次只修改 src/hooks/useApiKeyValidation.ts、src/hooks/__tests__/useApiKeyValidation.test.tsx 和本记录；保留此前成果，不修改 Rust、CI、.env.example、IPC/ADR，也不扩展 A1–A3。code-review.md 保持原审查事实，由 code-reviewer 复核后更新结论，本节不自行宣称审查通过。

## 问题与修复

使用 diagnose 技能建立假时钟复现：有效原密钥在第 23 小时候选 401/网络/存储失败或删除失败，到第 24 小时应自动重验。修改前四个新增用例都失败：实际 validateApiKey 请求次数为 1，预期为 2。根因是所有操作共享 lastAttempt，失败修改/删除刷新它，而到期和周期回调又用该时间限制现用密钥校验。

修复将聚焦活动节流与现用密钥尝试时间分开；有效密钥到期完全依据已提交元数据 lastValidatedAt。同步元数据 ref 让周期/到期/操作结束检查最新状态，不依赖 React 是否完成渲染。在途到期通知合并到一个 pendingExpiry 布尔值；修改/删除完成后，旧密钥仍过期才补验，替换成功、删除成功则跳过。现用密钥尝试已经覆盖重叠通知时不再追加校验，失败后也不会无限立即重试。自动补验保留候选失败反馈。

调度中只存元数据、时间和布尔标志，不排队保存动作或候选明文；提交 IPC 后清除 hook 参数引用，finally 再清除一次。不声称 JS 不可变字符串或 IPC 内存可以被彻底擦除。未增加日志/原始异常输出；卸载清除待重验标志、定时器与 listener。

## 回归用例与实际命令

新增 13 个假时钟用例：候选 401/网络/存储失败、删除失败不改变原期限；上述操作跨过到期后恢复门控且只补验一次；重复保存、focus、手动重试不会与在途请求并行；成功替换使用新期限并跳过原 48h 周期，成功删除跳过待重验；当前校验跨期成功无额外请求、跨期失败不循环重试且手动重试恢复；卸载丢弃通知。断言真实 hook 经 fake IPC 的请求次数和门控恢复，检查候选不出现在日志/localStorage，不向失败快照输出密码值。

| 命令 | 本次结果 |
| --- | --- |
| npm test -- src/hooks/__tests__/useApiKeyValidation.test.tsx（修复前） | exit 1：21 tests，4 个 B1 新用例失败、原 17 个通过；四例均预期请求 2 次、实际 1 次。 |
| npm test -- src/hooks/__tests__/useApiKeyValidation.test.tsx（修复后） | exit 0：30 tests passed，包含 13 个 B1 回归用例。 |
| npm run lint | exit 0。 |
| npm test | exit 0：11 files / 104 tests passed。 |
| VITE_API_KEY=metabook-public-canary-not-a-credential-2026 npm run build && node scripts/check-api-key-bundle.mjs dist | exit 0：1900 modules，构建成功；dist canary 扫描无输出、通过。只有公开无价值回归 canary，无生产 key。 |
| git diff --check | exit 0。 |

本次没有修改 Rust/IPC 或 E2E harness，未重复 Rust/native/E2E 检查。此前 macOS release 构建、原生 Keychain 及其他平台测试记录属于此前版本，不能冒充本次 B1 在真实 UI/IPC 中的运行结果。真实服务 URL/语义仍 BLOCKED；Windows E2E、macOS UI/授权/应用重启烟测与 Linux Secret Service 三态仍待平台验收。fake 假时钟回归证明调度修复，不代表完整平台流程验收。

---

# 用户自供 API key：前端交付记录（2026-11-03）

承接超时任务保留的后端与前端改动，未修改 Rust 源码、CI、.env.example、IPC 目录或 ADR。下方后端记录及更早归档保留原样；其中“前端尚未迁移/canary 注入失败”描述为旧阶段事实，本节记录最终前端结果。ui-design.md 未提供，因此沿用项目已有主题变量、glass/圆角样式、lucide 图标和表单交互约定，没有新建缺失设计文档。

## 实现与文件清单

- src/services/tauriClient.ts、tauriClient.real.ts、tauriClient.fake.ts：ApiKeyStatus/SetApiKeyResult 和四个 IPC 方法；validateApiKey 无参数。fake 仅保存元数据，不保存候选、不记调用日志、不持久化有效性。
- src/services/apiKeySafety.ts（新增）：与 Rust 一致的 ASCII trim/格式检查和固定安全错误映射；未知异常不转字符串。
- src/hooks/useApiKeyValidation.ts：唯一管理 hook；启动查询与现用密钥验证、24 小时过期/周期、60 秒聚焦节流、保存/删除/重试、稳定回调、操作序号、卸载清理与串行操作保护。忙时拒绝重复操作，不排队保留候选。保存直接采用返回 state；候选失败/删除失败保留原门控，现用密钥验证失败撤销信任。日志只使用本地化固定状态及 HTTP 数字。
- src/contexts/MultiDeviceContext.tsx、MultiDeviceProvider.tsx：暴露 manager、设置弹窗动作与未过期 valid 门控，删除 E2E 有效性绕过；保留 scriptsDir fixture 初始化。
- src/components/ApiKeySettingsModal.tsx、ApiKeyStatusText.tsx（新增）：空的密码输入、粘贴/Enter、保存并校验/重试/确认删除、提交锁定、结束/关闭/卸载清空、错误关联/aria-live、Tab/Escape 与焦点进入/恢复。删除确认复用 ThemedModal。
- src/components/ThemedModal.tsx：给复用确认弹窗的关闭按钮增加本地化无障碍标签。
- src/App.tsx、components/Header.tsx、OnboardingModal.tsx：常驻入口/状态、未配置持续提示、即使 scrcpy 已安装也显示首次 API key 引导，延后只保存 scrcpy_api_key_intro_done UI 偏好；引导与设置不叠加。
- src/components/multi/MultiToolbar.tsx、ScriptPanel.tsx：现有门控展示精确状态和独立可点击管理入口，不扩大其他权限、不停止正在运行的任务。
- src/i18n/locales/en.ts、zh-CN.ts：状态、候选失败、网络/服务/地址/存储错误、系统授权等待、管理动作及安全日志双语文案。
- src/hooks/__tests__/useApiKeyValidation.test.tsx、components/__tests__/ApiKeySettingsModal.test.tsx、ApiKeyApp.test.tsx（新增）；更新 Header.test.tsx、services/__tests__/tauriClient.test.tsx；src/test/apiKey.ts（新增）提供元数据 fixture。覆盖首次使用/延后、无 E2E 绕过、保留 scriptsDir、保存即刻启用、候选失败、当前 401、重试、删除失败/幂等、遮罩/清空、重复提交、StrictMode/卸载/定时竞争和 DOM/localStorage/日志导出无候选内容。
- src/test/setup.ts：失败诊断先移除密码 value；不对密码值做失败快照。vite.config.ts 仅将 Node 的 scripts 测试排除出 Vitest（扫描器测试继续用 node --test），保留 rolldown/oxc 配置。
- e2e/helpers/apiKeyServer.ts（新增）：本机 HTTP fixture，204/401/429/500、替换身份、延迟/断网/同端口恢复，不记录头部或正文。
- e2e/helpers/credentials.ts、restart.ts（新增）：严格限定 wdio 测试 namespace 的 Windows CredDeleteW 兜底清理；reloadSession 原生重启并断言 debug 进程 PID 更换，不以页面 reload 冒充进程重启。
- e2e/pageobjects/ApiKeySettingsPage.ts、specs/api-key.spec.ts、helpers/apiKeyServer.test.mjs（新增）；更新 helpers/testids.ts、specs/multi-script.spec.ts、wdio.conf.ts。所有旧 spec 经 UI 配置 fixture；动态 loopback URL/隔离 namespace 只用于 debug，禁止 release 回退。finally/after/afterSession 清理；禁 WDIO/native driver 协议日志、对输入失败替换安全错误、采集截图前清空密码、诊断 HTML 克隆移除密码输入。
- src/services/e2e.ts：更新 seam 注释，保留非 key 行为。
- README.md、GUIDE.md、docs/e2e.md：UI 配置/修改/删除/重试、系统存储/更新/卸载、Linux/NixOS Secret Service 和 D-Bus 前提、公共 Cargo URL、E2E 隔离与日志规则。移除不存在的内建任务获取函数描述，区分应用验证 key、脚本 backend.json 和 OSS，不扩展脚本实现。

## 实际验证

| 命令 | 实际结果 |
| --- | --- |
| npm run lint | 最终 exit 0。初次暴露 Header 测试缺新增 props 和 ES target 不支持 Object.hasOwn/Array.at；已修正，不更改 TS target。 |
| npm test | 最终 exit 0：11 files / 91 tests passed。中间暴露定时重复验证、StrictMode 测试 wrapper、卸载 ref 清空及 jsdom spellcheck 测试问题，已修正；Node 扫描器测试改由其原生 runner 执行。 |
| ./e2e/node_modules/.bin/tsc -p e2e/tsconfig.json | 最终 exit 0，包含 harness/page object/spec。仅类型验证，不是 Windows E2E 通过。 |
| VITE_API_KEY=metabook-public-canary-not-a-credential-2026 npm run build | 最终 exit 0，1900 modules；公开无价值 canary，没有生产密钥。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml | 沙箱首次禁止 loopback：109 passed / 1 failed / 1 ignored，未算通过。允许本机端口后最终 exit 0：110 unit + 6 ADB + 10 API key + 8 command surface + 4 error wire + 2 scrcpy wire = 140 passed，另 ignored 项；/tmp/metabook-frontend-rust-tests.log。 |
| CARGO_NET_OFFLINE=true VITE_API_KEY=metabook-public-canary-not-a-credential-2026 METABOOK_VALIDATE_URL= METABOOK_E2E=1 METABOOK_E2E_VALIDATE_URL=http://127.0.0.1:9/release-override-canary METABOOK_E2E_CREDENTIAL_NAMESPACE=release-override-canary npm run tauri build -- --bundles app | 首次 exit 0，macOS release 可执行文件与 Metabook.app，1m12s；最后无障碍标签更新后再次构建 exit 0，release 1m05s，.app 生成成功。真实 URL 为空，不能把可构建视为真实服务验收；/tmp/metabook-frontend-tauri-build.log。 |
| node scripts/check-api-key-bundle.mjs --release dist src-tauri/target/release/metabook src-tauri/target/release/bundle/macos/Metabook.app | 首次 canary 构建后 exit 0，无输出，未发现 canary 或 release E2E override token；最后构建后再扫描 exit 0，无输出，三个最终路径均通过。 |
| node --test scripts/check-api-key-bundle.test.mjs | exit 0，1 scanner regression passed。 |
| node --experimental-strip-types --test e2e/helpers/apiKeyServer.test.mjs | 允许 loopback 后 exit 0，2 passed：HTTP 状态/空正文/替换身份/延迟/断网/同端口重启，以及拒绝不安全/生产 cleanup namespace。Node v24.18.1，只有既有 package 未声明 module type 的加载告警；未更改 WDIO CommonJS 配置。此前直接 HTTP 烟测在沙箱中 EPERM，未算通过。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml --test api_key_flow isolated_native_store_round_trip -- --ignored | 本次允许原生凭据库访问后 exit 0：1 passed，macOS 实际 Keychain 隔离读写删除；自动清理，未访问生产项。不能代表 UI 或应用进程重启验收。 |
| cargo fmt --manifest-path src-tauri/Cargo.toml --check | exit 1：已有全仓格式差异；/tmp/metabook-frontend-fmt.log。不改 Rust、不格式化无关源码。 |
| cargo clippy --offline --manifest-path src-tauri/Cargo.toml -- -D warnings | exit 101：既有 runner.rs:91 AST_CACHE / util.rs:128 COORDS_CACHE 的 type_complexity；/tmp/metabook-frontend-clippy.log。未压低严格检查要求或声称通过。 |
| git diff --check | exit 0。 |

## 平台与服务验收限制

- BLOCKED：未提供部署确认的真实 HTTPS 校验 URL 与 GET/X-API-Key/2xx/401/403 语义；保留明确 config_error，不编造 URL。
- Windows npm run e2e 未执行：当前 Darwin，未安装 tauri-driver，无 Windows WebView2/实际 Windows 凭据库。完整真实 UI/IPC/进程重启 spec 已实现并通过 TS 检查，仍需 Windows runner 验收；Windows 兜底删除调用只在该平台实际验证。
- macOS：release 构建与后端隔离 Keychain 测试不代表完整 UI 烟测。当前没有 GUI 自动化工具，macOS 无 WKWebViewDriver；手动密码交互/授权弹窗/实际应用进程重启仍待验收。
- Linux/NixOS：当前没有对应平台/Secret Service 用户会话；已解锁、缺失、锁定三态需实际验证。
- 本节明确区分 React/fake 测试、HTTP harness 测试、Rust 测试、原生凭据库测试与完整平台 E2E；未将任何前者描述成完整流程通过。未触发/修改 CI，也未修改已有 code-review.md 的审核结论。

---

# 用户自供 API key：后端交付记录（2026-11-03）

本节是当前后端范围的实施与验证事实；下方归档内容属于此前性能任务，不适用于本次 IPC 变更。未修改 React UI、TS 客户端、E2E harness 或用户指南。已有 multiclaw.config.ts 修改及架构/评审/计划文件保持原状。

## 已实现

Rust ApiKeyService 是应用密钥的唯一所有者；CredentialStore 同步接口通过 spawn_blocking 调用。原生 keyring 3.6.3 使用 com.kb.metabook / user-api-key，Windows Credential Manager、macOS Keychain、Linux Secret Service，无明文降级。NoEntry 表示未配置，其余故障为固定安全代码。keyring 锁定/平台访问错误保守映射 credential_store_unavailable，其他错误映射对应 read/write/delete_failed。

四个 command 仅允许注入的 main WebviewWindow，validate_api_key 不再接受前端 key/url；保留 ApiKeyOk 的 valid/status/message 和全部既有 AppError kind。异步操作锁串行化；短状态锁不跨 await。候选先校验再保存，失败保留原 key/状态；保存与删除成功原子发布状态并增加 revision。启动 unchecked、有效性不持久化、24 小时过期。当前校验读失败撤销信任并允许重读初始化；HTTP 后再次读取系统凭据，防止校验期间外部替换获得旧值的有效状态。

固定 GET/X-API-Key、生产 HTTPS、无 userinfo/query/fragment、禁重定向、5 秒连接/10 秒总超时。请求头 sensitive，不读取正文、不记录 key/HTTP 正文/原始错误。URL 缺失允许构建，返回明确配置错误。build.rs 接收公开 METABOOK_VALIDATE_URL，CI 改用 vars.METABOOK_VALIDATE_URL；删除四处固定 key secret 注入。PR build-check 的 VITE_API_KEY 仅为公开无价值回归 canary，绝无 secret 回退。Linux CI 明确安装 libdbus-1-dev。

debug_assertions + METABOOK_E2E 存在时才读取 E2E URL/namespace；release 不编译覆盖分支。debug E2E 缺失/不合法 namespace 拒绝存储访问，不触碰真实项；URL 只接受字面量 http://127.0.0.1 或 http://[::1]，拒绝 localhost、整数或缩写地址。没有 key env、测试 IPC command 或 valid bypass。平台烟测使用隔离项与 RAII 清理。

## 文件清单

新增：

- src-tauri/src/domain/api_key.rs：服务、原生存储、HTTP、状态/结果 DTO、时钟/传输 seam、配置单测。
- src-tauri/src/commands/api_key.rs：四个薄 command 和窗口授权单测。
- src-tauri/tests/api_key_flow.rs：MemoryCredentialStore、HTTP 模拟、事务/时效/并发/保密性测试、隔离原生烟测。
- scripts/check-api-key-bundle.mjs：递归流式扫描 dist/maps/可执行文件；失败只输出路径，缺失文件亦失败。
- scripts/check-api-key-bundle.test.mjs：canary 跨流块、maps、release override、缺失路径与路径输出回归。
- docs/adr/ADR-011-user-api-key.md：存储/信任边界、公开配置、frontend/E2E 交付契约与限制。

修改：

- src-tauri/Cargo.toml、Cargo.lock：按 target 的 keyring 后端；chrono serde。版本 5.7.3 与 release profile 未变。
- src-tauri/build.rs：公开编译配置与 rerun-if-env-changed。
- src-tauri/src/domain/mod.rs：导出服务。
- src-tauri/src/commands/adb.rs：删除旧正文读取校验；commands/mod.rs 导出新模块；commands/wire.rs 重导出无密钥 DTO（ApiKeyOk 为原三字段类型别名）。
- src-tauri/src/lib.rs：管理服务与注册新增 handlers。
- src-tauri/tests/command_surface.rs、error_wire.rs：保留原检查，增加 command 参数/窗口/注册、无日志正文路径和错误形状检查。
- .env.example：仅公开 URL，明确 Cargo 不加载 Vite .env。*(当时结论；2026-11-04 晚起 build.rs 已主动读取仓库根 `.env`，本地 dev 无需 export，CI 的显式注入仍优先。)*
- .github/workflows/release.yml、pull_request.yml、flake-check.yml：删除固定 secret 注入、公开 URL、产物/扫描器回归步骤及必要 Linux 依赖。
- implementation-notes.md：本次后端交付记录，保留原记录归档。

## 实际执行的验证命令与结果

| 命令 | 实际输出/结果 |
| --- | --- |
| cargo fetch --manifest-path src-tauri/Cargo.toml | 初次沙箱 DNS 失败；允许网络后成功。锁定 keyring 3.6.3，新增 53 个跨 target 依赖；核对下载的 Cargo.toml 确认 windows-native/apple-native/sync-secret-service/crypto-rust。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml --no-run | 初次报 chrono DateTime 缺 Serialize；启用 chrono serde 后编译成功，全部测试目标生成。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml --test api_key_flow | 初次沙箱拒绝本机端口，6 passed/3 failed/1 ignored；允许 loopback 后 HTTP/超时测试通过。未把沙箱端口失败计作后端成功。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml | 最终 exit 0：unit 110 passed/1 ignored、ADB 6、API key flow 10 passed/1 ignored、command_surface 8、error_wire 4、scrcpy wire 2；共 140 passed、0 failed，另 1 个既有 doctest ignored。完整输出 /tmp/metabook-api-key-tests-final.log。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml --test api_key_flow isolated_native_store_round_trip -- --ignored | macOS 原生 Keychain 隔离读写删除：1 passed/0 failed；自动清理隔离项，未操作生产凭据项。 |
| cargo test --offline --manifest-path src-tauri/Cargo.toml --release --lib domain::api_key::configuration_tests::runtime_overrides_obey_build_mode_and_isolation | 最终 exit 0：1 passed，三个子进程验证 release 忽略 E2E URL/namespace；debug 完整测试验证隔离/非法配置/不开 E2E。中间一次 URL 编辑转义错误导致 E0762，修正后完成上述重跑。 |
| cargo fmt --manifest-path src-tauri/Cargo.toml --check | exit 1：仓库已有全局格式差异（包括 commands/input.rs、mirror.rs、domain/scripts/*、scrcpy/* 及既有测试）。未保留全仓格式化带来的无关改动。完整输出 /tmp/metabook-api-key-fmt-final.log。 |
| rustfmt --check --edition 2021 --config skip_children=true src-tauri/src/domain/api_key.rs src-tauri/src/commands/api_key.rs src-tauri/tests/api_key_flow.rs src-tauri/build.rs | exit 0，新文件/build.rs 格式通过。新增的既有契约测试片段也已格式化，旧片段保持原状。 |
| cargo clippy --offline --manifest-path src-tauri/Cargo.toml -- -D warnings | exit 101：已有 runner.rs:91 AST_CACHE 与 util.rs:128 COORDS_CACHE 两处 type_complexity。完整输出 /tmp/metabook-api-key-clippy.log。 |
| cargo clippy --offline --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings -A clippy::type_complexity | exit 101：既有 util.rs:558 的 clippy::if_let_some_result 已改名。 |
| cargo clippy --offline --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings -A clippy::type_complexity -A renamed_and_removed_lints | 最终 exit 0（3.76s）；只在检查命令排除上述既有告警，未修改源码/CI lint 配置；不宣称严格 Clippy 全通过。 |
| npm run lint | exit 0：tsc --noEmit。现有 TS 尚未迁移，因此这不能证明新 IPC 的前端集成。 |
| npm test | exit 0：8 files/53 tests，5.90s；既有前端测试。 |
| node --test scripts/check-api-key-bundle.test.mjs | exit 0：1 test passed；跨 64 KiB 块 canary、maps、三个 release token、缺失路径和失败只报路径。此前同等 Node inline 回归亦通过。 |
| node --check scripts/check-api-key-bundle.mjs；node --check scripts/check-api-key-bundle.test.mjs | 均 exit 0。 |
| CARGO_NET_OFFLINE=true VITE_API_KEY=metabook-public-canary-not-a-credential-2026 METABOOK_E2E=1 METABOOK_E2E_VALIDATE_URL=http://127.0.0.1:9/release-override-canary METABOOK_E2E_CREDENTIAL_NAMESPACE=release-override-canary npm run tauri build -- --bundles app | exit 0：frontend build 1897 modules/2.27s；Rust release 1m55s；Metabook.app bundle 生成。无敏感 key；仅公开无价值 canary。 |
| node scripts/check-api-key-bundle.mjs dist | canary 构建后 exit 1，仅输出 /Users/C5406922/code/metabook/dist/assets/index-BNIr6o0o.js。旧 frontend hook 的 VITE_API_KEY 引用实际注入 canary；这是前端集成等待项，不能标为整体保密性验收通过。 |
| node scripts/check-api-key-bundle.mjs --release src-tauri/target/release/metabook | canary 构建二进制扫描 exit 0，无 canary/E2E 变量名/override canary 明文。嵌入资产可能压缩，必须同时扫描 dist，不能以二进制单独通过替代前端产物验收。 |
| node scripts/check-api-key-bundle.mjs --release dist src-tauri/target/release/bundle/macos/Metabook.app | canary 构建后 exit 1，仅输出上述 JS 路径。 |
| CARGO_NET_OFFLINE=true VITE_API_KEY= VITE_VALIDATE_URL= METABOOK_VALIDATE_URL= METABOOK_E2E=1 METABOOK_E2E_VALIDATE_URL=http://127.0.0.1:9/release-override-canary METABOOK_E2E_CREDENTIAL_NAMESPACE=release-override-canary npm run tauri build -- --bundles app | 续接中断后获取完整 exit 0：无 key/无真实 URL；release 1m27s，Metabook.app 成功。完整输出 /tmp/metabook-api-key-build-final.log。之前中断任务句柄失效，未将其部分输出当成验证通过。 |
| node scripts/check-api-key-bundle.mjs --release dist src-tauri/target/release/metabook src-tauri/target/release/bundle/macos/Metabook.app | 最终无密钥构建后 exit 0、无输出，全部指定产物通过。此结果不替代前述 canary 实验：旧前端仍有注入路径，CI canary gate 仍需前端迁移后重跑。 |
| git diff --check | exit 0。 |

补充实际执行：pwd、rg --files（约束/设计/Cargo/契约文件）、git status --short、git diff --stat/--numstat/--check、cat/sed/tail 阅读设计/配置/验证记录；通过 CodeGraph 查询 validate_api_key、ApiKeyOk、commands/mod.rs、command_surface.rs、lib.rs 的源码与影响范围。未使用真实 key 请求实际校验服务。为避免无关格式变更，曾执行 cargo fmt 后恢复本轮开始为干净状态的无关文件，仅保留业务改动；没有撤销用户已有修改。

## 集成待办与已知限制

> **状态更新（2026-11-04 晚）**：以下为当时的阶段性记录。第 2 项「前端集成等待」
> **已完成**——前端现只通过四个无参 IPC 走系统凭据库，`VITE_API_KEY` /
> `VITE_VALIDATE_URL` 已从运行代码清除。此后又变更两点：`build.rs` 支持从仓库根
> `.env` 自动加载 `METABOOK_VALIDATE_URL`（CI 的 export 仍优先），`endpoint()`
> 放宽为 http/https 均可。当前规范见 `README.md` / `ADR-011` / `api-spec.md`。

1. **真实联调/发布配置**：部署方应配置 vars.METABOOK_VALIDATE_URL 并确认 GET/X-API-Key/2xx/401/403。缺失地址构建成功、校验明确拒绝。
2. **（已完成）前端集成**：hook/client 曾使用 VITE_API_KEY/VITE_VALIDATE_URL 与旧 validateApiKey(key,url)，现已迁移为四个无参 IPC、UI/密码清空、本地化/状态门控、删除 E2E valid bypass，并同步 E2E harness/spec 与文档。
3. **平台验证**：macOS 隔离原生存储烟测已通过；实际桌面 UI/进程重启验收未执行。Windows 实际 Credential Manager/UI E2E 与 Linux Secret Service 已解锁/缺失/锁定尚未执行，本机无法代表这些平台。macOS 无 WKWebViewDriver。
4. **严格检查既有问题**：全仓 fmt 与严格 Clippy 失败位置如上。未弱化原契约测试或引入全局 allow；隔离告警的 Clippy 通过只能证明没有新增告警，不能代替严格检查通过。
5. **安全边界**：只对系统凭据静态存储提供保护；IPC 参数和运行中内存仍短暂有明文，不防同用户恶意进程。未返回/记录密钥片段、长度、指纹或正文。平台错误保守提示存储不可用；真实系统权限/锁定路径仍需各平台验证。

## frontend-developer 稳定交付契约

- invoke('get_api_key_status', {}) → ApiKeyStatus；invoke('set_api_key', {apiKey}) → {saved,validation,state}；invoke('validate_api_key', {}) → 原三字段；invoke('delete_api_key', {}) → ApiKeyStatus。所有 mutation 结果在返回前提交完成。
- configured=false 固定 storage=none/validation=unconfigured/time=null；已有 key 启动 unchecked/revision=0；门控以当前状态为准。校验后再取状态，尤其外部凭据变化时，不能仅用一个旧 HTTP valid 结果更新门控。
- HTTP 安全代码 valid/invalid_key/rate_limited/service_unavailable/unexpected_status/not_configured；rejection 使用原 invalidConfig/io/network/timeout 和 IPC 目录列出的固定安全码。候选失败仅展示候选错误，原 valid 保持。
- Cargo 公共配置 METABOOK_VALIDATE_URL；debug runtime METABOOK_E2E 存在 + METABOOK_E2E_VALIDATE_URL loopback + 必填 METABOOK_E2E_CREDENTIAL_NAMESPACE（1–64 ASCII 字母/数字/-/_）。每个并行测试唯一 namespace，重启复用，finally 经删除 UI 清理；不提供 key env 或绕过。
- 详细 DTO/安全代码见 docs/ipc-surface.md，配置/隔离与职责见 docs/adr/ADR-011-user-api-key.md。

---

# 归档：此前性能任务记录

# Implementation Notes — Memory & CPU Optimisation

## Task
Optimise memory and CPU usage for the metabook Tauri v2 desktop app (React 19 + Rust backend)
without breaking any existing functionality. IPC surface, AppError kinds, localStorage keys,
Vite config, and e2e testid scheme are frozen and were not changed.

---

## Files Created or Modified

| File | Change |
|---|---|
| `src/components/group/DeviceStream.tsx` | Memoize `configKey`; add `desynchronized: true` to `getContext('2d')`; wrap with `React.memo` |
| `src/components/multi/MultiDeviceView.tsx` | Memoize all inline callback/lambda props; memoize `detailEffectiveConfig` |
| `src/components/multi/MultiToolbar.tsx` | Wrap with `React.memo` |
| `src/components/multi/DeviceGroupPanel.tsx` | Wrap with `React.memo`; memoize internal handlers |
| `src/components/multi/DeviceGrid.tsx` | Wrap with `React.memo` |
| `src/components/multi/DeviceCard.tsx` | Wrap with `React.memo`; memoize `onListenerReady` callback |
| `src/components/multi/_group-panel/AllDevicesList.tsx` | Wrap with `React.memo` |
| `src/components/multi/_group-panel/GroupList.tsx` | Wrap with `React.memo` |
| `src/components/__tests__/import-graph.test.tsx` | Update assertion to accept `React.memo` wrappers |

---

## Changes Detailed

### `DeviceStream.tsx`
1. **`configKey` memoization** — moved `JSON.stringify(config)` inside `React.useMemo([config])`.
   Previously it was computed on every render even when `config` hadn't changed. Because
   `PREVIEW_CONFIG` is a module-level constant, the memoized key is stable across all card
   renders where `config` is that constant.
2. **Canvas `desynchronized: true`** — passed `{ desynchronized: true }` to `getContext('2d')`.
   This hints to the browser to composite the canvas on an independent thread/timeline from the
   main JS thread, decoupling the video paint from the main-thread render loop and reducing
   input-handling jitter. `willReadFrequently` stays at its default `false` because we never
   call `getImageData`.
3. **`React.memo` wrapper** — `export default React.memo(DeviceStream)` added so parent
   components (`DeviceCard`, `DeviceControlWindow`) do not trigger a full re-render of the
   streaming canvas whenever they re-render (e.g. selection change). Because `configKey`,
   `restartTick`, and `device` are the actual stream restart deps (in the useEffect), the memo
   is effective as long as parents pass stable `config` refs — guaranteed: `PREVIEW_CONFIG` is
   a module-level constant in `DeviceCard`, and `DeviceControlWindow` wraps `streamConfig` in
   `useMemo`.

### `MultiDeviceView.tsx`
All inline lambdas passed to child components were converted to `useCallback`-memoized handlers:
- `handleKillAdb` — now `useCallback`
- `handleAddLog` / `handleToolbarLog` — now `useCallback`
- `handleToggleConnectedOnly` — now `useCallback` (was `() => setShowConnectedOnly(v => !v)` inline)
- `handleAddToGroup` — now `useCallback` (was `(groupId, serial) => addDevicesToGroup(groupId, [serial])`)
- `handleDisconnect` — now `useCallback`
- `handleAddDeviceOpen/Close`, `handleDetailClose`, `handleRefresh`, `handleDetailConfigChange` — all `useCallback`
- `emptyMessage` — hoisted out of JSX into a variable (avoids `t(...)` being called on every render when `activeGroupId` hasn't changed — though the string itself is cheap, it keeps the JSX clean)
- `detailEffectiveConfig` — wrapped in `React.useMemo([detailSerial, getEffectiveConfig, scrcpy.config])`.
  Previously computed inline on every render, which would produce a new object reference every
  time even when `detailSerial` hadn't changed. Now `DeviceDetailDrawer` receives a stable prop.

**Why this matters:** `DeviceGroupPanel` and `DeviceGrid` are now `React.memo`-wrapped. If their
props are not stable, memo has no effect. Every inline `() => ...` in JSX creates a new function
reference on every render, defeating memo. Memoizing at the `MultiDeviceView` level is the
necessary complement to wrapping children with memo.

### `MultiToolbar.tsx`
- Wrapped with `React.memo`. The toolbar holds internal state (`opStatus`, `showAdbInput`,
  `showKillConfirm`) and responds to infrequent props (`selectedCount`, `masterDevice`).
  Wrapping it prevents the entire toolbar from re-rendering when unrelated `MultiDeviceView`
  state changes (e.g. device list updates, group transitions).

### `DeviceGroupPanel.tsx`
- Wrapped with `React.memo`.
- All internal handler functions that are passed as props to `GroupList`, `AllDevicesList`, and
  `GroupPanelModals` are now `useCallback`-memoized. This means those children receive stable
  function references even when `DeviceGroupPanel` itself re-renders due to `selectedDevices` or
  `runningDevices` changes.

### `DeviceGrid.tsx`
- Wrapped with `React.memo`. The grid only re-renders when any of its props (device list,
  selection state, master device, callback refs) actually changes.

### `DeviceCard.tsx`
- Wrapped with `React.memo`. Per-card re-renders now only happen when that specific card's
  `serial`, `status`, `isSelected`, or `isMaster` changes — not when another card's selection
  state changes.
- `onListenerReady` callback memoized via `useCallback([tauri, serial])`. This was previously an
  inline `() => tauri.resetDeviceVideo(serial)` arrow function, which caused `DeviceStream`'s
  prop reference to change on every `DeviceCard` render (e.g. toggling selection), triggering
  `DeviceStream`'s effect unnecessarily. The effect itself is guarded by `configKey`, but
  avoiding unnecessary prop churn is still good practice.
- `handleReconnectOpen/Close` memoized.

### `AllDevicesList.tsx` and `GroupList.tsx`
Both wrapped with `React.memo`. These components are re-rendered by `DeviceGroupPanel` whenever
its own local state changes (modal open/close, etc.). With memo they skip re-rendering as long as
their props (device list, selection set, group data, callbacks) are unchanged.

---

## Rust Backend Audit

### `domain/registry.rs` — mutex and `.await`
**Finding:** `evict_and_shutdown` already correctly drops the `parking_lot::Mutex` guard before
any `.await` point. The guard is taken at line 288, all data is extracted, and the guard drops at
line 315 before `remove_forward(...).await` and `tokio::join!(...)`. **No change needed.**
`clippy await_holding_lock` would already catch any regression here.

### `commands/mirror.rs` — frame relay / Vec clone
**Finding:** The frame relay loop (lines 604–688) already contains a task-local buffer pool
(`POOL_CAP = 4`) introduced to avoid per-frame heap allocation on keyframe merges. The
`FramePayload::Frame { data }` variant moves (not clones) the `Vec<u8>` into the payload.
`FramePayload` derives `Clone` for the Tauri channel API, but the channel's `.send()` does not
clone — it moves the payload to the receiving end. **No change needed.**

### `domain/scripts/bindings/screenshot.rs` — PNG→JPEG pipeline
**Finding:** `png_to_jpeg` allocates `let mut buf = Vec::new()` each call, which is correct since
the `image` crate's `JpegEncoder` takes `&mut W` and can't accept a pre-allocated caller buffer
at the API level without unsafe code. The allocation is proportional to the compressed JPEG
output size (~1–3 frames of a 480px thumbnail = tens of kB), not repeated on a hot path (this
is a Rhai `capture_burst` call, at most 3 captures per invocation). **No change needed.**

### `domain/scrcpy_server.rs` — `build_server_argv`
**Finding:** `build_server_argv` allocates a new `Vec<String>` per call. It is called once per
`start_mirror_stream` invocation (i.e. once per device stream start, not on every frame). The
allocation is O(~15 strings) and is negligible compared to the network I/O that follows.
Caching would complicate the code with no measurable benefit. **No change needed.**

### General Rust: large `.clone()` in hot paths
**Finding:** In the broadcast/input path (`broadcast_input`), `ScrcpyControlMsg` values are
constructed fresh per sender — no clones of large data. The `msg.into()` that converts to bytes
is a one-shot move. **No change needed.**

---

## i18n Verification (Step 10)

`I18nProvider` in `src/i18n/index.tsx` already memoizes:
- `translations` via `useMemo([locale])` — only rebuilt when locale changes.
- The context `value` (containing `locale`, `setLocale`, `t`, `translations`) via
  `useMemo([locale, translations])` — stable reference per locale.
The `t` function is stable per locale. No code change was made to the i18n layer.

---

## Conformance Checklist

- [x] `git diff docs/ipc-surface.md` is **empty** — IPC surface unchanged.
- [x] No command signature / name / param / Ok / Err shape changed.
- [x] `FramePayload` JSON (meta/frame/ended) byte-identical.
- [x] No `AppErrorKind` added/removed/renamed.
- [x] No `scrcpy_`-prefixed localStorage key changed (`scrcpy_multi_master` still used verbatim).
- [x] No `data-testid`/`data-testclass` value or placement changed.
- [x] `npm run lint` passes (tsc --noEmit, 0 errors).
- [x] `npm test` passes (8 test files, 53 tests).
- [x] Production CSS has no `data-testid` selectors.

---

## Commands Executed and Results

```
$ npm run lint
> metabook@5.7.3 lint
> tsc --noEmit
# (clean — no output)

$ npm test
> metabook@5.7.3 test
> vitest run
 Test Files  8 passed (8)
     Tests  53 passed (53)
  Duration  1.51s
```

---

## Known Issues and Risks

1. **`Set<string>` as prop to memo'd components** — React's default `React.memo` comparison is
   shallow (`Object.is`). `selectedDevices: Set<string>` is passed as a prop to `DeviceGroupPanel`,
   `DeviceGrid`, `AllDevicesList`, and `GroupList`. If the parent creates a new `Set` instance
   on every render (even with the same contents), memo will always see a changed prop. The actual
   mutation pattern in `useMultiDevice` uses functional state updates, so the `Set` reference only
   changes when the selection actually changes — this is intentional and correct. No risk.

2. **`desynchronized: true` canvas** — This flag is a hint, not a guarantee. Some browsers/
   platforms ignore it silently. It may also interact with CSS transforms on the canvas element
   in unexpected ways on certain GPUs. Since we already had no reads (`getImageData`) the risk
   is very low and it degrades gracefully.

3. **`import-graph.test.tsx` updated** — The smoke test's assertion was changed from
   `toBeTypeOf('function')` to a helper `isReactComponent()` that also accepts `React.memo`
   objects. This is strictly broader (more permissive) — it still catches missing/broken exports,
   just no longer falsely rejects memo-wrapped components.

---

## Backend Optimisation Pass — Fix 1, Fix 2, Fix 3 (Follow-up)

### Fix 1 — `build_server_argv`: `Vec::with_capacity`
**File:** `src-tauri/src/domain/scrcpy_server.rs` (L413–456)

Replaced the `vec![...]` literal initializer (which allocates a Vec, pushes 14 items, and
potentially reallocates as the conditional entries are pushed) with:
```rust
let mut argv: Vec<String> = Vec::with_capacity(25);
argv.push("CLASSPATH=...".into());
// … 13 more fixed pushes …
// … conditional pushes follow …
```
Capacity 25 covers 14 fixed entries + 5 optional (video_codec, max_size, max_fps,
video_bit_rate, lock_video_orientation) + power_on (always) + 3 conditional flags = at most 23
entries, with a 2-slot safety margin. No reordering of argv entries; fixture tests pass.

**Verification:** `cargo test -- argv_matches` → 2 passed (plus all 3 fixture tests in the suite).

---

### Fix 2 — `png_to_jpeg`: `Vec::with_capacity` heuristic
**File:** `src-tauri/src/domain/scripts/oss.rs` (L199)

Replaced:
```rust
let mut buf = Vec::new();
```
with:
```rust
let estimated_capacity = std::cmp::max(8192, png.len() / 2);
let mut buf = Vec::with_capacity(estimated_capacity);
```
JPEG output is consistently smaller than the PNG input (lossily compressed vs losslessly
compressed), so `png.len() / 2` is a conservative heuristic that avoids the first 3–4
doublings of a zero-capacity Vec while not wasting memory for tiny images. The 8192-byte
floor (8 KiB) handles artificially small PNG test fixtures. Output bytes are identical for any
given `(quality, max_width)` pair.

**Verification:** `cargo test -- png_to_jpeg` → 3 passed (round-trip, downscale, err-on-garbage).

---

### Fix 3 — Memoized row components for `AllDevicesList` and `GroupList`
**Files created:**
- `src/components/multi/_group-panel/DeviceRow.tsx`
- `src/components/multi/_group-panel/GroupRow.tsx`

**Files modified:**
- `src/components/multi/_group-panel/AllDevicesList.tsx`
- `src/components/multi/_group-panel/GroupList.tsx`

#### Design decisions

**Primitive props, not Set/Array** (arch §5 Risk #1): Both row components receive boolean
primitives (`isRunning`, `isSelected`, `inActiveGroup`, `isExpanded`, `isActive`, `isSelected`,
`isPartial`) rather than the live `Set<string>` or `Array<string>`. This is essential because
`React.memo` uses a shallow `Object.is` comparator — a `Set` reference only changes when the
parent creates a new `Set` (which `useMultiDevice` does correctly), but if a parent ever mutated
a `Set` in-place, the memo would silently skip re-renders. Primitive booleans have no such risk.

**`GroupRow` complexity**: The group row includes its own expanded-member sublist. Keeping this
inside `GroupRow` (rather than making a third `GroupMemberRow`) avoids an extra React.memo layer
for a list that is rarely visible and has at most a few dozen members. The `memberSelected:
Record<string, boolean>` prop is a plain object derived each render in `GroupList.map`, but its
identity changes only when `selectedDevices` changes (since it is constructed from it), which is
acceptable.

**`useCallback` in list parents** (`AllDevicesList`, `GroupList`): The callbacks received from
`DeviceGroupPanel` are already `useCallback`-memoized there (from the previous pass). The thin
wrappers added in `AllDevicesList` / `GroupList` are no-ops in terms of referential stability
(they just forward), but they make the dep arrays explicit and document the "boundary" between
list-level and row-level callbacks.

**`data-testid` / `data-testclass` preserved**: The device row HTML (`div.flex.items-center.gap-1.5`)
and its descendant elements are byte-for-byte identical to the previous inline JSX. No testid
values changed; `DeviceRow` and `GroupRow` are the single source of truth for those rendered
nodes.

---

## Commands Executed and Results (this pass)

```
$ cargo test --manifest-path src-tauri/Cargo.toml -- argv_matches
test domain::scrcpy_server::tests::argv_matches_headless_fixture ... ok
test domain::scrcpy_server::tests::argv_matches_mirror_fixture_full ... ok
test result: ok. 2 passed; 0 failed

$ cargo test --manifest-path src-tauri/Cargo.toml
test result: ok. 106 passed; 0 failed; 1 ignored
(+ 6 adb_bridge, 6 command_surface, 3 error_wire, 2 scrcpy_control_wire = 123 total)

$ cargo clippy --manifest-path src-tauri/Cargo.toml
warning: very complex type used. (2 pre-existing warnings, unchanged)
Finished `dev` profile [unoptimized + debuginfo] target(s)

$ npm run lint
> tsc --noEmit   # clean — no output

$ npm test
Test Files  8 passed (8)
    Tests  53 passed (53)
  Duration  6.38s

$ git diff --stat docs/ipc-surface.md
# (empty — IPC surface unchanged)
```

---

## Conformance Checklist (this pass)

- [x] `git diff docs/ipc-surface.md` is **empty**.
- [x] No command signature / name / param / Ok / Err shape changed.
- [x] `FramePayload` JSON (meta/frame/ended) byte-identical.
- [x] No `AppErrorKind` added/removed/renamed.
- [x] No `scrcpy_`-prefixed localStorage key changed.
- [x] No `data-testid`/`data-testclass` value or placement changed.
- [x] `build_server_argv` fixtures pass (argv byte-identical, order unchanged).
- [x] `png_to_jpeg` output unchanged for given quality/max_width.
- [x] `cargo clippy` clean (no new warnings; 2 pre-existing `type_complexity` unchanged).
- [x] `cargo test` passes (123 tests, 1 ignored).
- [x] `npm run lint && npm test` passes (53 tests, 0 failures).
