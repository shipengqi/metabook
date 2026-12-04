import { testIds } from '../helpers/testids';
import { TEST_API_KEYS } from '../helpers/apiKeyServer';

/** Per-click wait for the dialog to mount. Short on purpose: a dropped
 *  click is detected in seconds rather than after the spec's 30s wait. */
const DIALOG_MOUNT_TIMEOUT_MS = 6_000;
/** Each click is guarded by an "already mounted?" check, so retries are
 *  idempotent. 3 attempts covers WebView2 handler-attach races without
 *  masking a genuine UI failure. */
const OPEN_MAX_ATTEMPTS = 3;

class ApiKeySettingsPage {
    get manage() { return $('[data-testid="' + testIds.apiKeyManage + '"]'); }
    get input() { return $('[data-testid="' + testIds.apiKeyInput + '"]'); }
    get validateButton() { return $('[data-testid="' + testIds.apiKeyValidate + '"]'); }
    get saveButton() { return $('[data-testid="' + testIds.apiKeySave + '"]'); }
    get feedback() { return $('[data-testid="' + testIds.apiKeyFeedback + '"]'); }
    get closeButton() { return $('[data-testid="' + testIds.apiKeyClose + '"]'); }
    get addDevice() { return $('[data-testid="' + testIds.addDeviceBtn + '"]'); }
    async deferIntro() {
        const later = $('[data-testid="' + testIds.apiKeyLater + '"]');
        if (await later.isExisting() && await later.isDisplayed()) await later.click();
    }
    /**
     * Dialog presence must be checked in page context, not via a WDIO
     * element query: `waitForEnabled` reports "still not enabled" both
     * when the element is disabled and when it does not exist at all.
     * Asserting the dialog actually mounted gives a precise failure and
     * lets us retry a click that was swallowed during session churn.
     */
    private async dialogMounted(): Promise<boolean> {
        return browser.execute(() => {
            const dialog = document.querySelector('[role="dialog"][aria-modal="true"]');
            const input = document.getElementById('api-key-input');
            // Only assert presence here. `input.disabled` is a separate
            // concern (initial validation) handled by waitForEnabled at
            // the end — treating a busy-but-mounted dialog as "not open"
            // would trigger a redundant Manage click behind the backdrop.
            return !!dialog && !!input;
        });
    }

    private async openDiagnostic(): Promise<string> {
        // Boolean/enum snapshot only — never read the password value back.
        return browser.execute(() => {
            const status = document.querySelector('[data-testid="api-key-status"]');
            const dialog = document.querySelector('[role="dialog"]');
            const input = document.getElementById('api-key-input');
            return `status=${String(status?.getAttribute('data-state') ?? '(none)')} ` +
                `dialog=${String(!!dialog)} aria-busy=${String(dialog?.getAttribute('aria-busy') ?? '(none)')} ` +
                `input=${String(!!input)}`;
        });
    }

