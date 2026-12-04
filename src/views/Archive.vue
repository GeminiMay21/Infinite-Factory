<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";

import type { AnnualReportRaw } from "../api/ipc";
import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const archive = computed(() => engine.snapshot?.archive ?? null);

const PAGE_SIZE = 20;
const page = ref(0);
const reports = ref<AnnualReportRaw[]>([]);
const loading = ref(false);

async function load(target: number): Promise<void> {
  loading.value = true;
  reports.value = await engine.archivePage(target * PAGE_SIZE, PAGE_SIZE);
  loading.value = false;
}

onMounted(() => load(0));
watch(page, (target) => load(target));

const totalPages = computed(() =>
  Math.max(1, Math.ceil((archive.value?.totalReports ?? 0) / PAGE_SIZE)),
);

function producedText(produced: Record<string, string>): string {
  const parts = Object.entries(produced).map(([res, amount]) => `${res} ${amount}`);
  return parts.length ? parts.join(" · ") : "—";
}
</script>

<template>
  <div class="archive">
    <section class="card panel">
      <header class="panel-head">
        <h2>纪念碑</h2>
        <span class="panel-tag">只增 · 不可删除</span>
      </header>
      <ul class="monuments">
        <li v-for="monument in archive?.monuments ?? []" :key="monument.id">
          <span class="mono year">第 {{ monument.year }} 年</span>
          <div class="monument-main">
            <strong>{{ monument.name }}</strong>
            <span class="muted">{{ monument.description }}</span>
          </div>
        </li>
        <li v-if="!(archive?.monuments.length ?? 0)" class="muted">
          还没有纪念碑。跨过百年、五百年、千年时会自动立碑。
        </li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>年度报告</h2>
        <span class="panel-tag">共 {{ archive?.totalReports ?? 0 }} 年</span>
      </header>

      <table class="reports">
        <thead>
          <tr>
            <th>年份</th>
            <th>时代</th>
            <th>营收</th>
            <th>结余</th>
            <th>主要产出</th>
            <th>转生</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="report in reports" :key="report.year">
            <td class="mono">第 {{ report.year }} 年</td>
            <td class="mono">E{{ report.era + 1 }}</td>
            <td class="mono income">{{ report.revenue }}</td>
            <td class="mono">{{ report.money }}</td>
            <td class="produced">{{ producedText(report.produced) }}</td>
            <td class="mono">{{ report.prestiges }}</td>
          </tr>
          <tr v-if="!reports.length">
            <td colspan="6" class="empty">
              {{ loading ? "加载中……" : "还没有年度报告：跨过下一年边界后生成。" }}
            </td>
          </tr>
        </tbody>
      </table>

      <div class="pager">
        <button class="btn btn--small" type="button" :disabled="page === 0" @click="page--">
          上一页
        </button>
        <span class="muted mono">{{ page + 1 }} / {{ totalPages }}</span>
        <button
          class="btn btn--small"
          type="button"
          :disabled="page + 1 >= totalPages"
          @click="page++"
        >
          下一页
        </button>
      </div>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>事件流</h2>
        <span class="panel-tag">最近 20 条</span>
      </header>
      <ul class="events">
        <li v-for="(event, index) in archive?.recentEvents ?? []" :key="index">
          <span class="mono muted">第 {{ event.year }} 年</span>
          <span class="kind">{{ event.kind }}</span>
          <span>{{ event.message }}</span>
        </li>
        <li v-if="!(archive?.recentEvents.length ?? 0)" class="muted">暂无事件。</li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.archive {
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

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.monuments,
.events {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.monuments li,
.events li {
  display: flex;
  align-items: baseline;
  gap: 12px;
  padding: 9px 10px;
  font-size: 12.5px;
  color: var(--text-dim);
}

.monuments li + li,
.events li + li {
  border-top: 1px solid var(--border);
}

.year {
  color: var(--accent);
  min-width: 84px;
}

.monument-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.kind {
  padding: 1px 8px;
  border-radius: 999px;
  border: 1px solid var(--border);
  color: var(--text-faint);
  font-size: 10px;
}

.reports {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.reports th {
  padding: 8px 10px;
  text-align: left;
  color: var(--text-faint);
  font-weight: 500;
  font-size: 11px;
  border-bottom: 1px solid var(--border);
}

.reports td {
  padding: 9px 10px;
  border-bottom: 1px solid var(--border);
  color: var(--text-dim);
}

.reports tr:last-child td {
  border-bottom: none;
}

.income {
  color: var(--green);
}

.produced {
  max-width: 260px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
  font-size: 11px;
}

.empty {
  text-align: center;
  color: var(--text-faint);
  padding: 18px;
}

.pager {
  display: flex;
  align-items: center;
  gap: 12px;
  justify-content: flex-end;
  margin-top: 12px;
}
</style>
