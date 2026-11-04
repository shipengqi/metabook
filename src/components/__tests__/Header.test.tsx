// Smoke test: Header mounts with representative props without crashing.
// The i18n hook has an outside-provider fallback (returns key or English),
// so no I18nProvider wrapper is needed for this smoke.
import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, it, expect, vi } from 'vitest';
import Header from '../Header';
import { emptyManager, validState } from '../../test/apiKey';
import { I18nProvider } from '../../i18n';
import { en } from '../../i18n/locales/en';
import { zhCN } from '../../i18n/locales/zh-CN';
import type { ApiKeyManager } from '../../hooks/useApiKeyValidation';

function baseProps() {
    return {
        onThemeChange: vi.fn(),
        currentTheme: 'ultraviolet',
        colorMode: 'system' as const,
        onColorModeChange: vi.fn(),
        binaryStatus: { found: true, message: 'scrcpy 5.0.1' },
        onSetPath: vi.fn(),
        onResetPath: vi.fn(),
        version: '5.6.2',
        apiKey: emptyManager(),
        onManageApiKey: vi.fn(),
    };
}

describe('Header (smoke)', () => {
    it('renders without crashing when binary found', () => {
        render(<Header {...baseProps()} />);
        expect(screen.getByText(/5\.6\.2/)).toBeInTheDocument();
    });

});

describe('compact API key entry', () => {
    const states: Array<[string, Partial<ApiKeyManager>]> = [
        ['unconfigured', {}],
        ...(['unchecked', 'valid', 'invalid', 'network_error', 'service_error', 'config_error'] as const)
            .map(validation => [validation, { state: { ...validState(), validation } }] as [string, Partial<ApiKeyManager>]),
        ['checking', { busy: true }],
        ['errors.storage', { error: 'storage' }],
        ['errors.unknown', { error: 'unknown' }],
    ];
    it.each(['en', 'zh-CN'] as const)('keeps all status variants inside the one management button: %s', locale => {
        const copy = locale === 'en' ? en : zhCN;
        const props = baseProps();
        const view = (overrides: Partial<ApiKeyManager>) => <I18nProvider initialLocale={locale}>
            <Header {...props} apiKey={{ ...emptyManager(), ...overrides }} />
        </I18nProvider>;
        const { rerender } = render(view({}));
        for (const [key, overrides] of states) {
            rerender(view(overrides));
            const button = screen.getByRole('button', { name: copy.apiKey.manage });
            const status = within(button).getByRole('status');
            const text = key === 'errors.storage' ? copy.apiKey.compact.errors.storage
                : key === 'errors.unknown' ? copy.apiKey.compact.errors.unknown
                    : copy.apiKey.compact[key as keyof Omit<typeof copy.apiKey.compact, 'errors'>];
            expect(status).toHaveTextContent(text);
            expect(screen.getAllByTestId('api-key-status')).toHaveLength(1);
            expect(button.classList.contains('api-key-needs-configuration')).toBe(key === 'unconfigured');
            if (key === 'unconfigured') expect(status).toHaveClass('text-orange-300');
            fireEvent.click(status);
        }
        expect(props.onManageApiKey).toHaveBeenCalledTimes(states.length);
    });
    it('supports keyboard activation and keeps theme and mode controls interactive', async () => {
        const props = baseProps();
        const user = userEvent.setup();
        render(<I18nProvider initialLocale="en"><Header {...props} /></I18nProvider>);
        await user.tab();
        expect(screen.getByTestId('api-key-manage')).toHaveFocus();
        await user.keyboard('{Enter} ');
        expect(props.onManageApiKey).toHaveBeenCalledTimes(2);
        await user.click(screen.getByRole('button', { name: en.header.themes.astro }));
        expect(props.onThemeChange).toHaveBeenCalledWith('astro');
        await user.click(screen.getByTitle(en.header.colorModes.light));
        expect(props.onColorModeChange).toHaveBeenCalledWith('light');
        expect(screen.getByTitle(en.header.languageLabel)).toBeEnabled();
        await user.click(screen.getByTitle(en.header.languageLabel));
        await user.click(screen.getByRole('button', { name: 'Simplified Chinese' }));
        expect(screen.getByRole('button', { name: zhCN.apiKey.manage })).toBeInTheDocument();
        expect(screen.getByTitle(zhCN.header.languageLabel)).toHaveTextContent('简体中文');
    });
    it('supports keyboard language selection, dismissal and selected theme/mode labels', async () => {
        const user = userEvent.setup();
        render(<I18nProvider initialLocale="en"><Header {...baseProps()} /></I18nProvider>);
        expect(screen.getByRole('button', { name: en.header.themes.ultraviolet })).toHaveAttribute('aria-pressed', 'true');
        expect(screen.getByRole('button', { name: en.header.colorModes.system })).toHaveAttribute('aria-pressed', 'true');
        const language = screen.getByRole('button', { name: en.header.languageLabel });
        language.focus();
        await user.keyboard('{Enter}');
        expect(language).toHaveAttribute('aria-expanded', 'true');
        await user.tab();
        await user.keyboard('{Escape}');
        expect(language).toHaveFocus();
        expect(language).toHaveAttribute('aria-expanded', 'false');
        await user.keyboard('{Enter}');
        await user.tab();
        await user.tab();
        expect(screen.getByRole('button', { name: 'Simplified Chinese' })).toHaveFocus();
        await user.keyboard('{Enter}');
        expect(screen.getByRole('button', { name: zhCN.header.languageLabel })).toHaveAttribute('aria-expanded', 'false');
    });
    it('keeps path controls available without an API key', async () => {
        const props = { ...baseProps(), binaryStatus: { found: false, message: 'Not installed' } };
        const user = userEvent.setup();
        render(<I18nProvider initialLocale="en"><Header {...props} /></I18nProvider>);
        await user.click(screen.getByRole('button', { name: en.header.selectFolder }));
        await user.click(screen.getByRole('button', { name: en.header.resetPath }));
        expect(props.onSetPath).toHaveBeenCalledOnce();
        expect(props.onResetPath).toHaveBeenCalledOnce();
        expect(screen.getByRole('button', { name: en.header.selectFolder })).toBeEnabled();
        expect(screen.getByRole('button', { name: en.header.resetPath })).toBeEnabled();
        await user.click(screen.getByTestId('api-key-manage'));
        expect(props.onManageApiKey).toHaveBeenCalledOnce();
    });
});
