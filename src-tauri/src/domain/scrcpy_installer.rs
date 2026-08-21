//! scrcpy release-metadata resolution.
//!
//! # Why this module exists
//!
//! Before PR-15, `commands/setup.rs` had two functions that both
//! reached for the "latest scrcpy release" from GitHub, with the
//! same two-step fallback pattern:
//!
//! 1. `download_scrcpy` (L226-267) hit
//!    `api.github.com/repos/Genymobile/scrcpy/releases/latest`, then
//!    on 403 (rate-limited) or empty asset match, followed the
//!    redirect from `github.com/.../releases/latest` and reconstructed
//!    the asset URL from the tag.
//! 2. `get_latest_scrcpy_version` (L417-461) hit the same API,
//!    fell back the same way, but only kept the tag.
//!
//! The API-then-redirect dance is fragile enough (rate limits,
//! redirect target format) that two independent implementations is
//! two independent places to update when GitHub changes anything.
//!
//! # This module ships
//!
//! - {@link platform_tags}: the pure "which archive do I want" mapping
//!   from Rust's `cfg!(target_os = ...)` / `cfg!(target_arch = ...)`.
//! - {@link compare_versions}: string-based semver comparison used by
//!   the "update available?" check. Pure, no I/O.
//! - {@link fetch_latest_tag}: the single GitHub probe that both
//!   callers consolidate onto. Returns just the tag (`v3.2` → `3.2`);
//!   callers reconstruct asset URLs themselves.
//!
//! # Scope
//!
//! PR-15 deliberately does NOT touch the unzip / untar / extract
//! logic in `download_scrcpy`. That's a substantial pile of code
//! but it's a single copy, not duplicated — no immediate deep-module
//! win.

/// Platform-specific naming for scrcpy release assets.
///
/// Fields mirror the three variables the pre-PR-15 code named at
/// the top of `download_scrcpy`: `os_tag`, `arch_tag`, `extension`.
/// Returned as a struct instead of a tuple so callers reading
/// `tags.arch_tag` are obvious about intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformTags {
    /// Coarse OS name used in log lines (`"windows"`, `"linux"`, `"macos"`).
    pub os_tag: &'static str,
    /// Fine-grained arch used in asset filenames
    /// (`"win64"`, `"linux-x86_64"`, `"macos-aarch64"` …).
    pub arch_tag: &'static str,
    /// Archive extension including the leading dot (`.zip`, `.tar.gz`).
    pub extension: &'static str,
}

/// Determine the {@link PlatformTags} for the current build target.
/// Returns `Err` on unsupported OS — the pre-PR-15 code returned
/// the same string.
pub fn platform_tags() -> Result<PlatformTags, String> {
    if cfg!(target_os = "windows") {
        let arch = if cfg!(target_arch = "x86_64") { "win64" } else { "win32" };
        Ok(PlatformTags { os_tag: arch, arch_tag: arch, extension: ".zip" })
    } else if cfg!(target_os = "linux") {
        Ok(PlatformTags { os_tag: "linux", arch_tag: "linux-x86_64", extension: ".tar.gz" })
    } else if cfg!(target_os = "macos") {
        let arch = if cfg!(target_arch = "aarch64") { "macos-aarch64" } else { "macos-x86_64" };
        Ok(PlatformTags { os_tag: "macos", arch_tag: arch, extension: ".tar.gz" })
    } else {
        Err("Unsupported OS for auto-download".to_string())
    }
}

/// Compare two `MAJOR.MINOR[.PATCH]` version strings and return
/// `true` when `remote` is strictly newer than `local`.
///
/// # Parsing rules
///
/// Each segment is truncated at the first non-digit character
/// (so `"3.2-beta"` becomes `3`, `2`), then parsed as `u32`.
/// Missing segments compare as `0`. This is the exact behaviour
/// the pre-PR-15 `compare_versions` had — we keep it identical
/// so `check_scrcpy_update` produces the same JSON payload.
pub fn compare_versions(local: &str, remote: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.split('.')
            .filter_map(|seg| {
                seg.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .ok()
            })
            .collect()
    };
    let local_parts = parse(local);
    let remote_parts = parse(remote);
    for i in 0..std::cmp::max(local_parts.len(), remote_parts.len()) {
        let l = local_parts.get(i).cloned().unwrap_or(0);
        let r = remote_parts.get(i).cloned().unwrap_or(0);
        if r > l {
            return true;
        } else if l > r {
            return false;
        }
    }
    false
}