    /**
     * Open the settings dialog and wait until its input is editable.
     *
     * After `restartApp()`'s `browser.reloadSession()`, msedgedriver /
     * WebView2 can service `manage.click()` before React has attached the
     * `onClick` handler (or against a DOM node about to be replaced). The
     * click is silently lost and the dialog never mounts — the source of
     * the "api-key-input still not enabled after 30000ms" CI failure.
     *
     * Retry the click a bounded number of times, asserting dialog mount
     * after each, and report a safe-state snapshot on final failure.
     */
    async open() {
        await this.deferIntro();
        let opened = await this.dialogMounted(); // idempotent: already open
        let lastError = '';
        for (let attempt = 1; attempt <= OPEN_MAX_ATTEMPTS && !opened; attempt++) {
            try {
                await this.manage.waitForClickable();
                await this.manage.click();
                await browser.waitUntil(async () => await this.dialogMounted(), {
                    timeout: DIALOG_MOUNT_TIMEOUT_MS,
                    interval: 200,
                    timeoutMsg: `settings dialog did not mount after click #${attempt}`,
                });
                opened = true;
            } catch (error) {
                lastError = String(error);
                // A click may have landed just as the timeout fired.
                opened = await this.dialogMounted();
            }
        }
        if (!opened) {
            throw new Error(
                `API key settings dialog did not open after ${OPEN_MAX_ATTEMPTS} clicks ` +
                `(${await this.openDiagnostic()}). Last error: ${lastError}`
            );
        }
        // Dialog is mounted; the initial validation may still be running.
        await this.input.waitForEnabled();
    }
    async enter(key: string) {
        await this.input.waitForEnabled();
        // WDIO and native-driver output are disabled in the harness. Never log command args.
        try { await this.input.setValue(key); }
        catch { throw new Error('Unable to enter the test credential'); }
    }
    async validate() {
        await this.validateButton.waitForClickable();
        await this.validateButton.click();
        await this.input.waitForEnabled();
    }
    async waitCleared() {
        await browser.waitUntil(async () => await browser.execute(() => {
            const input = document.getElementById('api-key-input') as HTMLInputElement | null;
            return !!input && !input.disabled && input.value === '';
        }), { timeout: 30_000, timeoutMsg: 'API key submission did not finish safely' });
        // Boolean only: never ask WebDriver to return the password value.
        const cleared = await browser.execute(() => (document.getElementById('api-key-input') as HTMLInputElement | null)?.value === '');
        if (!cleared) throw new Error('API key input was not cleared');
    }
    async waitClosed() {
        await browser.waitUntil(async () => await browser.execute(() => !document.getElementById('api-key-input')), {
            timeout: 30_000,
            timeoutMsg: 'API key settings dialog did not close after saving',
        });
    }
    async save(key: string) {
        // d87a914: a successful save auto-closes the dialog. Guard every
        // dialog operation so a caller can save several keys in a row.
        if (!(await this.dialogMounted())) await this.open();
        await this.enter(key);
        await this.validate();
        await this.saveButton.waitForClickable();
        await this.saveButton.click();
        await this.waitClosed();
    }
    async reject(key: string) {
        // After the previous save closed the dialog, enter() would wait
        // 30s on a non-existent input — the root cause of the CI failure.
        if (!(await this.dialogMounted())) await this.open();
        await this.enter(key);
        await this.validate();
        await this.waitCleared();
    }
    async waitState(state: string) {
        let lastSeen = '(no status element yet)';
        try {
            await browser.waitUntil(async () => {
                const statuses = await $$('[data-testid="' + testIds.apiKeyStatus + '"]');
                if ((await statuses.length) === 0) return false;
                lastSeen = String(await statuses[0].getAttribute('data-state'));
                return lastSeen === state;
            }, { timeout: 30_000, timeoutMsg: 'API key status did not reach the expected safe state' });
        } catch (error) {
            // A bare "did not reach" hides whether the key is missing,
            // rejected, or the whole panel failed to mount. Always report
            // the last observed state so CI failures are actionable.
            throw new Error(
                `API key status did not reach "${state}" (last seen: ${lastSeen}). ` +
                `Original: ${String(error)}`
            );
        }
    }
    /**
     * d87a914 removed the in-dialog Retry button; real revalidation is
     * 30min-throttled behind window focus. The app exposes the same retry
     * callback as `__metabookApiKeyRetry` under the E2E flag so this spec
     * can exercise it repeatedly without waiting half an hour. Wait for the
     * busy flag (aria-busy / dialog absence) to settle before returning.
     */
    async retry() {
        const settled = await browser.execute(async () => {
            const hook = (globalThis as unknown as { __metabookApiKeyRetry?: () => Promise<boolean> }).__metabookApiKeyRetry;
            if (typeof hook !== 'function') return null;
            // Await the real hook.retry() so React state is updated before
            // the spec's waitState reads the status element.
            await hook();
            return true;
        });
        if (settled === null) {
            throw new Error('__metabookApiKeyRetry E2E seam missing — API key hook not mounted or isE2E() false');
        }
    }
    async close() { if (await this.closeButton.isExisting()) await this.closeButton.click(); }
    /** Cleanup through the retained IPC command; the settings dialog no longer exposes Delete. */
    async deleteIfConfigured() {
        await browser.execute(async () => {
            const internals = (globalThis as unknown as {
                __TAURI_INTERNALS__?: { invoke?: (command: string) => Promise<unknown> };
            }).__TAURI_INTERNALS__;
            if (internals?.invoke) await internals.invoke('delete_api_key');
        });
    }
    async configureFixture() { await this.open(); await this.save(TEST_API_KEYS.first); await this.waitState('valid'); await this.close(); }
}
export default new ApiKeySettingsPage();
