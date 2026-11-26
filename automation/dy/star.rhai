// 抖音点赞脚本（文件名沿用 star.rhai，后端 type 为 like）
// 通过 POST /api/live/task/claim 领取一个 repeating + like 任务，
// 在屏幕中间快速双击点赞，按服务端租约续心跳，并上报完成/失败。
//
// 注意：claim 接口只接受普通 API Key；管理员/root Key 会被拒绝。
// API Key 从客户端设置（系统钥匙串）读取；configs/backend.json 不再保存凭证。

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

// repeating 模式不绑定设备，每次运行都要用全新的幂等键，否则会重放上一次的快照。
let nonce = rand_float() * 1000000000.0;
let resp = http("POST", `${cfg.url}/live/task/claim`, #{
    device_id: dev,
    idempotency_key: `dy-like-${dev}-${nonce}`,
    claim_mode: "repeating",
    type: "like"
}, #{
    "Authorization": api_key(),
    "X-Client-Id": client_id()
});

if resp.status != 200 {
    throw `claim like task failed: status ${resp.status}, body ${resp.body}`;
}
let data = resp.body.data;
if type_of(data) == "()" {
    print(`[${dev}] 暂无可领取的点赞任务`);
    return;
}
if data.task_type != "like" {
    throw `unexpected task_type: ${data.task_type}`;
}
let like = data.like;
if type_of(like) == "()" {
    throw `claim response missing like payload`;
}

let count = like.like_count;
let size = screen_size();
let half_w = size[0] / 2;
let half_h = size[1] / 2;
let x = half_w;
let y = half_h;
let claim_id = data.claim_id;
let heartbeat_interval = data.heartbeat_interval_seconds;
if heartbeat_interval <= 0 {
    heartbeat_interval = 120;
}
let heartbeat_interval_ms = heartbeat_interval * 1000;
let last_heartbeat = now_ms();
print(`[${dev}] claim ${claim_id}: 开始点赞 ${count} 次，每 ${heartbeat_interval}s 续租一次`);

try {
    let i = 1;
    while i <= count {
        last_heartbeat = heartbeat_if_due(cfg, dev, claim_id, heartbeat_interval_ms, last_heartbeat);
        tap(x, y);
        sleep(0.12);
        tap(x, y);
        print(`[${dev}] 点赞 ${i}/${count}`);
        sleep(0.3 + rand_float() * 0.2);
        i += 1;
    }
    print(`[${dev}] 点赞任务执行完毕`);
    report_complete(cfg, dev, claim_id, "");
} catch (err) {
    report_fail(cfg, dev, claim_id, `${err}`);
    throw err;
}
