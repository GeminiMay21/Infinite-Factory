<script setup lang="ts">
import { computed, ref } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const research = computed(() => engine.snapshot?.research ?? null);
const active = computed(() => research.value?.active ?? null);

const BRANCH_NAMES: Record<string, string> = {
  production: "生产",
  energy: "能源",
  logistics: "物流",
  science: "科研",
  civilization: "文明",
};

const groups = computed(() => {
  const map = new Map<string, NonNullable<typeof research.value>["available"]>();
  for (const tech of research.value?.available ?? []) {
    const list = map.get(tech.branch) ?? [];
    list.push(tech);
    map.set(tech.branch, list);
  }
  return [...map.entries()];
});

const busy = ref<string | null>(null);

async function study(id: string): Promise<void> {
  busy.value = id;
  await engine.enqueueResearch(id);
  busy.value = null;
}

async function cancel(id: string): Promise<void> {
  await engine.cancelResearch(id);
}
</script>

<template>
  <div class="research">
    <section class="card panel">
      <header class="panel-head">
        <h2>研究</h2>
        <span class="panel-tag">
          已研究 {{ research?.researched ?? 0 }} / {{ research?.total ?? 0 }}
        </span>
      </header>

      <div v-if="active" class="active">
        <div class="active-main">
          <strong>{{ active.name }}</strong>
          <span class="mono">{{ (active.progress * 100).toFixed(0) }}%</span>
        </div>
        <div class="bar"><span :style="{ width: `${active.progress * 100}%` }" /></div>
        <div class="active-foot">
          <span>总时长 {{ active.timeSec }} 游戏秒</span>
          <button class="btn btn--small" type="button" @click="cancel(active.id)">取消并退款</button>
        </div>
      </div>
      <p v-else class="empty">空闲中。选择下方科技开始研究。</p>

      <div v-if="research && research.queue.length > 0" class="queue">
        <span class="queue-label">队列</span>
        <span v-for="id in research.queue" :key="id" class="chip mono">{{ id }}</span>
      </div>
    </section>

    <section v-for="[branch, items] in groups" :key="branch" class="card panel">
      <header class="panel-head">
        <h2>{{ BRANCH_NAMES[branch] ?? branch }}</h2>
        <span class="panel-tag">{{ items.length }} 项可研究</span>
      </header>

      <ul class="tech-list">
        <li v-for="tech in items" :key="tech.id" class="tech">
          <div class="tech-main">
            <strong>{{ tech.name }}</strong>
            <span class="tech-meta">
              T{{ tech.tier }} · {{ tech.cost }} 资金 · {{ tech.timeSec }} 游戏秒
            </span>
            <span class="tech-effects mono">{{ tech.effects.join(" · ") }}</span>
          </div>
          <button
            class="btn btn--small"
            type="button"
            :disabled="!tech.affordable || busy === tech.id"
            @click="study(tech.id)"
          >
            {{ tech.affordable ? "研究" : "资金不足" }}
          </button>
        </li>
      </ul>
    </section>

    <p v-if="!groups.length" class="empty">暂无可研究科技（前置未完成或已全部研究）。</p>
  </div>
</template>

<style scoped>
.research {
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

.active {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.active-main {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
}

.bar {
  height: 6px;
  border-radius: 999px;
  background: var(--bg-elevated);
  overflow: hidden;
}

.bar span {
  display: block;
  height: 100%;
  background: var(--accent);
}

.active-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--text-faint);
  font-size: 11.5px;
}

.empty {
  color: var(--text-faint);
  font-size: 12.5px;
}

.queue {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 14px;
  flex-wrap: wrap;
}

.queue-label {
  color: var(--text-faint);
  font-size: 11px;
}

.chip {
  padding: 3px 9px;
  border-radius: 999px;
  border: 1px solid var(--border);
  color: var(--text-dim);
  font-size: 11px;
}

.tech-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.tech {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px;
  border-radius: var(--radius-sm);
}

.tech + .tech {
  border-top: 1px solid var(--border);
}

.tech-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.tech-meta {
  color: var(--text-faint);
  font-size: 11.5px;
}

.tech-effects {
  color: var(--green);
  font-size: 11px;
}
</style>
