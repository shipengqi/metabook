import { useState, useEffect, useCallback } from 'react';
import type { ScrcpyConfig } from './useScrcpy';

const LS_KEY = 'scrcpy_device_configs';

export function useDeviceConfigs() {
  const [configs, setConfigs] = useState<Record<string, Partial<ScrcpyConfig>>>({});

  useEffect(() => {
    try {
      const saved = localStorage.getItem(LS_KEY);
      if (saved) setConfigs(JSON.parse(saved));
    } catch { /* ignore */ }
  }, []);

  useEffect(() => {
    localStorage.setItem(LS_KEY, JSON.stringify(configs));
  }, [configs]);

  const setDeviceConfig = useCallback((serial: string, partial: Partial<ScrcpyConfig>) => {
    setConfigs(prev => ({ ...prev, [serial]: { ...prev[serial], ...partial } }));
  }, []);

  const clearDeviceConfig = useCallback((serial: string) => {
    setConfigs(prev => {
      const next = { ...prev };
      delete next[serial];
      return next;
    });
  }, []);

  const getEffectiveConfig = useCallback(
    (serial: string, globalConfig: ScrcpyConfig): ScrcpyConfig => ({
      ...globalConfig,
      ...configs[serial],
      device: serial,
    }),
    [configs]
  );

  return { configs, setDeviceConfig, clearDeviceConfig, getEffectiveConfig };
}
