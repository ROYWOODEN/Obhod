<script setup lang="ts">
import { ref, watch } from 'vue'
import AppIcon from './AppIcon.vue'
import ProxyConnect from './ProxyConnect.vue'
import ProxyControls from './ProxyControls.vue'
import { tr } from '../i18n'
import {
  proxy,
  proxyAction,
  proxyActive,
  proxyDesktop,
  proxyError,
  proxyMessage,
  proxyPending,
  proxyStatus,
} from '../telegramProxy'

const port = ref<number | ''>('')
const autoStart = ref(false)
const defaultDomains = ref(false)
const saved = ref(false)
const rotated = ref(false)
watch(
  [() => proxy.value?.port, () => proxy.value?.autoStart, () => proxy.value?.defaultDomains],
  ([value, startup, defaults]) => {
    port.value = value ?? ''
    autoStart.value = startup ?? false
    defaultDomains.value = defaults ?? false
  },
  { immediate: true },
)

async function save() {
  if (
    typeof port.value !== 'number' ||
    !Number.isInteger(port.value) ||
    port.value < 1 ||
    port.value > 65535
  )
    return
  saved.value = await proxyAction('configure', {
    port: port.value,
    autoStart: autoStart.value,
    defaultDomains: defaultDomains.value,
    rotateSecret: false,
  })
  rotated.value = false
}

async function rotate() {
  if (
    !window.confirm(
      tr(
        'Создать новый ключ? Telegram потребуется подключить заново.',
        'Generate a new key? Telegram will need to reconnect.',
      ),
    )
  )
    return
  rotated.value = await proxyAction('rotate_secret')
}
</script>

<template>
  <div class="panel-title">
    <h2>Telegram Proxy</h2>
    <span class="status" :class="{ healthy: proxy?.phase === 'running' }"
      ><i></i>{{ proxyStatus }}</span
    >
  </div>
  <p v-if="!proxyDesktop" class="panel-description update-note">
    {{
      tr(
        'Для управления прокси откройте настольное приложение Obhod.',
        'Open the Obhod desktop app to manage the proxy.',
      )
    }}
  </p>
  <template v-else>
    <p v-if="proxyError" class="form-error" role="alert">{{ proxyMessage(proxyError) }}</p>
    <template v-if="proxy">
      <div class="setting-row">
        <span
          ><strong>{{ tr('Локальный адрес', 'Local address') }}</strong
          ><small>{{
            tr('Доступен на этом компьютере', 'Available on this computer')
          }}</small></span
        >
        <code>127.0.0.1:{{ proxy.port }}</code>
      </div>
      <div v-if="proxy.version" class="setting-row">
        <strong>{{ tr('Версия прокси', 'Proxy version') }}</strong
        ><code>{{ proxy.version }}</code>
      </div>
      <div class="panel-actions">
        <ProxyControls restart />
      </div>

      <ProxyConnect />

      <form class="proxy-form" @submit.prevent="save" @input="saved = false">
        <h2>{{ tr('Настройки подключения', 'Connection settings') }}</h2>
        <p v-if="proxyActive" class="panel-description">
          {{
            tr(
              'Для смены порта или маршрута сначала остановите прокси.',
              'Stop the proxy before changing its port or route.',
            )
          }}
        </p>
        <label class="field proxy-port"
          ><span>{{ tr('Порт', 'Port') }}</span
          ><input
            v-model.number="port"
            class="input"
            type="number"
            min="1"
            max="65535"
            required
            :disabled="proxyActive || proxyPending"
        /></label>
        <label class="setting-row">
          <span
            ><strong>{{ tr('Запускать вместе с Obhod', 'Start with Obhod') }}</strong
            ><small>{{
              tr(
                'Выключено по умолчанию. Чтобы включить, отметьте и нажмите «Сохранить».',
                'Off by default. Enable this option and click Save to opt in.',
              )
            }}</small></span
          >
          <input v-model="autoStart" class="switch" type="checkbox" :disabled="proxyPending" />
        </label>
        <label class="setting-row">
          <span
            ><strong>{{ tr('Резервное подключение Flowseal', 'Flowseal fallback routing') }}</strong
            ><small>{{
              tr(
                'Использовать резервные маршруты Flowseal, если прямое подключение недоступно.',
                'Use Flowseal fallback routes when the direct connection is unavailable.',
              )
            }}</small></span
          >
          <input
            v-model="defaultDomains"
            class="switch"
            type="checkbox"
            :disabled="proxyActive || proxyPending"
          />
        </label>
        <div class="setting-row">
          <span
            ><strong>{{ tr('Ключ подключения', 'Connection key') }}</strong
            ><small>{{
              tr(
                'После смены ключа подключите Telegram по новой ссылке',
                'After rotating the key, connect Telegram with the new link',
              )
            }}</small></span
          >
          <button
            type="button"
            class="button"
            :disabled="proxyPending || ['starting', 'stopping'].includes(proxy.phase)"
            @click="rotate"
          >
            {{ tr('Создать новый ключ', 'Generate a new key') }}
          </button>
        </div>
        <p v-if="rotated" class="inline-success" role="status">
          {{ tr('Ключ обновлён. Используйте новую ссылку.', 'Key updated. Use the new link.') }}
        </p>
        <div class="panel-actions">
          <button class="button primary" type="submit" :disabled="proxyPending">
            {{ tr('Сохранить', 'Save') }}
          </button>
          <span v-if="saved" class="inline-success" role="status"
            ><AppIcon name="check" :size="16" /> {{ tr('Сохранено', 'Saved') }}</span
          >
          <a class="text-action" href="#/logs?source=telegram"
            >{{ tr('Журнал прокси', 'Proxy logs') }} <AppIcon name="arrow" :size="15"
          /></a>
        </div>
      </form>
    </template>
  </template>
</template>
