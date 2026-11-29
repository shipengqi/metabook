// Livesrv SDK — script-side wrapper for the livesrv Task endpoints.
//
// This file is a Rhai module under automation/lib/, NOT an engine built-in.
// The engine only provides generic `import` resolution plus the existing
// `http()`, `api_key()` and `client_id()` capabilities. Task endpoints,
// payloads, retry/heartbeat policy and error text stay with the caller.
//
// Every exported function is pure with respect to module state: `cfg` is
// the parsed backend.json map supplied by the caller (it holds `url`), and
// `body` is the full request body supplied by the caller. The SDK only
// joins the endpoint URL, adds the two auth headers and returns http()'s
// `#{ status, body }` unchanged. Reporting calls never throw.

fn auth_headers() {
    #{
        "Authorization": api_key(),
        "X-Client-Id": client_id()
    }
}

// Claim a Task. Body comes from the caller (device_id, idempotency_key,
// claim_mode, type, …). Use `expect` at the call site to enforce success.
fn claim(cfg, body) {
    return http("POST", `${cfg.url}/live/task/claim`, body, auth_headers());
}

// Renew a Task lease. Retry policy and timing belong to the caller.
fn heartbeat(cfg, claim_id, body) {
    return http("POST", `${cfg.url}/live/task/claims/${claim_id}/heartbeat`, body, auth_headers());
}

// Report completion. Failures are printed by the caller, never thrown here.
fn complete(cfg, claim_id, body) {
    return http("POST", `${cfg.url}/live/task/claims/${claim_id}/complete`, body, auth_headers());
}

// Report failure. Failures are printed by the caller, never thrown here.
fn fail(cfg, claim_id, body) {
    return http("POST", `${cfg.url}/live/task/claims/${claim_id}/fail`, body, auth_headers());
}

// Throw on a non-200 response using the caller's label, so the exact error
// text is preserved at the call site, e.g.
//   `claim comment task failed: status 403, body denied`
// Intended for claim only: heartbeat / complete / fail are Task reporting
// calls and must never interrupt the Script.
fn expect(resp, label) {
    if resp.status != 200 {
        throw `${label}: status ${resp.status}, body ${resp.body}`;
    }
    return resp;
}
