<script setup lang="ts">
import { computed, ref } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const snapshot = computed(() => engine.snapshot);

const theme = ref(
  document.documentElement.dataset.theme === "light" ? "light" : "dark",
);

function toggleTheme(): void {
  theme.value = theme.value === "dark" ? "light" : "dark";
  document.documentElement.dataset.theme = theme.value;
  localStorage.setItem("if-theme", theme.value);
}

const stats = computed(() => {
  const snap = snapshot.value;
  if (!snap) return null;
  const unlockedRegions = snap.regions.regions.filter((region) => region.unlocked).length;
  return {
    year: snap.year,
    playedHours: (snap.playSeconds / 3600).toFixed(1),
    money: snap.money,
    buildings: snap.buildings.reduce((sum, building) => sum + building.count, 0),
    researched: `${snap.research.researched}/${snap.research.total}`,
    regions: `${unlockedRegions}/${snap.regions.regions.length}`,
    reports: snap.archive.totalReports,
    prestiges: snap.civilization.prestigeCount,
    revenue: snap.civilization.lifetimeRevenue,
  };
});

interface Achievement {
  id: string;
  name: string;
  description: string;
  unlocked: boolean;
}

const achievements = computed<Achievement[]>(() => {
  const snap = snapshot.value;
  if (!snap) return [];
  const unlockedRegions = snap.regions.regions.filter((region) => region.unlocked).length;
  return [
    {
      id: "first_building",
      name: "第一座厂房",
      description: "建造或拥有任意一座建筑",
      unlocked: snap.buildings.length > 0,
    },
    {
      id: "first_sale",
      name: "第一笔交易",
      description: "累计销售额大于 0",
      unlocked: snap.civilization.lifetimeRevenue !== "0",
    },
    {
      id: "first_tech",
      name: "首位研究员",
      description: "完成一项科技研究",
      unlocked: snap.research.researched > 0,
    },
    {
      id: "first_prestige",
      name: "第一次转生",
      description: "完成任意一层转生",
      unlocked: snap.civilization.prestigeCount > 0,
    },
    {
      id: "century",
      name: "百年工厂",
      description: "游戏时间达到第 100 年",
      unlocked: snap.year >= 100,
    },
    {
      id: "global_network",
      name: "全球网络",
      description: "解锁至少 4 个区域",
      unlocked: unlockedRegions >= 4,
    },
    {
      id: "archive_100",
      name: "百年档案",
      description: "生成至少 100 份年度报告",
      unlocked: snap.archive.totalReports >= 100,
    },
    {
      id: "ai_handover",
      name: "交给 AI",
      description: "开启工业 AI",
      unlocked: snap.ai.enabled,
    },
  ];
});

const exportText = ref("");
const busy = ref(false);
const message = ref<string | null>(null);

async function exportSave(): Promise<void> {
  busy.value = true;
  message.value = null;
  const hex = await engine.exportSave();
  busy.value = false;
  if (!hex) {
    message.value = "导出失败，请查看引擎状态";
    return;
  }
  exportText.value = hex;
  try {
    await navigator.clipboard.writeText(hex);
    message.value = `已导出 ${Math.round(hex.length / 2)} 字节并复制到剪贴板`;
  } catch {
    message.value = `已导出 ${Math.round(hex.length / 2)} 字节（剪贴板不可用，请手动复制）`;
  }
}

async function importSave(): Promise<void> {
  const hex = exportText.value.trim();
  if (!hex) {
    message.value = "请先粘贴导出的存档文本";
    return;
  }
  if (!window.confirm("导入会覆盖当前存档，且不可撤销。继续？")) return;
  busy.value = true;
  message.value = null;
  await engine.importSave(hex);
  busy.value = false;
  message.value = engine.lastError ?? "已导入并保存";
}
</script>

