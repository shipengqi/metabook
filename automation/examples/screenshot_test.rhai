// 截图 + OSS 上传功能测试脚本
//
// 覆盖新版 API：
//   1. screenshot_save(label)              —— 保存单张 PNG 到 scripts_dir/screenshots/
//   2. capture_burst(label)                —— 连拍 3 张 JPEG，只保存本地，不自动上传
//   3. oss_upload_file(cfg, key, path, ct) —— 由脚本显式上传，返回访问 URL
//   4. oss_safe_key(s)                     —— 把任意字符串转成 URL/签名安全的 key 段
//
// 凭证由脚本自己提供：这里用 load_json 读脚本目录下自己管理的
// configs/oss.json。引擎不读取任何配置文件，也不会自动上传。
//
// 准备：configs/oss.json 需包含 access_key_id / access_key_secret /
//       bucket_name / endpoint 四个字段。
// 运行：设备网格选一台设备 → "运行脚本" → 选此文件。

let dev = device_serial();
print(`[${dev}] === 截图与上传测试开始 ===`);

// ── 1. 凭证：脚本自己读，引擎不参与 ────────────────────────────────────────
let oss_cfg = load_json(`${scripts_dir()}/configs/oss.json`);
let prefix = `screenshot_test/${oss_safe_key(dev)}`;

// ── 2. 单张 PNG 截图（只存本地）────────────────────────────────────────────
print(`[${dev}] 单张 PNG 截图 × 3`);
for i in 0..3 {
    let path = screenshot_save(`test_single_${i + 1}`);
    print(`[${dev}]   #${i + 1}: ${path}`);
    sleep(0.2);
}

// ── 3. 连拍 + 显式上传 ─────────────────────────────────────────────────────
print(`[${dev}] capture_burst × 2 组（每组 3 张，逐张上传）`);
let uploaded = 0;

for i in 0..2 {
    // 只返回本地 JPEG 路径数组；文件会保留，不会被异步删除
    let paths = capture_burst(`burst_test_${i + 1}`);
    print(`[${dev}]   组 ${i + 1}: ${paths.len()} 张`);

    for j in 0..paths.len() {
        let key = `${prefix}/group_${i + 1}_${j + 1}.jpg`;
        try {
            let url = oss_upload_file(oss_cfg, key, paths[j], "image/jpeg");
            uploaded += 1;
            print(`[${dev}]     [ok] ${url}`);
        } catch (err) {
            // 单张失败不影响其余帧
            print(`[${dev}]     [fail] ${key}: ${err}`);
        }
    }
    sleep(0.5);
}

// ── 4. 汇总 ────────────────────────────────────────────────────────────────
print(`[${dev}] 上传完成 ${uploaded} 张；本地文件保留在 ${scripts_dir()}/screenshots/`);
print(`[${dev}] === 截图与上传测试完成 ===`);
