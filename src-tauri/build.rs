use std::ffi::OsString;
use std::path::{Path, PathBuf};

const KEY: &str = "METABOOK_VALIDATE_URL";

fn main() {
    println!("cargo:rerun-if-env-changed={KEY}");
    // Declare unconditionally so Cargo also notices the file being *created*
    // after an earlier build. CI has no .env; the path is simply absent there.
    println!("cargo:rerun-if-changed={}", dotenv_path().display());
    let url = resolve_url();
    // Build-script directives must stay on one line. Malformed configuration
    // builds successfully but is rejected by the service at runtime.
    let url = if url.contains(['\r', '\n']) {
        "invalid"
    } else {
        &url
    };
    println!("cargo:rustc-env={KEY}={url}");
    #[cfg(not(test))]
    tauri_build::build()
}

/// GitHub Actions exports the URL (vars.METABOOK_VALIDATE_URL). Local development
/// keeps it in the gitignored .env at the workspace root, so no manual export is
/// needed. An explicitly exported non-empty value always wins over the file.
fn resolve_url() -> String {
    let from_file = read_dotenv(&dotenv_path(), KEY);
    select_url(std::env::var_os(KEY), from_file)
}

fn dotenv_path() -> PathBuf {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    manifest.parent().unwrap_or(Path::new("..")).join(".env")
}

fn select_url(shell: Option<OsString>, from_file: Option<String>) -> String {
    let exported = shell
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.trim().is_empty());
    exported.or(from_file).unwrap_or_default()
}

fn read_dotenv(path: &Path, key: &str) -> Option<String> {
    parse_dotenv(&std::fs::read_to_string(path).ok()?, key)
}

/// Minimal dotenv reader: comments, `export `, blank lines, BOM, CRLF and
/// paired quotes. Inline comments are only stripped from unquoted values.
fn parse_dotenv(text: &str, key: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim() != key {
            continue;
        }
        let mut value = value.trim();
        if !value.starts_with('"') && !value.starts_with('\'') {
            if let Some((head, _)) = value.split_once(" #") {
                value = head.trim_end();
            }
        }
        let bytes = value.as_bytes();
        let paired = bytes.len() >= 2
            && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
                || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''));
        let value = if paired {
            &value[1..value.len() - 1]
        } else {
            value
        };
        return Some(value.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_quoted_and_exported_values() {
        assert_eq!(
            parse_dotenv("METABOOK_VALIDATE_URL=http://host:8080/v\n", KEY).as_deref(),
            Some("http://host:8080/v")
        );
        assert_eq!(
            parse_dotenv("METABOOK_VALIDATE_URL='https://host/v'\n", KEY).as_deref(),
            Some("https://host/v")
        );
        assert_eq!(
            parse_dotenv("export METABOOK_VALIDATE_URL = \"https://host/v\"\n", KEY).as_deref(),
            Some("https://host/v")
        );
    }

    #[test]
    fn tolerates_comments_bom_crlf_and_unrelated_keys() {
        let text = "\u{feff}# comment\r\nOTHER=value\r\n\r\nMETABOOK_VALIDATE_URL=https://host/v # inline\r\n";
        assert_eq!(parse_dotenv(text, KEY).as_deref(), Some("https://host/v"));
        assert_eq!(parse_dotenv("# only a comment\n", KEY), None);
        assert_eq!(parse_dotenv("OTHER=https://host/v\n", KEY), None);
        assert_eq!(
            parse_dotenv("METABOOK_VALIDATE_URL=\"https://host/v #keep\"\n", KEY).as_deref(),
            Some("https://host/v #keep")
        );
    }

    #[test]
    fn exported_url_wins_and_empty_export_falls_back_to_dotenv() {
        let file = Some("https://from-file/v".to_owned());
        assert_eq!(
            select_url(Some(OsString::from("https://from-ci/v")), file.clone()),
            "https://from-ci/v"
        );
        assert_eq!(
            select_url(Some(OsString::from("  ")), file.clone()),
            "https://from-file/v"
        );
        assert_eq!(select_url(None, file), "https://from-file/v");
        assert_eq!(select_url(None, None), "");
    }

    #[test]
    fn dotenv_path_points_at_workspace_root() {
        assert!(dotenv_path().ends_with(".env"));
    }
}
