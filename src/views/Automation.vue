<script setup lang="ts">
import { computed, ref } from "vue";

import { useEngineStore } from "../stores/engine";

const engine = useEngineStore();
const automation = computed(() => engine.snapshot?.automation ?? null);
const resources = computed(() => engine.snapshot?.resources ?? []);

const newResource = ref("steel");
const newThreshold = ref("100");
const newCooldown = ref("10");
const message = ref<string | null>(null);

async function toggleAll(): Promise<void> {
  await engine.setAutomation(!(automation.value?.enabled ?? false));
}

async function addRule(): Promise<void> {
  message.value = null;
  const threshold = newThreshold.value.trim();
  const cooldown = Number(newCooldown.value);
  if (!threshold || Number.isNaN(cooldown) || cooldown < 0) {
    message.value = "阈值与冷却必须是合法数字";
    return;
  }
  await engine.saveRule({
    id: `auto_${newResource.value}`,
    resource: newResource.value,
    threshold,
    cooldownSec: cooldown,
    enabled: true,
  });
}

async function removeRule(id: string): Promise<void> {
  await engine.deleteRule(id);
}

async function setRuleEnabled(rule: {
  id: string;
  resource: string;
  threshold: string;
  cooldownSec: number;
  enabled: boolean;
}): Promise<void> {
  await engine.saveRule({
    id: rule.id,
    resource: rule.resource,
    threshold: rule.threshold,
    cooldownSec: rule.cooldownSec,
    enabled: !rule.enabled,
  });
}
</script>

<template>
  <div class="automation">
    <section class="card panel">
      <header class="panel-head">
        <h2>自动化</h2>
        <button class="btn btn--small" type="button" @click="toggleAll">
          {{ automation?.enabled ? "已启用 · 点击停用" : "已停用 · 点击启用" }}
        </button>
      </header>

      <p class="note">
        规则会在资源超过阈值时，把超出部分按当前市价卖出；冷却避免每拍都触发。
      </p>

      <form class="form" @submit.prevent="addRule">
        <label>
          资源
          <select v-model="newResource">
            <option v-for="res in resources" :key="res.id" :value="res.id">{{ res.name }}</option>
          </select>
        </label>
        <label>
          阈值
          <input v-model="newThreshold" class="mono" inputmode="decimal" />
        </label>
        <label>
          冷却（秒）
          <input v-model="newCooldown" class="mono" inputmode="decimal" />
        </label>
        <button class="btn btn--primary btn--small" type="submit">保存规则</button>
      </form>
      <p v-if="message" class="error">{{ message }}</p>

      <ul class="rules">
        <li v-for="rule in automation?.rules ?? []" :key="rule.id" class="rule">
          <span class="mono">{{ rule.id }}</span>
          <span class="muted">{{ rule.resource }} &gt; {{ rule.threshold }}</span>
          <span class="muted">冷却 {{ rule.cooldownSec }}s</span>
          <span class="dot" :class="{ 'dot--live': rule.enabled, 'dot--paused': !rule.enabled }" />
          <div class="rule-actions">
            <button class="btn btn--small" type="button" @click="setRuleEnabled(rule)">
              {{ rule.enabled ? "停用" : "启用" }}
            </button>
            <button class="btn btn--small btn--danger" type="button" @click="removeRule(rule.id)">
              删除
            </button>
          </div>
        </li>
        <li v-if="!(automation?.rules.length ?? 0)" class="empty">还没有规则。</li>
      </ul>
    </section>

    <section class="card panel">
      <header class="panel-head">
        <h2>最近动作</h2>
        <span class="panel-tag">审计日志</span>
      </header>
      <ul class="log">
        <li v-for="(action, index) in automation?.actions ?? []" :key="`${action.ruleId}-${index}`">
          <span class="mono">T+{{ Math.floor(action.atSec) }}s</span>
          <span>{{ action.resource }} × {{ action.amount }}</span>
          <span class="mono income">+{{ action.total }}</span>
          <span class="muted">{{ action.ruleId }}</span>
        </li>
        <li v-if="!(automation?.actions.length ?? 0)" class="empty">暂无动作。</li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.automation {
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

.form {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 12px;
  margin-bottom: 16px;
}

.form label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: var(--text-faint);
  font-size: 11px;
}

.form select,
.form input {
  padding: 6px 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text);
  font-size: 12.5px;
  min-width: 110px;
}

.error {
  color: var(--red);
  font-size: 12px;
  margin-bottom: 10px;
}

.rules {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.rule {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 10px;
  border-radius: var(--radius-sm);
  font-size: 12.5px;
}

.rule + .rule {
  border-top: 1px solid var(--border);
}

.rule-actions {
  margin-left: auto;
  display: flex;
  gap: 6px;
}

.muted {
  color: var(--text-faint);
  font-size: 11.5px;
}

.empty {
  color: var(--text-faint);
  font-size: 12.5px;
  padding: 8px 10px;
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
  align-items: center;
  gap: 12px;
  padding: 8px 10px;
  font-size: 12px;
  color: var(--text-dim);
}

.log li + li {
  border-top: 1px solid var(--border);
}

.income {
  color: var(--green);
}
</style>
