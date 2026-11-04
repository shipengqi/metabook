import '@testing-library/jest-dom/vitest';

// Testing Library failure diagnostics must never serialize a password value.
import { configure, prettyDOM } from '@testing-library/react';
configure({
    getElementError(message, container) {
        const clone = container.cloneNode(true) as HTMLElement;
        clone.querySelectorAll('input[type="password"]').forEach(input => {
            input.removeAttribute('value');
            (input as HTMLInputElement).value = '';
        });
        return new Error([message, prettyDOM(clone)].filter(Boolean).join('\n'));
    },
});
