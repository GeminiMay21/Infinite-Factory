import { defineStore } from "pinia";
import { ref, shallowRef } from "vue";

import {
  fetchSnapshot,
  fetchStatus,
  setPaused,
  type EngineStatus,
  type Snapshot,
} from "../api/ipc";

/** 前台轮询间隔：4 Hz，人眼无感且足够平滑。 */
const FOREGROUND_MS = 250;
/** 后台（窗口隐藏/最小化）间隔：降低 CPU 占用。 */
const BACKGROUND_MS = 1000;

export const useEngineStore = defineStore("engine", () => {
  const snapshot = shallowRef<Snapshot | null>(null);
  const status = shallowRef<EngineStatus | null>(null);
  const connected = ref(false);
  const lastError = ref<string | null>(null);
  /** 每次收到新快照自增，用来驱动"心跳"指示灯。 */
  const heartbeat = ref(0);
  /** 最近一次成功同步的本机时间。 */
  const syncedAt = ref(0);

  let timer: ReturnType<typeof setTimeout> | null = null;
  let running = false;
  let rev = 0;

  async function poll(): Promise<void> {
    try {
      const next = await fetchSnapshot(rev);
      if (next) {
        snapshot.value = next;
        rev = next.rev;
        heartbeat.value += 1;
      }
      connected.value = true;
      syncedAt.value = Date.now();
      lastError.value = null;
    } catch (error) {
      connected.value = false;
      lastError.value = error instanceof Error ? error.message : String(error);
    }

    try {
      status.value = await fetchStatus();
    } catch {
      // 状态查询失败不影响快照主链路
    }
  }

  function schedule(): void {
    if (!running) return;
    const interval = document.hidden ? BACKGROUND_MS : FOREGROUND_MS;
    timer = setTimeout(async () => {
      await poll();
      schedule();
    }, interval);
  }

  function start(): void {
    if (running) return;
    running = true;
    void poll().then(schedule);
  }

  function stop(): void {
    running = false;
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  async function togglePause(): Promise<void> {
    const next = !(snapshot.value?.paused ?? false);
    try {
      await setPaused(next);
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
    await poll();
  }

  return {
    snapshot,
    status,
    connected,
    lastError,
    heartbeat,
    syncedAt,
    start,
    stop,
    togglePause,
  };
});
