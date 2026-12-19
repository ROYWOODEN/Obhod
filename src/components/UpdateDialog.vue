<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  restoreComponents,
  dismissUpdateDialog,
  installUpdate,
  updateInstallation,
} from '../appState'
import { locale, localizedError, tr } from '../i18n'
import AppIcon from './AppIcon.vue'

const dialog = ref<HTMLDialogElement>()
const title = ref<HTMLHeadingElement>()
const phase = computed(() => updateInstallation.phase)
const downloading = computed(() => phase.value === 'downloading')
const active = computed(() => downloading.value || phase.value === 'installing')
const percentage = computed(() => {
  const { downloaded, total } = updateInstallation
  if (!downloading.value || !total) return undefined
  return Math.min(100, Math.floor((downloaded / total) * 100))
})
const downloadedSize = computed(() => {
  const format = new Intl.NumberFormat(locale.value, {
    style: 'unit',
    unit: 'megabyte',
    maximumFractionDigits: 1,
  })
  return format.format(updateInstallation.downloaded / 1_000_000)
})
const stage = computed(() => {
  switch (phase.value) {
    case 'installing':
      return { title: tr('Устанавливаем обновление', 'Installing update'), icon: 'refresh' }
    case 'failed':
      return { title: tr('Не удалось обновить Obhod', 'Could not update Obhod'), icon: 'info' }
    case 'complete':
      return { title: tr('Obhod обновлён', 'Obhod is up to date'), icon: 'check' }
    default:
      return { title: tr('Загружаем обновление', 'Downloading update'), icon: 'download' }
  }
})

watch(
  [dialog, phase],
  ([element, current]) => {
    if (!element) return
    if (current === 'idle') {
      if (element.open) element.close()
      return
    }
    if (!element.open) element.showModal()
    if (current !== 'installing') title.value?.focus()
  },
  { flush: 'post' },
)
</script>

<template>
  <dialog
    ref="dialog"
    class="confirmation-dialog update-dialog"
    aria-labelledby="update-dialog-title"
    aria-describedby="update-dialog-description"
    @cancel.prevent="dismissUpdateDialog"
  >
    <div class="update-dialog-heading">
      <span class="update-dialog-icon" :class="{ 'is-error': phase === 'failed' }">
        <AppIcon :name="stage.icon" :size="24" :class="{ 'update-spin': phase === 'installing' }" />
      </span>
      <div>
        <h2 id="update-dialog-title" ref="title" tabindex="-1" aria-live="polite">
          {{ stage.title }}
        </h2>
        <span class="update-dialog-version">Obhod {{ updateInstallation.version }}</span>
      </div>
    </div>
    <p v-if="phase === 'failed'" id="update-dialog-description" class="form-error" role="alert">
      {{ localizedError(updateInstallation.error, 'update') }}
    </p>
    <p v-else id="update-dialog-description">
      {{
        phase === 'complete'
          ? tr('Новая версия уже запущена.', 'The new version is now running.')
          : tr(
              'После установки Obhod перезапустится автоматически.',
              'Obhod will restart automatically after installation.',
            )
      }}
    </p>
    <p v-if="phase === 'failed' && updateInstallation.canRestore" class="panel-description">
      {{
        tr(
          'Можно снова запустить остановленные компоненты. Windows может запросить подтверждение.',
          'You can restart the stopped components. Windows may ask for confirmation.',
        )
      }}
    </p>
    <p v-if="updateInstallation.restoreError" role="alert" class="form-error">
      {{ updateInstallation.restoreError }}
    </p>
    <div v-if="active" class="update-dialog-progress">
      <progress aria-labelledby="update-dialog-title" :value="percentage" max="100"></progress>
      <span v-if="downloading" aria-hidden="true">
        {{ percentage === undefined ? downloadedSize : `${percentage}%` }}
      </span>
    </div>
    <div v-else class="confirmation-dialog-actions">
      <button
        class="button"
        :class="{ primary: phase === 'complete' }"
        type="button"
        @click="dismissUpdateDialog"
      >
        {{ phase === 'complete' ? tr('Готово', 'Done') : tr('Закрыть', 'Close') }}
      </button>
      <button
        v-if="phase === 'failed' && updateInstallation.canRestore"
        class="button"
        type="button"
        :disabled="updateInstallation.restoring"
        @click="restoreComponents"
      >
        {{ tr('Запустить компоненты', 'Restart components') }}
      </button>
      <button
        v-if="phase === 'failed'"
        :disabled="updateInstallation.restoring"
        class="button primary"
        type="button"
        @click="installUpdate"
      >
        <AppIcon name="refresh" :size="16" />
        {{ tr('Повторить', 'Try again') }}
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.update-dialog {
  border-top: 3px solid var(--green);
}
.update-dialog-heading {
  display: flex;
  align-items: center;
  gap: 14px;
}
.update-dialog-heading h2 {
  line-height: 1.25;
}
.update-dialog-heading h2:focus {
  outline: none;
}
.update-dialog-icon {
  display: grid;
  flex: none;
  place-items: center;
  width: 48px;
  height: 48px;
  border-radius: 12px;
  background: var(--green-soft);
  color: var(--green);
}
.update-dialog-icon.is-error,
.update-dialog .form-error {
  color: var(--error);
}
.update-dialog-icon.is-error {
  background: var(--subtle);
}
.update-dialog-version {
  display: block;
  margin-top: 4px;
  color: var(--green);
  font-size: 13px;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.update-dialog p {
  margin-top: 16px;
}
.update-dialog-progress {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 18px;
  color: var(--green);
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.update-dialog-progress progress {
  flex: 1;
  width: 100%;
  min-width: 0;
  height: 10px;
  accent-color: var(--green);
}
</style>
