<script setup lang="ts">
import { ref, watch } from 'vue'
import AppIcon from './AppIcon.vue'
import { tr } from '../i18n'
import { proxy, proxyPending, proxyRequest, type ProxyConnection } from '../telegramProxy'
defineProps<{ compact?: boolean }>()
const connection = ref<ProxyConnection>()
const feedback = ref<'link' | 'secret' | 'manual' | 'openFailed'>()
watch(
  () => proxy.value?.revision,
  (_, previous) => {
    if (proxy.value?.logs[0]?.event === 'secret_rotated' && proxy.value.revision !== previous)
      hideConnection()
  },
)
watch(() => proxy.value?.port, hideConnection)
function hideConnection() {
  connection.value = undefined
  feedback.value = undefined
}
async function revealConnection() {
  try {
    connection.value = await proxyRequest<ProxyConnection>('proxy_connection')
  } catch {
    connection.value = undefined
  }
}

async function copyConnection(field: 'link' | 'secret') {
  let data: ProxyConnection
  try {
    data = await proxyRequest<ProxyConnection>('proxy_connection')
  } catch {
    return
  }
  try {
    await navigator.clipboard.writeText(data[field])
    feedback.value = field
  } catch {
    connection.value = data
    feedback.value = 'manual'
  }
}

async function openTelegram() {
  feedback.value = undefined
  try {
    await proxyRequest('proxy_open_telegram')
  } catch {
    await revealConnection()
    feedback.value = 'openFailed'
  }
}
</script>
<template>
  <section class="proxy-connect" :aria-labelledby="compact ? undefined : 'proxy-connect-title'">
    <h2 v-if="!compact" id="proxy-connect-title">
      {{ tr('Подключение в Telegram Desktop', 'Connect in Telegram Desktop') }}
    </h2>
    <p v-if="!compact" class="panel-description">
      {{
        tr(
          'Откройте ссылку и подтвердите добавление прокси в Telegram. Для подключения запустите прокси в Obhod.',
          'Open the link and confirm the proxy in Telegram. Start the proxy in Obhod to connect.',
        )
      }}
    </p>
    <div class="panel-actions">
      <button class="button primary" type="button" :disabled="proxyPending" @click="openTelegram">
        <AppIcon name="send" :size="16" /> {{ tr('Добавить в Telegram', 'Add to Telegram') }}
      </button>
      <button class="button" type="button" :disabled="proxyPending" @click="copyConnection('link')">
        {{ tr('Скопировать ссылку', 'Copy link') }}
      </button>
      <button
        v-if="!compact"
        class="button"
        type="button"
        :disabled="proxyPending"
        :aria-expanded="Boolean(connection)"
        aria-controls="proxy-manual"
        @click="connection ? hideConnection() : revealConnection()"
      >
        {{
          connection
            ? tr('Скрыть параметры', 'Hide details')
            : tr('Показать параметры', 'Show details')
        }}
      </button>
    </div>
    <p v-if="feedback" class="panel-description" role="status">
      {{
        feedback === 'link'
          ? tr('Ссылка скопирована.', 'Link copied.')
          : feedback === 'secret'
            ? tr('Секрет скопирован.', 'Secret copied.')
            : feedback === 'openFailed'
              ? tr(
                  'Telegram не открылся. Используйте параметры ниже.',
                  'Telegram did not open. Use the details below.',
                )
              : tr(
                  'Выделите и скопируйте значение из поля.',
                  'Select and copy the value from the field.',
                )
      }}
    </p>
    <div v-if="connection" id="proxy-manual" class="proxy-manual">
      <p class="panel-description">
        {{
          tr(
            'В Telegram Desktop откройте «Настройки → Продвинутые настройки → Тип соединения → Добавить прокси». Выберите MTProto, заполните поля и сохраните.',
            'In Telegram Desktop, open Settings → Advanced → Connection Type → Add Proxy. Choose MTProto, fill in the fields and save.',
          )
        }}
      </p>
      <dl class="proxy-address">
        <div>
          <dt>{{ tr('Тип', 'Type') }}</dt>
          <dd><code>MTProto</code></dd>
        </div>
        <div>
          <dt>{{ tr('Сервер', 'Server') }}</dt>
          <dd>
            <code>{{ connection.server }}</code>
          </dd>
        </div>
        <div>
          <dt>{{ tr('Порт', 'Port') }}</dt>
          <dd>
            <code>{{ connection.port }}</code>
          </dd>
        </div>
      </dl>
      <label class="field"
        ><span>{{ tr('Секрет', 'Secret') }}</span>
        <input
          class="input proxy-link"
          type="text"
          :value="connection.secret"
          readonly
          @focus="($event.target as HTMLInputElement).select()"
        />
      </label>
      <div class="panel-actions">
        <button class="button" type="button" @click="copyConnection('secret')">
          {{ tr('Скопировать секрет', 'Copy secret') }}
        </button>
      </div>
      <label class="field proxy-full-link"
        ><span>{{ tr('Ссылка Telegram', 'Telegram link') }}</span>
        <input
          class="input proxy-link"
          type="text"
          :value="connection.link"
          readonly
          @focus="($event.target as HTMLInputElement).select()"
        />
      </label>
    </div>
  </section>
</template>
