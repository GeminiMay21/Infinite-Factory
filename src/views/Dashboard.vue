<script setup lang="ts">
import { computed, ref } from "vue";

import { hideWindow, quitApp } from "../api/ipc";
import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();

const SPEEDS = [1, 2, 5, 10];
const buildRegion = ref("factory");

const unlockedRegions = computed(() =>
  (engine.snapshot?.regions.regions ?? []).filter((region) => region.unlocked),
);

const snapshot = computed(() => engine.snapshot);
const save = computed(() => snapshot.value?.save ?? null);
const boot = computed(() => engine.boot);
const offline = computed(() => boot.value?.offline ?? null);
const paused = computed(() => Boolean(snapshot.value?.paused));

function formatDuration(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  if (hours > 0) return `${hours}h ${minutes}m`;
  if (minutes > 0) return `${minutes}m ${rest}s`;
  return `${rest}s`;
}

function formatClock(ms: number): string {
  if (!ms) return "——";
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

function trendLabel(trend: "up" | "down" | "flat"): string {
  if (trend === "up") return "▲ 增长";
  if (trend === "down") return "▼ 消耗";
  return "＝ 平衡";
}

const stats = computed(() => {
  const current = snapshot.value;
  const currentSave = save.value;
  return [
    {
      label: "游戏年份",
      value: current ? `第 ${current.year} 年` : "——",
      hint: current ? `${current.month} 月 ${current.day} 日 · ${current.eraName}` : "等待引擎快照",
    },
    {
      label: "累计游玩",
      value: current ? formatDuration(current.playSeconds) : "——",
      hint: "现实时间，含离线补算",
    },
    {
      label: "存档次数",
      value: currentSave ? currentSave.writes.toLocaleString("zh-CN") : "——",
      hint: currentSave?.lastOkMs ? `最近 ${formatClock(currentSave.lastOkMs)}` : "尚未落盘",
    },
    {
      label: "时间倍率",
      value: current ? `${current.speed}×` : "——",
      hint: "1 / 2 / 5 / 10 可切换",
    },
  ];
});

const storageRows = computed(() => {
  const currentBoot = boot.value;
  const currentSave = save.value;
  const report = offline.value;
  return [
    {
      name: "数据目录",
      value: currentBoot?.dataDir ?? "——",
      ok: Boolean(currentBoot),
    },
    {
      name: "启动来源",
      value: !currentBoot
        ? "——"
        : currentBoot.recoveredFromBackup
          ? "从备份恢复"
          : currentBoot.saveLoaded
            ? "读取存档"
            : "新游戏",
      ok: !currentBoot?.recoveredFromBackup,
    },
    {
      name: "离线补算",
      value: report
        ? `${formatDuration(report.awaySeconds)} → ${Math.floor(report.simulatedSeconds)} 游戏秒${
            report.capped ? "（已截断）" : ""
          }`
        : "无间隔",
      ok: !report || report.simulatedSeconds > 0,
    },
    {
      name: "存档结构",
      value: currentBoot ? `v${currentBoot.schemaVersion}` : "——",
      ok: true,
    },
    {
      name: "最近写盘",
      value: currentSave?.lastOkMs
        ? `${formatClock(currentSave.lastOkMs)} · ${currentSave.lastDurationMs}ms · ${currentSave.lastBytes}B`
        : "——",
      ok: !currentSave?.lastError,
    },
  ];
});

const diagnostics = computed(() => {
  const current = snapshot.value;
  return [
    {
      name: "引擎线程",
      value: current?.engineThread ?? "——",
      ok: Boolean(current),
    },
    {
      name: "节拍心跳",
      value: current ? `${current.tick.toLocaleString("zh-CN")} 次` : "——",
      ok: (current?.tick ?? 0) > 0,
    },
    {
      name: "快照版本",
      value: current ? `#${current.rev.toLocaleString("zh-CN")}` : "——",
      ok: (current?.rev ?? 0) > 0,
    },
    {
      name: "节拍模式",
      value: engine.status?.background ? "1 Hz（后台降频）" : "4 Hz（前台）",
      ok: true,
    },
    {
      name: "最近同步",
      value: engine.syncedAt ? formatClock(engine.syncedAt) : "——",
      ok: engine.connected,
    },
  ];
});

const saveTone = computed(() => {
  if (save.value?.lastError) return "error";
  if (save.value?.saving) return "busy";
  return "ok";
});

async function onTogglePause(): Promise<void> {
  await engine.togglePause();
}

async function onChangeSpeed(speed: number): Promise<void> {
  await engine.changeSpeed(speed);
}

async function onSaveNow(): Promise<void> {
  await engine.saveNow();
}

async function onHide(): Promise<void> {
  await hideWindow();
}

async function onQuit(): Promise<void> {
  const confirmed = window.confirm("完全退出会先写入存档，然后停止引擎与后台生产。确定退出吗？");
  if (!confirmed) return;
  await quitApp();
}
</script>

<template>
  <div class="dashboard">
    <section class="card hero">
      <div class="hero-main">
        <p class="eyebrow">P3 · 工业体系与可视化</p>
        <h1>矿进炉，钢出线</h1>
        <p class="lede">
          铁矿石经冶炼成锭，再精炼为钢材、加工为零件、组装成组件；电力作为一等资源参与约束。
          生产按事件边界推进，离线与在线走同一套求解器。
        </p>
      </div>

      <div class="hero-pulse" :class="{ 'is-paused': paused }">
        <div class="pulse-ring" :key="engine.heartbeat">
          <span class="pulse-value mono">{{ snapshot?.year ?? 0 }}</span>
        </div>
        <span class="pulse-label">{{ paused ? "已暂停（时间冻结）" : `第 ${snapshot?.year ?? 1} 年` }}</span>
      </div>
    </section>

    <p v-if="engine.lastError" class="banner banner--error">
      操作未完成：{{ engine.lastError }}
    </p>

    <p v-if="offline && offline.awaySeconds > 0" class="banner" :class="{ 'banner--warn': offline.capped || offline.clockSkew }">
      本次启动补算了 {{ formatDuration(offline.awaySeconds) }} 的现实间隔，
      折算为 {{ Math.floor(offline.simulatedSeconds) }} 游戏秒。
      <span v-if="offline.capped">离线补算已达上限（30 天），超出部分未计入。</span>
      <span v-if="offline.clockSkew">检测到系统时间回拨，本次未推进时间。</span>
      <span v-if="boot && boot.offlineProduced.length > 0">
        产出：{{ boot.offlineProduced.map(([id, amount]) => `${id} ${amount}`).join("、") }}。
      </span>
    </p>

    <p v-if="boot?.recoveredFromBackup" class="banner banner--warn">
      主存档损坏，已自动从备份恢复。原因：{{ boot.recoveryReason ?? "未知" }}
    </p>

    <section class="grid">
      <article v-for="card in stats" :key="card.label" class="card stat">
        <span class="stat-label">{{ card.label }}</span>
        <strong class="stat-value mono">{{ card.value }}</strong>
        <span class="stat-hint">{{ card.hint }}</span>
      </article>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>生产线</h2>
        <span class="panel-tag">资金 {{ snapshot?.money ?? "——" }}</span>
      </header>

      <div class="resource-grid">
        <article v-for="res in snapshot?.resources ?? []" :key="res.id" class="resource">
          <span class="resource-name">{{ res.name }}</span>
          <strong class="resource-amount mono">{{ res.amount }}</strong>
          <span class="resource-meta">
            <span class="trend" :class="`trend--${res.trend}`">{{ trendLabel(res.trend) }}</span>
            <span class="mono">{{ res.ratePerSec }}/秒</span>
            · 上限 {{ res.capacity }}
          </span>
          <div class="resource-foot">
            <span class="resource-value">单价 {{ res.unitValue }}</span>
            <button
              class="btn btn--small"
              type="button"
              :disabled="res.amount === '0'"
              @click="engine.sellResource(res.id)"
            >
              全部卖出
            </button>
          </div>
        </article>
      </div>

      <div class="build-region">
        <span class="muted">建造区域</span>
        <select v-model="buildRegion">
          <option v-for="region in unlockedRegions" :key="region.id" :value="region.id">
            {{ region.name }}
          </option>
        </select>
      </div>

      <ul class="building-list">
        <li v-for="item in snapshot?.buildings ?? []" :key="item.defId" class="building">
          <div class="building-main">
            <span class="building-name">{{ item.name }}</span>
            <span class="building-meta mono">
              Lv.{{ item.level }} · ×{{ item.count }} · {{ item.outputPerSec }}/秒
            </span>
            <span v-if="item.regions.length" class="building-regions mono">
              {{ item.regions.map((region) => `${region.regionName}×${region.count}`).join(" · ") }}
            </span>
          </div>
          <span class="building-cost">建造：{{ item.buildCost }}</span>
          <span class="building-cost">升级：{{ item.upgradeCost }}</span>
          <div class="building-actions">
            <button
              class="btn btn--small"
              type="button"
              @click="engine.buildBuilding(item.defId, 1, buildRegion)"
            >
              建造
            </button>
            <button
              class="btn btn--small"
              type="button"
              :disabled="item.count === 0"
              @click="engine.upgradeBuilding(item.defId)"
            >
              升级
            </button>
            <button
              class="btn btn--small"
              type="button"
              :disabled="item.count === 0"
              @click="engine.toggleBuilding(item.defId, !item.enabled)"
            >
              {{ item.enabled ? "停用" : "启用" }}
            </button>
          </div>
        </li>
      </ul>
    </section>

    <section class="columns">
      <article class="card panel">
        <header class="panel-head">
          <h2>存档与恢复</h2>
          <span class="panel-tag" :class="`panel-tag--${saveTone}`">
            {{ save?.saving ? "写入中" : save?.lastError ? "异常" : "正常" }}
          </span>
        </header>
        <ul class="diag">
          <li v-for="row in storageRows" :key="row.name">
            <span class="dot" :class="{ 'dot--live': row.ok, 'dot--error': !row.ok }" />
            <span class="diag-name">{{ row.name }}</span>
            <span class="diag-value mono">{{ row.value }}</span>
          </li>
        </ul>
        <p v-if="save?.lastError" class="inline-error">存档错误：{{ save.lastError }}</p>
      </article>

      <article class="card panel">
        <header class="panel-head">
          <h2>控制台</h2>
          <span class="panel-tag">P1 可用</span>
        </header>

        <div class="speed-group" role="group" aria-label="时间倍率">
          <button
            v-for="speed in SPEEDS"
            :key="speed"
            type="button"
            class="chip"
            :class="{ 'chip--active': (snapshot?.speed ?? 1) === speed }"
            @click="onChangeSpeed(speed)"
          >
            {{ speed }}×
          </button>
        </div>

        <div class="controls">
          <button class="btn btn--primary" type="button" @click="onTogglePause">
            {{ paused ? "恢复运行" : "暂停游戏" }}
          </button>
          <button class="btn" type="button" @click="onSaveNow">立即保存</button>
          <button class="btn" type="button" @click="onHide">隐藏到托盘</button>
          <button class="btn btn--danger" type="button" @click="onQuit">完全退出</button>
        </div>

        <p class="note">
          关闭窗口 = 隐藏到托盘，引擎与自动存档继续；托盘菜单可唤回窗口、暂停、立即保存或完全退出。
        </p>
      </article>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>运行诊断</h2>
        <span class="panel-tag">实时</span>
      </header>
      <ul class="diag diag--grid">
        <li v-for="row in diagnostics" :key="row.name">
          <span class="dot" :class="{ 'dot--live': row.ok, 'dot--error': !row.ok }" />
          <span class="diag-name">{{ row.name }}</span>
          <span class="diag-value mono">{{ row.value }}</span>
        </li>
      </ul>
    </section>

    <section class="card next">
      <div>
        <p class="eyebrow">下一阶段 P4 · 科技与自动化</p>
        <h2>科技树、市场订单与自动化规则</h2>
      </div>
      <p class="next-body">
        P3 打通了多级配方、电力约束、比例分配与瓶颈告警。P4 接入五分支科技树、效果乘区、
        市场价格与订单、自动化规则引擎，让工厂从"手动点按钮"走向"无人值守"。
      </p>
    </section>
  </div>
</template>

<style scoped>
.dashboard {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.hero {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 28px;
  padding: 26px 28px;
}

.eyebrow {
  color: var(--accent);
  font-size: 11px;
  letter-spacing: 0.18em;
  text-transform: uppercase;
  margin-bottom: 8px;
}

.hero h1 {
  font-size: 26px;
  font-weight: 650;
  letter-spacing: 0.01em;
}

.lede {
  margin-top: 8px;
  max-width: 640px;
  color: var(--text-dim);
  font-size: 13px;
  line-height: 1.75;
}

.hero-pulse {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  flex: none;
}

.pulse-ring {
  display: grid;
  place-items: center;
  width: 86px;
  height: 86px;
  border-radius: 50%;
  border: 1px solid rgba(47, 123, 255, 0.45);
  background: radial-gradient(circle at 50% 40%, rgba(47, 123, 255, 0.28), transparent 68%);
  animation: beat 0.25s ease-out;
}

.is-paused .pulse-ring {
  border-color: rgba(245, 166, 35, 0.45);
  background: radial-gradient(circle at 50% 40%, rgba(245, 166, 35, 0.22), transparent 68%);
  animation: none;
}

.pulse-value {
  font-size: 20px;
  font-weight: 650;
}

.pulse-label {
  color: var(--text-faint);
  font-size: 11px;
  letter-spacing: 0.08em;
}

@keyframes beat {
  from {
    transform: scale(0.94);
    opacity: 0.6;
  }
  to {
    transform: scale(1);
    opacity: 1;
  }
}

.banner {
  margin: 0;
  padding: 12px 16px;
  border-radius: var(--radius-md);
  border: 1px solid rgba(47, 123, 255, 0.28);
  background: var(--accent-weak);
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.7;
}

.banner--warn {
  border-color: rgba(245, 166, 35, 0.4);
  background: rgba(245, 166, 35, 0.1);
}

.banner--error {
  border-color: rgba(255, 95, 95, 0.45);
  background: rgba(255, 95, 95, 0.1);
}

.grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}

.stat {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 18px 20px;
}

.stat-label {
  color: var(--text-faint);
  font-size: 11.5px;
  letter-spacing: 0.08em;
}

.stat-value {
  font-size: 22px;
  font-weight: 600;
  letter-spacing: 0.01em;
}

.stat-hint {
  color: var(--text-dim);
  font-size: 11.5px;
}

.resource-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 16px;
}

