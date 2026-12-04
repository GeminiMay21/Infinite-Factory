<script setup lang="ts">
import { computed } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const rows = computed(() => engine.snapshot?.market ?? []);
const orders = computed(() => engine.snapshot?.orders ?? []);

async function sellAll(res: string): Promise<void> {
  await engine.sellResource(res);
}

async function accept(id: number): Promise<void> {
  await engine.acceptOrder(id);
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

    <section class="card panel">
      <header class="panel-head">
        <h2>限时订单</h2>
        <span class="panel-tag">溢价收购 · 过期作废</span>
      </header>

      <ul class="orders">
        <li v-for="order in orders" :key="order.id" class="order">
          <div class="order-main">
            <strong>{{ order.name }} × {{ order.amount }}</strong>
            <span class="mono muted">
              单价 {{ order.unitPrice }} · 总价 {{ order.total }}
            </span>
          </div>
          <span class="mono countdown">{{ Math.ceil(order.expiresInSec) }}s</span>
          <button class="btn btn--primary btn--small" type="button" @click="accept(order.id)">
            接单
          </button>
        </li>
        <li v-if="!orders.length" class="empty">
          暂无订单。每 2 游戏分钟生成一单，最多同时 3 单。
        </li>
      </ul>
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

.orders {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.order {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px;
  border-radius: var(--radius-sm);
}

.order + .order {
  border-top: 1px solid var(--border);
}

.order-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
}

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.countdown {
  color: var(--amber);
  font-size: 12px;
}

.empty {
  color: var(--text-faint);
  font-size: 12px;
  padding: 10px;
}
</style>
