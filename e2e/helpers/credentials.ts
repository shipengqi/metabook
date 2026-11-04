import { execFileSync } from 'node:child_process';
import { platform } from 'node:os';
/** Cleanup only our debug test item; never enumerate or read credentials. */
export function cleanDebugCredential(namespace: string): void {
    if (!/^wdio-[a-zA-Z0-9_-]{1,48}$/.test(namespace)) throw new Error('Refusing unsafe E2E credential namespace');
    if (platform() !== 'win32') throw new Error('Fallback cleanup is Windows-only; delete the isolated item through settings');
    // keyring 3.6.3 windows-native uses user.service as the generic credential target.
    const target = 'user-api-key.com.kb.metabook.e2e.' + namespace;
    const script = [
        "Add-Type -TypeDefinition @'",
        'using System;',
        'using System.Runtime.InteropServices;',
        'public static class MetabookE2ECleanup {',
        ' [DllImport("Advapi32.dll", EntryPoint="CredDeleteW", CharSet=CharSet.Unicode, SetLastError=true)]',
        ' public static extern bool Delete(string target, uint type, uint flags);',
        '}',
        "'@",
        "if (![MetabookE2ECleanup]::Delete('" + target + "', 1, 0)) {",
        ' if ([Runtime.InteropServices.Marshal]::GetLastWin32Error() -ne 1168) { exit 1 }',
        '}',
    ].join('\n');
    try { execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { stdio: 'ignore' }); }
    catch { throw new Error('Isolated E2E credential cleanup failed'); }
}
