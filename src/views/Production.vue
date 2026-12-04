<script setup lang="ts">
import { computed } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();

const snapshot = computed(() => engine.snapshot);

const SEVERITY_ORDER: Record<string, number> = { error: 0, warn: 1, info: 2 };

const alerts = computed(() =>
  [...(snapshot.value?.alerts ?? [])].sort(
    (a, b) => (SEVERITY_ORDER[a.severity] ?? 9) - (SEVERITY_ORDER[b.severity] ?? 9),
  ),
);

function nodeLabel(id: string): string {
  return snapshot.value?.chain.nodes.find((node) => node.id === id)?.label ?? id;
}

const recipes = computed(() => {
  const chain = snapshot.value?.chain;
  if (!chain) return [];
  return chain.nodes
    .filter((node) => node.kind === "recipe")
    .map((node) => ({
      id: node.id,
      label: node.label,
      rate: node.rate,
      inputs: chain.edges
        .filter((edge) => edge.to === node.id)
        .map((edge) => `${nodeLabel(edge.from)} ${edge.rate}`),
      outputs: chain.edges
        .filter((edge) => edge.from === node.id)
        .map((edge) => `${nodeLabel(edge.to)} ${edge.rate}`),
    }));
});

const power = computed(() =>
  snapshot.value?.resources.find((resource) => resource.id === "power"),
);

const severityLabel = (severity: string): string => {
  if (severity === "error") return "阻塞";
  if (severity === "warn") return "受限";
  return "提示";
};
</script>

<template>
  <div class="production">
    <section class="card panel">
      <header class="panel-head">
        <h2>瓶颈告警</h2>
        <span class="panel-tag">{{ alerts.length }} 条</span>
      </header>

      <ul v-if="alerts.length" class="alerts">
        <li v-for="alert in alerts" :key="alert.id" :class="`alert alert--${alert.severity}`">
          <span class="alert-badge">{{ severityLabel(alert.severity) }}</span>
          <span class="alert-text">{{ alert.message }}</span>
        </li>
      </ul>
      <p v-else class="empty">当前生产链没有瓶颈，所有产线都在满负荷运行。</p>
    </section>

    <section v-if="power" class="card panel">
      <header class="panel-head">
        <h2>电力</h2>
        <span class="panel-tag">MW</span>
      </header>
      <div class="power">
        <div class="power-main">
          <strong class="mono">{{ power.amount }}</strong>
          <span class="power-cap">/ {{ power.capacity }}</span>
        </div>
        <span class="power-rate mono">
          净速率 {{ power.ratePerSec }}/秒 ·
          {{ power.trend === "up" ? "盈余" : power.trend === "down" ? "消耗中" : "平衡" }}
        </span>
      </div>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>生产链</h2>
        <span class="panel-tag">实时速率</span>
      </header>

      <table v-if="recipes.length" class="chain">
        <thead>
          <tr>
            <th>产线</th>
            <th>速率</th>
            <th>输入 / 秒</th>
            <th>输出 / 秒</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in recipes" :key="row.id">
            <td class="chain-label">{{ row.label }}</td>
            <td class="mono">{{ row.rate }}</td>
            <td class="chain-flow mono">{{ row.inputs.join(" · ") || "—" }}</td>
            <td class="chain-flow mono">{{ row.outputs.join(" · ") || "—" }}</td>
          </tr>
        </tbody>
      </table>
      <p v-else class="empty">等待引擎快照……</p>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>资源库存</h2>
        <span class="panel-tag">按配置顺序</span>
      </header>
      <div class="resource-grid">
        <article
          v-for="res in snapshot?.resources ?? []"
          :key="res.id"
          class="resource"
          :class="{ 'resource--power': res.id === 'power' }"
        >
          <span class="resource-name">{{ res.name }}</span>
          <strong class="resource-amount mono">{{ res.amount }}</strong>
          <span class="resource-meta">
            <span class="trend" :class="`trend--${res.trend}`">{{ res.trend === "up" ? "▲" : res.trend === "down" ? "▼" : "＝" }}</span>
            <span class="mono">{{ res.ratePerSec }}/秒</span>
            · 上限 {{ res.capacity }}
          </span>
        </article>
      </div>
    </section>
  </div>
</template>

<style scoped>
.production {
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

.alerts {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.alert {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.015);
  font-size: 12.5px;
}

.alert--error {
  border-color: rgba(255, 95, 95, 0.45);
  background: rgba(255, 95, 95, 0.08);
}

.alert--warn {
  border-color: rgba(245, 166, 35, 0.4);
  background: rgba(245, 166, 35, 0.08);
}

.alert--info {
  border-color: rgba(47, 123, 255, 0.28);
  background: var(--accent-weak);
}

.alert-badge {
  flex: none;
  padding: 1px 8px;
  border-radius: 999px;
  border: 1px solid currentColor;
  font-size: 10.5px;
  letter-spacing: 0.06em;
}

.alert--error .alert-badge {
  color: var(--red);
}

.alert--warn .alert-badge {
  color: var(--amber);
}

.alert--info .alert-badge {
  color: var(--accent);
}

.alert-text {
  color: var(--text-dim);
}

.empty {
  color: var(--text-faint);
  font-size: 12.5px;
}

.power {
  display: flex;
  align-items: baseline;
  gap: 18px;
}

.power-main {
  display: flex;
  align-items: baseline;
  gap: 6px;
}

.power-main strong {
  font-size: 24px;
}

.power-cap {
  color: var(--text-faint);
  font-size: 12px;
}

.power-rate {
  color: var(--text-dim);
  font-size: 12px;
}

.chain {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

.chain th {
  padding: 8px 10px;
  text-align: left;
  color: var(--text-faint);
  font-weight: 500;
  font-size: 11px;
  letter-spacing: 0.06em;
  border-bottom: 1px solid var(--border);
}

.chain td {
  padding: 9px 10px;
  border-bottom: 1px solid var(--border);
  color: var(--text-dim);
}

.chain tr:last-child td {
  border-bottom: none;
}

.chain-label {
  color: var(--text);
}

.chain-flow {
  font-size: 11.5px;
  white-space: nowrap;
}

.resource-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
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

.resource--power {
  border-color: rgba(47, 123, 255, 0.35);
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

.trend--up {
  color: var(--green);
}

.trend--down {
  color: var(--amber);
}

.trend--flat {
  color: var(--text-faint);
}
</style>
