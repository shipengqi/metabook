// Smoke test: ErrorBoundary passes children through in the happy path AND
// contains a thrown child instead of tearing down the whole tree.
import React from 'react';
import { render, screen } from '@testing-library/react';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import ErrorBoundary from '../ErrorBoundary';

function Bomb(): React.ReactElement {
    throw new Error('boom');
}

describe('ErrorBoundary (smoke)', () => {
    // React logs the caught error via console.error — silence it here so
    // the test output stays clean.
    let originalError: typeof console.error;
    beforeEach(() => {
        originalError = console.error;
        console.error = vi.fn();
    });
    afterEach(() => {
        console.error = originalError;
    });

    it('renders children when nothing throws', () => {
        render(
            <ErrorBoundary>
                <div data-testid="ok">happy path</div>
            </ErrorBoundary>
        );
        expect(screen.getByTestId('ok')).toBeInTheDocument();
    });

    it('does not blow up the tree when a child throws', () => {
        // The boundary catches, so render() must not itself throw.
        expect(() =>
            render(
                <ErrorBoundary>
                    <Bomb />
                </ErrorBoundary>
            )
        ).not.toThrow();
    });
});
