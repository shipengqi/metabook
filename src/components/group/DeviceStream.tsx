import React from 'react';
// `Channel` is a Tauri IPC primitive (binary transport for frame payloads)
// that has no equivalent on the TauriClient interface — it's part of the
// call, not a command. Import it directly here; every other command still
// goes through the useTauriClient() seam below.
import { Channel } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useTauriClient } from '../../services/TauriClientContext';
import type { GroupInputEvent } from '../../services/generated';
import type { MirrorFailure } from '../../types/multiDevice';
import { isAppError, appErrorMessage } from '../../services/appError';
import { useI18n } from '../../i18n';

// One Tauri listener per event name, shared by every DeviceStream card.
// Previously each card installed its own `stream-released` + `stream-died`
// listeners (2N listeners for N cards, O(N) dispatch per event).
type SharedHandler = (payload: unknown) => void;
const sharedHandlers = new Map<string, Set<SharedHandler>>();
const sharedListening = new Set<string>();

function subscribeShared<T>(eventName: string, handler: (payload: T) => void): () => void {
  let handlers = sharedHandlers.get(eventName);
  if (!handlers) {
    handlers = new Set();
    sharedHandlers.set(eventName, handlers);
  }
  const wrapped = handler as SharedHandler;
  handlers.add(wrapped);

  if (!sharedListening.has(eventName)) {
    sharedListening.add(eventName);
    // Keep this listener installed for the lifetime of the module: an
    // async unlisten racing a re-subscribe could drop events. With no
    // subscribers the Set is empty and dispatch is a no-op.
    listen(eventName, (event) => {
      for (const h of [...(sharedHandlers.get(eventName) ?? [])]) h(event.payload);
    }).catch(() => { sharedListening.delete(eventName); });
  }

  return () => {
    handlers?.delete(wrapped);
  };
}

/**
 * Shape of `DeviceStreamConfig` on the Rust side (see commands.rs).
 * All fields optional — omitted values fall back to scrcpy defaults.
 */
export interface StreamConfig {
  customPath?: string | null;
  maxSize?: number | null;
  maxFps?: number | null;
  bitrate?: number | null;      // Mbps (backend multiplies by 1_000_000)
  rotation?: number | null;
  stayAwake?: boolean | null;
  keepActive?: boolean | null;
  turnOffScreen?: boolean | null;
  hidKeyboard?: boolean | null;
  hidMouse?: boolean | null;
}

/** Rust → frontend frame payload, delivered over the ipc::Channel. */
export type FramePayload =
  | { kind: 'meta'; width: number; height: number }
  | { kind: 'frame'; data: number[] | Uint8Array; keyframe: boolean }
  | { kind: 'ended' };

interface Props {
  device: string;
  broadcastTargets: string[];
  /** Stream configuration — cards should pass low-res preview settings,
   *  the standalone control window should pass the device's effective config.
   *  Any change triggers a stop-and-restart so the new config takes effect. */
  config: StreamConfig;
  className?: string;
  interactive?: boolean;
  onSizeReady?: (w: number, h: number) => void;
  onListenerReady?: () => void;
  /** Report stream start failures (and recovery) to the owner. */
  onErrorChange?: (error: MirrorFailure | null) => void;
  /** Increment to force a fresh stream start (explicit retry). */
  retryTick?: number;
}