.resource {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: rgba(255, 255, 255, 0.015);
}

.resource-name {
  color: var(--text-faint);
  font-size: 11.5px;
}

.resource-amount {
  font-size: 19px;
  font-weight: 600;
}

.resource-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-faint);
  font-size: 11px;
}

.resource-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 6px;
}

.resource-value {
  color: var(--text-faint);
  font-size: 11px;
}

.trend {
  font-size: 10.5px;
  letter-spacing: 0.02em;
}

.trend--up {
  color: var(--green);
}

.trend--down {
  color: var(--amber);
}

.trend--flat {
  color: var(--text-faint);
}

.building-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.building {
  display: grid;
  grid-template-columns: 1.1fr 1fr 1fr auto;
  align-items: center;
  gap: 12px;
  padding: 10px;
  border-radius: var(--radius-sm);
}

.building + .building {
  border-top: 1px solid var(--border);
}

.building-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.building-name {
  font-size: 13px;
}

.building-meta {
  color: var(--text-faint);
  font-size: 11px;
}

.building-regions {
  color: var(--accent);
  font-size: 10.5px;
}

.build-region {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 4px 0 10px;
}

.build-region select {
  padding: 4px 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text);
  font-size: 11.5px;
}

.muted {
  color: var(--text-faint);
  font-size: 11px;
}

