/**
 * React Context + hook that provides a {@link TauriClient} to any
 * descendant component.
 *
 * # Fallback behaviour
 *
 * Consumers used outside a `<TauriClientProvider>` fall back to
 * `defaultTauriClient` (the production `RealTauriClient` singleton).
 * That behaviour is deliberate:
 *
 * - PR-1 only *adds* this layer; it doesn't rewrite the ~30 existing
 *   `invoke()` call sites. Until PR-2 wraps `App.tsx` in the provider,
 *   any new component that opts into `useTauriClient()` should still work
 *   in production without a provider being mounted yet.
 * - Tests supply a `FakeTauriClient` via the provider explicitly, so the
 *   fallback never trips there.
 *
 * If you catch the fallback firing in a test, add a provider — the fallback
 * is a stopgap, not a testing seam.
 */
import React, { createContext, useContext } from 'react';
import type { TauriClient } from './tauriClient';
import { defaultTauriClient } from './tauriClient.real';

const TauriClientContext = createContext<TauriClient | null>(null);

interface TauriClientProviderProps {
    /**
     * The client instance to expose. In production this is
     * `defaultTauriClient` (or omit — the fallback handles it); in tests
     * pass a `FakeTauriClient`.
     */
    value?: TauriClient;
    children: React.ReactNode;
}

export function TauriClientProvider({ value, children }: TauriClientProviderProps) {
    return (
        <TauriClientContext.Provider value={value ?? defaultTauriClient}>
            {children}
        </TauriClientContext.Provider>
    );
}

/**
 * Grab the ambient `TauriClient`. Falls back to the production singleton
 * when called outside a provider — see the file-level doc for why.
 */
export function useTauriClient(): TauriClient {
    return useContext(TauriClientContext) ?? defaultTauriClient;
}
