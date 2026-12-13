import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { computed, reactive, ref, watch } from 'vue'
import { bundledBuild, lists, selected, selectedStrategy, type Build, type ListFile } from './zapret'
import { tr } from './i18n'

export const desktop = isTauri()
type Status = {
  phase: string
  strategy: string
  error: string
  diagnostic: boolean
  driver_conflict: string | null
}
type Preferences = {
  autoStart: boolean
  strategy: string
  lists: Record<string, string>
}
export const engine = ref<Status>({
  phase: '',
  strategy: '',
  error: '',
  diagnostic: false,
  driver_conflict: null,
})
export const ready = ref(false)
export const busy = ref(false)
export const engineError = ref('')
export const autoEngine = ref(false)
export type ProbeRow = {
  host: string
  method: string
  outcome: string
  milliseconds: number
  status: number | null
}
export type DiagnosticResult = { strategy: string; rows: ProbeRow[]; error?: string }
export const diagnosis = reactive({
  total: 0,
  methods: [] as string[],
  results: [] as DiagnosticResult[],
})
export async function diagnose(
  strategies: string[],
  hosts: string[],
  methods: string[],
  timeout: number,
  stopCurrent: boolean,
) {
  engineError.value = ''
  busy.value = true
  try {
    if (stopCurrent) await stopEngineAndWait()
    diagnosis.total = strategies.length
    diagnosis.methods = methods
    diagnosis.results = []
    await invoke('engine_diagnose', {
      choice: engineChoice(),
      plan: { strategies, hosts, methods, timeout },
    })
  } catch (e) {
    engineError.value = String(e)
  } finally {
    busy.value = false
  }
}
export const running = computed(() =>
  ['running', 'starting', 'stopping'].includes(engine.value.phase),
)
export const statusText = computed(
  () =>
    ({
      running: engine.value.diagnostic
        ? tr('Идёт диагностика', 'Testing')
        : tr('Работает', 'Running'),
      starting: tr('Запускается', 'Starting'),
      stopping: tr('Останавливается', 'Stopping'),
      failed: tr('Ошибка', 'Error'),
    })[engine.value.phase] ?? tr('Остановлен', 'Stopped'),
)
if (desktop)
  watch(engineError, (message) => {
    if (message)
      void invoke('journal_ui_error', { message: 'zapret: ' + message }).catch(() => undefined)
  })
let queued: Promise<void> = Promise.resolve()
function engineChoice(): Preferences {
  return {
    strategy: selectedStrategy.value?.id ?? '',
    autoStart: autoEngine.value,
    lists: { ...lists },
  }
}
function save(change?: { file: ListFile; value: string }) {
  queued = queued
    .catch(() => undefined)
    .then(async () => {
      // Include lists committed by earlier writes, never their unconfirmed drafts.
      const choice = engineChoice()
      if (change) choice.lists[change.file] = change.value
      await invoke<void>('engine_configure', { choice })
      if (change) lists[change.file] = change.value
    })
  void queued.catch((e) => {
    engineError.value = String(e)
  })
  return queued
}
export async function saveList(file: ListFile, value: string) {
  engineError.value = ''
  await save({ file, value })
}
export async function initializeEngine() {
  if (!desktop) return
  try {
    await listen<Status>('engine-changed', (e) => {
      engine.value = e.payload
    })
    await listen<DiagnosticResult>('engine-diagnostic-result', ({ payload }) =>
      diagnosis.results.push(payload),
    )
    engine.value = await invoke('engine_status')
    const prefs = await invoke<Preferences>('engine_preferences')
    bundledBuild.value = await invoke<Build>('engine_build')
    Object.assign(lists, prefs.lists)
    selected.value = prefs.strategy
    autoEngine.value = prefs.autoStart
    await save()
    ready.value = true
    watch([selected, autoEngine], () => {
      void save()
    })
  } catch (e) {
    engineError.value = String(e)
  }
}
export async function startEngine() {
  if (!ready.value || running.value) return
  await save()
  await invoke('engine_start')
}
async function stopEngineAndWait() {
  await invoke('engine_stop')
  for (let i = 0; i < 60; i++) {
    const state = await invoke<Status>('engine_status')
    if (state.phase === 'failed') throw state.error
    if (state.phase === 'stopped') return
    await new Promise((resolve) => window.setTimeout(resolve, 200))
  }
  throw 'Worker stop timeout'
}

export async function applySelectedStrategy() {
  if (!ready.value || busy.value || engine.value.diagnostic) return
  busy.value = true
  engineError.value = ''
  try {
    await save()
    await stopEngineAndWait()
    await invoke('engine_start')
  } catch (e) {
    engineError.value = String(e)
  } finally {
    busy.value = false
  }
}
export async function toggleEngine() {
  if (!ready.value || busy.value) return
  busy.value = true
  engineError.value = ''
  try {
    if (running.value) await invoke('engine_stop')
    else {
      await startEngine()
    }
  } catch (e) {
    engineError.value = String(e)
  } finally {
    busy.value = false
  }
}
