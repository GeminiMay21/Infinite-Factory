<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";

import Ai from "./views/Ai.vue";
import Archive from "./views/Archive.vue";
import Automation from "./views/Automation.vue";
import Civilization from "./views/Civilization.vue";
import Dashboard from "./views/Dashboard.vue";
import Expansion from "./views/Expansion.vue";
import Market from "./views/Market.vue";
import Production from "./views/Production.vue";
import Research from "./views/Research.vue";
import Settings from "./views/Settings.vue";
import { useEngineStore } from "./stores/engine";

const savedTheme = localStorage.getItem("if-theme");
document.documentElement.dataset.theme = savedTheme === "light" ? "light" : "dark";

const engine = useEngineStore();

/** 单页内视图切换：离线环境装不上 vue-router，先用最简单的多页切换。 */
type ViewKey =
  | "dashboard"
  | "production"
  | "research"
  | "market"
  | "automation"
  | "civilization"
  | "expansion"
  | "ai"
  | "archive"
  | "settings";
const view = ref<ViewKey>("dashboard");

const VIEW_ORDER: ViewKey[] = [
  "dashboard",
  "production",
  "research",
  "market",
  "automation",
  "civilization",
  "expansion",
  "ai",
  "archive",
  "settings",
];

const welcomeOpen = ref(localStorage.getItem("if-welcome-seen") !== "1");

function dismissWelcome(): void {
  welcomeOpen.value = false;
  localStorage.setItem("if-welcome-seen", "1");
}

function onKeydown(event: KeyboardEvent): void {
  const target = event.target as HTMLElement | null;
  if (
    target &&
    (target.tagName === "INPUT" ||
      target.tagName === "TEXTAREA" ||
      target.tagName === "SELECT")
  ) {
    return;
  }
  const index = event.key === "0" ? 10 : Number(event.key);
  if (!Number.isInteger(index) || index < 1 || index > VIEW_ORDER.length) return;
  view.value = VIEW_ORDER[index - 1];
}

const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | null = null;

onMounted(() => {
  engine.start();
  window.addEventListener("keydown", onKeydown);
  clock = setInterval(() => {
    now.value = Date.now();
  }, 1000);
});

onUnmounted(() => {
  engine.stop();
  window.removeEventListener("keydown", onKeydown);
  if (clock !== null) {
    clearInterval(clock);
  }
});

const pad = (value: number) => String(value).padStart(2, "0");

const realTime = computed(() =>
  new Date(now.value).toLocaleString("zh-CN", { hour12: false }),
);

const gameDate = computed(() => {
  const snapshot = engine.snapshot;
  if (!snapshot) return "——";
  const time = `${pad(snapshot.hour)}:${pad(snapshot.minute)}`;
  return `第 ${snapshot.year} 年 ${snapshot.month} 月 ${snapshot.day} 日 ${time}`;
});

const era = computed(() => engine.snapshot?.eraName ?? "——");

const money = computed(() => engine.snapshot?.money ?? "——");

const speedLabel = computed(() => {
  const speed = engine.snapshot?.speed ?? 1;
  return `${speed}×`;
});

const saveLabel = computed(() => {
  const save = engine.snapshot?.save;
  if (!save) return "等待存档信息";
  if (save.lastError) return "存档异常";
  if (save.saving) return "保存中…";
  if (save.writes === 0) return "尚未保存";
  const time = new Date(save.lastOkMs).toLocaleTimeString("zh-CN", { hour12: false });
  return `已保存 ${time}`;
});

const saveClass = computed(() => ({
  "pill--live": Boolean(engine.snapshot?.save) && !engine.snapshot?.save.lastError,
  "pill--paused": Boolean(engine.snapshot?.save?.saving),
  "pill--error": Boolean(engine.snapshot?.save?.lastError),
}));

const statusLabel = computed(() => {
  if (!engine.connected) return "未连接引擎";
  return engine.snapshot?.paused ? "已暂停" : "运行中";
});

const statusClass = computed(() => ({
  "pill--live": engine.connected && !engine.snapshot?.paused,
  "pill--paused": engine.connected && Boolean(engine.snapshot?.paused),
  "pill--error": !engine.connected,
}));
</script>