function DeviceStream({
  device,
  broadcastTargets,
  config,
  className = '',
  interactive = true,
  onSizeReady,
  onListenerReady,
  onErrorChange,
  retryTick = 0,
}: Props) {
  const canvasRef = React.useRef<HTMLCanvasElement>(null);
  const pendingFrameRef = React.useRef<VideoFrame | null>(null);
  const rafRef = React.useRef<number>(0);
  const tauri = useTauriClient();
  const { t } = useI18n();
  const [size, setSize] = React.useState<{ w: number; h: number }>({ w: 0, h: 0 });
  const [preempted, setPreempted] = React.useState(false);
  // Surface start_mirror_stream failures in the DOM. Prior to this the
  // catch below was a bare `console.error`, so a failed mirror left the
  // card stuck on the "正在连接..." placeholder forever with no signal
  // to the user (or to e2e specs) that anything was wrong. `kind`
  // carries the Rust AppErrorKind for callers/tests that want to
  // branch on the failure category without parsing the message.
  const [error, setError] = React.useState<MirrorFailure | null>(null);
  // Bumped whenever we want to force a fresh start attempt (e.g. after a
  // stream-released event indicates the higher-priority consumer is gone).
  const [restartTick, setRestartTick] = React.useState(0);

  // Serialize config so any change (deep or shallow) triggers a fresh
  // start/stop cycle. Memoized so that the value is only recomputed
  // when `config` changes reference (parent must pass a stable object
  // or PREVIEW_CONFIG constant to avoid spurious restarts).
  const configKey = React.useMemo(() => JSON.stringify(config), [config]);

  React.useEffect(() => {
    if (!canvasRef.current) return;
    const canvas = canvasRef.current;
    // `desynchronized: true` lets the browser composite the canvas on a
    // separate thread from the main JS thread, reducing input latency and
    // eliminating frame-rate coupling to the main render loop.
    // `willReadFrequently: false` (the default) is the right choice here
    // because we only write via drawImage; we never read pixels back.
    const ctx = canvas.getContext('2d', { desynchronized: true });
    if (!ctx) return;

    let cancelled = false;
    let decoder: VideoDecoder | null = null;
    // Local flag — once we know we were preempted, ignore any late frames
    // that might still arrive on the (already-obsolete) Channel.
    let preemptedLocal = false;
    // Backpressure state: last time we asked the encoder for a keyframe.
    let lastKeyframeRequest = 0;

    setPreempted(false);
    // Clear any lingering error from a previous session so a
    // config/device/restart-tick change gets a fresh chance to succeed.
    setError(null);
    onErrorChange?.(null);

    const teardown = () => {
      // Rust side detects Channel drop and exits the read loop on its own,
      // but we still need to invoke stop_device_stream to reap the
      // scrcpy-server process and remove the adb forward.
      tauri.stopDeviceStream(device).catch(() => { /* device may already be gone */ });
      if (decoder && decoder.state !== 'closed') {
        try { decoder.close(); } catch { /* already closed */ }
      }
      decoder = null;
      cancelAnimationFrame(rafRef.current);
      rafRef.current = 0;
      if (moveRafRef.current !== 0) {
        cancelAnimationFrame(moveRafRef.current);
        moveRafRef.current = 0;
      }
      pendingMoveRef.current = null;
      pendingFrameRef.current?.close();
      pendingFrameRef.current = null;
    };

    decoder = new VideoDecoder({
      output: (frame) => {
        pendingFrameRef.current?.close();
        pendingFrameRef.current = frame;
        if (rafRef.current === 0) {
          rafRef.current = requestAnimationFrame(() => {
            rafRef.current = 0;
            const f = pendingFrameRef.current;
            if (f) {
              ctx.drawImage(f, 0, 0, canvas.width, canvas.height);
              f.close();
              pendingFrameRef.current = null;
            }
          });
        }
      },
      error: (e) => console.error('[DeviceStream] decoder error', e),
    });
    // avc1.640034 = H.264 High Profile Level 5.2 — broad enough to accept
    // Baseline/Main/High output from any common Android hardware encoder.
    // avc1.42001f (Baseline 3.1) caused WKWebView to silently reject frames
    // from Main/High Profile encoders (different encoders at different bitrates).
    decoder.configure({ codec: 'avc1.640034', optimizeForLatency: true });

    const channel = new Channel<FramePayload>();
    channel.onmessage = (msg) => {
      if (cancelled || preemptedLocal) return;
      if (msg.kind === 'meta') {
        setSize({ w: msg.width, h: msg.height });
        onSizeReady?.(msg.width, msg.height);
        return;
      }
      if (msg.kind === 'ended') {
        // Another consumer (typically the standalone control window) took
        // over this device. Stop decoding and show a placeholder — a
        // `stream-released` event will trigger a restart when they're done.
        preemptedLocal = true;
        setPreempted(true);
        if (decoder && decoder.state !== 'closed') {
          try { decoder.close(); } catch { /* already closed */ }
        }
        decoder = null;
        // Do NOT invoke stop_device_stream here — we didn't stop it; someone
        // else took over. The `MirrorState` map no longer references us.
        return;
      }
      if (!decoder || decoder.state === 'closed') return;
      // Backpressure: when the decoder queue is backed up, drop delta
      // frames instead of letting them pile up in the IPC channel. A
      // keyframe always goes through and resynchronises the stream. Ask
      // the server for a fresh keyframe, but no more than once per 500 ms
      // so a slow decoder can't flood the control channel with resets.
      if (!msg.keyframe && decoder.decodeQueueSize > 4) {
        const now = performance.now();
        if (now - lastKeyframeRequest >= 500) {
          lastKeyframeRequest = now;
          tauri.resetDeviceVideo(device).catch(() => { /* stream may be ending */ });
        }
        return;
      }
      if (msg.keyframe) lastKeyframeRequest = 0;
      // msg.kind === 'frame'. Tauri may deliver `data` as a plain number[]
      // (JSON path) or as a Uint8Array (binary path). Normalize.
      const bytes = msg.data instanceof Uint8Array ? msg.data : new Uint8Array(msg.data);
      try {
        decoder.decode(new EncodedVideoChunk({
          type: msg.keyframe ? 'key' : 'delta',
          timestamp: performance.now() * 1000,
          data: bytes,
        }));
      } catch (e) {
        console.warn('[DeviceStream] decode error', e);
      }
    };

    tauri.startMirrorStream(device, config, channel)
      .then(([w, h]) => {
        if (cancelled) return;
        if (w > 0 && h > 0) {
          setSize({ w, h });
          onSizeReady?.(w, h);
        }
        onListenerReady?.();
      })
      .catch(e => {
        if (cancelled) return;
        console.error('[DeviceStream] start_mirror_stream failed:', e);
        // Surface the failure in the DOM. Before this catch was
        // silent, so callers only found out via the browser console
        // — the card stayed on "正在连接..." indefinitely. The
        // e2e spec (`mirror.spec.ts`) asserts on `data-error-kind`.
        const kind = isAppError(e) ? e.kind : 'other';
        const failure: MirrorFailure = { kind, message: appErrorMessage(e) };
        setError(failure);
        onErrorChange?.(failure);
      });

    return () => {
      cancelled = true;
      teardown();
    };
    // configKey drives restart on config change. restartTick drives restart
    // on stream-released (auto-recover after preemption); retryTick drives
    // explicit retries. `onErrorChange` is intentionally omitted: callers
    // pass a stable callback, so including it would restart healthy streams.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [device, configKey, restartTick, retryTick]);

  // Listen for stream-released globally. When our device is released by
  // whoever preempted us, bump restartTick to re-run the start effect.
  React.useEffect(() => subscribeShared<string>('stream-released', (payload) => {
    if (payload === device) {
      // Only rearm if we were actually preempted. Otherwise this event is
      // just noise (someone else's stop_device_stream on the same device).
      setPreempted(prev => {
        if (prev) setRestartTick(t => t + 1);
        return prev;
      });
    }
  }), [device]);

  // Listen for unexpected stream death (TCP drop, server crash). Only restart
  // if we are the active consumer (not preempted) — a preempted card preview
  // should wait for stream-released from the window that took over.
  React.useEffect(() => subscribeShared<string>('stream-died', (payload) => {
    if (payload === device) {
      setPreempted(prev => {
        if (!prev) setRestartTick(t => t + 1);
        return prev;
      });
    }
  }), [device]);

  const toDeviceCoords = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = canvasRef.current!.getBoundingClientRect();
    const x = (e.clientX - rect.left) / rect.width;
    const y = (e.clientY - rect.top) / rect.height;
    return { x, y };
  };

  // `GroupInputEvent` is generated from the Rust `#[serde(tag = "type")]`
  // enum, so a typo in `type` or a missing field is now a compile error
  // instead of a silently dropped group-control input.
  const broadcast = (event: GroupInputEvent) => {
    tauri.broadcastInput(broadcastTargets, event).catch(console.error);
  };

  const isPointerDown = React.useRef(false);
  // Mouse moves arrive at 60-120 Hz. Sending one IPC per event (and
  // fanning it out to every target) saturates the 64-slot broadcast
  // channel, so keep only the latest coordinate per animation frame.
  const pendingMoveRef = React.useRef<{ x: number; y: number } | null>(null);
  const moveRafRef = React.useRef<number>(0);

  const flushMove = () => {
    moveRafRef.current = 0;
    const coords = pendingMoveRef.current;
    pendingMoveRef.current = null;
    if (coords) broadcast({ type: 'TouchMove', ...coords });
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (e.button !== 0) return;
    isPointerDown.current = true;
    broadcast({ type: 'TouchDown', ...toDeviceCoords(e) });
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!isPointerDown.current) return;
    pendingMoveRef.current = toDeviceCoords(e);
    if (moveRafRef.current === 0) {
      moveRafRef.current = requestAnimationFrame(flushMove);
    }
  };

  const handleMouseUp = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!isPointerDown.current) return;
    isPointerDown.current = false;
    // Send the final position before UP so the follower ends where the
    // user released, not one frame earlier.
    if (moveRafRef.current !== 0) {
      cancelAnimationFrame(moveRafRef.current);
      flushMove();
    }
    broadcast({ type: 'TouchUp', ...toDeviceCoords(e) });
  };

  const handleMouseLeave = () => {
    if (!isPointerDown.current) return;
    isPointerDown.current = false;
    if (moveRafRef.current !== 0) {
      cancelAnimationFrame(moveRafRef.current);
      flushMove();
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    e.preventDefault();
    const keyMap: Record<string, string> = {
      Enter: 'ENTER', Backspace: 'BACK', Home: 'HOME', Escape: 'BACK',
      VolumeUp: 'VOLUME_UP', VolumeDown: 'VOLUME_DOWN',
    };
    const mapped = keyMap[e.key];
    if (mapped) {
      broadcast({ type: 'Key', keycode: mapped });
    } else if (e.key.length === 1) {
      broadcast({ type: 'Text', text: e.key });
    }
  };

  return (
    <div className={`relative w-full h-full flex items-center justify-center bg-black ${className}`}>
      <canvas
        ref={canvasRef}
        width={size.w || 1080}
        height={size.h || 1920}
        tabIndex={interactive ? 0 : -1}
        className={`max-w-full max-h-full object-contain outline-none ${interactive ? 'cursor-crosshair' : ''}`}
        style={{ aspectRatio: size.w && size.h ? `${size.w}/${size.h}` : '9/16' }}
        onMouseDown={interactive ? handleMouseDown : undefined}
        onMouseMove={interactive ? handleMouseMove : undefined}
        onMouseUp={interactive ? handleMouseUp : undefined}
        onMouseLeave={interactive ? handleMouseLeave : undefined}
        onKeyDown={interactive ? handleKeyDown : undefined}
      />
      {error && (
        <div
          data-testid="mirror-error"
          data-error-kind={error.kind}
          className="absolute inset-0 flex flex-col items-center justify-center bg-red-950/70 backdrop-blur-sm text-center px-3 pointer-events-none"
        >
          <div
            className="text-red-100 text-xs font-bold tracking-wider"
            style={{ textShadow: '0 1px 3px rgba(0,0,0,0.9), 0 0 8px rgba(0,0,0,0.7)' }}
          >
            {t('multi.deviceCard.mirrorFailedTitle')}
          </div>
          <div
            className="text-red-100/90 text-[10px] mt-1 line-clamp-3 break-words"
            style={{ textShadow: '0 1px 2px rgba(0,0,0,0.9)' }}
          >
            {error.message}
          </div>
        </div>
      )}
      {!error && preempted && (
        <div className="absolute inset-0 flex flex-col items-center justify-center bg-black/40 backdrop-blur-sm text-center px-3 pointer-events-none">
          <div className="text-white text-xs font-bold tracking-wider" style={{ textShadow: '0 1px 3px rgba(0,0,0,0.9), 0 0 8px rgba(0,0,0,0.7)' }}>
            控制窗口使用中
          </div>
          <div className="text-white/90 text-[10px] mt-1" style={{ textShadow: '0 1px 2px rgba(172, 33, 33, 0.9)' }}>
            关闭后自动恢复
          </div>
        </div>
      )}
      {!error && !preempted && size.w === 0 && (
        <div className="absolute inset-0 flex items-center justify-center text-zinc-500 text-xs">
          正在连接...
        </div>
      )}
    </div>
  );
}

// React.memo prevents re-renders when props haven't changed (stable refs from parent).
// The key dep for the stream useEffect is configKey/restartTick/device — not the component.
export default React.memo(DeviceStream);

/** Hardcoded low-res preview settings — used by DeviceCard for grid thumbnails. */
export const PREVIEW_CONFIG: StreamConfig = {
  maxSize: 480,
  maxFps: 15,
  bitrate: 2, // 2 Mbps — 1 Mbps was too low; some hardware encoders fail to init
};
