<script setup lang="ts">
import { invoke } from '@tauri-apps/api/core'
import { computed, ref, watch } from 'vue'
import { engine } from '../engine'
import { tr } from '../i18n'

const dialog = ref<HTMLDialogElement>()
const pending = ref(false)
const actionFailed = ref(false)
const path = computed(() => engine.value.driver_conflict)
const failurePrefix = 'WinDivert unload failed:'
const unloadError = computed(() =>
  engine.value.error.startsWith(failurePrefix)
    ? engine.value.error.slice(failurePrefix.length).trim()
    : '',
)
const unloadFailed = computed(() => !!unloadError.value)

watch(
  [dialog, path, unloadFailed],
  ([element, conflict, failed]) => {
    if (!element) return
    actionFailed.value = false
    if (conflict || failed) {
      if (!element.open) element.showModal()
    } else {
      element.close()
    }
  },
  { flush: 'post' },
)

async function resolve(unload: boolean) {
  if (pending.value) return
  if (unloadFailed.value) {
    dialog.value?.close()
    return
  }
  pending.value = true
  actionFailed.value = false
  try {
    await invoke('engine_resolve_driver', { unload })
  } catch {
    actionFailed.value = true
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <dialog
    ref="dialog"
    class="confirmation-dialog"
    aria-labelledby="driver-dialog-title"
    aria-describedby="driver-dialog-description"
    @cancel.prevent="resolve(false)"
  >
    <h2 id="driver-dialog-title">
      {{
        unloadFailed
          ? tr('Не удалось выгрузить WinDivert', 'Could not unload WinDivert')
          : tr('WinDivert уже занят', 'WinDivert is already in use')
      }}
    </h2>
    <p id="driver-dialog-description">
      {{
        unloadFailed
          ? tr(
              'Закройте приложение, которое использует драйвер, и повторите запуск zapret. Подробности в журнале Obhod.',
              'Close the app using the driver and try starting zapret again. See the Obhod log for details.',
            )
          : tr(
              'WinDivert уже зарегистрирован в Windows. Перед выгрузкой Obhod остановит zapret из папки драйвера, если он запущен. Это может прервать работу сетевых приложений.',
              'WinDivert is already registered in Windows. Obhod will stop any running zapret from the driver folder before unloading it. This may interrupt network apps.',
            )
      }}
    </p>
    <code v-if="path">{{ path }}</code>
    <code v-else-if="unloadError">{{ unloadError }}</code>
    <p v-if="actionFailed" class="form-error" role="alert">
      {{
        tr(
          'Не удалось отправить ответ. Повторите попытку.',
          'Could not send your choice. Try again.',
        )
      }}
    </p>
    <div class="confirmation-dialog-actions">
      <button class="button" type="button" autofocus :disabled="pending" @click="resolve(false)">
        {{ unloadFailed ? tr('Закрыть', 'Close') : tr('Не запускать', 'Cancel launch') }}
      </button>
      <button
        v-if="!unloadFailed"
        class="button primary"
        type="button"
        :disabled="pending"
        @click="resolve(true)"
      >
        {{ tr('Выгрузить и запустить', 'Unload and start') }}
      </button>
    </div>
  </dialog>
</template>
