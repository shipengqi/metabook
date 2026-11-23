import type { ApiKeyManager } from '../hooks/useApiKeyValidation';
import type { ApiKeyStatus } from '../services/tauriClient';
export const emptyState: ApiKeyStatus = { configured: false, storage: 'none', validation: 'unconfigured', lastValidatedAt: null, revision: 0 };
export function validState(revision = 1): ApiKeyStatus { return { configured: true, storage: 'system', validation: 'valid', lastValidatedAt: new Date().toISOString(), revision }; }
export function emptyManager(): ApiKeyManager {
    return { state: emptyState, apiKeyValid: false, busy: false, error: null, candidateError: null, notice: null, retry: async () => true, save: async () => true, validateCandidate: async () => ({ ok: true }), remove: async () => true, clearFeedback: () => {} };
}
export function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (reason: unknown) => void;
    const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
    return { promise, resolve, reject };
}
