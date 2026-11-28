export interface DeviceGroup {
  id: string;
  name: string;
  deviceSerials: string[];
  color?: string;
}

export type DeviceStatus = 'mirroring' | 'idle' | 'offline';

/** Failure reported by a DeviceStream when start_mirror_stream rejects. */
export interface MirrorFailure {
  kind: string;
  message: string;
}

export interface BatchOperationResult {
  device: string;
  success: boolean;
  error?: string;
}
