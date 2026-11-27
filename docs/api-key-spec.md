# API 规范：用户 API key

> **现行规范 / Normative** — 用户自供 API key 的 IPC 契约（DTO、错误映射、远端校验、并发语义）。
> 命令目录见 [IPC surface](ipc-surface.md)，决策背景见 [ADR-011](adr/ADR-011-user-api-key.md)。
> 修改本文件时必须与 `docs/ipc-surface.md` 在同一提交中同步。

## 1. 本地传输

本地 API 为 Tauri invoke，不新增 HTTP 服务或 REST 路由。ipc://command 仅为文档路径标识；方法均为 IPC command，实际 invoke('command', args)，统一经 TauriClient。Rust 返回 AppResult<T>：resolve 为下述 JSON，reject 为既有 {kind,message}。

validate_api_key 从 {apiKey,url} 改为 {}，读取系统凭据及可信编译配置；ApiKeyOk 的 valid/status/message 三字段保持原形。另增 validate_api_key_candidate(apiKey) 仅校验候选、不落库、不触发服务端 Key 绑定；真正绑定只发生在 set_api_key 保存时。所有密钥 command 同步 docs/ipc-surface.md、lib.rs 注册、commands 导出、real/fake TS 客户端/测试，不修改其他 API。所有密钥 command 检查调用 WebviewWindow 标签为 main，其他窗口 reject {kind:'invalidConfig',message:'api_key_window_forbidden'}。

## 2. DTO

~~~ts
type ApiKeyValidationState =
  | 'unconfigured' | 'unchecked' | 'valid' | 'invalid'
  | 'network_error' | 'service_error' | 'config_error';
interface ApiKeyStatus {
  configured: boolean;
  storage: 'none' | 'system';
  validation: ApiKeyValidationState;
  lastValidatedAt: string | null; // UTC RFC3339，最后完成的远端尝试
  revision: number;              // 非负安全整数，进程内保存/删除成功递增
}
interface ApiKeyValidationResult {
  valid: boolean;
  status: number;                // 远端 HTTP 状态；没有响应时 0
  message: string;               // 固定安全代码，绝不是响应正文
}
interface SetApiKeyResult {
  saved: boolean;
  validation: ApiKeyValidationResult;
  state: ApiKeyStatus;           // 已提交状态；候选失败为原状态
}
~~~

Rust 新 DTO 使用 serde camelCase。不返回 key、片段、长度、指纹或凭据库路径。configured=false 时 storage=none、validation=unconfigured、lastValidatedAt=null；configured=true 时 storage=system。重启已有 key 为 unchecked、时间为空、revision=0。有效结果最长 24 小时，过期 status 呈 unchecked；失败读取用 rejection 表示，不伪装未配置。revision 仅进程内排序，不是持久版本。

## 3. ipc://get_api_key_status

方法 IPC；TS getApiKeyStatus(): Promise<ApiKeyStatus>；请求 {}，无参数。

首次初始化读系统凭据库；NoEntry 为未配置，其他异常拒绝。后续查询内存元数据及过期，不发送 HTTP。启动先调用，再对已有 key 调用 validate。读取失败允许下一次调用重新初始化。

示例：{"configured":false,"storage":"none","validation":"unconfigured","lastValidatedAt":null,"revision":0}。

错误：io / credential_store_unavailable 或 credential_store_read_failed；窗口错误见 §1。

## 4. ipc://set_api_key

方法 IPC；TS setApiKey(apiKey: string): Promise<SetApiKeyResult>；请求 {"apiKey":"<用户输入>"}；Rust api_key: String，经 Tauri camelCase 映射。

去首尾 ASCII 空白后为 1–4096 字节，只允许可打印 ASCII 0x21–0x7E；禁止内部空白/换行/控制字符/非 ASCII，不限定业务前缀。格式不符 reject invalidConfig / api_key_format_invalid；零网络和存储变更。前端做同样的空值/长度提示，Rust 最终校验。

获取操作锁 → 保存校验（请求带 `X-Bind-Client: 1`，服务端在此时绑定/换绑 Key，并停用该客户端原来的 Key）→ 2xx 才写系统凭据库 → 写成功发布 valid 并递增 revision。候选失败不写、不删除、不改变旧 key/状态；先校验后替换，不先删除。

成功示例：
~~~json
{
  "saved": true,
  "validation": {"valid":true,"status":204,"message":"valid"},
  "state": {"configured":true,"storage":"system","validation":"valid","lastValidatedAt":"2026-11-03T04:00:00Z","revision":1}
}
~~~

首次配置候选无效示例：
~~~json
{
  "saved": false,
  "validation": {"valid":false,"status":401,"message":"invalid_key"},
  "state": {"configured":false,"storage":"none","validation":"unconfigured","lastValidatedAt":null,"revision":0}
}
~~~

429/5xx/其他非 2xx 同样 resolve saved=false，validation 为服务异常代码，state 保留原值。网络、超时、配置、存储异常 reject（§8）；远端成功但存储失败不能 saved=true。替换已有 key 的失败不取消旧 key 的 valid 状态；UI 将候选错误单独呈现。输入不回传；前端在校验失败或保存完成时清空输入。

## 5. ipc://validate_api_key_candidate

方法 IPC；TS validateApiKeyCandidate(apiKey: string): Promise<ApiKeyValidationResult>；请求 {"apiKey":"<用户输入>"}；Rust api_key: String。

