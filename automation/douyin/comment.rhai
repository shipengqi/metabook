// 抖音评论常驻脚本
// 与 automation/dy/comment.rhai 的区别：
//   - 本脚本长期运行：领一个任务 -> 执行完 -> 上报状态 -> 再领下一个；
//   - 领取的是 once_per_device + comment 任务（dy 下是 repeating）。
//
// 截图先向 livesrv 申请签名 URL（按 API Key 归属用户隔离 OSS 前缀），再直传 OSS。
// 循环策略（等待间隔、失败重试）放在脚本里，引擎只提供 http/sleep/停止令牌。
// 点 UI 的「停止」即可中断：sleep 和 http 都会检查取消令牌。
//
// 状态上报接口（都在 /api/live/task/claims/:id 下）：
//   - heartbeat：执行中按服务端下发的 heartbeat_interval_seconds 续租
//   - complete ：执行完成后上报，可附最后一张截图 URL
//   - fail     ：执行异常时上报原因
//
// 注意：这些接口只接受普通 API Key；管理员/root Key 会被拒绝。
// API Key 从客户端设置（系统钥匙串）读取脚本不保存第二份凭证；
// OSS 凭证仍由脚本自己的 configs/oss.json 提供。

// Livesrv SDK 是脚本模块（automation/lib/livesrv.rhai），不是引擎内置函数。
// 引擎只提供通用 import 解析；端点、payload 与重试策略仍由本脚本决定。
import "lib/livesrv" as livesrv;

fn comment_sleep(interval) {
    let secs = if interval <= 0 {
        2.0 + rand_float() * 3.0
    } else {
        let jitter = interval * (rand_float() * 0.4 - 0.2);
        max(interval + jitter, 0.5)
    };
    sleep(secs);
}

// 重试参数来自脚本自己的 configs/backend.json；引擎不代管配置。
// 缺字段或类型不对时用保守默认值，避免一个坏配置让脚本直接退出。
fn cfg_retry_delay(cfg) {
    let v = cfg["retry_delay"];
    if type_of(v) == "f64" {
        return max(v, 0.1);
    }
    if type_of(v) == "i64" {
        return max(v.to_float(), 0.1);
    }
    2.0
}

fn cfg_max_retries(cfg) {
    let v = cfg["max_retries"];
    if type_of(v) == "i64" {
        return max(v, 1);
    }
    if type_of(v) == "f64" {
        return max(v.to_int(), 1);
    }
    3
}

// 指数退避，封顶 60s：网络抖动时不再每 10s 打一条同样的日志。
fn claim_backoff(base, failures) {
    let delay = base;
    let i = 1;
    while i < failures && delay < 60.0 {
        delay = delay * 2.0;
        i += 1;
    }
    if delay > 60.0 {
        60.0
    } else {
        delay
    }
}

// http binding 把传输层错误统一标记为 `http transport(...)`；
// 非 200 的 HTTP 响应由 livesrv::expect 抛出，文案以 label 开头。
fn is_transport_error(err) {
    return `${err}`.starts_with("http transport(");
}

fn heartbeat(cfg, dev, claim_id) {
    // 心跳失败不能悄悄吞掉：重试一次，仍失败则由调用方继续尝试。
    for attempt in 0..2 {
        let resp = livesrv::heartbeat(cfg, claim_id, #{
            device_id: dev
        });
        if resp.status == 200 {
            return true;
        }
        print(`[${dev}] claim ${claim_id} 心跳失败(第 ${attempt + 1} 次): status ${resp.status}, body ${resp.body}`);
        if attempt == 0 {
            sleep(1.0);
        }
    }
    return false;
}

fn heartbeat_if_due(cfg, dev, claim_id, interval_ms, last_ms) {
    if now_ms() - last_ms < interval_ms {
        return last_ms;
    }
    if heartbeat(cfg, dev, claim_id) {
        return now_ms();
    }
    return last_ms;
}

fn report_complete(cfg, dev, claim_id, screenshot_url) {
    let resp = livesrv::complete(cfg, claim_id, #{
        device_id: dev,
        screenshot_url: screenshot_url
    });
    if resp.status != 200 {
        print(`[${dev}] claim ${claim_id} 完成上报失败: status ${resp.status}, body ${resp.body}`);
    }
}

fn report_fail(cfg, dev, claim_id, reason) {
    let resp = livesrv::fail(cfg, claim_id, #{
        device_id: dev,
        reason: reason
    });
    if resp.status != 200 {
        print(`[${dev}] claim ${claim_id} 失败上报失败: status ${resp.status}, body ${resp.body}`);
    }
}

// 每次调用都生成全新的幂等键。once_per_device 虽然有 dedup_key 做设备级去重，
// 但幂等键命中仍会返回旧快照，所以不能复用。
fn claim_comment_task(cfg, dev) {
    let nonce = rand_float() * 1000000000.0;
    let claim_body = #{
        device_id: dev,
        idempotency_key: `dy-once-${dev}-${nonce}`,
        claim_mode: "once_per_device",
        type: "comment"
    };
    let resp = livesrv::expect(livesrv::claim(cfg, claim_body), "claim comment task failed");
    return resp.body.data;
}

