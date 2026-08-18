/**
 * `useTheme` — pure-frontend theme + colour-mode manager.
 *
 * # What it owns
 *
 * - The active theme name (`ultraviolet` by default) and its
 *   persistence to `localStorage.scrcpy_theme`.
 * - The colour-mode selector (`light | dark | system`) and its
 *   persistence to `localStorage.scrcpy_color_mode`.
 * - The DOM side-effects that make either take effect:
 *   `data-theme` and `data-mode` attributes on `<html>`.
 * - The `prefers-color-scheme` media-query listener when the user is in
 *   `system` mode.
 *
 * # What it does NOT own
 *
 * Anything involving Tauri IPC. This hook is pure browser state — that's
 * the whole point of splitting it out of the old `useScrcpy` monolith.
 * If you find yourself wanting to add a device or network call here,
 * that's a sign it belongs in `useBinaryStatus` / `useDeviceRegistry`
 * instead.
 *
 * # Persistence keys
 *
 * The `scrcpy_` prefix is legacy (kept for compatibility with existing
 * Metabook installations). Do NOT rename these keys without a migration
 * step; users have theme preferences saved under them today.
 */
import { useEffect, useState } from 'react';

export type ColorMode = 'light' | 'dark' | 'system';

const LS_THEME = 'scrcpy_theme';
const LS_COLOR_MODE = 'scrcpy_color_mode';

interface UseThemeOptions {
    /**
     * When false, effects that WRITE to localStorage / DOM are suppressed
     * until the caller flips it to true. Prevents an overwrite during the
     * first render pass while the rest of the app is still hydrating other
     * localStorage-derived state. The original `useScrcpy` gated writes
     * behind `isInitialized`; this option preserves that behaviour.
     */
    initialized?: boolean;
}

export function useTheme({ initialized = true }: UseThemeOptions = {}) {
    const [theme, setTheme] = useState<string>('ultraviolet');
    const [colorMode, setColorModeState] = useState<ColorMode>(() => {
        try {
            return (localStorage.getItem(LS_COLOR_MODE) as ColorMode) || 'system';
        } catch {
            return 'system';
        }
    });

    // Load saved theme on mount — colorMode is already initialised from
    // localStorage in the useState initialiser above.
    useEffect(() => {
        const savedTheme = localStorage.getItem(LS_THEME);
        if (savedTheme) setTheme(savedTheme);
    }, []);

    // Persist + apply theme. Gated on `initialized` so the initial render
    // doesn't stomp on user's saved value with the default.
    useEffect(() => {
        if (!initialized) return;
        localStorage.setItem(LS_THEME, theme);
        document.documentElement.setAttribute('data-theme', theme);
    }, [theme, initialized]);

    // Apply colour mode. `system` follows `prefers-color-scheme`; explicit
    // modes short-circuit the media query.
    useEffect(() => {
        const applyMode = (dark: boolean) => {
            document.documentElement.setAttribute('data-mode', dark ? 'dark' : 'light');
        };
        if (colorMode === 'system') {
            const mq = window.matchMedia('(prefers-color-scheme: dark)');
            applyMode(mq.matches);
            const handler = (e: MediaQueryListEvent) => applyMode(e.matches);
            mq.addEventListener('change', handler);
            return () => mq.removeEventListener('change', handler);
        } else {
            applyMode(colorMode === 'dark');
        }
    }, [colorMode]);

    const setColorMode = (mode: ColorMode) => {
        setColorModeState(mode);
        // Colour-mode is persisted eagerly — no initialisation gating
        // because we already read it from localStorage in the useState
        // initialiser. The write path can't stomp anything.
        localStorage.setItem(LS_COLOR_MODE, mode);
    };

    return { theme, setTheme, colorMode, setColorMode };
}
