import { useEffect, useRef, useState } from 'react';
import { X, KeyRound } from 'lucide-react';
import { useI18n } from '../i18n';
import type { ApiKeyManager } from '../hooks/useApiKeyValidation';
import { normalizeApiKey } from '../services/apiKeySafety';
import ThemedModal from './ThemedModal';
import ApiKeyStatusText from './ApiKeyStatusText';

interface Props { apiKey: ApiKeyManager; onClose: () => void }
/** Mounted only while open: never read back or prefill the stored key. */
export default function ApiKeySettingsModal({ apiKey, onClose }: Props) {
    const { t } = useI18n();
    const [input, setInput] = useState('');
    const [formatError, setFormatError] = useState(false);
    const [confirmDelete, setConfirmDelete] = useState(false);
    const inputRef = useRef<HTMLInputElement>(null);
    const dialogRef = useRef<HTMLDivElement>(null);
    const submitting = useRef(false);
    const mounted = useRef(true);
    const latest = useRef({ apiKey, onClose, confirmDelete });
    latest.current = { apiKey, onClose, confirmDelete };
    const clear = () => { if (inputRef.current) inputRef.current.value = ''; if (mounted.current) setInput(''); };
    const close = () => {
        if (latest.current.apiKey.busy || submitting.current) return;
        clear(); latest.current.apiKey.clearFeedback(); latest.current.onClose();
    };
    useEffect(() => {
        mounted.current = true;
        const restore = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        const field = inputRef.current;
        field?.focus();
        const keydown = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                if (latest.current.confirmDelete) { setConfirmDelete(false); return; }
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
        if (!apiKey.busy && document.activeElement === document.body) inputRef.current?.focus();
    }, [apiKey.busy]);
    useEffect(() => {
        if (confirmDelete) dialogRef.current?.querySelector<HTMLElement>('[data-testid="api-key-delete-confirm"]')?.focus();
        else inputRef.current?.focus();
    }, [confirmDelete]);
    const submit = async (event: React.FormEvent) => {
        event.preventDefault();
        if (apiKey.busy || submitting.current) return;
        const candidate = normalizeApiKey(input);
        if (!candidate) { setFormatError(true); clear(); return; }
        submitting.current = true;
        setFormatError(false);
        try { await apiKey.save(candidate); }
        finally { clear(); submitting.current = false; }
    };
    const feedbackError = formatError ? 'format' : apiKey.candidateError ?? apiKey.error;
    const buttonClass = 'px-4 py-2 rounded-xl border border-zinc-700 text-sm disabled:opacity-40 disabled:cursor-not-allowed';
    return (
        <div className="fixed inset-0 z-[250] flex items-center justify-center bg-black/70 backdrop-blur-md p-6" onMouseDown={event => { if (event.target === event.currentTarget) close(); }}>
            <div ref={dialogRef} role="dialog" aria-modal="true" aria-labelledby={confirmDelete ? undefined : "api-key-title"} aria-label={confirmDelete ? t('apiKey.deleteTitle') : undefined} aria-describedby={confirmDelete ? undefined : "api-key-storage"} aria-busy={apiKey.busy} tabIndex={-1} className="relative w-full max-w-lg rounded-2xl glass border border-zinc-700 p-6 shadow-2xl" style={{ backgroundColor: 'var(--bg-base)', color: 'var(--text-base)' }}>
                <h2 id="api-key-title" className="flex items-center gap-2 text-lg font-bold pr-10"><KeyRound size={20} />{t('apiKey.title')}</h2>
                {!confirmDelete && <>
                    <button type="button" data-testid="api-key-close" aria-label={t('common.close')} disabled={apiKey.busy} onClick={close} className="absolute top-4 right-4 p-2 disabled:opacity-40"><X size={20} /></button>
                    <p id="api-key-storage" className="text-sm text-zinc-400 my-4">{t('apiKey.storage')}</p>
                    <ApiKeyStatusText apiKey={apiKey} />
                    <form onSubmit={submit} className="space-y-4 mt-4">
                        <label htmlFor="api-key-input" className="block text-sm">{t('apiKey.input')}</label>
                        <input ref={inputRef} id="api-key-input" data-testid="api-key-input" type="password" autoComplete="off" spellCheck={false} autoCapitalize="none" value={input} disabled={apiKey.busy} onChange={event => { setInput(event.target.value); setFormatError(false); }} aria-invalid={!!feedbackError} aria-describedby={'api-key-format' + (feedbackError ? ' api-key-error' : '')} className="w-full rounded-xl bg-transparent border border-zinc-600 px-3 py-2 focus:outline-primary" />
                        <p id="api-key-format" className="text-xs text-zinc-400">{t('apiKey.errors.format')}</p>
                        <div aria-live="polite" role="status" data-testid="api-key-feedback">
                            {apiKey.busy && <p>{t('apiKey.waiting')}</p>}
                            {apiKey.candidateError && <p>{t('apiKey.candidate')}</p>}
                            {feedbackError && <p id="api-key-error" className="text-red-400">{t('apiKey.errors.' + feedbackError)}</p>}
                            {apiKey.notice && <p className="text-emerald-500">{t('apiKey.' + apiKey.notice)}</p>}
                        </div>
                        <div className="flex flex-wrap gap-2">
                            <button type="submit" data-testid="api-key-save" disabled={apiKey.busy || !input} className={buttonClass + ' bg-primary text-on-primary'}>{t('apiKey.save')}</button>
                            <button type="button" data-testid="api-key-retry" disabled={apiKey.busy} onClick={async () => { try { await apiKey.retry(); } finally { clear(); } }} className={buttonClass}>{t('apiKey.retry')}</button>
                            <button type="button" data-testid="api-key-delete" disabled={apiKey.busy || !apiKey.state?.configured} onClick={() => { clear(); setConfirmDelete(true); }} className={buttonClass + ' text-red-400'}>{t('apiKey.delete')}</button>
                        </div>
                    </form>
                </>}
                <ThemedModal isOpen={confirmDelete} onClose={() => { setConfirmDelete(false); inputRef.current?.focus(); }} title={t('apiKey.deleteTitle')} message={t('apiKey.deleteMessage')} kind="warning" showCancel cancelLabel={t('common.cancel')} actionLabel={t('apiKey.delete')} actionTestid="api-key-delete-confirm" onAction={() => { clear(); void apiKey.remove(); }} />
            </div>
        </div>
    );
}