/// GitHub URLs pinned in one place. Overridden by tests via the
/// caller-facing `fetch_latest_tag_from` variant.
pub const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/Genymobile/scrcpy/releases/latest";
pub const GITHUB_HTML_LATEST: &str = "https://github.com/Genymobile/scrcpy/releases/latest";

/// Ask GitHub for the latest scrcpy release tag.
///
/// # Fallback strategy
///
/// 1. Hit the JSON API (`api.github.com/.../releases/latest`).
///    On success, pull `tag_name` and strip a leading `v`.
/// 2. On 403 (rate-limited), network error, or missing/empty
///    `tag_name`, follow the redirect of
///    `github.com/.../releases/latest` — GitHub 302's it to
///    `.../releases/tag/vX.Y`. Extract the last URL segment.
///
/// Returns the naked version string (`"3.2"`), never with a
/// leading `v`. Errors are best-effort English messages —
/// callers may wrap into their own envelope.
pub async fn fetch_latest_tag() -> Result<String, String> {
    fetch_latest_tag_from(&reqwest::Client::builder()
        .user_agent("metabook-Updater")
        .build()
        .map_err(|e| e.to_string())?,
        GITHUB_API_LATEST,
        GITHUB_HTML_LATEST,
    )
    .await
}

/// Testable variant of {@link fetch_latest_tag}: caller supplies the
/// `reqwest::Client` (so tests can inject a `wiremock`-style server)
/// and the two URLs. Kept as a separate function so the "default"
/// entry point stays as a nullary async — the shape most call sites
/// want.
///
/// Not currently unit-tested against a fake HTTP server (that would
/// add a `wiremock` / `httpmock` dev-dep, out of scope for PR-15).
/// The pure-parsing branches are exercised via {@link extract_tag_from_redirect}
/// and {@link extract_tag_from_api_json} below.
pub async fn fetch_latest_tag_from(
    client: &reqwest::Client,
    api_url: &str,
    html_url: &str,
) -> Result<String, String> {
    let api_resp = client.get(api_url).send().await;

    let mut tag: String = String::new();
    let mut used_fallback = false;

    match api_resp {
        Ok(resp) => {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(t) = extract_tag_from_api_json(&json) {
                        tag = t;
                    }
                }
            } else if resp.status() == reqwest::StatusCode::FORBIDDEN {
                used_fallback = true;
            }
        }
        Err(_) => used_fallback = true,
    }

    if used_fallback || tag.is_empty() {
        let redirect_res = client
            .get(html_url)
            .send()
            .await
            .map_err(|e| format!("Fallback failed: {}", e))?;
        if let Some(t) = extract_tag_from_redirect(redirect_res.url().as_str()) {
            tag = t;
        }
    }

    if tag.is_empty() {
        Err("Could not determine latest version".to_string())
    } else {
        Ok(tag)
    }
}

/// Pull `tag_name` from a GitHub release JSON. Strips leading `v`.
/// Split out so it's testable without a live HTTP call.
pub fn extract_tag_from_api_json(json: &serde_json::Value) -> Option<String> {
    json.get("tag_name")
        .and_then(|t| t.as_str())
        .map(|t| t.trim_start_matches('v').to_string())
        .filter(|s| !s.is_empty())
}

