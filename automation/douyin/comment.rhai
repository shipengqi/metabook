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
    // 心跳失败不能悄悄吞掉：重试一次，仍失败则由调用方继续尝试。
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

// 每次调用都生成全新的幂等键。once_per_device 虽然有 dedup_key 做设备级去重，
// 但幂等键命中仍会返回旧快照，所以不能复用。
fn claim_comment_task(cfg, dev) {
    let nonce = rand_float() * 1000000000.0;
    let resp = http("POST", `${cfg.url}/live/task/claim`, #{
        device_id: dev,
        idempotency_key: `dy-once-${dev}-${nonce}`,
        claim_mode: "once_per_device",
        type: "comment"
    }, #{
        "Authorization": api_key(),
        "X-Client-Id": client_id()
    });

    if resp.status != 200 {
        throw `claim comment task failed: status ${resp.status}, body ${resp.body}`;
    }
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
let key_prefix = `dy-qirui/${oss_safe_key(dev)}`;

loop {
    try {
        let data = claim_comment_task(cfg, dev);
        if type_of(data) == "()" {
            // once_per_device：该设备已领完当前所有任务。等运营新建任务或重置后再试。
            print(`[${dev}] 暂无可领取任务，30s 后重试`);
            sleep(30.0);
        } else {
            run_comment_task(data, cfg, dev, key_prefix);
        }
    } catch (err) {
        print(`[${dev}] 本轮失败: ${err}，10s 后重试`);
        sleep(10.0);
    }
}
