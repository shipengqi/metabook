// stop_repro.rhai —— 复现 "点了停止按钮但脚本不停" 的最小脚本。
//
// 三个阶段，每一段之间打醒目分隔线，方便在 UI 日志区里定位卡在哪儿。
// 使用方式：
//   1. 选一台在线设备 → 运行脚本 → 选此文件。
//   2. 观察日志推进到哪一阶段，在该阶段中间按下"停止"按钮。
//   3. 记录：日志停在哪一行、停止后 UI 状态是否切回、多久才真正停。
//
// 预期（假设 on_progress 是唯一的取消入口）：
//   Phase A (纯 sleep):        停止立即生效，出现 "AFTER-A" 前中止。
//   Phase B (tap 循环):        停止不生效或严重延迟，日志会继续打印 tap #N。
//   Phase C (screenshot 循环): 停止不生效或严重延迟，直到当前那张截图/连拍完成。
//
// 说明：脚本本身不依赖任何 configs/ui_coords.json，坐标写死在屏幕中央
// 附近（500,500 / 500,600），tap 到桌面或任意 App 都是安全无副作用的。

let dev = device_serial();
print(`[${dev}] ================ stop_repro START ================`);

// ── Phase A: 纯 sleep，30 秒。on_progress 应该在 100ms 粒度内命中取消。─────
print(`[${dev}] --- Phase A: sleep(30) —— 在这里按停止应立即生效 ---`);
sleep(30.0);
print(`[${dev}] AFTER-A (若看到这行，说明 Phase A 没被取消)`);

// ── Phase B: tap 循环，30 次，每次间隔 1s。每一次 tap 都会进入 Rust 侧
//    block_on，取消令牌在 tap 的 future 里不会被 select，只能等 tap
//    返回后 sleep 里的 on_progress / cancel 轮询才有机会命中。──────────────
print(`[${dev}] --- Phase B: 30 × tap+sleep(1) —— 在这里按停止观察延迟 ---`);
for i in 0..30 {
    print(`[${dev}]   tap #${i + 1} 开始`);
    tap(500, 500);
    print(`[${dev}]   tap #${i + 1} 结束，sleep(1)`);
    sleep(1.0);
}
print(`[${dev}] AFTER-B (若看到这行，说明 Phase B 没被取消)`);

// ── Phase C: 截图循环。screenshot_save 是一次 adb exec-out screencap 的
//    同步 block_on，动辄几百毫秒到 1~2 秒，最能放大"停止不响应"的观感。─────
print(`[${dev}] --- Phase C: 10 × screenshot_save —— 停止观感最差的路径 ---`);
for i in 0..10 {
    print(`[${dev}]   screencap #${i + 1} 开始`);
    let path = screenshot_save(`stop_repro_${i + 1}`);
    print(`[${dev}]   screencap #${i + 1} 完成 → ${path}`);
    sleep(0.5);
}
print(`[${dev}] AFTER-C (若看到这行，说明 Phase C 没被取消)`);

print(`[${dev}] ================ stop_repro END ================`);
