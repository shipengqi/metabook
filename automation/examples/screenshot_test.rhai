// 截图功能测试脚本
//
// 覆盖两个截图 API：
//   1. screenshot_save(label)        —— 保存单张 PNG 到 scripts_dir/screenshots/
//   2. capture_burst(label, task)    —— 连拍 3 张 JPEG（间隔 100~250ms），
//                                       同时尝试上传 OSS（若 configs/oss.json 存在）
//
// 附带耗时打点，方便验证 §3.4（CRLF strip 优化后 Windows 上截图应更快）。
//
// 使用方式：在设备网格里选一台设备 → "运行脚本" → 选此文件。
// 截图会保存到 automation/screenshots/。

let dev = device_serial();
print(`[${dev}] === 截图测试开始 ===`);

// ── 1. 单张 PNG 截图，测量 3 次取平均 ──────────────────────────────────────
print(`[${dev}] 单张 PNG 截图 × 3`);
let png_total_secs = 0.0;

for i in 0..3 {
    let t0 = timestamp();
    let path = screenshot_save(`test_single_${i + 1}`);
    let elapsed_secs = elapsed(t0);
    png_total_secs += elapsed_secs;
    print(`[${dev}]   #${i + 1}: ${elapsed_secs * 1000.0} ms → ${path}`);
    sleep(0.2);
}

print(`[${dev}] PNG 单张平均: ${png_total_secs / 3.0 * 1000.0} ms`);

// ── 2. capture_burst 连拍 3 张 JPEG ────────────────────────────────────────
print(`[${dev}] capture_burst × 2 组`);
let burst_total_secs = 0.0;

for i in 0..2 {
    let t0 = timestamp();
    let paths = capture_burst(`burst_test_${i + 1}`, "screenshot_test");
    let elapsed_secs = elapsed(t0);
    burst_total_secs += elapsed_secs;
    print(`[${dev}]   组 ${i + 1}: ${elapsed_secs * 1000.0} ms, ${paths.len()} 张`);
    for p in paths {
        print(`[${dev}]     ${p}`);
    }
    sleep(0.5);
}

print(`[${dev}] capture_burst 单组平均: ${burst_total_secs / 2.0 * 1000.0} ms (含 3 次 screencap + JPEG 编码)`);

// ── 3. 汇总 ────────────────────────────────────────────────────────────────
print(`[${dev}] === 截图测试完成 ===`);
print(`[${dev}] 输出目录: ${scripts_dir()}/screenshots/`);
