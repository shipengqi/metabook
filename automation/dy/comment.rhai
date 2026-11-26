// 抖音评论脚本
// 通过 POST /api/live/task/claim 领取一个 repeating + comment 任务，
// 逐条发送任务下发的评论，上传截图，并按服务端租约续心跳 + 上报完成/失败。
//
// 注意：claim 接口只接受普通 API Key；管理员/root Key 会被拒绝。
// API Key 从客户端设置（系统钥匙串）读取；configs/backend.json 不再保存凭证。
// 截图先向 livesrv 申请签名 URL（按用户隔离 OSS 前缀），再直传 OSS。

fn comment_sleep(interval) {
    let secs = if interval <= 0 {
        2.0 + rand_float() * 3.0
    } else {
        let jitter = interval * (rand_float() * 0.4 - 0.2);
        max(interval + jitter, 0.5)
    };
    sleep(secs);
}

fn heartbeat(cfg, dev, claim_id) {
    for attempt in 0..2 {
        let resp = http("POST", `${cfg.url}/live/task/claims/${claim_id}/heartbeat`, #{
            device_id: dev
        }, #{
            "Authorization": api_key(),
            "X-Client-Id": client_id()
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

// 按真实经过时间续租；失败时保留旧时间戳，下一轮继续尝试。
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
    let resp = http("POST", `${cfg.url}/live/task/claims/${claim_id}/complete`, #{
        device_id: dev,
        screenshot_url: screenshot_url
    }, #{
        "Authorization": api_key(),
        "X-Client-Id": client_id()
    });
    if resp.status != 200 {
        print(`[${dev}] claim ${claim_id} 完成上报失败: status ${resp.status}, body ${resp.body}`);
    }
}

fn report_fail(cfg, dev, claim_id, reason) {
    let resp = http("POST", `${cfg.url}/live/task/claims/${claim_id}/fail`, #{
        device_id: dev,
        reason: reason
    }, #{
        "Authorization": api_key(),
        "X-Client-Id": client_id()
    });
    if resp.status != 200 {
        print(`[${dev}] claim ${claim_id} 失败上报失败: status ${resp.status}, body ${resp.body}`);
    }
}

let cfg = load_json(`${scripts_dir()}/configs/backend.json`);
let dev = device_serial();
let key_prefix = `dy-qirui/${oss_safe_key(dev)}`;

// repeating 模式不绑定设备，每次运行都要用全新的幂等键，否则会重放上一次的快照。
let nonce = rand_float() * 1000000000.0;
let resp = http("POST", `${cfg.url}/live/task/claim`, #{
    device_id: dev,
    idempotency_key: `dy-comment-${dev}-${nonce}`,
    claim_mode: "repeating",
    type: "comment"
}, #{
    "Authorization": api_key(),
    "X-Client-Id": client_id()
});

if resp.status != 200 {
    throw `claim comment task failed: status ${resp.status}, body ${resp.body}`;
}
let data = resp.body.data;
if type_of(data) == "()" {
    print(`[${dev}] 暂无可领取的评论任务`);
    return;
}
if data.task_type != "comment" {
    throw `unexpected task_type: ${data.task_type}`;
}
let comment = data.comment;
if type_of(comment) == "()" {
    throw `claim response missing comment payload`;
}

let phrases = comment.phrases;
let interval = comment.comment_interval;
let require_screenshot = comment.require_screenshot;
let claim_id = data.claim_id;
let heartbeat_interval = data.heartbeat_interval_seconds;
if heartbeat_interval <= 0 {
    heartbeat_interval = 120;
}
let heartbeat_interval_ms = heartbeat_interval * 1000;
let last_heartbeat = now_ms();
let screenshot_url = "";
print(`[${dev}] claim ${claim_id}: 开始发送 ${phrases.len()} 条评论，每 ${heartbeat_interval}s 续租一次`);

try {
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
            let shots = capture_burst(`comment_${i}`);
            for j in 0..shots.len() {
                let n = j + 1;
                let filename = `comment_${claim_id}_${i}_${n}.jpg`;
                try {
                    // 服务端按 API Key 归属用户隔离目录，并签发本次 PUT URL。
                    let url = oss_upload_via_livesrv(cfg.url, key_prefix, filename, shots[j], "image/jpeg");
                    screenshot_url = url;
                    print(`[${dev}] 截图 ${i}-${n}: ${url}`);
                } catch (err) {
                    print(`[${dev}] 截图 ${i}-${n} 上传失败: ${err}`);
                }
            }
        }

        last_heartbeat = heartbeat_if_due(cfg, dev, claim_id, heartbeat_interval_ms, last_heartbeat);
        comment_sleep(interval);
        i += 1;
    }
    print(`[${dev}] 评论任务执行完毕`);
    report_complete(cfg, dev, claim_id, screenshot_url);
} catch (err) {
    report_fail(cfg, dev, claim_id, `${err}`);
    throw err;
}
