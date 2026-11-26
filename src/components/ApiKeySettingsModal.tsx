import { useEffect, useRef, useState } from 'react';
import { X, KeyRound } from 'lucide-react';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';
import type { ApiKeyManager } from '../hooks/useApiKeyValidation';
import { normalizeApiKey, type ApiKeyError } from '../services/apiKeySafety';

interface Props { apiKey: ApiKeyManager; onClose: () => void }
type Feedback = { kind: 'success' | 'error'; key: string; detail?: string } | null;

const errorKeys: Record<ApiKeyError, string> = {
    format: 'apiKey.compact.format',
    invalid: 'apiKey.invalid',
    network: 'apiKey.compact.network_error',
    service: 'apiKey.compact.service_error',
    config: 'apiKey.compact.config_error',
    storage: 'apiKey.compact.errors.storage',
    unknown: 'apiKey.compact.errors.unknown',
};

/** Mounted only while open: never read back or prefill the stored key. */
export default function ApiKeySettingsModal({ apiKey, onClose }: Props) {
    const { t } = useI18n();
    const tauri = useTauriClient();
    const [clientId, setClientId] = useState('');
    const [input, setInput] = useState('');
    const [validatedKey, setValidatedKey] = useState<string | null>(null);
    const [feedback, setFeedback] = useState<Feedback>(null);
    const [pending, setPending] = useState<'validate' | 'save' | null>(null);
    const inputRef = useRef<HTMLInputElement>(null);
    const dialogRef = useRef<HTMLDivElement>(null);
    const actionRef = useRef(false);
    const mounted = useRef(true);
    const latest = useRef({ apiKey, onClose });
    latest.current = { apiKey, onClose };
    const clearInput = () => {
        if (inputRef.current) inputRef.current.value = '';
        if (mounted.current) setInput('');
    };
    const clearAll = () => {
        clearInput();
        setValidatedKey(null);
        setFeedback(null);
    };
    const close = () => {
        if (latest.current.apiKey.busy || actionRef.current) return;
        clearAll(); latest.current.apiKey.clearFeedback(); latest.current.onClose();
    };
    useEffect(() => {
        mounted.current = true;
        const restore = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        const field = inputRef.current;
        field?.focus();
        const keydown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                close();
            }
            if (event.key === 'Tab') {
                const nodes = dialogRef.current?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), [tabindex="0"]');
                const first = nodes?.[0], last = nodes?.[nodes.length - 1];
                if (!first || !last) { event.preventDefault(); dialogRef.current?.focus(); return; }
                if (event.shiftKey && (document.activeElement === first || document.activeElement === dialogRef.current)) { event.preventDefault(); last.focus(); }
                else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
            }
        };
        document.addEventListener('keydown', keydown);
        return () => {
            mounted.current = false;
            if (field) field.value = '';
            document.removeEventListener('keydown', keydown);
            if (restore?.isConnected) restore.focus();
        };
    }, []);
    useEffect(() => {
        let active = true;
        void tauri.getClientId().then(id => { if (active && mounted.current) setClientId(id); }).catch(() => {});
        return () => { active = false; };
    }, [tauri]);
    useEffect(() => {
        if (!apiKey.busy && document.activeElement === document.body) inputRef.current?.focus();
    }, [apiKey.busy]);

    const validate = async (event: React.FormEvent) => {
        event.preventDefault();
        if (apiKey.busy || actionRef.current) return;
        let candidate = normalizeApiKey(input);
        if (!candidate) {
            clearInput(); setValidatedKey(null);
            setFeedback({ kind: 'error', key: errorKeys.format, detail: t('apiKey.errors.format') });
            return;
        }
        actionRef.current = true;
        setPending('validate');
        try {
            const result = await apiKey.validateCandidate(candidate);
            if (!mounted.current) return;
            if (result.ok) {
                setValidatedKey(candidate);
                setFeedback({ kind: 'success', key: 'apiKey.valid' });
                return;
            }
            clearInput(); setValidatedKey(null);
            setFeedback({ kind: 'error', key: errorKeys[result.error], detail: t('apiKey.errors.' + result.error) });
        } finally {
            candidate = '';
            actionRef.current = false;
            if (mounted.current) setPending(null);
        }
    };
    const save = async () => {
        if (apiKey.busy || actionRef.current) return;
        let candidate = normalizeApiKey(input);
        if (!candidate || candidate !== validatedKey) {
            setValidatedKey(null); setFeedback(null);
            return;
        }
        actionRef.current = true;
        setPending('save');
        try {
            const saved = await apiKey.save(candidate);
            if (!mounted.current) return;
            if (saved) {
                latest.current.apiKey.clearFeedback();
                latest.current.onClose();
                return;
            }
            const error = apiKey.candidateError ?? 'unknown';
            clearInput(); setValidatedKey(null);
            setFeedback({ kind: 'error', key: 'apiKey.saveFailed', detail: t('apiKey.errors.' + error) });
        } finally {
            candidate = '';
            actionRef.current = false;
            if (mounted.current) setPending(null);
        }
    };
    const canSave = !apiKey.busy && validatedKey !== null && normalizeApiKey(input) === validatedKey;
    const buttonClass = 'inline-flex items-center justify-center gap-2 px-4 py-2 rounded-xl border border-zinc-700 text-sm disabled:opacity-40 disabled:cursor-not-allowed';
    const spinner = (action: 'validate' | 'save') => <span data-testid="api-key-spinner" data-action={action} aria-hidden="true" className="inline-block h-3.5 w-3.5 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent" />;
    const validating = pending === 'validate' || (apiKey.busy && pending === null);
    return (
        <div className="fixed inset-0 z-[250] flex items-center justify-center bg-black/70 backdrop-blur-md p-6" onMouseDown={event => { if (event.target === event.currentTarget) close(); }}>
            <div ref={dialogRef} role="dialog" aria-modal="true" aria-labelledby="api-key-title" aria-describedby="api-key-storage" aria-busy={apiKey.busy} tabIndex={-1} className="relative w-full max-w-lg rounded-2xl glass border border-zinc-700 p-6 shadow-2xl" style={{ backgroundColor: 'var(--bg-base)', color: 'var(--text-base)' }}>
                <h2 id="api-key-title" className="flex items-center gap-2 text-lg font-bold pr-10"><KeyRound size={20} />{t('apiKey.title')}</h2>
                <button type="button" data-testid="api-key-close" aria-label={t('common.close')} disabled={apiKey.busy} onClick={close} className="absolute top-4 right-4 p-2 disabled:opacity-40"><X size={20} /></button>
                <p id="api-key-storage" className="text-sm text-zinc-400 my-4">{t('apiKey.storage')}</p>
                {clientId && (
                    <p data-testid="api-key-client-id" className="text-xs text-zinc-400 -mt-2 mb-4 break-all">
                        本机客户端 ID：<code className="text-primary">{clientId}</code>（点「保存」后 Key 会绑定到这个 ID，同一台电脑控制的多台手机共用该 Key）
                    </p>
                )}
                <form onSubmit={validate} className="space-y-4 mt-4">
                    <label htmlFor="api-key-input" className="block text-sm">{t('apiKey.input')}</label>
                    <input ref={inputRef} id="api-key-input" data-testid="api-key-input" type="password" placeholder={t('apiKey.placeholder')} autoComplete="off" spellCheck={false} autoCapitalize="none" value={input} disabled={apiKey.busy} onChange={event => { setInput(event.target.value); setValidatedKey(null); setFeedback(null); }} aria-invalid={feedback?.kind === 'error'} aria-describedby={feedback ? 'api-key-feedback' : undefined} className="w-full rounded-xl bg-transparent border border-zinc-600 px-3 py-2 focus:outline-primary placeholder:text-zinc-500" />
                    <div className="flex flex-wrap items-center gap-2">
                        <button type="submit" data-testid="api-key-validate" disabled={apiKey.busy || !input} aria-busy={validating} className={buttonClass + ' bg-primary text-on-primary'}>{validating && spinner('validate')}{validating ? t('apiKey.validating') : t('apiKey.validate')}</button>
                        <button type="button" data-testid="api-key-save" disabled={!canSave} aria-busy={pending === 'save'} onClick={() => { void save(); }} className={buttonClass + ' bg-primary text-on-primary'}>{pending === 'save' && spinner('save')}{pending === 'save' ? t('apiKey.saving') : t('apiKey.save')}</button>
                        {feedback && <span id="api-key-feedback" data-testid="api-key-feedback" role="status" aria-live="polite" title={feedback.detail} className={'text-sm ' + (feedback.kind === 'success' ? 'text-emerald-500 [[data-mode=light]_&]:text-emerald-700' : 'text-red-400 [[data-mode=light]_&]:text-red-600')}>{t(feedback.key)}</span>}
                    </div>
                </form>
            </div>
        </div>
    );
}
