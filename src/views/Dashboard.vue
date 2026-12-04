<script setup lang="ts">
import { computed } from "vue";

import { hideWindow, quitApp } from "../api/ipc";
import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();

const snapshot = computed(() => engine.snapshot);

function formatUptime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  if (hours > 0) return `${hours}h ${minutes}m ${rest}s`;
  if (minutes > 0) return `${minutes}m ${rest}s`;
  return `${rest}s`;
}

const cards = computed(() => {
  const current = snapshot.value;
  return [
    {
      label: "游戏年份",
      value: current ? `第 ${current.year} 年` : "——",
      hint: current ? `${current.era}` : "等待引擎快照",
    },
    {
      label: "引擎节拍",
      value: current ? current.tick.toLocaleString("zh-CN") : "——",
      hint: current ? `间隔 ${current.tickIntervalMs} ms` : "——",
    },
    {
      label: "运行时长",
      value: current ? formatUptime(current.uptimeSec) : "——",
      hint: "引擎线程独立计时",
    },
    {
      label: "快照版本",
      value: current ? `#${current.rev.toLocaleString("zh-CN")}` : "——",
      hint: "单调递增，未变化不重绘",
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
      name: "游戏时间",
      value: current ? `${current.gameSeconds.toFixed(1)} 游戏秒` : "——",
      ok: (current?.gameSeconds ?? 0) > 0,
    },
    {
      name: "节拍模式",
      value: engine.status?.background ? "1 Hz（后台降频）" : "4 Hz（前台）",
      ok: true,
    },
    {
      name: "最近同步",
      value: engine.syncedAt
        ? new Date(engine.syncedAt).toLocaleTimeString("zh-CN", { hour12: false })
        : "——",
      ok: engine.connected,
    },
  ];
});

const paused = computed(() => Boolean(snapshot.value?.paused));

async function onTogglePause(): Promise<void> {
  await engine.togglePause();
}

async function onHide(): Promise<void> {
  await hideWindow();
}

async function onQuit(): Promise<void> {
  const confirmed = window.confirm("完全退出后后台生产会停止。确定退出吗？");
  if (!confirmed) return;
  await quitApp();
}
</script>

<template>
  <div class="dashboard">
    <section class="card hero">
      <div class="hero-main">
        <p class="eyebrow">P0 · 工程基线</p>
        <h1>工业文明，持续进化</h1>
        <p class="lede">
          引擎已在独立线程运行，与界面解耦。关闭窗口只会隐藏到托盘，生产与时间推进不会中断。
        </p>
      </div>

      <div class="hero-pulse" :class="{ 'is-paused': paused }">
        <div class="pulse-ring" :key="engine.heartbeat">
          <span class="pulse-value mono">{{ snapshot?.tick ?? 0 }}</span>
        </div>
        <span class="pulse-label">{{ paused ? "已暂停（时间冻结）" : "引擎心跳" }}</span>
      </div>
    </section>

    <section class="grid">
      <article v-for="card in cards" :key="card.label" class="card stat">
        <span class="stat-label">{{ card.label }}</span>
        <strong class="stat-value mono">{{ card.value }}</strong>
        <span class="stat-hint">{{ card.hint }}</span>
      </article>
    </section>

    <section class="columns">
      <article class="card panel">
        <header class="panel-head">
          <h2>运行诊断</h2>
          <span class="panel-tag">实时</span>
        </header>
        <ul class="diag">
          <li v-for="row in diagnostics" :key="row.name">
            <span class="dot" :class="{ 'dot--live': row.ok, 'dot--error': !row.ok }" />
            <span class="diag-name">{{ row.name }}</span>
            <span class="diag-value mono">{{ row.value }}</span>
          </li>
        </ul>
      </article>

      <article class="card panel">
        <header class="panel-head">
          <h2>控制台</h2>
          <span class="panel-tag">P0 可用</span>
        </header>

        <div class="controls">
          <button class="btn btn--primary" type="button" @click="onTogglePause">
            {{ paused ? "恢复运行" : "暂停游戏" }}
          </button>
          <button class="btn" type="button" @click="onHide">隐藏到托盘</button>
          <button class="btn btn--danger" type="button" @click="onQuit">完全退出</button>
        </div>

        <p class="note">
          关闭窗口 = 隐藏到托盘，引擎继续跑；托盘菜单可恢复窗口、暂停、查看状态或完全退出。
        </p>
      </article>
    </section>

    <section class="card next">
      <div>
        <p class="eyebrow">下一阶段 P1 · 后台运行内核</p>
        <h2>存档、退出恢复与托盘状态</h2>
      </div>
      <p class="next-body">
        P0 已打通「Tauri 外壳 → 引擎线程 → 快照 → 前端」全链路。P1 接 SQLite 存档、版本化迁移、
        退出前落盘与托盘实时状态，让这台工厂真正具备 7×24 运行的地基。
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
  max-width: 620px;
  color: var(--text-dim);
  font-size: 13px;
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
  font-size: 15px;
  font-weight: 600;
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

.diag {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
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

.diag-name {
  color: var(--text-dim);
  font-size: 12.5px;
}

.diag-value {
  margin-left: auto;
  font-size: 12.5px;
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
  max-width: 560px;
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.7;
}
</style>
