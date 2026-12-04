import { invoke } from "@tauri-apps/api/core";

/** 引擎快照，字段与 `if_core::Snapshot` 一一对应（Rust 侧 serde camelCase）。 */
export interface Snapshot {
  rev: number;
  realTimeMs: number;
  tick: number;
  gameSeconds: number;
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  era: string;
  paused: boolean;
  uptimeSec: number;
  tickIntervalMs: number;
  engineThread: string;
}

export interface EngineStatus {
  running: boolean;
  paused: boolean;
  rev: number;
  tick: number;
  uptimeSec: number;
  background: boolean;
  tickIntervalMs: number;
  engineThread: string;
}

/** 拉取快照；`sinceRev` 与当前版本相同时返回 null（跳过重绘）。 */
export const fetchSnapshot = (sinceRev: number) =>
  invoke<Snapshot | null>("state_snapshot", { sinceRev });

export const fetchStatus = () => invoke<EngineStatus>("engine_status");

export const setPaused = (paused: boolean) => invoke<boolean>("engine_pause", { paused });

export const hideWindow = () => invoke<void>("window_hide");

export const quitApp = () => invoke<void>("app_quit");
