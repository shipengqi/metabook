import { createContext, useContext } from 'react';
import type { ScrcpyConfig } from '../hooks/useScrcpy';

interface MultiDeviceContextValue {
  scrcpyPath: string | undefined;
  config: ScrcpyConfig | undefined;
}

export const MultiDeviceContext = createContext<MultiDeviceContextValue>({
  scrcpyPath: undefined,
  config: undefined,
});

export function useMultiDeviceContext() {
  return useContext(MultiDeviceContext);
}
