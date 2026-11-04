fn main() {
    println!("cargo:rerun-if-env-changed=METABOOK_VALIDATE_URL");
    let url = std::env::var("METABOOK_VALIDATE_URL").unwrap_or_default();
    // Build-script directives must stay on one line. Malformed configuration
    // builds successfully but is rejected by the service at runtime.
    let url = if url.contains(['\r', '\n']) {
        "invalid"
    } else {
        &url
    };
    println!("cargo:rustc-env=METABOOK_VALIDATE_URL={url}");
    tauri_build::build()
}
