import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

interface Props {
  masterDevice: string;
  followerDevices: string[];
  width: number;
  height: number;
}

interface MirrorFramePayload {
  device: string;
  data: number[];
  keyframe: boolean;
}

export default function MasterCanvas({ masterDevice, followerDevices, width, height }: Props) {
  const canvasRef = React.useRef<HTMLCanvasElement>(null);
  const decoderRef = React.useRef<VideoDecoder | null>(null);
  const isPointerDown = React.useRef(false);
  const containerRef = React.useRef<HTMLDivElement>(null);

  // Initialize WebCodecs VideoDecoder and listen for mirror-frame events
  React.useEffect(() => {
    if (!canvasRef.current) return;
    const canvas = canvasRef.current;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const decoder = new VideoDecoder({
      output: (frame) => {
        ctx.drawImage(frame, 0, 0, canvas.width, canvas.height);
        frame.close();
      },
      error: (e) => console.error('[MasterCanvas] decoder error', e),
    });

    decoder.configure({
      codec: 'avc1.42001f',
      optimizeForLatency: true,
    });
    decoderRef.current = decoder;

    let unlisten: UnlistenFn | null = null;
    listen<MirrorFramePayload>('mirror-frame', (event) => {
      if (event.payload.device !== masterDevice) return;
      if (decoder.state === 'closed') return;
      const data = new Uint8Array(event.payload.data);
      try {
        decoder.decode(new EncodedVideoChunk({
          type: event.payload.keyframe ? 'key' : 'delta',
          timestamp: performance.now() * 1000,
          data,
        }));
      } catch (e) {
        console.warn('[MasterCanvas] decode error', e);
      }
    }).then(fn => { unlisten = fn; });

    return () => {
      unlisten?.();
      if (decoder.state !== 'closed') decoder.close();
      decoderRef.current = null;
    };
  }, [masterDevice]);

  // Convert canvas coordinates to device pixel coordinates
  const toDeviceCoords = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = canvasRef.current!.getBoundingClientRect();
    const x = Math.round(((e.clientX - rect.left) / rect.width) * width);
    const y = Math.round(((e.clientY - rect.top) / rect.height) * height);
    return { x, y };
  };

  const broadcast = (event: object) => {
    // Always include master itself — the master canvas IS the interaction surface
    const targets = [masterDevice, ...followerDevices];
    invoke('broadcast_input', { devices: targets, event }).catch(console.error);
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
    // No coordinates available on leave; send a TouchUp at last known position is not needed
    // since scrcpy will auto-cancel the touch after a brief timeout
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    e.preventDefault();
    // Map common keys to scrcpy keycodes first; fall back to InjectText for printable chars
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
    <div ref={containerRef} className="relative w-full h-full flex items-center justify-center bg-black">
      <canvas
        ref={canvasRef}
        width={width}
        height={height}
        tabIndex={0}
        className="max-w-full max-h-full object-contain cursor-crosshair outline-none"
        style={{ aspectRatio: `${width}/${height}` }}
        onMouseDown={handleMouseDown}
        onMouseMove={handleMouseMove}
        onMouseUp={handleMouseUp}
        onMouseLeave={handleMouseLeave}
        onKeyDown={handleKeyDown}
      />
      {width === 0 && (
        <div className="absolute inset-0 flex items-center justify-center text-zinc-500 text-sm">
          正在连接视频流...
        </div>
      )}
    </div>
  );
}
