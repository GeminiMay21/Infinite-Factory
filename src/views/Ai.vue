<script setup lang="ts">
import { computed } from "vue";

import type { AiObjective } from "../api/ipc";
import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const ai = computed(() => engine.snapshot?.ai ?? null);

const OBJECTIVES: { id: AiObjective; label: string; hint: string }[] = [
  { id: "growth", label: "扩张产能", hint: "优先建造买得起的最便宜建筑" },
  { id: "cash", label: "现金流", hint: "库存超过半仓就卖出超出部分" },
  { id: "research", label: "科研", hint: "研究队列为空时研究最便宜的科技" },
];
</script>

<template>
  <div class="ai">
    <section class="card panel">
      <header class="panel-head">
        <h2>工业 AI</h2>
        <button
          class="btn btn--small"
          type="button"
          @click="engine.setAiEnabled(!(ai?.enabled ?? false))"
        >
          {{ ai?.enabled ? "运行中 · 点击暂停" : "已暂停 · 点击接管" }}
        </button>
      </header>

      <p class="note">
        AI 每 5 游戏秒做一次决策，复用建造/卖货/研究的既有规则，不会改变游戏数值；
        每次决策都带输入哈希，可在下方审计。
      </p>

      <div class="objectives">
        <button
          v-for="item in OBJECTIVES"
          :key="item.id"
          class="objective"
          :class="{ 'objective--active': ai?.objective === item.id }"
          type="button"
          @click="engine.setAiObjective(item.id)"
        >
          <strong>{{ item.label }}</strong>
          <span>{{ item.hint }}</span>
        </button>
      </div>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>决策审计</h2>
        <span class="panel-tag">最近 10 条</span>
      </header>
      <ul class="log">
        <li v-for="(decision, index) in ai?.decisions ?? []" :key="index">
          <span class="mono muted">T+{{ Math.floor(decision.atSec) }}s</span>
          <span class="mono action">{{ decision.action }}</span>
          <span class="muted">{{ decision.reason }}</span>
          <span class="mono hash">#{{ decision.inputsHash.toString(16).slice(0, 8) }}</span>
        </li>
        <li v-if="!(ai?.decisions.length ?? 0)" class="muted">暂无决策。</li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.ai {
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
  margin-bottom: 12px;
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

.note {
  color: var(--text-faint);
  font-size: 11.5px;
  line-height: 1.7;
  margin-bottom: 14px;
}

.objectives {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.objective {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 12px 14px;
  border-radius: var(--radius-md);
  border: 1px solid var(--border);
  background: rgba(255, 255, 255, 0.015);
  text-align: left;
  font-size: 11.5px;
  color: var(--text-faint);
}

.objective strong {
  color: var(--text);
  font-size: 13px;
}

.objective--active {
  border-color: rgba(47, 123, 255, 0.5);
  background: var(--accent-weak);
}

.objective--active strong {
  color: var(--accent);
}

.log {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.log li {
  display: flex;
  align-items: baseline;
  gap: 12px;
  padding: 8px 10px;
  font-size: 12px;
  color: var(--text-dim);
}

.log li + li {
  border-top: 1px solid var(--border);
}

.action {
  color: var(--text);
}

.hash {
  margin-left: auto;
  font-size: 11px;
}

.muted {
  color: var(--text-faint);
}
</style>
