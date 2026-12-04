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

/** 一行资源（`if_core::snapshot::ResourceView`）。 */
export interface ResourceView {
  id: string;
  name: string;
  unit: string;
  amount: string;
  capacity: string;
  ratePerSec: string;
  unitValue: string;
  trend: "up" | "down" | "flat";
}

/** 一行建筑（`if_core::snapshot::BuildingView`）。 */
export interface RegionCountView {
  regionId: string;
  regionName: string;
  count: number;
}

export interface BuildingView {
  defId: string;
  name: string;
  tier: number;
  level: number;
  count: number;
  enabled: boolean;
  regions: RegionCountView[];
  outputPerSec: string;
  buildCost: string;
  upgradeCost: string;
  maxLevel: number;
  maxCount: number;
}

/** 瓶颈告警（`if_core::analysis::Alert`）。 */
export interface Alert {
  id: string;
  kind: string;
  severity: "error" | "warn" | "info";
  message: string;
}

/** 生产链节点（`if_core::analysis::ChainNode`）。 */
export interface ChainNode {
  id: string;
  label: string;
  kind: "resource" | "recipe";
  amount: string;
  rate: string;
  tier: number;
}

/** 生产链边。 */
export interface ChainEdge {
  from: string;
  to: string;
  rate: string;
}

export interface ChainGraph {
  nodes: ChainNode[];
  edges: ChainEdge[];
}

/** 科技候选（`if_core::snapshot::TechOptionView`）。 */
export interface TechOptionView {
  id: string;
  name: string;
  branch: string;
  tier: number;
  cost: string;
  timeSec: number;
  effects: string[];
  affordable: boolean;
}

export interface ActiveResearchView {
  id: string;
  name: string;
  progress: number;
  timeSec: number;
}

export interface ResearchView {
  researched: number;
  total: number;
  active: ActiveResearchView | null;
  queue: string[];
  available: TechOptionView[];
}

export interface MarketRowView {
  res: string;
  name: string;
  price: string;
  sold: string;
}

export interface OrderView {
  id: number;
  res: string;
  name: string;
  amount: string;
  unitPrice: string;
  total: string;
  expiresInSec: number;
}

export interface RuleView {
  id: string;
  resource: string;
  threshold: string;
  cooldownSec: number;
  enabled: boolean;
}

export interface ActionView {
  atSec: number;
  ruleId: string;
  resource: string;
  amount: string;
  total: string;
}

export interface AutomationView {
  enabled: boolean;
  rules: RuleView[];
  actions: ActionView[];
}

export interface PrestigeLayerView {
  id: string;
  name: string;
  currency: string;
  reward: string;
  resets: string[];
  keeps: string[];
}

export interface PermanentView {
  id: string;
  name: string;
  level: number;
  maxLevel: number;
  currency: string;
  cost: string;
  effect: string;
}

export interface HeritageView {
  id: string;
  name: string;
  selected: boolean;
  effect: string;
}

export interface HistoryView {
  layer: string;
  year: number;
  reward: string;
}

export interface CivilizationView {
  level: number;
  levelName: string;
  productionBonus: string;
  lifetimeRevenue: string;
  nextThreshold: string;
  peakEra: number;
  shards: string;
  civPoints: string;
  cosmicPoints: string;
  prestigeCount: number;
  heritagePicks: number;
  layers: PrestigeLayerView[];
  permanent: PermanentView[];
  heritage: HeritageView[];
  history: HistoryView[];
}

export interface PrestigePreview {
  layer: string;
  name: string;
  currency: string;
  reward: string;
  resets: string[];
  keeps: string[];
  peakEra: number;
  heritagePicks: number;
}

export type AiObjective = "growth" | "cash" | "research";

export interface AiDecisionView {
  atSec: number;
  objective: AiObjective;
  action: string;
  reason: string;
  inputsHash: number;
}

export interface AiView {
  enabled: boolean;
  objective: AiObjective;
  decisions: AiDecisionView[];
}

export interface RegionView {
  id: string;
  name: string;
  description: string;
  eraRequirement: number;
  cost: string;
  productionBonus: string;
  logistics: string;
  unlocked: boolean;
  available: boolean;
}

export interface RegionsView {
  currentEra: number;
  capacity: string;
  load: string;
  regions: RegionView[];
}

export interface ProducedView {
  res: string;
  name: string;
  amount: string;
}

