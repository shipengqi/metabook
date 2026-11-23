import ApiKeySettingsPage from '../pageobjects/ApiKeySettingsPage';
import { apiKeyServer, TEST_API_KEYS } from '../helpers/apiKeyServer';
import { restartApp } from '../helpers/restart';

describe('User API key via real IPC and Windows credential store', () => {
    it('validates before saving, preserves failed candidates, reuses after process restart, and retries failures', async function () {
        this.retries(0); // This is a stateful transaction across native process restarts.
        try {
            await ApiKeySettingsPage.waitState('unconfigured');
            await ApiKeySettingsPage.deferIntro();
            await expect(ApiKeySettingsPage.addDevice).toBeDisabled();
            await ApiKeySettingsPage.open();
            await expect(ApiKeySettingsPage.input).toHaveAttribute('type', 'password');
            await ApiKeySettingsPage.save(TEST_API_KEYS.first);
            await ApiKeySettingsPage.waitState('valid');
            await expect(ApiKeySettingsPage.addDevice).toBeEnabled();
            await ApiKeySettingsPage.reject(TEST_API_KEYS.invalid);
            await expect(ApiKeySettingsPage.feedback).toHaveText(expect.stringContaining('invalid'));
            await ApiKeySettingsPage.waitState('valid');
            await expect(ApiKeySettingsPage.addDevice).toBeEnabled();
            for (const candidate of [TEST_API_KEYS.limited, TEST_API_KEYS.unavailable]) {
                await ApiKeySettingsPage.reject(candidate);
                await ApiKeySettingsPage.waitState('valid');
                await expect(ApiKeySettingsPage.addDevice).toBeEnabled();
            }
            await ApiKeySettingsPage.save(TEST_API_KEYS.second);
            await ApiKeySettingsPage.waitState('valid');
            apiKeyServer.acceptOnly(TEST_API_KEYS.second); // Restart must read the replacement, not the old key.
            await ApiKeySettingsPage.close();
            await restartApp();
            await ApiKeySettingsPage.waitState('valid');
            await ApiKeySettingsPage.open();
            apiKeyServer.setResponse(401);
            await ApiKeySettingsPage.retry();
            await ApiKeySettingsPage.waitState('invalid');
            await expect(ApiKeySettingsPage.addDevice).toBeDisabled();
            apiKeyServer.setResponse(null);
            await ApiKeySettingsPage.retry();
            await ApiKeySettingsPage.waitState('valid');
            await apiKeyServer.stop();
            await ApiKeySettingsPage.retry();
            await ApiKeySettingsPage.waitState('network_error');
            await expect(ApiKeySettingsPage.addDevice).toBeDisabled();
            await apiKeyServer.start();
            apiKeyServer.setResponse(null, 250);
            await ApiKeySettingsPage.retry();
            await ApiKeySettingsPage.waitState('valid');
            await ApiKeySettingsPage.deleteIfConfigured();
            await ApiKeySettingsPage.retry();
            await ApiKeySettingsPage.waitState('unconfigured');
            await expect(ApiKeySettingsPage.addDevice).toBeDisabled();
            await ApiKeySettingsPage.close();
            await restartApp();
            await ApiKeySettingsPage.waitState('unconfigured');
            await expect(ApiKeySettingsPage.addDevice).toBeDisabled();
        } finally {
            apiKeyServer.setResponse(null);
            await apiKeyServer.start();
            // Config after/afterSession also clean up via IPC if native failure prevents UI access.
            await ApiKeySettingsPage.deleteIfConfigured();
        }
    });
});
