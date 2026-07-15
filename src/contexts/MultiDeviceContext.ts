import { createContext, useContext } from 'react';

interface MultiDeviceContextValue {
  screencapInterval: number;
  scrcpyPath: string | undefined;
}

export const MultiDeviceContext = createContext<MultiDeviceContextValue>({
  screencapInterval: 3000,
  scrcpyPath: undefined,
});

export function useMultiDeviceContext() {
  return useContext(MultiDeviceContext);
}
