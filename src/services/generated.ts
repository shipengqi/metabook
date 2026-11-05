/**
 * Bridge between the ts-rs generated type names and the public
 * `TauriClient` type names.
 *
 * `npm run gen:ts` derives TypeScript declarations from the Rust wire
 * structs in `src-tauri/src/commands/wire.rs` and the `GroupInputEvent`
 * enum in `src-tauri/src/commands/mirror.rs`. Generated files keep their
 * Rust names; this module re-exports them under the names the frontend
 * has always used, so no consumer needs to change and
 * `docs/ipc-surface.md` stays accurate.
 *
 * DO NOT edit `src/types/generated/*.ts` by hand. CI regenerates them and
 * fails on any diff. `AppError`, `FramePayload`, `DeviceStreamConfig` and
 * the API-key types remain hand-written on purpose — see
 * `docs/ipc-surface.md` ("Generated TypeScript types").
 */

export type { BinaryStatus } from '../types/generated/BinaryStatus';
export type { DevicesOk as DevicesResponse } from '../types/generated/DevicesOk';
export type { MdnsService } from '../types/generated/MdnsService';
export type { MdnsOk as MdnsResponse } from '../types/generated/MdnsOk';
export type { AdbOk as AdbResult } from '../types/generated/AdbOk';
export type { AdbShellOk as AdbCommandResult } from '../types/generated/AdbShellOk';
export type { TerminalOk as TerminalCommandResult } from '../types/generated/TerminalOk';
export type { ScrcpyOptionsOk as ScrcpyOptionsResult } from '../types/generated/ScrcpyOptionsOk';
export type { DriverEntry as RenderDriverEntry } from '../types/generated/DriverEntry';
export type { RenderDriversOk as RenderDriverSupport } from '../types/generated/RenderDriversOk';
export type { GroupInputEvent } from '../types/generated/GroupInputEvent';
