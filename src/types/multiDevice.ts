export interface DeviceGroup {
  id: string;
  name: string;
  deviceSerials: string[];
  color?: string;
}

export type DeviceStatus = 'mirroring' | 'idle' | 'offline';

export interface BatchOperationResult {
  device: string;
  success: boolean;
  error?: string;
}
