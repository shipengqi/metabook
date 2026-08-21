/**
 * Alert modal host.
 *
 * Mount once near the root of the app. Every descendant can call
 * `useAlert().show(...)` to pop a `<ThemedModal>` — see `hooks/useAlert.ts`
 * for the API. Without this host the `useAlert` hook throws.
 */
import type { ReactNode } from 'react';
import ThemedModal from './ThemedModal';
import { AlertContext, useAlertProvider } from '../hooks/useAlert';

interface AlertHostProps {
    children: ReactNode;
}

export default function AlertHost({ children }: AlertHostProps) {
    const alert = useAlertProvider();
    const { state } = alert;

    return (
        <AlertContext.Provider value={alert}>
            {children}
            <ThemedModal
                isOpen={state.isOpen}
                onClose={alert.close}
                title={state.title}
                message={state.message}
                kind={state.kind}
                actionLabel={state.actionLabel}
                onAction={state.onAction}
                showCancel={state.showCancel}
                cancelLabel={state.cancelLabel}
                onCancel={state.onCancel}
            />
        </AlertContext.Provider>
    );
}
