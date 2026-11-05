import { testIds } from '../helpers/testids';
import { TEST_API_KEYS } from '../helpers/apiKeyServer';

class ApiKeySettingsPage {
    get manage() { return $('[data-testid="' + testIds.apiKeyManage + '"]'); }
    get input() { return $('[data-testid="' + testIds.apiKeyInput + '"]'); }
    get saveButton() { return $('[data-testid="' + testIds.apiKeySave + '"]'); }
    get retryButton() { return $('[data-testid="' + testIds.apiKeyRetry + '"]'); }
    get deleteButton() { return $('[data-testid="' + testIds.apiKeyDelete + '"]'); }
    get feedback() { return $('[data-testid="' + testIds.apiKeyFeedback + '"]'); }
    get closeButton() { return $('[data-testid="' + testIds.apiKeyClose + '"]'); }
    get addDevice() { return $('[data-testid="' + testIds.addDeviceBtn + '"]'); }
    async deferIntro() {
        const later = $('[data-testid="' + testIds.apiKeyLater + '"]');
        if (await later.isExisting() && await later.isDisplayed()) await later.click();
    }
    async open() { await this.deferIntro(); await this.manage.waitForClickable(); await this.manage.click(); await this.input.waitForEnabled(); }
    async save(key: string) {
        await this.input.waitForEnabled();
        // WDIO and native-driver output are disabled in the harness. Never log command args.
        try { await this.input.setValue(key); }
        catch { throw new Error('Unable to enter the test credential'); }
        await this.saveButton.click();
        await browser.waitUntil(async () => await browser.execute(() => {
            const input = document.getElementById('api-key-input') as HTMLInputElement | null;
            return !!input && !input.disabled && input.value === '';
        }), { timeout: 30_000, timeoutMsg: 'API key submission did not finish safely' });
        // Boolean only: never ask WebDriver to return the password value.
        const cleared = await browser.execute(() => (document.getElementById('api-key-input') as HTMLInputElement | null)?.value === '');
        if (!cleared) throw new Error('API key input was not cleared');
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
    async retry() { await this.retryButton.waitForClickable(); await this.retryButton.click(); await this.input.waitForEnabled(); }
    async close() { await this.closeButton.waitForClickable(); await this.closeButton.click(); }
    async deleteIfConfigured() {
        if (!(await this.input.isExisting())) await this.open();
        await this.input.waitForEnabled();
        if (await this.deleteButton.isEnabled()) {
            await this.deleteButton.click(); await $('[data-testid="' + testIds.apiKeyDeleteConfirm + '"]').click();
            await this.waitState('unconfigured');
        }
    }
    async configureFixture() { await this.open(); await this.save(TEST_API_KEYS.first); await this.waitState('valid'); await this.close(); }
}
export default new ApiKeySettingsPage();