export interface AnnualReportView {
  year: number;
  era: number;
  money: string;
  revenue: string;
  prestiges: number;
  produced: ProducedView[];
}

export interface ArchiveEventView {
  atSec: number;
  year: number;
  kind: string;
  message: string;
}

export interface MonumentView {
  id: string;
  year: number;
  name: string;
  description: string;
}

export interface ArchiveView {
  totalReports: number;
  totalEvents: number;
  recentReports: AnnualReportView[];
  recentEvents: ArchiveEventView[];
  monuments: MonumentView[];
}

/** 原始年度报告（`archive_page` 命令返回值，`produced` 为资源 id → 数量）。 */
export interface AnnualReportRaw {
  year: number;
  era: number;
  money: string;
  revenue: string;
  produced: Record<string, string>;
  prestiges: number;
}

/** 自动化规则输入（与 Rust `AutomationRule` 对应）。 */
export interface AutomationRuleInput {
  id: string;
  resource: string;
  threshold: string;
  cooldownSec: number;
  enabled: boolean;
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
  money: string;
  resources: ResourceView[];
  buildings: BuildingView[];
  alerts: Alert[];
  chain: ChainGraph;
  research: ResearchView;
  market: MarketRowView[];
  orders: OrderView[];
  automation: AutomationView;
  civilization: CivilizationView;
  ai: AiView;
  regions: RegionsView;
  archive: ArchiveView;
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
  offlineProduced: [string, string][];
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

/** 建造建筑；`regionId` 省略时进入默认区域。 */
export const buildBuilding = (defId: string, count: number, regionId?: string) =>
  invoke<Ack>("building_build", { defId, count, regionId: regionId ?? null });

/** 升级建筑。 */
export const upgradeBuilding = (defId: string) => invoke<Ack>("building_upgrade", { defId });

/** 启用 / 停用建筑。 */
export const toggleBuilding = (defId: string, enabled: boolean) =>
  invoke<Ack>("building_toggle", { defId, enabled });

/** 卖出资源；不传 `amount` 表示全部库存。 */
export const sellResource = (res: string, amount?: string) =>
  invoke<Ack>("market_sell", { res, amount: amount ?? null });

/** 接受市场订单。 */
export const marketOrderAccept = (orderId: number) =>
  invoke<Ack>("market_order_accept", { orderId });

/** 科技研究入队。 */
export const researchEnqueue = (techId: string) =>
  invoke<Ack>("research_enqueue", { techId });

/** 取消研究。 */
export const researchCancel = (techId: string) =>
  invoke<Ack>("research_cancel", { techId });

/** 新增/更新自动化规则。 */
export const automationUpsert = (rule: AutomationRuleInput) =>
  invoke<Ack>("automation_upsert", { rule });

/** 删除自动化规则。 */
export const automationDelete = (ruleId: string) =>
  invoke<Ack>("automation_delete", { ruleId });

/** 自动化总开关。 */
export const automationToggle = (enabled: boolean) =>
  invoke<Ack>("automation_toggle", { enabled });

/** 转生预览。 */
export const prestigePreview = (layer: string) =>
  invoke<PrestigePreview>("prestige_preview", { layer });

/** 执行转生（不可逆）。 */
export const prestigeExecute = (layer: string, heritage: string[]) =>
  invoke<Ack>("prestige_execute", { layer, heritage });

/** 购买一级永久科技。 */
export const permanentBuy = (id: string) => invoke<Ack>("permanent_buy", { id });

/** AI 开关。 */
export const aiToggle = (enabled: boolean) => invoke<Ack>("ai_toggle", { enabled });

/** AI 目标。 */
export const aiObjective = (objective: AiObjective) =>
  invoke<Ack>("ai_objective", { objective });

/** 解锁区域。 */
export const regionUnlock = (id: string) => invoke<Ack>("region_unlock", { id });

/** 分页读取年度报告。 */
export const archivePage = (offset: number, limit: number) =>
  invoke<AnnualReportRaw[]>("archive_page", { offset, limit });

/** 导出存档为十六进制文本。 */
export const saveExport = () => invoke<string>("save_export");

/** 从十六进制文本导入存档。 */
export const saveImport = (hex: string) => invoke<Ack>("save_import", { hex });

export const hideWindow = () => invoke<void>("window_hide");

export const quitApp = () => invoke<void>("app_quit");
