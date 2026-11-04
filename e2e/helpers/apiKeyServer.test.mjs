// Optional harness verification on Node 24+ (native TypeScript stripping).
import assert from 'node:assert/strict';
import test from 'node:test';
import { ApiKeyServer, TEST_API_KEYS } from './apiKeyServer.ts';
import { cleanDebugCredential } from './credentials.ts';
test('HTTP harness maps statuses, omits bodies, verifies replacement, delay, disconnect and same-port restart', async () => {
    const server = new ApiKeyServer();
    try {
        await server.start();
        for (const [key, expected] of [[TEST_API_KEYS.first,204],[TEST_API_KEYS.second,204],[TEST_API_KEYS.invalid,401],[TEST_API_KEYS.limited,429],[TEST_API_KEYS.unavailable,500]]) {
            const response = await fetch(server.url, { headers: { 'X-API-Key': key } });
            assert.equal(response.status, expected); assert.equal(await response.text(), '');
        }
        server.acceptOnly(TEST_API_KEYS.second);
        assert.equal((await fetch(server.url, { headers: { 'X-API-Key': TEST_API_KEYS.first } })).status, 401);
        server.setResponse(204, 30);
        const start = Date.now(); await fetch(server.url); assert.ok(Date.now() - start >= 25);
        const url = server.url; await server.stop(); await assert.rejects(fetch(url));
        await server.start(); assert.equal(server.url, url);
        server.setResponse(null); assert.equal((await fetch(server.url, { headers: { 'X-API-Key': TEST_API_KEYS.second } })).status, 204);
    } finally { await server.stop(); }
});
test('cleanup rejects production or unsafe namespaces without touching credentials', () => {
    for (const namespace of ['', 'com.kb.metabook', '../unsafe', 'wdio-' + 'x'.repeat(49)]) {
        assert.throws(() => cleanDebugCredential(namespace), /unsafe/);
    }
});
