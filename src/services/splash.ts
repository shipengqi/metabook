/**
 * Splashscreen dismissal helper.
 *
 * On Windows the webview can call `close_splashscreen` before Tauri has
 * fully registered the command, so we retry a bounded number of times
 * with a small delay. Extracted from `App.tsx` so the retry logic has
 * one home and can be swapped for a Fake TauriClient in tests.
 */
import type { TauriClient } from './tauriClient';

const MAX_RETRIES = 10;
const RETRY_DELAY_MS = 500;

/**
 * Try to dismiss the splashscreen up to {@link MAX_RETRIES} times.
 *
 * Returns `true` on success, `false` if every retry failed. Never throws.
 */
export async function dismissSplash(tauri: TauriClient): Promise<boolean> {
    for (let i = 0; i < MAX_RETRIES; i++) {
        try {
            await tauri.closeSplashscreen();
            return true;
        } catch {
            await new Promise((r) => setTimeout(r, RETRY_DELAY_MS));
        }
    }
    return false;
}