.building-cost {
  color: var(--text-dim);
  font-size: 11.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.building-actions {
  display: flex;
  gap: 6px;
  justify-content: flex-end;
}

.btn--small {
  padding: 5px 10px;
  font-size: 11.5px;
}

.btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.btn:disabled:hover {
  background: var(--bg-elevated);
  border-color: var(--border-strong);
}

.columns {
  display: grid;
  grid-template-columns: 1.15fr 1fr;
  gap: 14px;
}

.panel {
  padding: 20px 22px;
}

.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 14px;
}

.panel-head h2 {
  font-size: 14px;
  font-weight: 600;
}

.panel-tag {
  padding: 2px 9px;
  border-radius: 999px;
  background: var(--accent-weak);
  color: var(--accent);
  font-size: 10.5px;
  letter-spacing: 0.08em;
}

.panel-tag--error {
  background: rgba(255, 95, 95, 0.14);
  color: var(--red);
}

.panel-tag--busy {
  background: rgba(245, 166, 35, 0.14);
  color: var(--amber);
}

.diag {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.diag--grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 18px;
}

.diag li {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 10px;
  border-radius: var(--radius-sm);
}

.diag li + li {
  border-top: 1px solid var(--border);
}

.diag--grid li + li {
  border-top: none;
}

.diag-name {
  color: var(--text-dim);
  font-size: 12.5px;
  flex: none;
}

.diag-value {
  margin-left: auto;
  font-size: 12.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 62%;
  text-align: right;
}

.speed-group {
  display: flex;
  gap: 8px;
  margin-bottom: 14px;
}

.chip {
  padding: 6px 14px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: transparent;
  color: var(--text-dim);
  font-family: var(--font-mono);
  font-size: 12px;
}

.chip--active {
  border-color: rgba(47, 123, 255, 0.5);
  background: var(--accent-weak);
  color: var(--accent);
}

.controls {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}

.note {
  margin-top: 16px;
  color: var(--text-faint);
  font-size: 11.5px;
  line-height: 1.7;
}

.inline-error {
  margin-top: 12px;
  color: var(--red);
  font-size: 12px;
  line-height: 1.6;
}

.next {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 30px;
  padding: 20px 24px;
}

.next h2 {
  font-size: 15px;
  font-weight: 600;
}

.next-body {
  max-width: 600px;
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.7;
}
</style>
