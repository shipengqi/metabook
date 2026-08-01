import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import ControlPanel from '.';
import { ScrcpyConfig } from '../../hooks/useScrcpy';

function createConfig(overrides: Partial<ScrcpyConfig> = {}): ScrcpyConfig {
    return {
        device: 'device-1',
        sessionMode: 'mirror',
        fps: 60,
        res: '0',
        ...overrides
    };
}

function renderControlPanel(config: ScrcpyConfig, setConfig = vi.fn()) {
    render(
        <ControlPanel
            config={config}
            setConfig={setConfig}
            isRunning={false}
        />
    );

    return setConfig;
}

describe('ControlPanel', () => {
    describe('resolution dropdown', () => {
        it('shows resolution label', () => {
            renderControlPanel(createConfig());
            expect(screen.getByText('Resolution')).toBeInTheDocument();
        });
    });

    describe('fps dropdown', () => {
        it('shows fps label', () => {
            renderControlPanel(createConfig());
            expect(screen.getByText('FPS')).toBeInTheDocument();
        });
    });

    describe('HID checkboxes', () => {
        let user: ReturnType<typeof userEvent.setup>;

        beforeEach(() => {
            user = userEvent.setup();
        });

        it('updates hidKeyboard when clicking HID Keyboard', async () => {
            const setConfig = renderControlPanel(createConfig({ hidKeyboard: false }));
            const label = screen.getByText('HID Keyboard');
            const row = label.closest('[class*="flex"]') as HTMLElement;
            await user.click(row);
            expect(setConfig).toHaveBeenCalledWith(expect.objectContaining({ hidKeyboard: true }));
        });

        it('updates hidMouse when clicking HID Mouse', async () => {
            const setConfig = renderControlPanel(createConfig({ hidMouse: false }));
            const label = screen.getByText('HID Mouse');
            const row = label.closest('[class*="flex"]') as HTMLElement;
            await user.click(row);
            expect(setConfig).toHaveBeenCalledWith(expect.objectContaining({ hidMouse: true }));
        });
    });

    describe('isRunning state', () => {
        it('shows active badge when running', () => {
            render(
                <ControlPanel
                    config={createConfig()}
                    setConfig={vi.fn()}
                    isRunning={true}
                />
            );
            expect(screen.getByText('Active')).toBeInTheDocument();
        });

        it('shows ready badge when not running', () => {
            render(
                <ControlPanel
                    config={createConfig()}
                    setConfig={vi.fn()}
                    isRunning={false}
                />
            );
            expect(screen.getByText('Ready')).toBeInTheDocument();
        });
    });
});
