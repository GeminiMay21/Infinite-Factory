<script setup lang="ts">
import { computed, ref, watch } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const civ = computed(() => engine.snapshot?.civilization ?? null);

const selected = ref<string[]>([]);
let initialized = false;

watch(
  civ,
  (value) => {
    if (initialized || !value) return;
    selected.value = value.heritage.filter((item) => item.selected).map((item) => item.id);
    initialized = true;
  },
  { immediate: true },
);

function toggleHeritage(id: string): void {
  const picks = civ.value?.heritagePicks ?? 0;
  if (selected.value.includes(id)) {
    selected.value = selected.value.filter((item) => item !== id);
    return;
  }
  if (selected.value.length >= picks) return;
  selected.value = [...selected.value, id];
}

async function performPrestige(layerId: string): Promise<void> {
  const preview = await engine.previewPrestige(layerId);
  if (!preview) return;
  const lines = [
    `执行「${preview.name}」？`,
    `获得：${preview.reward} ${preview.currency}`,
    `重置：${preview.resets.join("、")}`,
    `保留：${preview.keeps.join("、")}`,
    selected.value.length ? `携带遗产：${selected.value.join("、")}` : "未携带遗产",
    "",
    "该操作不可回滚。",
  ];
  if (!window.confirm(lines.join("\n"))) return;
  await engine.executePrestige(layerId, selected.value);
}

const currencyName = (key: string): string => {
  if (key === "shards") return "工业碎片";
  if (key === "civPoints") return "文明点数";
  if (key === "cosmicPoints") return "宇宙法则点";
  return key;
};
</script>

<template>
  <div class="civ">
    <section class="card panel">
      <header class="panel-head">
        <h2>文明</h2>
        <span class="panel-tag">
          Lv{{ civ?.level ?? 1 }} · {{ civ?.levelName ?? "——" }}
        </span>
      </header>

      <div class="grid">
        <div class="cell">
          <span class="cell-label">累计销售额</span>
          <strong class="mono">{{ civ?.lifetimeRevenue ?? "——" }}</strong>
          <span class="cell-hint">下一级：{{ civ?.nextThreshold ?? "——" }}</span>
        </div>
        <div class="cell">
          <span class="cell-label">文明加成</span>
          <strong class="mono">{{ civ?.productionBonus ?? "——" }}</strong>
          <span class="cell-hint">全局产能</span>
        </div>
        <div class="cell">
          <span class="cell-label">峰值时代</span>
          <strong class="mono">E{{ (civ?.peakEra ?? 0) + 1 }}</strong>
          <span class="cell-hint">历史最高</span>
        </div>
        <div class="cell">
          <span class="cell-label">转生次数</span>
          <strong class="mono">{{ civ?.prestigeCount ?? 0 }}</strong>
          <span class="cell-hint">不可回滚</span>
        </div>
      </div>

      <div class="wallets">
        <div class="wallet">
          <span>工业碎片</span><strong class="mono">{{ civ?.shards ?? "0" }}</strong>
        </div>
        <div class="wallet">
          <span>文明点数</span><strong class="mono">{{ civ?.civPoints ?? "0" }}</strong>
        </div>
        <div class="wallet">
          <span>宇宙法则点</span><strong class="mono">{{ civ?.cosmicPoints ?? "0" }}</strong>
        </div>
      </div>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>三层转生</h2>
        <span class="panel-tag">重置与保留会写在确认框里</span>
      </header>
      <ul class="layers">
        <li v-for="layer in civ?.layers ?? []" :key="layer.id" class="layer">
          <div class="layer-main">
            <strong>{{ layer.name }}</strong>
            <span class="mono reward">{{ layer.reward }} {{ currencyName(layer.currency) }}</span>
            <span class="muted">重置：{{ layer.resets.join("、") }}</span>
            <span class="muted">保留：{{ layer.keeps.join("、") }}</span>
          </div>
          <button
            class="btn btn--danger btn--small"
            type="button"
            :disabled="layer.reward === '0'"
            @click="performPrestige(layer.id)"
          >
            转生
          </button>
        </li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>永久科技</h2>
        <span class="panel-tag">跨周目保留</span>
      </header>
      <ul class="list">
        <li v-for="upgrade in civ?.permanent ?? []" :key="upgrade.id">
          <div class="row-main">
            <strong>{{ upgrade.name }}</strong>
            <span class="muted">Lv {{ upgrade.level }} / {{ upgrade.maxLevel }}</span>
            <span class="muted">{{ upgrade.effect }}</span>
          </div>
          <div class="row-side">
            <span class="mono">{{ upgrade.cost }} {{ currencyName(upgrade.currency) }}</span>
            <button
              class="btn btn--small"
              type="button"
              :disabled="upgrade.level >= upgrade.maxLevel"
              @click="engine.buyPermanent(upgrade.id)"
            >
              升级
            </button>
          </div>
        </li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>遗产</h2>
        <span class="panel-tag">选 {{ civ?.heritagePicks ?? 0 }} 项，转生时携带</span>
      </header>
      <ul class="list">
        <li v-for="item in civ?.heritage ?? []" :key="item.id">
          <label class="heritage">
            <input
              type="checkbox"
              :checked="selected.includes(item.id)"
              @change="toggleHeritage(item.id)"
            />
            <span>{{ item.name }}</span>
            <span class="muted">{{ item.effect }}</span>
          </label>
        </li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>转生历史</h2>
        <span class="panel-tag">只增</span>
      </header>
      <ul class="list">
        <li v-for="(record, index) in civ?.history ?? []" :key="index">
          <span class="mono">{{ record.layer }}</span>
          <span class="muted">第 {{ record.year }} 年</span>
          <span class="mono reward">{{ record.reward }}</span>
        </li>
        <li v-if="!(civ?.history.length ?? 0)" class="muted">还没有转生记录。</li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.civ {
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

.grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: rgba(255, 255, 255, 0.015);
}

.cell-label {
  color: var(--text-faint);
  font-size: 11.5px;
}

.cell strong {
  font-size: 19px;
}

.cell-hint {
  color: var(--text-faint);
  font-size: 11px;
}

.wallets {
  display: flex;
  gap: 18px;
  margin-top: 14px;
  color: var(--text-dim);
  font-size: 12.5px;
}

.wallet {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.layers {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.layer {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px 10px;
  border-radius: var(--radius-sm);
}

.layer + .layer {
  border-top: 1px solid var(--border);
}

.layer-main {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
}

.reward {
  color: var(--green);
}

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.list li {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 9px 10px;
  font-size: 12.5px;
  color: var(--text-dim);
}

.list li + li {
  border-top: 1px solid var(--border);
}

.row-main {
  display: flex;
  align-items: baseline;
  gap: 12px;
  flex: 1;
}

.row-side {
  display: flex;
  align-items: center;
  gap: 10px;
}

.heritage {
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
}
</style>
