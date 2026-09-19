// hello.rhai — minimal e2e fixture. Prints "hello from <serial>"
// so a spec can assert the print reached ScriptPanel's log area.
// In e2e mode this line will NOT execute because
// `ensure_control_alive_with_app` fails first (fake-scrcpy has no
// `scrcpy-server` sibling file). What the spec DOES observe is the
// upstream "[<serial>] 连接设备失败" stderr line emitted at
// `src-tauri/src/domain/scripts/runner.rs:178`.
print("hello from " + device_serial());