/// Parse a redirect target like
/// `https://github.com/Genymobile/scrcpy/releases/tag/v3.2` into
/// `3.2`. Accepts either `v3.2` or `3.2` (matches the pre-PR-15
/// `get_latest_scrcpy_version` behaviour which allowed either).
pub fn extract_tag_from_redirect(final_url: &str) -> Option<String> {
    let tail = final_url.split('/').next_back()?;
    let ok = tail.starts_with('v') || tail.chars().next().is_some_and(|c| c.is_ascii_digit());
    if !ok {
        return None;
    }
    let stripped = tail.trim_start_matches('v').to_string();
    if stripped.is_empty() {
        None
    } else {
        Some(stripped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ── platform_tags ───────────────────────────────────────────────

    #[test]
    fn platform_tags_returns_supported_for_current_build() {
        // Whatever `cfg!` picked at test-compile time must be one
        // of the three supported OSes — CI runs Windows/macOS/Linux.
        let tags = platform_tags().unwrap();
        assert!(matches!(tags.os_tag, "win64" | "win32" | "linux" | "macos"));
        assert!(matches!(tags.extension, ".zip" | ".tar.gz"));
    }

    // ── compare_versions ────────────────────────────────────────────

    #[test]
    fn newer_remote_triggers_update() {
        assert!(compare_versions("3.1", "3.2"));
        assert!(compare_versions("3.1.0", "3.1.1"));
        assert!(compare_versions("2", "3"));
    }

    #[test]
    fn same_version_no_update() {
        assert!(!compare_versions("3.2", "3.2"));
        assert!(!compare_versions("3.2.0", "3.2.0"));
    }

    #[test]
    fn older_remote_no_update() {
        assert!(!compare_versions("3.2", "3.1"));
        assert!(!compare_versions("3.2.1", "3.2.0"));
    }

    #[test]
    fn missing_segments_treated_as_zero() {
        // "3.2" should be equivalent to "3.2.0" for comparison.
        assert!(!compare_versions("3.2", "3.2.0"));
        assert!(compare_versions("3.2", "3.2.1"));
    }

    #[test]
    fn strips_non_numeric_suffix() {
        // Pre-refactor behaviour: `"3.2-beta"` → `3`, `2` (the `-beta`
        // is truncated by `.take_while(is_ascii_digit)`).
        assert!(!compare_versions("3.2-beta", "3.2"));
        assert!(compare_versions("3.2-beta", "3.3-rc"));
    }

    // ── extract_tag_from_api_json ───────────────────────────────────

    #[test]
    fn extracts_tag_from_json_and_strips_v() {
        let j = json!({ "tag_name": "v3.2", "assets": [] });
        assert_eq!(extract_tag_from_api_json(&j).as_deref(), Some("3.2"));
    }

    #[test]
    fn accepts_tag_without_leading_v() {
        let j = json!({ "tag_name": "3.2" });
        assert_eq!(extract_tag_from_api_json(&j).as_deref(), Some("3.2"));
    }

    #[test]
    fn returns_none_when_tag_missing() {
        let j = json!({ "assets": [] });
        assert!(extract_tag_from_api_json(&j).is_none());
    }

    #[test]
    fn returns_none_for_empty_tag() {
        // A GitHub 200 with `tag_name: ""` should not be treated as
        // a valid tag — caller falls back to the redirect probe.
        let j = json!({ "tag_name": "" });
        assert!(extract_tag_from_api_json(&j).is_none());
    }

    // ── extract_tag_from_redirect ───────────────────────────────────

    #[test]
    fn parses_v_prefixed_tag_from_redirect_url() {
        let got =
            extract_tag_from_redirect("https://github.com/Genymobile/scrcpy/releases/tag/v3.2");
        assert_eq!(got.as_deref(), Some("3.2"));
    }

    #[test]
    fn parses_bare_numeric_tag_from_redirect_url() {
        let got = extract_tag_from_redirect("https://github.com/x/y/releases/tag/3.2");
        assert_eq!(got.as_deref(), Some("3.2"));
    }

    #[test]
    fn rejects_non_release_redirect() {
        // Some other GitHub page shouldn't parse as a tag.
        let got = extract_tag_from_redirect("https://github.com/Genymobile/scrcpy");
        assert!(got.is_none());
    }
}
