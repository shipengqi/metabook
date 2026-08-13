import React from 'react';
import { invoke, Channel } from '@tauri-apps/api/core';
import DeviceStream, { type StreamConfig, type FramePayload, PREVIEW_CONFIG } from '../components/group/DeviceStream';

/**
 * Build the effective `StreamConfig` for a given device by merging the global
 * scrcpy config with any per-device overrides from localStorage. This is the
 * "high-quality" path — the standalone control window mirrors the device at
 * its full user-configured resolution/bitrate/fps.
 */
function getEffectiveConfig(device: string): StreamConfig {
  try {
    const global = JSON.parse(localStorage.getItem('scrcpy_config') ?? '{}');
    const perDevice = JSON.parse(localStorage.getItem('scrcpy_device_configs') ?? '{}');
    const cfg = { ...global, ...(perDevice[device] ?? {}) };
    return {
      customPath: cfg.scrcpyPath ?? null,
      maxSize: cfg.res && cfg.res !== '0' ? parseInt(cfg.res, 10) || null : null,
      maxFps: cfg.fps ?? null,
      bitrate: cfg.bitrate ?? null,
      rotation: cfg.rotation && cfg.rotation !== '0' ? parseInt(cfg.rotation, 10) || null : null,
      stayAwake: cfg.stayAwake ?? null,
      keepActive: cfg.keepActive ?? null,
      turnOffScreen: cfg.turnOff ?? null,
      hidKeyboard: cfg.hidKeyboard ?? null,
      hidMouse: cfg.hidMouse ?? null,
    };
  } catch {
    return {};
  }
}

export default function DeviceControlWindow() {
  const params = new URLSearchParams(window.location.search);
  const master = params.get('master') ?? '';
  const targets = params.get('targets')?.split(',').filter(Boolean) ?? [master];

  const [streamSize, setStreamSize] = React.useState<{ w: number; h: number }>({ w: 0, h: 0 });

  // Config is captured once when the window mounts — the standalone window
  // isn't expected to change device configuration on the fly. Reopening the
  // window is how users apply a new config here.
  const streamConfig = React.useMemo(
    () => (master ? getEffectiveConfig(master) : ({} as StreamConfig)),
    [master],
  );

  const handleListenerReady = React.useCallback(() => {
    // Ask the encoder for a fresh keyframe now that the frontend is decoding.
    invoke('reset_device_video', { device: master }).catch(console.error);
  }, [master]);

  const handleSizeReady = React.useCallback((w: number, h: number) => {
    setStreamSize({ w, h });
  }, []);

  // Ensure every follower has a live control socket for the duration of this
  // window. Without this, followers whose card previews scroll out of view
  // would lose their sockets and stop receiving broadcast_input events.
  React.useEffect(() => {
    const followers = targets.filter(t => t !== master);
    if (followers.length === 0) return;

    followers.forEach(device => {
      const channel = new Channel<FramePayload>();
      channel.onmessage = () => {}; // discard video frames — only the socket matters
      invoke('start_mirror_stream', { device, config: PREVIEW_CONFIG, onFrame: channel })
        .catch(console.error);
    });

    return () => {
      followers.forEach(device => {
        invoke('stop_device_stream', { device }).catch(() => {});
      });
    };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [master, targets.join(',')]);


  if (!master) {
    return (
      <div className="h-screen flex items-center justify-center bg-zinc-950 text-zinc-500 text-sm">
        无效的设备参数
      </div>
    );
  }

  const isGroup = targets.length > 1;

  return (
    <div className="h-screen flex flex-col bg-zinc-950">
      <div className="flex items-center gap-2 px-3 py-2 border-b border-zinc-800 bg-zinc-900 flex-shrink-0">
        <span className="text-[11px] text-zinc-400 font-mono truncate">{master}</span>
        {isGroup && (
          <span className="text-[10px] text-primary bg-primary/10 border border-primary/30 px-1.5 py-0.5 rounded">
            群控 {targets.length} 台
          </span>
        )}
        {streamSize.w > 0 && (
          <span className="text-[10px] text-zinc-600 ml-auto">{streamSize.w}×{streamSize.h}</span>
        )}
      </div>

      <div className="flex-1 overflow-hidden">
        <DeviceStream
          device={master}
          broadcastTargets={targets}
          config={streamConfig}
          interactive={true}
          onSizeReady={handleSizeReady}
          onListenerReady={handleListenerReady}
        />
      </div>
    </div>
  );
}
