<script setup lang="ts">
import { computed, ref, watch, onMounted, onUnmounted } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import AppIcon from './AppIcon.vue'
import { activity, logText } from '../appState'
import { locale, localizedError, tr } from '../i18n'
import { proxy, proxyMessage } from '../telegramProxy'

type Entry = { source: string; time: number; message: string }
const saved = ref<Entry[]>([]),
  logError = ref('')
let timer: number | undefined
async function refresh() {
  try {
    saved.value = await invoke<Entry[]>('journal_entries')
  } catch (e) {
    logError.value = String(e)
  }
}
async function showFolder() {
  try {
    await invoke('journal_folder')
  } catch (e) {
    logError.value = String(e)
  }
}
onMounted(() => {
  if (isTauri()) {
    void refresh()
    timer = window.setInterval(refresh, 3000)
  }
})
onUnmounted(() => clearInterval(timer))
const props = defineProps<{ source: string }>()
const sourceNames = computed<Record<string, string>>(() => ({
  zapret: 'zapret',
  telegram: 'Telegram Proxy',
  app: 'Obhod',
  diagnostics: tr('Диагностика', 'Diagnostics'),
}))
const source = ref(props.source)
const search = ref('')
watch(
  () => props.source,
  (value) => {
    source.value = value
  },
)
const entries = computed(() => {
  const local = activity.map((item) => ({
    ...item,
    id: `local-${item.id}`,
    message: logText(item.event, item.detail),
  }))
  const process = (proxy.value?.logs ?? []).map((item) => ({
    id: `proxy-${item.id}`,
    source: 'telegram',
    time: item.time * 1000,
    message:
      item.event === 'output'
        ? (item.detail ?? '')
        : [proxyMessage(item.event), item.detail].filter(Boolean).join(' · '),
  }))
  const historical = saved.value.map((e, i) => {
    let message = e.message
    if (e.source === 'zapret' && e.message.startsWith('failed '))
      message = localizedError(e.message, 'zapret')
    if (e.source === 'app' && e.message.startsWith('Update check:'))
      message = localizedError(e.message, 'update')
    if (e.source === 'telegram' && !e.message.startsWith('output ')) {
      const code = e.message.split(' ', 1)[0]!
      message = e.message.replace(code, proxyMessage(code))
    }
    return { ...e, id: 'disk-' + i, message }
  })
  return [...local, ...(isTauri() ? historical : process)]
    .filter(
      (item) =>
        (!source.value || item.source === source.value) &&
        item.message.toLowerCase().includes(search.value.trim().toLowerCase()),
    )
    .sort((a, b) => b.time - a.time)
})
</script>

<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Журналы', 'Logs') }}</h1>
    <p>
      {{
        tr('События Obhod и локальных компонентов.', 'Events from Obhod and its local components.')
      }}
    </p>
  </div>
  <section class="surface data-panel" :aria-label="tr('Журнал событий', 'Event log')">
    <div class="data-toolbar">
      <button v-if="isTauri()" class="button" @click="showFolder">
        {{ tr('Открыть папку журналов', 'Open log folder') }}
      </button>
      <p v-if="logError" role="alert">{{ localizedError(logError, 'app') }}</p>
      <div class="toolbar-filters">
        <select v-model="source" class="input" :aria-label="tr('Источник', 'Source')">
          <option value="">{{ tr('Все источники', 'All sources') }}</option>
          <option v-for="(name, key) in sourceNames" :key="key" :value="key">{{ name }}</option>
        </select>
      </div>
      <label class="search-field"
        ><AppIcon name="search" :size="17" /><input
          v-model="search"
          type="search"
          :placeholder="tr('Поиск по событиям', 'Search events')"
          :aria-label="tr('Поиск по событиям', 'Search events')"
      /></label>
    </div>
    <div v-if="!entries.length" class="empty-state">
      <span class="component-icon green"><AppIcon name="terminal" /></span
      ><strong>{{ tr('Событий по этому фильтру нет', 'No events match this filter') }}</strong>
    </div>
    <div v-else class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">{{ tr('Время', 'Time') }}</th>
            <th scope="col">{{ tr('Источник', 'Source') }}</th>
            <th scope="col">{{ tr('Событие', 'Event') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="entry in entries" :key="entry.id">
            <td>
              <code>{{ new Date(entry.time).toLocaleTimeString(locale) }}</code>
            </td>
            <td>{{ sourceNames[entry.source] ?? entry.source }}</td>
            <td>{{ entry.message }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
