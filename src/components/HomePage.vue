<script setup lang="ts">
import { computed, ref } from 'vue'
import AppIcon from './AppIcon.vue'
import ProxyConnect from './ProxyConnect.vue'
import ProxyControls from './ProxyControls.vue'
import {
  engine,
  engineError,
  busy,
  ready,
  desktop,
  chooseStrategy,
  savingSelection,
  loadingEngine,
  configurationError,
  loadEngine,
  running,
  statusText,
  toggleEngine,
  startEngine,
  applySelectedStrategy,
  pendingRestart,
  filters,
  gameNames,
  ipNames,
} from '../engine'

import { localizedError, tr } from '../i18n'
import {
  proxy,
  proxyError,
  proxyMessage,
  proxyStatus,
  proxyAction,
  proxyPending,
  proxyActive,
} from '../telegramProxy'
import { bundledBuild, strategies, selectedStrategy, isFavorite, strategyLabel } from '../zapret'
const strategy = computed(() => selectedStrategy.value?.id ?? '')
function changeStrategy(event: Event) {
  const select = event.target as HTMLSelectElement
  const id = select.value
  select.value = strategy.value
  void chooseStrategy(id)
}
const launching = ref(false)
const favoriteItems = computed(() => strategies.value.filter((s) => isFavorite(s.id)))
const otherItems = computed(() => strategies.value.filter((s) => !isFavorite(s.id)))
const shownFilters = computed(() => (running.value ? engine.value.filters : filters.value))
const selectionChanged = computed(
  () =>
    engine.value.phase === 'running' &&
    !engine.value.diagnostic &&
    engine.value.strategy !== strategy.value,
)
const anyActive = computed(() => (running.value && !engine.value.diagnostic) || proxyActive.value)
const groupBusy = computed(
  () =>
    launching.value ||
    busy.value ||
    proxyPending.value ||
    ['starting', 'stopping'].includes(engine.value.phase) ||
    ['starting', 'stopping'].includes(proxy.value?.phase ?? ''),
)
async function toggleAll() {
  const stop = anyActive.value
  launching.value = true
  engineError.value = ''
  try {
    if (stop) {
      await Promise.all([
        running.value && !engine.value.diagnostic ? toggleEngine() : undefined,
        proxyActive.value ? proxyAction('stop') : undefined,
      ])
    } else {
      await Promise.all([
        startEngine().catch((error) => {
          engineError.value = String(error)
        }),
        proxyAction('start'),
      ])
    }
  } finally {
    launching.value = false
  }
}
</script>

