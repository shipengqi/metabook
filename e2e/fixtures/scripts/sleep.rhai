// sleep.rhai — e2e fixture for stop-script.spec.ts.
//
// Prints a hello line so the running spec can wait on stdout as a
// "running" heartbeat, then sleeps 30 seconds. The Rhai `sleep(...)`
// binding polls its per-run cancel token every 100 ms — see
// `src-tauri/src/domain/scripts/bindings/device.rs`. `stopScript` from
// the frontend cancels the token, which unblocks the sleep with a
// "脚本已停止" error that emit_result surfaces as a stderr
// script-log line.
//
// The 30 s upper bound is longer than any e2e we run (individual specs
// budget ≤ 30 s waitforTimeout), so the sleep window is guaranteed to
// cover the "grab the Stop button" step. If a stop test ever takes
// longer, bump this — a normal test-suite tear-down still kills the
// script through cancel, not through sleep expiry.
print("[sleep] entering " + device_serial() + " for 30s");
sleep(30.0);
print("[sleep] exiting " + device_serial() + " (should not appear if stopped)");