// 通过 livesrv 换签名 URL：路径由服务端按 API Key 归属用户隔离。
fn upload_shots(cfg, key_prefix, claim_id, i, dev) {
    let shots = capture_burst(`comment_${i}`);
    let last_url = "";
    for j in 0..shots.len() {
        let n = j + 1;
        let filename = `comment_${claim_id}_${i}_${n}.jpg`;
        try {
            let url = oss_upload_via_livesrv(cfg.url, key_prefix, filename, shots[j], "image/jpeg");
            last_url = url;
            print(`[${dev}] 截图 ${i}-${n}: ${url}`);
        } catch (err) {
            print(`[${dev}] 截图 ${i}-${n} 上传失败: ${err}`);
        }
    }
    return last_url;
}

fn execute_comments(data, cfg, dev, key_prefix) {
    if data.task_type != "comment" {
        throw `unexpected task_type: ${data.task_type}`;
    }
    if data.claim_mode != "once_per_device" {
        throw `unexpected claim_mode: ${data.claim_mode}`;
    }
    let comment = data.comment;
    if type_of(comment) == "()" {
        throw `claim response missing comment payload`;
    }
    let phrases = comment.phrases;
    let comment_interval = comment.comment_interval;
    let require_screenshot = comment.require_screenshot;
    let claim_id = data.claim_id;
    let screenshot_url = "";

    // 按真实经过时间续租，而不是按评论条数估算：单条评论变慢也不会过期。
    let heartbeat_interval = data.heartbeat_interval_seconds;
    if heartbeat_interval <= 0 {
        heartbeat_interval = 120;
    }
    let heartbeat_interval_ms = heartbeat_interval * 1000;
    let last_heartbeat = now_ms();

    print(`[${dev}] claim ${claim_id} (${data.task_name}): 开始发送 ${phrases.len()} 条评论，每 ${heartbeat_interval}s 续租一次`);

    let i = 1;
    for phrase in phrases {
        last_heartbeat = heartbeat_if_due(cfg, dev, claim_id, heartbeat_interval_ms, last_heartbeat);
        tap(coord("dy.comment_input"));
        sleep(1.0);
        clear_and_type(phrase);
        sleep(0.8);
        press("ENTER");
        print(`[${dev}] 评论 ${i}/${phrases.len()}: ${phrase}`);

        if require_screenshot {
            screenshot_url = upload_shots(cfg, key_prefix, claim_id, i, dev);
        }
        last_heartbeat = heartbeat_if_due(cfg, dev, claim_id, heartbeat_interval_ms, last_heartbeat);
        comment_sleep(comment_interval);
        i += 1;
    }

    print(`[${dev}] claim ${claim_id} 评论执行完毕`);
    return screenshot_url;
}

fn run_comment_task(data, cfg, dev, key_prefix) {
    let claim_id = data.claim_id;
    let screenshot_url = "";
    try {
        screenshot_url = execute_comments(data, cfg, dev, key_prefix);
    } catch (err) {
        report_fail(cfg, dev, claim_id, `${err}`);
        throw err;
    }
    report_complete(cfg, dev, claim_id, screenshot_url);
}

let cfg = load_json(`${scripts_dir()}/configs/backend.json`);
let dev = device_serial();
let retry_delay = cfg_retry_delay(cfg);
let max_retries = cfg_max_retries(cfg);
let cooldown = max(retry_delay * 10.0, 30.0);
let transport_failures = 0;

// 截图目录按领取到的任务动态分组：claim 响应带 task_id（词库 id / 词库名拼音
// 都没有下发），服务端已按 API Key 归属用户隔离 u/<user_id>/，这里再按任务
// 和手机序列号分层，避免把所有任务的截图堆在同一个写死的前缀下。
loop {
    try {
        let data = claim_comment_task(cfg, dev);
        // 只要领到响应（哪怕是空响应）就说明后端可达，重置网络失败计数。
        transport_failures = 0;
        if type_of(data) == "()" {
            // once_per_device：该设备已领完当前所有任务。等运营新建任务或重置后再试。
            print(`[${dev}] 暂无可领取任务，30s 后重试`);
            sleep(30.0);
        } else {
            let key_prefix = `comment/task_${data.task_id}/${oss_safe_key(dev)}`;
            run_comment_task(data, cfg, dev, key_prefix);
        }
    } catch (err) {
        let msg = `${err}`;
        if is_transport_error(msg) {
            // 连接失败/超时：服务端暂时不可达，退避重试；连续失败超过阈值
            // 后进入较长冷却，避免疯狂刷日志，但脚本仍可被 UI 停止。
            transport_failures += 1;
            if transport_failures >= max_retries {
                print(`[${dev}] 连续 ${transport_failures} 次网络失败，${cooldown}s 后重试: ${msg}`);
                sleep(cooldown);
                transport_failures = 0;
            } else {
                let delay = claim_backoff(retry_delay, transport_failures);
                print(`[${dev}] 网络失败(${transport_failures}/${max_retries})，${delay}s 后重试: ${msg}`);
                sleep(delay);
            }
        } else {
            // 业务/任务执行错误保持原行为：上报后 10s 再试。
            transport_failures = 0;
            print(`[${dev}] 本轮失败: ${msg}，10s 后重试`);
            sleep(10.0);
        }
    }
}
