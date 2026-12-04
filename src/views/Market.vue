<script setup lang="ts">
import { computed } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const rows = computed(() => engine.snapshot?.market ?? []);

async function sellAll(res: string): Promise<void> {
  await engine.sellResource(res);
}
</script>

<template>
  <div class="market">
    <section class="card panel">
      <header class="panel-head">
        <h2>市场</h2>
        <span class="panel-tag">卖得越多，单价越低</span>
      </header>

      <table class="rows">
        <thead>
          <tr>
            <th>资源</th>
            <th>当前单价</th>
            <th>累计卖出</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in rows" :key="row.res">
            <td class="name">{{ row.name }}</td>
            <td class="mono">{{ row.price }}</td>
            <td class="mono">{{ row.sold }}</td>
            <td class="actions">
              <button class="btn btn--small" type="button" @click="sellAll(row.res)">
                全部卖出
              </button>
            </td>
          </tr>
          <tr v-if="!rows.length">
            <td colspan="4" class="empty">等待引擎快照……</td>
          </tr>
        </tbody>
      </table>

      <p class="note">
        市场价格随累计卖出量衰减；转生（P5）会重置累计量。想无人值守地卖货，去「自动化」页配置规则。
      </p>
    </section>
  </div>
</template>

<style scoped>
.market {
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

.rows {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

.rows th {
  padding: 8px 10px;
  text-align: left;
  color: var(--text-faint);
  font-weight: 500;
  font-size: 11px;
  border-bottom: 1px solid var(--border);
}

.rows td {
  padding: 10px;
  border-bottom: 1px solid var(--border);
  color: var(--text-dim);
}

.rows tr:last-child td {
  border-bottom: none;
}

.name {
  color: var(--text);
}

.actions {
  text-align: right;
}

.empty {
  color: var(--text-faint);
  text-align: center;
  padding: 18px;
}

.note {
  margin-top: 14px;
  color: var(--text-faint);
  font-size: 11.5px;
  line-height: 1.7;
}
</style>
