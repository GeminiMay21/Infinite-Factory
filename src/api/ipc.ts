import { invoke } from "@tauri-apps/api/core";

/**
 * 存档状态投影（`if_core::save::SaveStatus`）。
 * 由存储线程维护、引擎随快照下发，前端只展示。
 */
export interface SaveStatus {
  enabled: boolean;
  saving: boolean;
  writes: number;
  lastOkMs: number;
  lastDurationMs: number;
  lastBytes: number;
  lastError: string | null;
}

/** 离线补算报告（`if_core::offline::OfflineReport`）。 */
export interface OfflineReport {
  awaySeconds: number;
  simulatedSeconds: number;
  capped: boolean;
  clockSkew: boolean;
  suspicious: boolean;
  fromGameSeconds: number;
  toGameSeconds: number;
  speed: number;
}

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
  eraId: string;
  eraName: string;
  eraIndex: number;
  paused: boolean;
  speed: number;
  playSeconds: number;
  uptimeSec: number;
  tickIntervalMs: number;
  engineThread: string;
  save: SaveStatus;
  offline: OfflineReport | null;
  schemaVersion: number;
}

/** 命令回执（`if_core::command::Ack`）。 */
export interface Ack {
  ok: boolean;
  rev: number;
  /** 失败时的机器可读错误码，例如 E_INVALID / E_SAVE。 */
  code?: string;
}

export interface EngineStatus {
  running: boolean;
  paused: boolean;
  rev: number;
  tick: number;
  year: number;
  eraName: string;
  speed: number;
  uptimeSec: number;
  background: boolean;
  tickIntervalMs: number;
  engineThread: string;
  saveWrites: number;
  lastSaveMs: number;
  saveError: string | null;
}

/** 启动报告（`infinite_factory_lib::BootReport`）：这次是从存档恢复还是新开。 */
export interface BootReport {
  dataDir: string;
  saveLoaded: boolean;
  recoveredFromBackup: boolean;
  recoveryReason: string | null;
  offline: OfflineReport | null;
  schemaVersion: number;
  logFile: string | null;
  startedAtMs: number;
}

/** 拉取快照；`sinceRev` 与当前版本相同时返回 null（跳过重绘）。 */
export const fetchSnapshot = (sinceRev: number) =>
  invoke<Snapshot | null>("state_snapshot", { sinceRev });

export const fetchStatus = () => invoke<EngineStatus>("engine_status");

export const fetchBootReport = () => invoke<BootReport>("boot_report");

export const setPaused = (paused: boolean) => invoke<Ack>("engine_pause", { paused });

export const setSpeed = (speed: number) => invoke<Ack>("engine_speed", { speed });

/** 手动存档：投递后立即返回，落盘结果通过快照的 `save` 状态体现。 */
export const saveNow = () => invoke<Ack>("save_now");

export const hideWindow = () => invoke<void>("window_hide");

export const quitApp = () => invoke<void>("app_quit");
