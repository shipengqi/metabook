// comment_stop_repro.rhai
//
// dy/comment.rhai 的"能停吗"复现脚本：保留原脚本的调用序列（tap → sleep
// → clear_and_type → sleep → press → capture_burst → 长 sleep），但：
//   1. 不读远端任务，phrases 用本地字面量代替 → 不依赖 backend.json / API。
//   2. 坐标写死屏幕中央 → 不依赖 configs/ui_coords.json，不 resolve 型号。
//   3. clear_and_type 的字符串是无副作用的 ASCII —— 不会真发出评论。
//   4. capture_burst 保留 —— 它就是可疑对象之一，我们就是要测它。
//
// 使用方式：选一台在线设备 → 运行脚本 → 观察日志推进到哪一步，在该步
// 中间按下"停止"。记录：
//   - 日志最后一行；
//   - 按下停止到 UI 状态切回未运行之间的等待时间；
//   - 是否出现 "循环 N 完成" —— 出现即该轮没被取消。
//
// 预期（若 emit_result 的 ErrorTerminated 过滤已生效）：
//   任何一步按停止，最多再走完当前 block_on（tap/clear/press ≈几十~几百 ms,
//   capture_burst ≈1~2 s），然后静默中止，UI 切回未运行，无红色 stderr。

fn comment_sleep(interval) {
    let secs = if interval <= 0 {
        2.0 + rand_float() * 3.0
    } else {
        let jitter = interval * (rand_float() * 0.4 - 0.2);
        max(interval + jitter, 0.5)
    };
    sleep(secs);
}

let dev = device_serial();
print(`[${dev}] ================ comment_stop_repro START ================`);

// 本地 mock phrases —— 数量、长度模仿真实评论。
let phrases = [
    "test 1 - stop repro",
    "test 2 - stop repro",
    "test 3 - stop repro",
    "test 4 - stop repro",
    "test 5 - stop repro",
    "test 6 - stop repro",
    "test 7 - stop repro",
    "test 8 - stop repro",
];
let comment_interval = 3; // 秒；和 comment_sleep 的 jitter 一样

print(`[${dev}] 开始模拟发送 ${phrases.len()} 条评论`);

let i = 1;
for phrase in phrases {
    print(`[${dev}] --- 循环 ${i}/${phrases.len()} 开始 ---`);

    // 1) 点击评论输入框（原脚本用 coord("dy.comment_input")，这里写死屏幕中下）
    print(`[${dev}]   [${i}] tap 输入框 开始`);
    tap(500, 1900);
    print(`[${dev}]   [${i}] tap 输入框 结束`);
    sleep(1.0);

    // 2) 清空并输入评论
    print(`[${dev}]   [${i}] clear_and_type 开始 (${phrase})`);
    clear_and_type(phrase);
    print(`[${dev}]   [${i}] clear_and_type 结束`);
    sleep(0.8);

    // 3) 按回车"发送" —— 因为输入框在屏幕中下、没聚焦，多半只是回车事件
    //    不会真的发帖；即便发了，内容也是 "test N - stop repro"，无害。
    print(`[${dev}]   [${i}] press ENTER 开始`);
    press("ENTER");
    print(`[${dev}]   [${i}] press ENTER 结束`);

    print(`[${dev}] 评论 ${i}/${phrases.len()}: ${phrase}`);

    // 4) 连拍 —— 三张 JPEG，含 OSS 上传（若 configs/oss.json 存在）
    print(`[${dev}]   [${i}] capture_burst 开始`);
    capture_burst(`comment_stop_repro_${i}`, "stop-repro");
    print(`[${dev}]   [${i}] capture_burst 结束`);

    // 5) 评论间隔 sleep —— 原脚本里的 "取消检查点"
    print(`[${dev}]   [${i}] comment_sleep(${comment_interval}) 开始`);
    comment_sleep(comment_interval);
    print(`[${dev}]   [${i}] comment_sleep 结束`);

    print(`[${dev}] --- 循环 ${i} 完成 ---`);
    i += 1;
}

print(`[${dev}] ================ comment_stop_repro END ================`);
