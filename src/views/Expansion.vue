<script setup lang="ts">
import { computed } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const regions = computed(() => engine.snapshot?.regions ?? null);

async function unlock(id: string): Promise<void> {
  await engine.unlockRegion(id);
}
</script>

<template>
  <div class="expansion">
    <section class="card panel">
      <header class="panel-head">
        <h2>区域与物流</h2>
        <span class="panel-tag">当前时代 E{{ (regions?.currentEra ?? 0) + 1 }}</span>
      </header>

      <div class="logistics">
        <div class="logistics-cell">
          <span class="muted">物流容量</span>
          <strong class="mono">{{ regions?.capacity ?? "——" }}</strong>
          <span class="muted">单位 / 游戏秒</span>
        </div>
        <div class="logistics-cell">
          <span class="muted">当前负载</span>
          <strong class="mono">{{ regions?.load ?? "——" }}</strong>
          <span class="muted">超出会被整体降载</span>
        </div>
      </div>

      <ul class="regions">
        <li v-for="region in regions?.regions ?? []" :key="region.id" class="region">
          <div class="region-main">
            <div class="region-title">
              <strong>{{ region.name }}</strong>
              <span v-if="region.unlocked" class="badge badge--ok">已解锁</span>
              <span v-else-if="region.available" class="badge">可解锁</span>
              <span v-else class="badge badge--locked">未解锁</span>
            </div>
            <span class="muted">{{ region.description }}</span>
            <span class="region-meta mono">
              时代 E{{ region.eraRequirement + 1 }} · 成本 {{ region.cost }} ·
              产能 {{ region.productionBonus }} · 物流 {{ region.logistics }}
            </span>
          </div>
          <button
            class="btn btn--small"
            type="button"
            :disabled="!region.available"
            @click="unlock(region.id)"
          >
            {{ region.unlocked ? "已拥有" : region.available ? "解锁" : "未满足条件" }}
          </button>
        </li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.expansion {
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

.logistics {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-bottom: 16px;
}

.logistics-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: rgba(255, 255, 255, 0.015);
}

.logistics-cell strong {
  font-size: 20px;
}

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.regions {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.region {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px 10px;
  border-radius: var(--radius-sm);
}

.region + .region {
  border-top: 1px solid var(--border);
}

.region-main {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
}

.region-title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.region-meta {
  color: var(--text-faint);
  font-size: 11px;
}

.badge {
  padding: 1px 8px;
  border-radius: 999px;
  border: 1px solid rgba(47, 123, 255, 0.4);
  color: var(--accent);
  font-size: 10px;
}

.badge--ok {
  border-color: rgba(46, 204, 113, 0.4);
  color: var(--green);
}

.badge--locked {
  border-color: var(--border);
  color: var(--text-faint);
}
</style>
