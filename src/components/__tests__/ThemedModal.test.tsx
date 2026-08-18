// Smoke test: ThemedModal renders without crashing and honours `isOpen`.
// Part of the Phase 0 protection net (see plan file). Do NOT delete this
// test in a refactor — it exists to catch "the modal component broke"
// during unrelated refactors, not to spec-out its behaviour.
import { render, screen } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import ThemedModal from '../ThemedModal';

describe('ThemedModal (smoke)', () => {
    it('renders nothing when closed', () => {
        const { container } = render(
            <ThemedModal
                isOpen={false}
                onClose={vi.fn()}
                title="hidden"
                message="should not appear"
            />
        );
        // Closed modal short-circuits to null — the wrapper is empty.
        expect(container.firstChild).toBeNull();
    });

    it('renders title and message when open', () => {
        render(
            <ThemedModal
                isOpen={true}
                onClose={vi.fn()}
                title="Update available"
                message="A newer scrcpy is available."
            />
        );
        expect(screen.getByText('Update available')).toBeInTheDocument();
        expect(screen.getByText('A newer scrcpy is available.')).toBeInTheDocument();
    });

    it('supports all four kinds without crashing', () => {
        for (const kind of ['warning', 'error', 'info', 'success'] as const) {
            const { unmount } = render(
                <ThemedModal
                    isOpen={true}
                    onClose={vi.fn()}
                    title={`kind=${kind}`}
                    message="hello"
                    kind={kind}
                />
            );
            expect(screen.getByText(`kind=${kind}`)).toBeInTheDocument();
            unmount();
        }
    });
});