<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Главная', 'Home') }}</h1>
    <p>
      {{
        tr(
          'Управляйте локальными компонентами из одного окна.',
          'Manage your local components in one place.',
        )
      }}
    </p>
  </div>
  <section class="hero" aria-labelledby="hero-title">
    <div class="hero-art" aria-hidden="true">
      <span class="orbit orbit-outer"></span><span class="orbit orbit-middle"></span
      ><span class="orbit orbit-inner"></span><span class="orbit-axis"></span>
      <span class="orbit-node node-top"></span><span class="orbit-node node-right"></span
      ><span class="orbit-node node-left"></span>
      <span class="orbit-core"><AppIcon name="brand" :size="35" /></span>
    </div>
    <div class="hero-copy">
      <h2 id="hero-title">{{ tr('Управление подключением', 'Connection controls') }}</h2>
      <p>{{ tr('zapret и Telegram Proxy', 'zapret and Telegram Proxy') }}</p>
      <div class="hero-actions">
        <button
          class="button hero-button"
          type="button"
          :class="{ 'hero-stop': anyActive }"
          :disabled="groupBusy || (!anyActive && (!ready || !bundledBuild || !proxy || running))"
          @click="toggleAll"
        >
          <AppIcon :name="anyActive ? 'stop' : 'play'" :size="17" />
          {{
            anyActive
              ? tr('Остановить компоненты', 'Stop components')
              : tr('Запустить zapret и прокси', 'Start zapret and proxy')
          }}
        </button>
      </div>
    </div>
  </section>
  <div class="section-heading">
    <h2>{{ tr('Компоненты', 'Components') }}</h2>
  </div>
  <div class="component-grid">
    <section
      class="surface component-card"
      :class="{ 'component-running': engine.phase === 'running' && !engine.diagnostic }"
      aria-labelledby="zapret-title"
    >
      <div class="component-top">
        <span class="component-icon green"><AppIcon name="shield" :size="23" /></span>
        <span class="status" :class="{ healthy: engine.phase === 'running' && !engine.diagnostic }"
          ><i></i>{{ statusText }}</span
        >
      </div>
      <div class="component-heading">
        <h3 id="zapret-title">zapret</h3>
        <p>{{ bundledBuild ? `Flowseal ${bundledBuild.version}` : 'Flowseal' }}</p>
      </div>
      <div v-if="bundledBuild" class="component-fields">
        <label class="field"
          ><span>{{ tr('Стратегия', 'Strategy') }}</span>
          <select
            :value="strategy"
            :disabled="!ready || savingSelection"
            class="input"
            @change="changeStrategy"
          >
            <optgroup v-if="favoriteItems.length" :label="tr('Избранное', 'Favorites')">
              <option v-for="item in favoriteItems" :key="item.id" :value="item.id">
                {{ strategyLabel(item) }}
              </option>
            </optgroup>
            <optgroup v-if="otherItems.length" :label="tr('Стратегии', 'Strategies')">
              <option v-for="item in otherItems" :key="item.id" :value="item.id">
                {{ strategyLabel(item) }}
              </option>
            </optgroup>
          </select>
        </label>
      </div>
      <a v-if="ready" class="panel-description" href="#/zapret">
        {{ tr('Игровой фильтр', 'Game filter') }} · {{ gameNames[shownFilters.game] }} <br />IPSet ·
        {{ ipNames[shownFilters.ipset] }}
      </a>
      <p v-if="engineError || engine.error" class="form-error" role="alert">
        {{ localizedError(engineError || engine.error, 'zapret') }} ·
        <a href="#/logs?source=zapret">{{ tr('Журнал', 'Logs') }}</a>
      </p>
      <div v-if="!ready && desktop && !loadingEngine" class="panel-actions">
        <button type="button" class="button" :disabled="loadingEngine" @click="loadEngine()">
          {{ tr('Повторить загрузку', 'Retry loading') }}
        </button>
        <button
          v-if="configurationError"
          type="button"
          class="button"
          :disabled="loadingEngine"
          @click="loadEngine(true)"
        >
          {{ tr('Сбросить настройки zapret', 'Reset zapret settings') }}
        </button>
      </div>
      <p v-if="running" class="panel-description">
        {{ tr('Запущенная стратегия', 'Active strategy') }} ·
        {{ engine.strategy }}
      </p>
      <div class="card-footer">
        <button
          class="button"
          :class="{ primary: !running }"
          type="button"
          :disabled="(!ready && !running) || busy || engine.phase === 'stopping'"
          @click="toggleEngine"
        >
          <AppIcon :name="running ? 'stop' : 'play'" :size="16" />
          {{ running ? tr('Остановить', 'Stop') : tr('Запустить', 'Start') }}
        </button>
        <button
          v-if="selectionChanged || pendingRestart"
          type="button"
          class="button primary"
          :disabled="busy"
          @click="applySelectedStrategy"
        >
          {{
            pendingRestart
              ? tr('Перезапустить', 'Restart')
              : tr('Применить стратегию', 'Apply strategy')
          }}
        </button>
        <a v-else class="text-action" href="#/strategies"
          >{{ tr('Стратегии', 'Strategies') }} <AppIcon name="arrow" :size="15"
        /></a>
      </div>
    </section>
    <section
      class="surface component-card"
      :class="{ 'component-running': proxy?.phase === 'running' }"
      aria-labelledby="telegram-title"
    >
      <div class="component-top">
        <span class="component-icon blue"><AppIcon name="send" :size="22" /></span>
        <span class="status" :class="{ healthy: proxy?.phase === 'running' }"
          ><i></i>{{ proxyStatus }}</span
        >
      </div>
      <div class="component-heading">
        <h3 id="telegram-title">Telegram Proxy</h3>
        <p>{{ tr('Локальное подключение для Telegram', 'Local connection for Telegram') }}</p>
      </div>
      <div class="component-fields endpoint">
        <ProxyConnect v-if="proxy" compact />
        <p v-if="proxyError" class="form-error" role="alert">{{ proxyMessage(proxyError) }}</p>
      </div>
      <div class="card-footer">
        <ProxyControls />
        <a class="text-action" href="#/telegram"
          >{{ tr('Настройки', 'Settings') }} <AppIcon name="arrow" :size="15"
        /></a>
      </div>
    </section>
  </div>
</template>
