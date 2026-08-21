# ADR-006 — Rhai bindings use a helper function, not a `bind_control_op!` macro

Status: Accepted
Date: 2026-08

## Context

`commands/script.rs` registers ~16 Rhai bindings that all perform
the same six-line preamble before their real work:

```rust
engine.register_fn("tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
    let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
    Handle::current().block_on(async move {
        ensure_control_alive_with_app(&app, &device).await?;
        let state = app.state::<ControlState>();
        send_hid_tap(&state, &device, x as i32, y as i32).await
    }).map_err(|e| e.into())
});
```

The plan (PR-16 in
`.claude/plans/mattpocock-skills-improve-codebase-arch-lexical-blossom.md`)
originally suggested a `bind_control_op!` macro:

```rust
bind_control_op!(engine, "tap", |x: f64, y: f64| ControlOp::Tap(x, y));
```

Which would expand to the six-line preamble at every registration
site.

## Decision

Use a plain generic function instead:

```rust
pub(crate) fn run_control_op<F, Fut, T>(f: F) -> Result<T, Box<rhai::EvalAltResult>>
where
    F: FnOnce(tauri::AppHandle, String) -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
    tokio::runtime::Handle::current()
        .block_on(async move {
            crate::commands::mirror::ensure_control_alive_with_app(&app, &device).await?;
            f(app, device).await
        })
        .map_err(|e| e.into())
}
```

Every binding then reads:

```rust
engine.register_fn("tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
    run_control_op(move |app, device| async move {
        let state = app.state::<ControlState>();
        send_hid_tap(&state, &device, x as i32, y as i32).await
    })
});
```

The reasoning:

1. **Rhai bindings have variable signatures.** `|x: i64, y: i64|`,
   `|arr: rhai::Array|`, `|key: &str|`, `|from: &str, to: &str, ms: i64|`,
   etc. A macro would need to reproduce that variance in its own
   syntax; a function lets rustc's normal type inference handle it.
2. **Rustc error messages are readable.** A closure-type mismatch
   inside `run_control_op` reports as a normal type error at the
   caller. A macro expansion error can point deep into the
   expansion body.
3. **Three bindings need `scripts_dir`** (`tap(key)`,
   `swipe(from_key, to_key)`, `swipe(from_key, to_key, ms)`) —
   they resolve coordinates before the async block. Those keep the
   explicit `with_run_ctx(|ctx| (app, device, sd))` preamble;
   the differences are legible at the call site.

## Consequences

**Positive**:
- 11 of the 14 Rhai control-op bindings collapse to a `run_control_op(...)`
  call plus their unique async body — the preamble is one line
  instead of six.
- Rustc infers the closure's return type as `Result<T, String>`
  automatically; no explicit type annotation at each binding.
- The three coord-key bindings keep visible preambles, which
  correctly signals "this binding needs the scripts_dir" without
  paying macro complexity.

**Negative**:
- Callers still need to write out `move |app, device| async move { ... }`
  every time — Rust doesn't have implicit closures. A macro could
  hide this at the cost of expansion-error legibility.
- The three explicit preambles look inconsistent with the 11
  helper-using ones. Future contributors might "fix" the
  inconsistency by trying to fold coord-key bindings through the
  helper, which would need a separate variant (`run_control_op_with_scripts_dir`).
  Keep an eye on that.

**Neutral**:
- If the number of coord-key bindings grows to 4-5, add a second
  helper `run_control_op_with_scripts_dir(f)` returning `(app,
  device, sd)`. Two helpers is still fewer than one large macro.
