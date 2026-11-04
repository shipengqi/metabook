import type { ApiKeyManager } from '../hooks/useApiKeyValidation';
import { useI18n } from '../i18n';

export function apiKeyStatusKey(apiKey: ApiKeyManager): string {
    return apiKey.busy ? 'checking' : apiKey.error === 'storage' ? 'errors.storage' : apiKey.error === 'unknown' ? 'errors.unknown' : apiKey.state?.validation ?? 'unchecked';
}
export default function ApiKeyStatusText({ apiKey, compact = false }: { apiKey: ApiKeyManager; compact?: boolean }) {
    const { t } = useI18n();
    const statusKey = apiKeyStatusKey(apiKey);
    const color = statusKey === 'unconfigured'
        ? 'text-orange-300 [[data-mode=light]_&]:text-orange-700'
        : statusKey === 'valid'
            ? 'text-emerald-400 [[data-mode=light]_&]:text-emerald-700'
            : 'text-zinc-400';
    return <span data-testid="api-key-status" data-state={apiKey.busy ? 'checking' : apiKey.state?.validation ?? 'unknown'}
        className={compact ? `text-[10px] leading-4 ${color}` : undefined}
        role="status" aria-live="polite">{t('apiKey.' + (compact ? 'compact.' : '') + statusKey)}</span>;
}
