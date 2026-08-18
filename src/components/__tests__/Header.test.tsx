// Smoke test: Header mounts with representative props without crashing.
// The i18n hook has an outside-provider fallback (returns key or English),
// so no I18nProvider wrapper is needed for this smoke.
import { render, screen } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import Header from '../Header';

function baseProps() {
    return {
        onThemeChange: vi.fn(),
        currentTheme: 'ultraviolet',
        colorMode: 'system' as const,
        onColorModeChange: vi.fn(),
        binaryStatus: { found: true, message: 'scrcpy 4.1' },
        onDownload: vi.fn(),
        onSetPath: vi.fn(),
        onResetPath: vi.fn(),
        isDownloading: false,
        downloadProgress: 0,
        version: '5.6.2',
    };
}

describe('Header (smoke)', () => {
    it('renders without crashing when binary found', () => {
        render(<Header {...baseProps()} />);
        expect(screen.getByText(/5\.6\.2/)).toBeInTheDocument();
    });

    it('renders during a download in progress', () => {
        render(<Header {...baseProps()} isDownloading={true} downloadProgress={42} />);
        // Progress value 42 should reach the DOM in some form.
        expect(document.body.textContent).toContain('42');
    });
});