去首尾 ASCII 空白、1–4096 字节可打印无空白 ASCII 的规则与 set_api_key 相同；格式不符 reject invalidConfig / api_key_format_invalid，零请求。操作锁内只调用固定 URL 的 GET 校验（带 `X-Client-Id` 做冲突检查，但**不带** `X-Bind-Client`），不读凭据库、不写凭据库、不改内存状态、不递增 revision，也不能让用户操作门禁通过。服务端对候选校验不得写入 client_id。返回 §8 的 2xx/非 2xx 安全代码；网络、超时、配置异常按 §8 映射为 reject。UI 在 valid=true 后才允许点击保存；保存时 set_api_key 会再次校验（带绑定标记）再写库。

## 6. ipc://validate_api_key

方法 IPC；TS validateApiKey(): Promise<ApiKeyValidationResult>；请求 {}；不接收 api_key/url。旧前端参数用法全部移除。

每次从凭据库读当前 key，使用固定 URL GET。启动、24 小时周期、手动重试、聚焦节流重验共用此 API；不并发发起。返回后 getApiKeyStatus 取得完整状态；hook 按操作序号防止过期结果覆写修改/删除。

未配置：resolve {"valid":false,"status":0,"message":"not_configured"}，零请求。2xx/401/403/服务异常返回 §8 格式并更新当前状态/时间；revision 不变。当前 key 的网络/配置异常更新对应失败状态后 reject；存储读取异常取消当前校验可信度并 reject，UI 禁用旧 valid。收到 HTTP 响应或网络失败完成时更新 lastValidatedAt；配置/存储错误未发请求，不刷新时间。系统凭据库中 key 外部改变/删除时更新缓存元数据，并且校验旧值不能给新值有效状态。

## 7. ipc://delete_api_key

方法 IPC；TS deleteApiKey(): Promise<ApiKeyStatus>；请求 {}。

前端一次删除确认。获取操作锁 → 删除凭据项；成功/NoEntry 清空内存状态并递增 revision，返回 unconfigured。重复删除幂等成功（revision 仍递增），无 HTTP。失败 reject io / credential_store_delete_failed，保留原状态。已运行脚本/镜像不终止，既有 key 依赖 UI 的新操作立即禁用。

## 8. 外部 HTTP 校验与状态码

路径为 METABOOK_VALIDATE_URL 的完整路径；/api/apikeys/validate 仅示例，具体路径以部署方为准。方法 GET；无 query/body；X-API-Key: <当前或候选用户 key>；X-Client-Id: <本机客户端 ID，系统凭据库持久化>（冲突检查用）；仅 set_api_key 的保存校验额外带 X-Bind-Client: 1。服务端接受 X-API-Key 或 Authorization（Bearer / ApiKey / 裸值）。key 不进入 URL、环境变量或日志。允许 http 或 https 绝对地址（HTTPS 走系统 TLS 验证；HTTP 明文传输 key，仅限可信网络，由部署方承担传输安全）；仍需 host、禁止 userinfo/query/fragment/控制字符，无重定向，连接 5 秒/总请求 10 秒，无内部重试，不读取正文。地址由 build.rs 从 shell 环境变量或项目根 .env 在编译期注入，shell 值优先。

| 响应/故障 | ApiKeyOk 或 AppError | validate 当前状态 |
|---|---|---|
| 200–299 | valid=true，status=原值，message=valid | valid |
| 401/403 | valid=false，status=原值，message=invalid_key（403 可能是「已绑定其他客户端」，服务端日志会记录具体 Key/客户端；客户端不读正文） | invalid |
| 429 | valid=false，status=429，message=rate_limited | service_error |
| 500–599 | valid=false，status=原值，message=service_unavailable | service_error |
| 300–399/其他非 2xx | valid=false，status=原值，message=unexpected_status | service_error |
| DNS/连接/TLS 失败 | reject network / api_key_network_unavailable | network_error |
| 超时 | reject timeout / api_key_validation_timeout | network_error |
| URL 缺失 | reject invalidConfig / api_key_endpoint_not_configured | config_error |
| URL 格式/协议等约束不符 | reject invalidConfig / api_key_endpoint_invalid | config_error |

set 的错误映射相同，但只影响候选结果，不能更改原状态。不根据未知 JSON body 的 valid/message 判定成功；保持既有 2xx 语义。若真实服务另有语义，先协调更新规范。

部署方需提供真实地址并确认上述约定；仓库不包含远端服务实现。本地模拟服务可以完成客户端功能验证，不能替代真实联调。

## 8. 错误与并发契约

仅使用既有 AppError kinds：invalidConfig（输入/地址/窗口）、io（存储）、network、timeout。reject 示例：{"kind":"io","message":"credential_store_write_failed"}。keyring 锁定/无后端/访问拒绝使用 credential_store_unavailable，其他操作错误分别 credential_store_read_failed / credential_store_write_failed / credential_store_delete_failed。message 固定安全代码，禁止原始 keyring/reqwest 字符串。frontend 根据 kind/code 本地化，未知错误只显示通用安全失败，不能直接呈现或记录未知字符串。

没有第三个错误字段、没有本地 HTTP status code；payload.status 仅表示远端 HTTP 状态。后台 mutation/validate 串行，状态快照短锁，不持有同步 Mutex 跨 await。command 返回时提交已完成；旧校验不能覆写新凭据。系统凭据库可能弹出系统授权提示，UI 保持处理中并说明等待系统授权；不能用 Promise 本地超时报告失败而后端稍后仍成功保存。

debug E2E：仅 cfg(debug_assertions) 且 METABOOK_E2E 存在时可读取 METABOOK_E2E_VALIDATE_URL（http://127.0.0.1 或 http://[::1]，无 userinfo/query/fragment）与 METABOOK_E2E_CREDENTIAL_NAMESPACE（隔离测试 service）。release 不编译覆盖解析分支，不新增测试 command、不绕过校验、不注入 key。真实凭据库只操作隔离测试项，finally 清理。
