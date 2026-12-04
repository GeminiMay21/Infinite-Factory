import { defineStore } from "pinia";
import { ref, shallowRef } from "vue";

import {
  aiObjective as invokeAiObjective,
  aiToggle as invokeAiToggle,
  archivePage as invokeArchivePage,
  automationDelete as invokeAutomationDelete,
  automationToggle as invokeAutomationToggle,
  automationUpsert as invokeAutomationUpsert,
  buildBuilding as invokeBuild,
  fetchBootReport,
  fetchSnapshot,
  fetchStatus,
  marketOrderAccept as invokeMarketOrderAccept,
  permanentBuy as invokePermanentBuy,
  prestigeExecute as invokePrestigeExecute,
  prestigePreview as invokePrestigePreview,
  regionUnlock as invokeRegionUnlock,
  researchCancel as invokeResearchCancel,
  researchEnqueue as invokeResearchEnqueue,
  saveExport as invokeSaveExport,
  saveImport as invokeSaveImport,
  saveNow as invokeSaveNow,
  sellResource as invokeSell,
  setPaused,
  setSpeed,
  toggleBuilding as invokeToggle,
  upgradeBuilding as invokeUpgrade,
  type Ack,
  type AiObjective,
  type AnnualReportRaw,
  type AutomationRuleInput,
  type BootReport,
  type EngineStatus,
  type PrestigePreview,
  type Snapshot,
} from "../api/ipc";

/** 前台轮询间隔：4 Hz，人眼无感且足够平滑。 */
const FOREGROUND_MS = 250;
/** 后台（窗口隐藏/最小化）间隔：降低 CPU 占用。 */
const BACKGROUND_MS = 1000;

export const useEngineStore = defineStore("engine", () => {
  const snapshot = shallowRef<Snapshot | null>(null);
  const status = shallowRef<EngineStatus | null>(null);
  const boot = shallowRef<BootReport | null>(null);
  const connected = ref(false);
  const lastError = ref<string | null>(null);
  /** 每次收到新快照自增，用来驱动"心跳"指示灯。 */
  const heartbeat = ref(0);
  /** 最近一次成功同步的本机时间。 */
  const syncedAt = ref(0);
  /** 最近一次手动存档的时间（本地时间戳）。 */
  const lastManualSave = ref(0);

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
    void refreshBootReport();
  }

  function stop(): void {
    running = false;
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  async function refreshBootReport(): Promise<void> {
    try {
      boot.value = await fetchBootReport();
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
  }

  /** 统一的命令失败提示：把错误码翻译成可读文案。 */
  function describe(ack: Ack): string | null {
    if (ack.ok) return null;
    switch (ack.code) {
      case "E_INVALID":
        return "该操作在当前状态下不可用";
      case "E_FUNDS":
        return "资金不足";
      case "E_MATERIAL":
        return "材料不足";
      case "E_CAPACITY":
        return "已达数量或等级上限";
      case "E_SAVE":
        return "存档写入失败，请查看日志";
      case "E_ENGINE":
        return "引擎未响应，请稍后重试";
      default:
        return "操作被拒绝";
    }
  }

  async function runAction(action: Promise<Ack>): Promise<void> {
    try {
      const ack = await action;
      const problem = describe(ack);
      if (problem) lastError.value = problem;
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
    await poll();
  }

  async function setPausedState(paused: boolean): Promise<void> {
    try {
      const ack = await setPaused(paused);
      const problem = describe(ack);
      if (problem) lastError.value = problem;
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
    await poll();
  }

  async function togglePause(): Promise<void> {
    await setPausedState(!(snapshot.value?.paused ?? false));
  }

  async function changeSpeed(speed: number): Promise<void> {
    try {
      const ack = await setSpeed(speed);
      const problem = describe(ack);
      if (problem) lastError.value = problem;
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
    await poll();
  }

  async function saveNow(): Promise<void> {
    try {
      const ack = await invokeSaveNow();
      const problem = describe(ack);
      if (problem) {
        lastError.value = problem;
      } else {
        lastManualSave.value = Date.now();
      }
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
    }
    await poll();
  }

  async function buildBuilding(
    defId: string,
    count = 1,
    regionId?: string,
  ): Promise<void> {
    await runAction(invokeBuild(defId, count, regionId));
  }

  async function upgradeBuilding(defId: string): Promise<void> {
    await runAction(invokeUpgrade(defId));
  }

  async function toggleBuilding(defId: string, enabled: boolean): Promise<void> {
    await runAction(invokeToggle(defId, enabled));
  }

  async function sellResource(res: string, amount?: string): Promise<void> {
    await runAction(invokeSell(res, amount));
  }

  async function acceptOrder(orderId: number): Promise<void> {
    await runAction(invokeMarketOrderAccept(orderId));
  }

  async function enqueueResearch(techId: string): Promise<void> {
    await runAction(invokeResearchEnqueue(techId));
  }

  async function cancelResearch(techId: string): Promise<void> {
    await runAction(invokeResearchCancel(techId));
  }

  async function saveRule(rule: AutomationRuleInput): Promise<void> {
    await runAction(invokeAutomationUpsert(rule));
  }

  async function deleteRule(ruleId: string): Promise<void> {
    await runAction(invokeAutomationDelete(ruleId));
  }

  async function setAutomation(enabled: boolean): Promise<void> {
    await runAction(invokeAutomationToggle(enabled));
  }

  async function previewPrestige(layer: string): Promise<PrestigePreview | null> {
    try {
      return await invokePrestigePreview(layer);
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
      return null;
    }
  }

  async function executePrestige(layer: string, heritage: string[]): Promise<void> {
    await runAction(invokePrestigeExecute(layer, heritage));
  }

  async function buyPermanent(id: string): Promise<void> {
    await runAction(invokePermanentBuy(id));
  }

  async function setAiEnabled(enabled: boolean): Promise<void> {
    await runAction(invokeAiToggle(enabled));
  }

  async function setAiObjective(objective: AiObjective): Promise<void> {
    await runAction(invokeAiObjective(objective));
  }

  async function unlockRegion(id: string): Promise<void> {
    await runAction(invokeRegionUnlock(id));
  }

  async function archivePage(offset: number, limit: number): Promise<AnnualReportRaw[]> {
    try {
      return await invokeArchivePage(offset, limit);
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
      return [];
    }
  }

  async function exportSave(): Promise<string | null> {
    try {
      return await invokeSaveExport();
    } catch (error) {
      lastError.value = error instanceof Error ? error.message : String(error);
      return null;
    }
  }

  async function importSave(hex: string): Promise<void> {
    await runAction(invokeSaveImport(hex));
  }

  return {
    snapshot,
    status,
    boot,
    connected,
    lastError,
    heartbeat,
    syncedAt,
    lastManualSave,
    start,
    stop,
    refreshBootReport,
    togglePause,
    setPausedState,
    changeSpeed,
    saveNow,
    buildBuilding,
    upgradeBuilding,
    toggleBuilding,
    sellResource,
    acceptOrder,
    enqueueResearch,
    cancelResearch,
    saveRule,
    deleteRule,
    setAutomation,
    previewPrestige,
    executePrestige,
    buyPermanent,
    setAiEnabled,
    setAiObjective,
    unlockRegion,
    archivePage,
    exportSave,
    importSave,
  };
});