<template>
  <div class="shell">
    <aside class="rail">
      <div class="brand">
        <span class="brand-mark">IF</span>
        <span class="brand-text">
          <strong>INFINITE FACTORY</strong>
          <small>无限工厂</small>
        </span>
      </div>

      <nav class="rail-nav">
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'dashboard' }"
          type="button"
          @click="view = 'dashboard'"
        >
          <span>总览</span>
          <small>Dashboard</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'production' }"
          type="button"
          @click="view = 'production'"
        >
          <span>生产链</span>
          <small>Production</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'research' }"
          type="button"
          @click="view = 'research'"
        >
          <span>科技</span>
          <small>Research</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'market' }"
          type="button"
          @click="view = 'market'"
        >
          <span>市场</span>
          <small>Market</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'automation' }"
          type="button"
          @click="view = 'automation'"
        >
          <span>自动化</span>
          <small>Automation</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'civilization' }"
          type="button"
          @click="view = 'civilization'"
        >
          <span>文明</span>
          <small>Civilization</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'expansion' }"
          type="button"
          @click="view = 'expansion'"
        >
          <span>区域</span>
          <small>Expansion</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'ai' }"
          type="button"
          @click="view = 'ai'"
        >
          <span>工业 AI</span>
          <small>AI</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'archive' }"
          type="button"
          @click="view = 'archive'"
        >
          <span>档案</span>
          <small>Archive</small>
        </button>
        <button
          class="nav-item"
          :class="{ 'is-active': view === 'settings' }"
          type="button"
          @click="view = 'settings'"
        >
          <span>设置</span>
          <small>Settings</small>
        </button>
        <p class="rail-note">
          成就 / 统计 / 主题 / 存档导入导出都在设置页。
        </p>
      </nav>

      <div class="rail-foot">
        <span class="dot" :class="{ 'dot--live': engine.connected }" />
        <span class="mono">{{ engine.status?.engineThread ?? "if-engine" }}</span>
        <span class="rail-version">v0.1.0 · P4</span>
      </div>
    </aside>

    <div class="stage">
      <header class="topbar">
        <div class="topbar-cell">
          <span>现实时间</span>
          <strong class="mono">{{ realTime }}</strong>
        </div>
        <div class="topbar-cell">
          <span>游戏时间</span>
          <strong class="mono">{{ gameDate }}</strong>
        </div>
        <div class="topbar-cell">
          <span>纪元</span>
          <strong>{{ era }}</strong>
        </div>
        <div class="topbar-cell">
          <span>倍率</span>
          <strong class="mono">{{ speedLabel }}</strong>
        </div>
        <div class="topbar-cell">
          <span>资金</span>
          <strong class="mono">{{ money }}</strong>
        </div>
        <div class="topbar-spacer" />
        <span class="pill" :class="saveClass">
          <span class="dot" />
          {{ saveLabel }}
        </span>
        <span class="pill" :class="statusClass">
          <span class="dot" />
          {{ statusLabel }}
        </span>
      </header>

      <main class="content">
        <section v-if="welcomeOpen" class="card welcome">
          <h2>欢迎来到无限工厂</h2>
          <p>
            关闭窗口不会退出：生产会继续在系统托盘里运行。用左侧导航或数字键
            <span class="mono">1–9 / 0</span> 切换页面。
          </p>
          <button class="btn btn--primary" type="button" @click="dismissWelcome">开始</button>
        </section>
        <Dashboard v-if="view === 'dashboard'" />
        <Production v-else-if="view === 'production'" />
        <Research v-else-if="view === 'research'" />
        <Market v-else-if="view === 'market'" />
        <Automation v-else-if="view === 'automation'" />
        <Civilization v-else-if="view === 'civilization'" />
        <Expansion v-else-if="view === 'expansion'" />
        <Ai v-else-if="view === 'ai'" />
        <Archive v-else-if="view === 'archive'" />
        <Settings v-else />
      </main>
    </div>
  </div>
</template>

<style scoped>
.shell {
  display: grid;
  grid-template-columns: 208px 1fr;
  height: 100%;
}

.welcome {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-bottom: 16px;
  padding: 20px 22px;
  border-color: rgba(47, 123, 255, 0.35);
  background: linear-gradient(135deg, var(--accent-weak), transparent 70%);
}

.welcome h2 {
  font-size: 16px;
  font-weight: 600;
}

.welcome p {
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.7;
}

.welcome .btn {
  align-self: flex-start;
}

.rail {
  display: flex;
  flex-direction: column;
  gap: 26px;
  padding: 22px 16px;
  background: var(--bg-panel);
  border-right: 1px solid var(--border);
}

.brand {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 0 4px;
}

.brand-mark {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  border-radius: 9px;
  background: var(--accent);
  color: #fff;
  font-weight: 700;
  letter-spacing: 0.04em;
  font-size: 13px;
}

.brand-text {
  display: flex;
  flex-direction: column;
  line-height: 1.25;
}

.brand-text strong {
  font-size: 12.5px;
  letter-spacing: 0.06em;
}

.brand-text small {
  color: var(--text-faint);
  font-size: 11px;
  letter-spacing: 0.16em;
}

.rail-nav {
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex: 1;
}

.nav-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 1px;
  padding: 9px 12px;
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  background: transparent;
  text-align: left;
}

.nav-item span {
  font-size: 13.5px;
}

.nav-item small {
  color: var(--text-faint);
  font-size: 10.5px;
  letter-spacing: 0.14em;
  text-transform: uppercase;
}

.nav-item.is-active {
  background: var(--accent-weak);
  border-color: rgba(47, 123, 255, 0.28);
}

.nav-item.is-active span {
  color: var(--accent);
}

.rail-note {
  padding: 0 12px;
  color: var(--text-faint);
  font-size: 11.5px;
  line-height: 1.7;
}

.rail-foot {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 10px 12px;
  border-top: 1px solid var(--border);
  color: var(--text-faint);
  font-size: 11px;
}

.rail-version {
  margin-left: auto;
}

.stage {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.topbar {
  display: flex;
  align-items: center;
  gap: 34px;
  padding: 14px 26px;
  border-bottom: 1px solid var(--border);
  background: rgba(11, 17, 27, 0.72);
  backdrop-filter: blur(8px);
}

.topbar-cell {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.topbar-cell span {
  color: var(--text-faint);
  font-size: 11px;
  letter-spacing: 0.08em;
}

.topbar-cell strong {
  font-size: 13px;
  font-weight: 600;
}

.topbar-spacer {
  flex: 1;
}

.pill .dot {
  background: var(--green);
}

.pill--paused .dot {
  background: var(--amber);
}

.pill--error .dot {
  background: var(--red);
}

.pill--live {
  border-color: rgba(46, 204, 113, 0.4);
}

.pill--paused {
  border-color: rgba(245, 166, 35, 0.45);
}

.pill--error {
  border-color: rgba(255, 95, 95, 0.45);
}

.content {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 24px 26px 32px;
}
</style>