<template>
  <div class="settings">
    <section class="card panel">
      <header class="panel-head">
        <h2>设置</h2>
        <span class="panel-tag">本地偏好</span>
      </header>
      <div class="row">
        <div class="row-main">
          <strong>主题</strong>
          <span class="muted">深色 / 浅色，保存在本机 localStorage</span>
        </div>
        <button class="btn btn--small" type="button" @click="toggleTheme">
          {{ theme === "dark" ? "切换到浅色" : "切换到深色" }}
        </button>
      </div>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>统计</h2>
        <span class="panel-tag">当前存档</span>
      </header>
      <div v-if="stats" class="stats">
        <div class="stat"><span>年份</span><strong class="mono">{{ stats.year }}</strong></div>
        <div class="stat"><span>游玩时长</span><strong class="mono">{{ stats.playedHours }} h</strong></div>
        <div class="stat"><span>资金</span><strong class="mono">{{ stats.money }}</strong></div>
        <div class="stat"><span>建筑</span><strong class="mono">{{ stats.buildings }}</strong></div>
        <div class="stat"><span>科技</span><strong class="mono">{{ stats.researched }}</strong></div>
        <div class="stat"><span>区域</span><strong class="mono">{{ stats.regions }}</strong></div>
        <div class="stat"><span>年报</span><strong class="mono">{{ stats.reports }}</strong></div>
        <div class="stat"><span>转生</span><strong class="mono">{{ stats.prestiges }}</strong></div>
      </div>
      <p v-else class="muted">等待引擎快照……</p>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>成就</h2>
        <span class="panel-tag">
          {{ achievements.filter((item) => item.unlocked).length }} / {{ achievements.length }}
        </span>
      </header>
      <ul class="achievements">
        <li v-for="item in achievements" :key="item.id" :class="{ locked: !item.unlocked }">
          <span class="dot" :class="{ 'dot--ok': item.unlocked }" />
          <div class="row-main">
            <strong>{{ item.name }}</strong>
            <span class="muted">{{ item.description }}</span>
          </div>
          <span class="muted">{{ item.unlocked ? "已达成" : "未达成" }}</span>
        </li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>存档导出 / 导入</h2>
        <span class="panel-tag">十六进制文本</span>
      </header>
      <p class="muted note">
        导出会生成当前存档的完整文本（含迁移校验）；导入会覆盖当前局并立即写盘，请先备份。
      </p>
      <textarea
        v-model="exportText"
        class="textarea mono"
        rows="6"
        placeholder="点击「导出」生成，或粘贴要导入的存档文本"
      />
      <div class="actions">
        <button class="btn btn--small" type="button" :disabled="busy" @click="exportSave">
          导出
        </button>
        <button
          class="btn btn--danger btn--small"
          type="button"
          :disabled="busy || !exportText.trim()"
          @click="importSave"
        >
          导入并覆盖
        </button>
        <span v-if="message" class="muted">{{ message }}</span>
      </div>
    </section>
  </div>
</template>

<style scoped>
.settings {
  display: flex;
  flex-direction: column;
  gap: 16px;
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

.row {
  display: flex;
  align-items: center;
  gap: 14px;
}

.row-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
}

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.stat {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: rgba(255, 255, 255, 0.015);
}

.stat span {
  color: var(--text-faint);
  font-size: 11px;
}

.stat strong {
  font-size: 16px;
}

.achievements {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.achievements li {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 10px;
  font-size: 12.5px;
  color: var(--text-dim);
}

.achievements li + li {
  border-top: 1px solid var(--border);
}

.achievements li.locked {
  opacity: 0.55;
}

.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--border-strong);
}

.dot--ok {
  background: var(--green);
  box-shadow: 0 0 8px rgba(46, 204, 113, 0.5);
}

.note {
  margin-bottom: 10px;
  line-height: 1.7;
}

.textarea {
  width: 100%;
  resize: vertical;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text-dim);
  font-size: 11px;
}

.actions {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 10px;
}
</style>
