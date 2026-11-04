import { createServer, type Server } from 'node:http';

// Public, worthless fixture values. Never use a real credential in this harness.
export const TEST_API_KEYS = { first: 'metabook-e2e-valid-a', second: 'metabook-e2e-valid-b', invalid: 'metabook-e2e-invalid', limited: 'metabook-e2e-limited', unavailable: 'metabook-e2e-unavailable' } as const;
export class ApiKeyServer {
    private server: Server | null = null;
    private port = 0;
    private status: number | null = null;
    private delayMs = 0;
    private accepted: readonly string[] = [TEST_API_KEYS.first, TEST_API_KEYS.second];
    acceptOnly(key: string) { this.accepted = [key]; }
    get url() { return 'http://127.0.0.1:' + this.port + '/validate'; }
    setResponse(status: number | null, delayMs = 0) { this.status = status; this.delayMs = delayMs; }
    async start(): Promise<void> {
        if (this.server) return;
        const server = createServer((request, response) => {
            // Do not serialize requests/headers or reflect a key in a body.
            const key = request.headers['x-api-key'];
            const status = this.status ?? (typeof key === 'string' && this.accepted.includes(key) ? 204 : key === TEST_API_KEYS.limited ? 429 : key === TEST_API_KEYS.unavailable ? 500 : 401);
            const finish = () => { if (!response.destroyed) { response.writeHead(request.url === '/validate' && request.method === 'GET' ? status : 404); response.end(); } };
            if (this.delayMs) { const timer = setTimeout(finish, this.delayMs); response.on('close', () => clearTimeout(timer)); }
            else finish();
        });
        await new Promise<void>((resolve, reject) => { server.once('error', reject); server.listen(this.port, '127.0.0.1', () => { server.off('error', reject); resolve(); }); });
        this.port = (server.address() as { port: number }).port;
        this.server = server;
    }
    async stop(): Promise<void> {
        const server = this.server; this.server = null;
        if (!server) return;
        await new Promise<void>((resolve, reject) => { server.close(error => error ? reject(error) : resolve()); server.closeAllConnections(); });
    }
}
// WDIO hooks and specs run in the same worker and share this instance.
export const apiKeyServer = new ApiKeyServer();
