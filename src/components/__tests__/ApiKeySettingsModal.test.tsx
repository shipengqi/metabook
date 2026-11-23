import { useState } from 'react';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import ApiKeySettingsModal from '../ApiKeySettingsModal';
import OnboardingModal from '../OnboardingModal';
import { useApiKeyValidation } from '../../hooks/useApiKeyValidation';
import { FakeTauriClient } from '../../services/tauriClient.fake';
import { TauriClientProvider } from '../../services/TauriClientContext';
import { I18nProvider } from '../../i18n';
import { en } from '../../i18n/locales/en';
import { deferred } from '../../test/apiKey';
import type { ApiKeyValidationResult, SetApiKeyResult } from '../../services/tauriClient';
const key = 'test-disposable-private-candidate';
function setup(client = new FakeTauriClient(), locale: 'en' | 'zh-CN' = 'en') {
    const logs: string[] = [];
    function Harness() {
        const apiKey = useApiKeyValidation(line => logs.push(line));
        const [open, setOpen] = useState(true);
        return <><button onClick={() => setOpen(true)}>Open settings</button><button disabled={!apiKey.apiKeyValid}>Gated action</button>{open && <ApiKeySettingsModal apiKey={apiKey} onClose={() => setOpen(false)} />}</>;
    }
    return { logs, ...render(<I18nProvider initialLocale={locale}><TauriClientProvider value={client}><Harness /></TauriClientProvider></I18nProvider>) };
}
async function ready() { await waitFor(() => expect(screen.getByLabelText(/^API Key$/)).toBeEnabled()); }
function input() { return screen.getByLabelText(/^API Key$/) as HTMLInputElement; }
function typeKey(value = key) { fireEvent.change(input(), { target: { value } }); }
function validateButton() { return screen.getByTestId('api-key-validate'); }
function saveButton() { return screen.getByTestId('api-key-save'); }
function feedback() { return screen.getByTestId('api-key-feedback'); }
function assertNoLeak(logs: string[]) {
    // Boolean assertions never print secret-containing strings on failure.
    expect((document.body.textContent ?? '').includes(key)).toBe(false);
    expect(JSON.stringify(localStorage).includes(key)).toBe(false);
    expect(logs.join('\n').includes(key)).toBe(false);
}
describe('API key settings', () => {
    it('validates first, then saves; shows colored feedback beside Validate and hides delete', async () => {
        const { logs } = setup(); await ready();
        expect(input().type).toBe('password'); expect(input().autocomplete).toBe('off'); expect(input().getAttribute('spellcheck')).toBe('false');
        expect(input()).toHaveAttribute('placeholder', en.apiKey.placeholder);
        expect(screen.queryByTestId('api-key-delete')).toBeNull();
        typeKey(); expect(saveButton()).toBeDisabled();
        fireEvent.submit(input().closest('form')!);
        await waitFor(() => expect(saveButton()).toBeEnabled());
        expect(feedback()).toHaveTextContent(en.apiKey.valid);
        expect(feedback().className).toContain('text-emerald-500');
        expect(feedback().parentElement).toBe(validateButton().parentElement);
        fireEvent.click(saveButton());
        await waitFor(() => expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled());
        await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
        assertNoLeak(logs);
        let report = ''; const client = new FakeTauriClient(); client.saveReport = async content => { report = content; return '/fake/report'; };
        await client.saveReport(logs.join('\n'), 'report'); expect(report.includes(key)).toBe(false);
    });
    it('keeps a valid key when validation rejects the candidate and clears the rejected input', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('original-disposable');
        client.validateApiKeyCandidate = async () => ({ valid: false, status: 401, message: 'invalid_key' });
        const { logs } = setup(client); await ready(); typeKey(); fireEvent.click(validateButton());
        await waitFor(() => expect(feedback()).toHaveTextContent(en.apiKey.invalid));
        expect(feedback().className).toContain('text-red-400');
        expect(saveButton()).toBeDisabled();
        expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled();
        expect(input().value === '').toBe(true); assertNoLeak(logs);
    });
    it('shows a red save failure and preserves the previous key', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('original-disposable');
        client.setApiKey = async () => ({ saved: false, validation: { valid: false, status: 401, message: key }, state: await client.getApiKeyStatus() });
        const { logs } = setup(client); await ready(); typeKey(); fireEvent.click(validateButton());
        await waitFor(() => expect(saveButton()).toBeEnabled());
        fireEvent.click(saveButton());
        await waitFor(() => expect(feedback()).toHaveTextContent(en.apiKey.saveFailed));
        expect(feedback().className).toContain('text-red-400');
        expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled();
        expect(input().value === '').toBe(true); assertNoLeak(logs);
    });
    it.each([
        ['api_key_network_unavailable', '网络不可用'],
        ['credential_store_write_failed', '凭据库不可用'],
        ['arbitrary-raw-error', '操作未能完成'],
    ])('clears candidates after validation rejection %s and localizes safe guidance', async (message, label) => {
        const client = new FakeTauriClient(); client.validateApiKeyCandidate = async () => { throw { kind: 'io', message }; };
        const { logs } = setup(client, 'zh-CN'); await ready(); typeKey(); fireEvent.click(validateButton());
        await waitFor(() => expect(feedback()).toHaveTextContent(label));
        expect(input().value === '').toBe(true); assertNoLeak(logs);
        expect((document.body.textContent ?? '').includes(message)).toBe(false);
    });
    it('clears malformed input without calling the validator', async () => {
        const client = new FakeTauriClient(); let submitted = false;
        client.validateApiKeyCandidate = async () => { submitted = true; throw {}; };
        setup(client); await ready(); typeKey('with internal space'); fireEvent.click(validateButton());
        expect(submitted).toBe(false); expect(input().value === '').toBe(true);
        expect(input()).toHaveAttribute('aria-invalid','true');
        expect(feedback()).toHaveTextContent(en.apiKey.compact.format);
    });
    it('invalidates a passed validation when the input changes', async () => {
        setup(); await ready(); typeKey(); fireEvent.click(validateButton());
        await waitFor(() => expect(saveButton()).toBeEnabled());
        typeKey('another-disposable-candidate');
        expect(saveButton()).toBeDisabled();
        expect(screen.queryByTestId('api-key-feedback')).toBeNull();
    });
    it('prevents duplicate validation, closing, and saving during a pending operation', async () => {
        const client = new FakeTauriClient(), pending = deferred<ApiKeyValidationResult>(); let calls = 0;
        client.validateApiKeyCandidate = async () => { calls++; return pending.promise; };
        setup(client); await ready(); typeKey(); const form = input().closest('form')!;
        fireEvent.submit(form); fireEvent.submit(form); fireEvent.keyDown(document, { key: 'Escape' });
        expect(screen.getByRole('dialog')).toBeInTheDocument(); expect(screen.getByRole('button', { name: 'Close' })).toBeDisabled(); expect(saveButton()).toBeDisabled(); expect(calls).toBe(1);
        expect(screen.getByTestId('api-key-spinner')).toHaveAttribute('data-action', 'validate');
        expect(validateButton()).toHaveAttribute('aria-busy', 'true');
        await act(async () => { pending.resolve({ valid: true, status: 204, message: 'valid' }); });
        await waitFor(() => expect(saveButton()).toBeEnabled());
    });
    it('shows a saving spinner and label while the save is pending', async () => {
        const client = new FakeTauriClient(), pending = deferred<SetApiKeyResult>();
        setup(client); await ready(); typeKey(); fireEvent.click(validateButton());
        await waitFor(() => expect(saveButton()).toBeEnabled());
        client.setApiKey = async () => pending.promise;
        fireEvent.click(saveButton());
        expect(screen.getByTestId('api-key-spinner')).toHaveAttribute('data-action', 'save');
        expect(saveButton()).toHaveAttribute('aria-busy', 'true');
        expect(saveButton()).toHaveTextContent(en.apiKey.saving);
        await act(async () => { pending.resolve({ saved: true, validation: { valid: true, status: 204, message: 'valid' }, state: await client.getApiKeyStatus() }); });
        await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    });
    it('clears on cancel/reopen and restores focus to the opener', async () => {
        setup(); await ready(); fireEvent.click(screen.getByRole('button', { name: 'Close' }));
        const opener = screen.getByText('Open settings'); opener.focus(); fireEvent.click(opener); await ready(); typeKey();
        fireEvent.keyDown(document, { key: 'Escape' }); expect(screen.queryByRole('dialog')).toBeNull(); expect(opener).toHaveFocus();
        fireEvent.click(opener); await ready();
        expect(input().value === '').toBe(true); expect(saveButton()).toBeDisabled(); expect(screen.queryByTestId('api-key-feedback')).toBeNull();
    });
    it('clears the DOM password value on unmount while validation is pending', async () => {
        const client = new FakeTauriClient(), pending = deferred<ApiKeyValidationResult>(); client.validateApiKeyCandidate = async () => pending.promise;
        const { unmount } = setup(client); await ready(); typeKey(); const field = input();
        fireEvent.submit(field.closest('form')!); unmount(); expect(field.value === '').toBe(true);
        await act(async () => { pending.resolve({ valid: true, status: 204, message: 'valid' }); });
    });
    it('offers first-use configuration and deferral', () => {
        let deferredUse = false, configured = false;
        render(<OnboardingModal isOpen onClose={() => { deferredUse = true; }} onManageApiKey={() => { configured = true; }} binaryStatus={{ found: true, message: '' }} onComplete={() => {}} />);
        fireEvent.click(screen.getByText('Configure later')); expect(deferredUse).toBe(true);
        expect(screen.getByText(en.apiKey.manage)); expect(configured).toBe(false);
        fireEvent.click(screen.getByText(en.apiKey.manage)); expect(configured).toBe(true);
    });
});
