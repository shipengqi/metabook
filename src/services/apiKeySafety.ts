/** Match Rust's ASCII trim and printable, whitespace-free 1–4096 byte contract. */
export function normalizeApiKey(value: string): string | null {
    const candidate = value.replace(/^[\x09-\x0d\x20]+|[\x09-\x0d\x20]+$/g, '');
    return /^[\x21-\x7e]{1,4096}$/.test(candidate) ? candidate : null;
}

export type ApiKeyError = 'format' | 'invalid' | 'network' | 'service' | 'config' | 'storage' | 'unknown';
const codes: Record<string, ApiKeyError> = {
    api_key_format_invalid: 'format', invalid_key: 'invalid',
    api_key_network_unavailable: 'network', api_key_validation_timeout: 'network',
    rate_limited: 'service', service_unavailable: 'service', unexpected_status: 'service',
    api_key_endpoint_not_configured: 'config', api_key_endpoint_invalid: 'config', api_key_window_forbidden: 'config',
    credential_store_unavailable: 'storage', credential_store_read_failed: 'storage',
    credential_store_write_failed: 'storage', credential_store_delete_failed: 'storage',
};
/** Unknown payloads are never stringified, displayed, or logged. */
export function safeApiKeyError(error: unknown): ApiKeyError {
    if (typeof error !== 'object' || error === null || !('message' in error)) return 'unknown';
    const code = error.message;
    return typeof code === 'string' && Object.prototype.hasOwnProperty.call(codes, code) ? codes[code] : 'unknown';
}
