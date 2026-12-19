<script setup lang="ts">
import { computed, ref } from 'vue'
import { desktop, ready, engineError, saveList } from '../engine'
import { tr } from '../i18n'
import {
  bundledBuild,
  countEntries,
  files,
  getList,
  listDrafts,
  referenceFiles,
  tidyList,
  type ListFile,
} from '../zapret'

const props = defineProps<{ ipset: boolean }>()
const activeFile = ref<ListFile>(props.ipset ? files[3] : files[0])
const definitions = computed(() => [
  {
    file: files[0],
    title: tr('Домены пользователя', 'User domains'),
    hint: tr('Для этих доменов применяется стратегия.', 'The strategy applies to these domains.'),
  },
  {
    file: files[1],
    title: tr('Исключения доменов', 'Domain exclusions'),
    hint: tr('Эти домены исключаются из обработки.', 'These domains are excluded from processing.'),
  },
  {
    file: files[2],
    title: tr('Исключения IP', 'IP exclusions'),
    hint: tr(
      'IP-адреса и сети CIDR, которые нужно пропустить.',
      'IP addresses and CIDR ranges to skip.',
    ),
  },
  {
    file: files[3],
    title: tr('IPSet · Мои адреса', 'IPSet · My addresses'),
    hint: tr(
      'Личные IP и сети CIDR. Используются в режимах «По списку» и «Только мои».',
      'Personal IPs and CIDR networks used in By list and Personal only modes.',
    ),
  },
])
const definition = computed(() => definitions.value.find((item) => item.file === activeFile.value)!)
const reference = computed(() => referenceFiles[files.indexOf(activeFile.value)])
const original = computed(() =>
  reference.value ? bundledBuild.value?.original[reference.value] : undefined,
)
const savedText = computed(() => getList(activeFile.value))
const text = computed({
  get: () => listDrafts[activeFile.value] ?? savedText.value,
  set: (value) => {
    listDrafts[activeFile.value] = value
  },
})

const saving = ref(false)
async function save() {
  const file = activeFile.value
  const value = text.value
  saving.value = true
  try {
    await saveList(file, value)
    if (listDrafts[file] === value) delete listDrafts[file]
  } catch {
    // The engine reports the error. Keep the draft available for export or retry.
  } finally {
    saving.value = false
  }
}

function exportList() {
  const content = text.value.replace(/\r?\n/g, '\r\n')
  const url = URL.createObjectURL(new Blob([content], { type: 'text/plain;charset=utf-8' }))
  const link = document.createElement('a')
  link.href = url
  link.download = activeFile.value
  link.click()
  window.setTimeout(() => URL.revokeObjectURL(url), 1000)
}
</script>

<template>
  <div class="page-heading heading-with-action">
    <div>
      <h1 tabindex="-1">{{ tr('Списки', 'Lists') }}</h1>
      <p>
        {{
          tr(
            'Пользовательские домены, исключения и IPSet zapret.',
            'Custom domains, exclusions and the zapret IPSet.',
          )
        }}
      </p>
    </div>
  </div>

  <div class="lists-layout">
    <aside class="surface panel list-panel">
      <nav class="list-nav" :aria-label="tr('Файлы списков', 'List files')">
        <button
          v-for="item in definitions"
          :key="item.file"
          type="button"
          :aria-pressed="item.file === activeFile"
          @click="activeFile = item.file"
        >
          <span>{{ item.title }}</span
          ><code>{{ item.file }}</code>
        </button>
      </nav>
    </aside>

    <section class="surface panel list-editor">
      <div class="panel-title">
        <h2>{{ definition.title }}</h2>
      </div>
      <p class="panel-description">{{ definition.hint }}</p>
      <label class="field list-text">
        <span
          ><code>lists/{{ activeFile }}</code></span
        >
        <textarea
          v-model="text"
          class="input"
          rows="12"
          spellcheck="false"
          :placeholder="tr('По одной записи в строке', 'One entry per line')"
        ></textarea>
      </label>
      <div class="list-actions">
        <a v-if="activeFile === files[3]" class="text-action" href="#/zapret">{{
          tr('Настроить IPSet', 'Configure IPSet')
        }}</a>
        <button class="button" type="button" @click="text = tidyList(text, 'sort')">
          {{ tr('Сортировать', 'Sort') }}
        </button>
        <button class="button" type="button" @click="text = tidyList(text, 'dedupe')">
          {{ tr('Убрать дубли', 'Remove duplicates') }}
        </button>
        <button class="button" type="button" @click="exportList">
          {{ tr('Скачать .txt', 'Download .txt') }}
        </button>
        <button
          class="button primary"
          type="button"
          :disabled="!desktop || text === savedText || !ready || saving"
          @click="save"
        >
          {{ tr('Сохранить', 'Save') }}
        </button>
      </div>
      <p v-if="engineError" role="alert" class="form-error">{{ engineError }}</p>
      <p class="panel-description" aria-live="polite">
        {{ tr('Записей', 'Entries') }} {{ countEntries(text) }} ·
        {{
          text !== savedText
            ? tr('Есть несохранённые изменения.', 'Unsaved changes.')
            : tr(
                desktop
                  ? 'Сохранено. Применится при следующем запуске стратегии.'
                  : 'Редактирование доступно в настольном Obhod.',
                desktop
                  ? 'Saved. Changes apply the next time the strategy starts.'
                  : 'Editing is available in Obhod desktop.',
              )
        }}
      </p>
      <details v-if="original !== undefined" class="reference-list">
        <summary>
          {{ tr('Базовый список сборки', 'Built-in list') }} · <code>{{ reference }}</code>
        </summary>
        <textarea
          class="input"
          rows="7"
          readonly
          :value="original"
          :aria-label="tr('Базовый список сборки', 'Built-in list')"
        ></textarea>
      </details>
    </section>
  </div>
</template>
