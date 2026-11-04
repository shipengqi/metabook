import { execFileSync } from 'node:child_process';
import * as path from 'node:path';
import * as os from 'node:os';
import { seedE2ELocalStorage, waitForRoot } from './browser';

function debugAppPids(): number[] {
    const binary = path.resolve(__dirname, '../../src-tauri/target/debug/metabook.exe');
    const script = "Get-Process metabook -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '" + binary.replace(/'/g, "''") + "' } | ForEach-Object { $_.Id }";
    const output = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { encoding: 'utf8' });
    return output.split(/\s+/).filter(value => /^\d+$/.test(value)).map(Number);
}
/** A new native session must correspond to a different debug app process. */
export async function restartApp(): Promise<void> {
    if (os.platform() !== 'win32') throw new Error('Native restart assertion requires Windows');
    const old = debugAppPids();
    if (!old.length) throw new Error('Cannot identify the debug application process');
    // reloadSession deletes the native session and launches the app again;
    // WDIO beforeSession/afterSession do not run here. The driver retains the namespace/URL.
    await browser.reloadSession();
    await browser.waitUntil(async () => {
        const next = debugAppPids();
        return next.length > 0 && old.every(pid => !next.includes(pid));
    }, { timeout: 30_000, timeoutMsg: 'Application did not restart as a new process' });
    const url = await browser.getUrl();
    if (!url || url === 'about:blank' || url.startsWith('data:')) await browser.url('http://tauri.localhost/');
    await waitForRoot(browser);
    await seedE2ELocalStorage(browser, path.resolve(__dirname, '../fixtures/scripts').replace(/\\/g, '/'));
    await waitForRoot(browser);
}
