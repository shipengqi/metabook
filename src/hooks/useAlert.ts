/**
 * `useAlert` — imperative alert-modal API backed by a shared context.
 *
 * Mount `<AlertHost>` once at the app root (see components/AlertHost.tsx)
 * and any descendant can call `useAlert().show(...)` to pop a modal. The
 * host renders `<ThemedModal>` on demand.
 *
 * Before PR-4 of the refactor, `App.tsx` held this state inline and
 * threaded a `showAlert` callback down the tree. Extracting it here
 * removes ~15 lines of state management from `App.tsx` and gives every
 * component (including deeply-nested ones like `MultiToolbar`) access
 * to the same alert queue without prop drilling.
 */
import { createContext, useCallback, useContext, useMemo, useState } from 'react';

export type AlertKind = 'warning' | 'error' | 'info' | 'success';

export interface AlertOptions {
    title: string;
    message: string;
    kind?: AlertKind;
    actionLabel?: string;
    onAction?: () => void;
    showCancel?: boolean;
    cancelLabel?: string;
    onCancel?: () => void;
}

interface AlertState extends AlertOptions {
    isOpen: boolean;
}

const CLOSED: AlertState = {
    isOpen: false,
    title: '',
    message: '',
    kind: 'info',
};

interface AlertContextValue {
    state: AlertState;
    show: (opts: AlertOptions) => void;
    close: () => void;
}

const AlertContext = createContext<AlertContextValue | null>(null);

/**
 * Provider that owns the alert state. Wrap it around the tree that
 * should share one alert queue. Consumers use {@link useAlert}.
 */
export function useAlertProvider(): AlertContextValue {
    const [state, setState] = useState<AlertState>(CLOSED);

    const show = useCallback((opts: AlertOptions) => {
        setState({ isOpen: true, kind: 'info', ...opts });
    }, []);

    const close = useCallback(() => {
        setState((prev) => ({ ...prev, isOpen: false }));
    }, []);

    return useMemo(() => ({ state, show, close }), [state, show, close]);
}

export { AlertContext };

/** Access the ambient alert API. Throws if no `<AlertHost>` is mounted. */
export function useAlert(): Pick<AlertContextValue, 'show' | 'close'> {
    const ctx = useContext(AlertContext);
    if (!ctx) {
        throw new Error('useAlert() called outside <AlertHost>. Mount AlertHost at the app root.');
    }
    const { show, close } = ctx;
    return { show, close };
}
