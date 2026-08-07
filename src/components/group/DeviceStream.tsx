import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

interface Props {
  device: string;
  broadcastTargets: string[];
  width: number;
  height: number;
  className?: string;
  interactive?: boolean;
  onListenerReady?: () => void;
}

interface MirrorFramePayload {
  device: string;
  data: string;
  keyframe: boolean;
}

export default function DeviceStream({
  device,
  broadcastTargets,
  width,
  height,
  className = '',
  interactive = true,
  onListenerReady,
}: Props) {
  const canvasRef = React.useRef<HTMLCanvasElement>(null);
  const decoderRef = React.useRef<VideoDecoder | null>(null);
  const isPointerDown = React.useRef(false);
  const pendingFrameRef = React.useRef<VideoFrame | null>(null);
  const rafRef = React.useRef<number>(0);

  React.useEffect(() => {
    if (!canvasRef.current) return;
    const canvas = canvasRef.current;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    console.log('[DeviceStream] init decoder for device:', device);

    const decoder = new VideoDecoder({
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

    decoder.configure({ codec: 'avc1.42001f', optimizeForLatency: true });
    console.log('[DeviceStream] decoder configured, state:', decoder.state);
    decoderRef.current = decoder;

    let frameCount = 0;
    let unlisten: UnlistenFn | null = null;
    listen<MirrorFramePayload>('mirror-frame', (event) => {
      if (event.payload.device !== device) return;
      if (decoder.state === 'closed') return;
      frameCount++;
      if (frameCount <= 5 || frameCount % 60 === 0) {
        console.log(`[DeviceStream] frame #${frameCount} keyframe=${event.payload.keyframe} size=${event.payload.data.length} decoder=${decoder.state}`);
      }
      const raw = atob(event.payload.data);
      const data = new Uint8Array(raw.length);
      for (let i = 0; i < raw.length; i++) data[i] = raw.charCodeAt(i);
      try {
        decoder.decode(new EncodedVideoChunk({
          type: event.payload.keyframe ? 'key' : 'delta',
          timestamp: performance.now() * 1000,
          data,
        }));
      } catch (e) {
        console.warn('[DeviceStream] decode error', e);
      }
    }).then(fn => {
      unlisten = fn;
      console.log('[DeviceStream] listener registered, calling onListenerReady');
      onListenerReady?.();
    });

    return () => {
      console.log('[DeviceStream] cleanup device:', device, 'frames received:', frameCount);
      unlisten?.();
      if (decoder.state !== 'closed') decoder.close();
      decoderRef.current = null;
      cancelAnimationFrame(rafRef.current);
      rafRef.current = 0;
      pendingFrameRef.current?.close();
      pendingFrameRef.current = null;
    };
  }, [device]);

  const toDeviceCoords = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = canvasRef.current!.getBoundingClientRect();
    const x = Math.round(((e.clientX - rect.left) / rect.width) * width);
    const y = Math.round(((e.clientY - rect.top) / rect.height) * height);
    return { x, y };
  };

  const broadcast = (event: object) => {
    invoke('broadcast_input', { devices: broadcastTargets, event }).catch(console.error);
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (e.button !== 0) return;
    isPointerDown.current = true;
    broadcast({ type: 'TouchDown', ...toDeviceCoords(e) });
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!isPointerDown.current) return;
    broadcast({ type: 'TouchMove', ...toDeviceCoords(e) });
  };

  const handleMouseUp = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!isPointerDown.current) return;
    isPointerDown.current = false;
    broadcast({ type: 'TouchUp', ...toDeviceCoords(e) });
  };

  const handleMouseLeave = () => {
    if (!isPointerDown.current) return;
    isPointerDown.current = false;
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
        width={width || 1080}
        height={height || 1920}
        tabIndex={interactive ? 0 : -1}
        className={`max-w-full max-h-full object-contain outline-none ${interactive ? 'cursor-crosshair' : ''}`}
        style={{ aspectRatio: width && height ? `${width}/${height}` : '9/16' }}
        onMouseDown={interactive ? handleMouseDown : undefined}
        onMouseMove={interactive ? handleMouseMove : undefined}
        onMouseUp={interactive ? handleMouseUp : undefined}
        onMouseLeave={interactive ? handleMouseLeave : undefined}
        onKeyDown={interactive ? handleKeyDown : undefined}
      />
      {width === 0 && (
        <div className="absolute inset-0 flex items-center justify-center text-zinc-500 text-xs">
          正在连接...
        </div>
      )}
    </div>
  );
}
