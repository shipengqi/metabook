import React from 'react';
import DeviceStream, { type StreamConfig } from '../components/group/DeviceStream';
import { useTauriClient } from '../services/TauriClientContext';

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
  const followers = targets.filter(t => t !== master);

  const tauri = useTauriClient();
  const [streamSize, setStreamSize] = React.useState<{ w: number; h: number }>({ w: 0, h: 0 });
  // master is ready once start_mirror_stream resolves and the decoder is live
  const [masterReady, setMasterReady] = React.useState(false);
  // followers are ready once all ensure_control_socket calls resolve
  const [followersReady, setFollowersReady] = React.useState(followers.length === 0);

  const allReady = masterReady && followersReady;

  // Config is captured once when the window mounts — the standalone window
  // isn't expected to change device configuration on the fly. Reopening the
  // window is how users apply a new config here.
  const streamConfig = React.useMemo(
    () => (master ? getEffectiveConfig(master) : ({} as StreamConfig)),
    [master],
  );

  const handleListenerReady = React.useCallback(() => {
    // Ask the encoder for a fresh keyframe now that the frontend is decoding.
    tauri.resetDeviceVideo(master).catch(console.error);
    // On some devices the scrcpy server closes the control TCP connection
    // immediately after accepting it (device-specific behaviour). The
    // reset_device_video write above will trigger the writer task to detect the
    // failure and evict the socket. Give the async eviction ~200 ms to land,
    // then re-ensure the socket exists (idempotent: instant if still alive,
    // ~700 ms headless-server fallback if it was evicted). Only then unlock
    // the canvas — so the user's first click always has a live socket.
    setTimeout(() => {
      tauri.ensureControlSocket(master)
        .catch(e => console.error('[control-window] master socket fallback:', e))
        .finally(() => setMasterReady(true));
    }, 200);
  }, [master, tauri]);

  const handleSizeReady = React.useCallback((w: number, h: number) => {
    setStreamSize({ w, h });
  }, []);

  // Ensure every follower has a live control socket. Awaiting all of them
  // before marking followersReady so the canvas stays non-interactive until
  // every target can actually receive input — previously this was fire-and-
  // forget which silently dropped the user's first clicks.
  //
  // No cleanup callback — the Rust `Destroyed` window-event handler already
  // calls `cleanup_device_stream` for every target when this window closes.
  React.useEffect(() => {
    if (followers.length === 0) return;
    setFollowersReady(false);
    Promise.all(
      followers.map(device =>
        tauri.ensureControlSocket(device).catch(e =>
          console.error(`[group-ctrl] ensure_control_socket err: ${device}`, e)
        )
      )
    ).then(() => setFollowersReady(true));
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
  const loadingMsg = !masterReady
    ? '正在连接主控设备...'
    : `正在准备 ${followers.length} 台从控设备...`;

  return (
    <div className="h-screen flex flex-col bg-zinc-950">
      <div className="flex items-center gap-2 px-3 py-2 border-b border-zinc-800 bg-zinc-900 flex-shrink-0">
        <span className="text-[11px] text-zinc-400 font-mono truncate">{master}</span>
        {isGroup && (
          <span className="text-[10px] text-primary bg-primary/10 border border-primary/30 px-1.5 py-0.5 rounded">
            群控 {targets.length} 台
          </span>
        )}
        {!allReady && (
          <span className="text-[10px] text-amber-400/80 animate-pulse ml-1">{loadingMsg}</span>
        )}
        {streamSize.w > 0 && (
          <span className="text-[10px] text-zinc-600 ml-auto">{streamSize.w}×{streamSize.h}</span>
        )}
      </div>

      <div className="flex-1 overflow-hidden relative">
        <DeviceStream
          device={master}
          broadcastTargets={targets}
          config={streamConfig}
          interactive={allReady}
          onSizeReady={handleSizeReady}
          onListenerReady={handleListenerReady}
        />
        {!allReady && (
          <div className="absolute inset-0 flex items-center justify-center bg-black/40 pointer-events-none">
            <span className="text-zinc-400 text-xs">{loadingMsg}</span>
          </div>
        )}
      </div>
    </div>
  );
}
