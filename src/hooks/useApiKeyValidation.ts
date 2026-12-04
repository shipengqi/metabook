import { useState, useEffect, useCallback, useRef } from 'react';
import { useTauriClient } from '../services/TauriClientContext';
import { useI18n } from '../i18n';
import type { ApiKeyStatus } from '../services/tauriClient';
import { safeApiKeyError, type ApiKeyError } from '../services/apiKeySafety';
import { isE2E } from '../services/e2e';

const DAY = 86_400_000;
const FOCUS_THROTTLE = 30 * 60_000;
export type CandidateCheck = { ok: true } | { ok: false; error: ApiKeyError };
export function isApiKeyValid(state: ApiKeyStatus | null, now = Date.now()): boolean {
    const time = Date.parse(state?.lastValidatedAt ?? '');
    return state?.configured === true && state.validation === 'valid' && Number.isFinite(time) && now - time < DAY && time <= now;
}

function isExpiryDue(state: ApiKeyStatus | null): boolean {
    const time = Date.parse(state?.lastValidatedAt ?? '');
    return state?.configured === true && (state.validation === 'valid' || state.validation === 'unchecked') && Number.isFinite(time) && Date.now() - time >= DAY;
}

/** One owner for metadata and IPC operations. Candidates exist only as action arguments. */
export function useApiKeyValidation(onLog?: (msg: string) => void) {
    const tauri = useTauriClient();
    const { t } = useI18n();
    const latest = useRef({ t, onLog });
    latest.current = { t, onLog };
    const [state, setReactState] = useState<ApiKeyStatus | null>(null);
    // Timers and operation completions inspect the latest committed metadata,
    // including updates React has not rendered yet.
    const stateRef = useRef<ApiKeyStatus | null>(null);
    const setState = useCallback((next: ApiKeyStatus | null | ((prev: ApiKeyStatus | null) => ApiKeyStatus | null)) => {
        stateRef.current = typeof next === 'function' ? next(stateRef.current) : next;
        setReactState(stateRef.current);
    }, []);
    const [busy, setBusy] = useState(true);
    const [error, setError] = useState<ApiKeyError | null>(null);
    const [candidateError, setCandidateError] = useState<ApiKeyError | null>(null);
    const [notice, setNotice] = useState<'saved' | 'deleted' | null>(null);
    const active = useRef(false);
    const inFlight = useRef(false);
    const sequence = useRef(0);
    const lastFocusActivity = useRef(0);
    const lastCurrentAttempt = useRef(0);
    const pendingExpiry = useRef(false);
    const automaticRetry = useRef<() => void>(() => {});
    const revalidateExpired = useCallback(() => {
        if (!active.current || !isExpiryDue(stateRef.current)) return;
        if (stateRef.current?.validation === 'valid') setState({ ...stateRef.current, validation: 'unchecked' });
        // Coalesce expiry/periodic notifications; never queue an action or a candidate.
        if (inFlight.current) { pendingExpiry.current = true; return; }
        pendingExpiry.current = false;
        automaticRetry.current();
    }, [setState]);

    const log = useCallback((key: string, status?: number) => {
        const http = Number.isInteger(status) && status! >= 100 && status! <= 599 ? ' (HTTP ' + status + ')' : '';
        latest.current.onLog?.(latest.current.t('apiKey.log.' + key) + http);
    }, []);
    const perform = useCallback(async (kind: 'retry' | 'save' | 'delete', candidate?: string, preserveFeedback = false) => {
        // Reject repeated actions rather than queueing plaintext candidates.
        if (!active.current || inFlight.current) return false;
        inFlight.current = true;
        const id = ++sequence.current;
        const current = () => active.current && id === sequence.current;
        setBusy(true);
        if (!preserveFeedback) { setCandidateError(null); setNotice(null); }
        if (kind === 'retry') setError(null);
        lastFocusActivity.current = Date.now();
        if (kind === 'retry') lastCurrentAttempt.current = Date.now();
        try {
            if (kind === 'save') {
                const submission = tauri.setApiKey(candidate ?? '');
                candidate = undefined;
                const result = await submission;
                if (!current()) return false;
                setState(result.state);
                if (result.saved) { setError(null); setNotice('saved'); log('saved', result.validation.status); }
                else { setCandidateError(safeApiKeyError(result.validation)); log('candidateFailed', result.validation.status); }
                return result.saved;
            }
            if (kind === 'delete') {
                const next = await tauri.deleteApiKey();
                if (!current()) return false;
                setState(next); setError(null); setNotice('deleted'); log('deleted');
                return true;
            }
            const initial = await tauri.getApiKeyStatus();
            if (!current()) return false;
            setState(initial);
            if (initial.configured) {
                log('checking');
                const result = await tauri.validateApiKey();
                const next = await tauri.getApiKeyStatus();
                if (!current()) return false;
                setState(next);
                log(result.valid ? 'valid' : 'failed', result.status);
            }
            return true;
        } catch (failure: unknown) {
            if (!current()) return false;
            const safe = safeApiKeyError(failure);
            if (kind === 'save') setCandidateError(safe);
            else {
                setError(safe);
                if (kind === 'retry') {
                    // Current validation failure revokes trust; candidate/delete failures preserve it.
                    setState(prev => prev ? { ...prev, validation: safe === 'config' ? 'config_error' : safe === 'network' ? 'network_error' : 'unchecked' } : null);
                    try {
                        const next = await tauri.getApiKeyStatus();
                        if (current()) setState(next);
                    } catch { /* Safe error remains visible; never inspect raw payload. */ }
                }
            }
            if (current()) log(kind === 'save' ? 'candidateFailed' : 'failed');
            return false;
        } finally {
            candidate = undefined;
            if (current()) {
                inFlight.current = false;
                setBusy(false);
                const expiryRequested = pendingExpiry.current;
                pendingExpiry.current = false;
                // A current-key attempt already fulfills overlapping notifications,
                // even on failure. Mutations must leave the old key's deadline intact.
                if (kind !== 'retry' && (expiryRequested || isExpiryDue(stateRef.current))) revalidateExpired();
            }
        }
    }, [tauri, log, setState, revalidateExpired]);
    const retry = useCallback(() => perform('retry'), [perform]);
    automaticRetry.current = () => { void perform('retry', undefined, true); };
    const save = useCallback((candidate: string) => perform('save', candidate), [perform]);
    const validateCandidate = useCallback(async (candidate: string): Promise<CandidateCheck> => {
        if (!active.current || inFlight.current) return { ok: false, error: 'unknown' };
        inFlight.current = true;
        const id = ++sequence.current;
        const current = () => active.current && id === sequence.current;
        setBusy(true);
        lastFocusActivity.current = Date.now();
        let value = candidate;
        try {
            const result = await tauri.validateApiKeyCandidate(value);
            value = '';
            if (!current()) return { ok: false, error: 'unknown' };
            log(result.valid ? 'candidateValid' : 'candidateFailed', result.status);
            if (result.valid) return { ok: true };
            return { ok: false, error: safeApiKeyError({ message: result.message }) };
        } catch (failure: unknown) {
            if (!current()) return { ok: false, error: 'unknown' };
            const safe = safeApiKeyError(failure);
            log('candidateFailed');
            return { ok: false, error: safe };
        } finally {
            value = '';
            if (current()) {
                inFlight.current = false;
                setBusy(false);
                const expiryRequested = pendingExpiry.current;
                pendingExpiry.current = false;
                if (expiryRequested || isExpiryDue(stateRef.current)) revalidateExpired();
            }
        }
    }, [tauri, log, revalidateExpired]);
    const remove = useCallback(() => perform('delete'), [perform]);
    const clearFeedback = useCallback(() => { setCandidateError(null); setNotice(null); }, []);

    // E2E seam: the in-dialog Retry button was removed in the two-step
    // validate/save redesign; real users revalidate via the 30min-throttled
    // focus path. The api-key E2E spec needs to change the fake server's
    // response and revalidate within seconds, so expose the *same* retry
    // callback under an opt-in flag. Gated by isE2E() — production builds
    // never install it. See e2e/pageobjects/ApiKeySettingsPage.ts::retry.
    useEffect(() => {
        if (!isE2E()) return;
        type Seam = { __metabookApiKeyRetry?: () => Promise<boolean> };
        (globalThis as unknown as Seam).__metabookApiKeyRetry = () => retry();
        return () => { delete (globalThis as unknown as Seam).__metabookApiKeyRetry; };
    }, [retry]);

    useEffect(() => {
        active.current = true;
        inFlight.current = false;
        pendingExpiry.current = false;
        void retry();
        const focus = () => { if (Date.now() - lastFocusActivity.current >= FOCUS_THROTTLE) void retry(); };
        window.addEventListener('focus', focus);
        const timer = window.setInterval(() => {
            if (isExpiryDue(stateRef.current)) revalidateExpired();
            else if (!isApiKeyValid(stateRef.current) && Date.now() - lastCurrentAttempt.current >= DAY) automaticRetry.current();
        }, DAY);
        return () => { active.current = false; pendingExpiry.current = false; sequence.current++; window.clearInterval(timer); window.removeEventListener('focus', focus); };
    }, [retry, revalidateExpired]);
    useEffect(() => {
        if (!isApiKeyValid(state)) return;
        const timer = window.setTimeout(revalidateExpired, Math.max(0, Date.parse(state!.lastValidatedAt!) + DAY - Date.now()));
        return () => window.clearTimeout(timer);
    }, [state, revalidateExpired]);

    return { state, busy, error, candidateError, notice, retry, save, validateCandidate, remove, clearFeedback, apiKeyValid: isApiKeyValid(state) };
}
export type ApiKeyManager = ReturnType<typeof useApiKeyValidation>;
