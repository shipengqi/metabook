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
import type { SetApiKeyResult } from '../../services/tauriClient';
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
async function ready() { await waitFor(() => expect(screen.getByLabelText(/New API key|新的 API key/)).toBeEnabled()); }
function typeKey(value = key) { fireEvent.change(screen.getByLabelText(/New API key|新的 API key/), { target: { value } }); }
function assertNoLeak(logs: string[]) {
    // Boolean assertions never print secret-containing strings on failure.
    expect((document.body.textContent ?? '').includes(key)).toBe(false);
    expect(JSON.stringify(localStorage).includes(key)).toBe(false);
    expect(logs.join('\n').includes(key)).toBe(false);
}
describe('API key settings', () => {
    it('masks input, accepts Enter, clears on success, enables gates immediately, and exports only safe logs', async () => {
        const { logs } = setup(); await ready();
        const input = screen.getByLabelText('New API key') as HTMLInputElement;
        expect(input.type).toBe('password'); expect(input.autocomplete).toBe('off'); expect(input.getAttribute('spellcheck')).toBe('false');
        typeKey(); fireEvent.submit(input.closest('form')!);
        await waitFor(() => expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled());
        expect(input.value === '').toBe(true); assertNoLeak(logs);
        let report = ''; const client = new FakeTauriClient(); client.saveReport = async content => { report = content; return '/fake/report'; };
        await client.saveReport(logs.join('\n'), 'report'); expect(report.includes(key)).toBe(false);
    });
    it('keeps a valid key and clears the rejected candidate without displaying reflected responses', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('original-disposable');
        client.setApiKey = async () => ({ saved: false, validation: { valid: false, status: 401, message: key }, state: await client.getApiKeyStatus() });
        const { logs } = setup(client); await ready(); typeKey(); fireEvent.click(screen.getByText('Save and validate'));
        await waitFor(() => expect(screen.getByText(/new key was not saved/i)).toBeInTheDocument());
        expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled();
        expect((screen.getByLabelText('New API key') as HTMLInputElement).value === '').toBe(true); assertNoLeak(logs);
    });
    it.each(['api_key_network_unavailable','credential_store_write_failed','arbitrary-raw-error'])('clears candidates after rejection %s and localizes safe guidance', async message => {
        const client = new FakeTauriClient(); client.setApiKey = async () => { throw { kind: 'io', message }; };
        const { logs } = setup(client, 'zh-CN'); await ready(); typeKey(); fireEvent.click(screen.getByText('保存并校验'));
        await waitFor(() => expect(screen.getByText(/新密钥未保存/)).toBeInTheDocument());
        expect((screen.getByLabelText('新的 API key') as HTMLInputElement).value === '').toBe(true); assertNoLeak(logs);
        expect((document.body.textContent ?? '').includes(message)).toBe(false);
    });
    it('clears malformed input without submitting', async () => {
        const client = new FakeTauriClient(); let submitted = false;
        client.setApiKey = async () => { submitted = true; throw {}; };
        setup(client); await ready(); typeKey('with internal space'); fireEvent.click(screen.getByText('Save and validate'));
        expect(submitted).toBe(false); expect((screen.getByLabelText('New API key') as HTMLInputElement).value === '').toBe(true);
        expect(screen.getByLabelText('New API key')).toHaveAttribute('aria-invalid','true');
    });
    it('prevents duplicate submit, closing, and deletion during a pending operation', async () => {
        const client = new FakeTauriClient(), pending = deferred<SetApiKeyResult>(); let calls = 0;
        client.setApiKey = async () => { calls++; return pending.promise; };
        setup(client); await ready(); typeKey(); const form = screen.getByLabelText('New API key').closest('form')!;
        fireEvent.submit(form); fireEvent.submit(form); fireEvent.keyDown(document, { key: 'Escape' });
        expect(screen.getByRole('dialog')).toBeInTheDocument(); expect(screen.getByRole('button', { name: 'Close' })).toBeDisabled(); expect(screen.getByText('Delete API key')).toBeDisabled(); expect(calls).toBe(1);
        await act(async () => { pending.reject({ message: 'invalid_key' }); });
        expect((screen.getByLabelText('New API key') as HTMLInputElement).value === '').toBe(true);
    });
    it('clears on cancel/reopen and restores focus to the opener', async () => {
        setup(); await ready(); fireEvent.click(screen.getByRole('button', { name: 'Close' }));
        const opener = screen.getByText('Open settings'); opener.focus(); fireEvent.click(opener); await ready(); typeKey();
        fireEvent.keyDown(document, { key: 'Escape' }); expect(screen.queryByRole('dialog')).toBeNull(); expect(opener).toHaveFocus();
        fireEvent.click(opener); await ready(); expect((screen.getByLabelText('New API key') as HTMLInputElement).value === '').toBe(true);
    });
    it('confirms deletion, cancels safely, and immediately disables the gate on success', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('original-disposable'); setup(client); await ready();
        fireEvent.click(screen.getByText('Delete API key')); fireEvent.click(screen.getByText('Cancel')); expect(screen.getByRole('button', { name: 'Gated action' })).toBeEnabled();
        fireEvent.click(screen.getByText('Delete API key')); fireEvent.click(screen.getByTestId('api-key-delete-confirm'));
        await waitFor(() => expect(screen.getByRole('button', { name: 'Gated action' })).toBeDisabled()); expect(screen.getByText('API key deleted.')).toBeInTheDocument();
    });
    it('clears the DOM password value on unmount while awaiting IPC', async () => {
        const client = new FakeTauriClient(), pending = deferred<SetApiKeyResult>(); client.setApiKey = async () => pending.promise;
        const { unmount } = setup(client); await ready(); typeKey(); const input = screen.getByLabelText('New API key') as HTMLInputElement;
        fireEvent.submit(input.closest('form')!); unmount(); expect(input.value === '').toBe(true);
        await act(async () => { pending.reject({ message: 'invalid_key' }); });
    });
    it('offers first-use configuration and deferral', () => {
        let deferredUse = false, configured = false;
        render(<OnboardingModal isOpen onClose={() => { deferredUse = true; }} onManageApiKey={() => { configured = true; }} binaryStatus={{ found: true, message: '' }} onDownload={() => {}} isDownloading={false} downloadProgress={0} onComplete={() => {}} />);
        fireEvent.click(screen.getByText('Configure later')); expect(deferredUse).toBe(true);
        fireEvent.click(screen.getByText(en.apiKey.manage)); expect(configured).toBe(true);
    });
});
