import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import DeviceStream from '../components/group/DeviceStream';

function getEffectiveConfig(device: string) {
  try {
    const global = JSON.parse(localStorage.getItem('scrcpy_config') ?? '{}');
    const perDevice = JSON.parse(localStorage.getItem('scrcpy_device_configs') ?? '{}');
    return { ...global, ...(perDevice[device] ?? {}) };
  } catch {
    return {};
  }
}

export default function DeviceControlWindow() {
  const params = new URLSearchParams(window.location.search);
  const master = params.get('master') ?? '';
  const targets = params.get('targets')?.split(',').filter(Boolean) ?? [master];

  const [streamSize, setStreamSize] = React.useState<{ w: number; h: number }>({ w: 0, h: 0 });
  const startedRef = React.useRef(false);
  const startedFollowersRef = React.useRef<string[]>([]);

  React.useEffect(() => {
    if (!master || startedRef.current) return;
    startedRef.current = true;
    startedFollowersRef.current = [];
    let cancelled = false;

    console.log('[DCW] starting for master:', master, 'targets:', targets);

    const cfg = getEffectiveConfig(master);
    const streamConfig = {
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
    console.log('[DCW] effective config for', master, streamConfig);

    // Ensure each follower has an active control socket.
    // If DeviceCard already started a stream, reuse it; otherwise start one now.
    const followers = targets.filter(t => t !== master);
    for (const follower of followers) {
      invoke<[number, number]>('get_stream_size', { device: follower })
        .then(([w, h]) => {
          if (cancelled) return;
          if (w === 0 && h === 0) {
            console.log('[DCW] starting stream for follower:', follower);
            startedFollowersRef.current.push(follower);
            invoke('start_mirror_stream', { device: follower, config: streamConfig })
              .catch(e => console.error('[DCW] follower start_mirror_stream error', follower, e));
          } else {
            console.log('[DCW] reusing existing stream for follower:', follower);
          }
        })
        .catch(e => console.error('[DCW] follower get_stream_size error', follower, e));
    }

    invoke<[number, number]>('get_stream_size', { device: master })
      .then(([w, h]) => {
        console.log('[DCW] get_stream_size returned:', w, h);
        if (w > 0 && h > 0) {
          console.log('[DCW] reusing existing stream, setting size');
          setStreamSize({ w, h });
        } else {
          console.log('[DCW] no existing stream, calling start_mirror_stream');
          invoke<[number, number]>('start_mirror_stream', { device: master, config: streamConfig })
            .then(([sw, sh]) => {
              console.log('[DCW] start_mirror_stream returned:', sw, sh);
              setStreamSize({ w: sw, h: sh });
            })
            .catch(e => console.error('[DCW] start_mirror_stream error', e));
        }
      })
      .catch(e => {
        console.error('[DCW] get_stream_size error', e);
        invoke<[number, number]>('start_mirror_stream', { device: master, config: streamConfig })
          .then(([w, h]) => {
            console.log('[DCW] fallback start_mirror_stream returned:', w, h);
            setStreamSize({ w, h });
          })
          .catch(e2 => console.error('[DCW] fallback start_mirror_stream error', e2));
      });

    return () => {
      cancelled = true;
      // Reset so StrictMode's second mount (and any future re-mount) runs fully and registers cleanup
      startedRef.current = false;
      startedFollowersRef.current.forEach(f =>
        invoke('stop_mirror_stream', { device: f }).catch(console.error)
      );
      startedFollowersRef.current = [];
    };
  }, [master]);

  const handleListenerReady = React.useCallback(() => {
    console.log('[DCW] onListenerReady fired, calling reset_device_video');
    invoke('reset_device_video', { device: master }).catch(console.error);
  }, [master]);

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
          width={streamSize.w}
          height={streamSize.h}
          interactive={true}
          onListenerReady={handleListenerReady}
        />
      </div>
    </div>
  );
}
