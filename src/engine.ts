import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { computed, reactive, ref, watch } from 'vue'
import {
  bundledBuild,
  lists,
  selected,
  selectedStrategy,
  type Build,
  type ListFile,
} from './zapret'
import { addLog } from './appState'
import { tr } from './i18n'

export const desktop = isTauri()
export type Filters = {
  game: 'disabled' | 'all' | 'tcp' | 'udp'
  tcp: string
  udp: string
  ipset: 'none' | 'loaded' | 'personal' | 'any'
}
export const defaults: Filters = {
  game: 'disabled',
  tcp: '1024-65535',
  udp: '1024-65535',
  ipset: 'none',
}
export const filters = ref({ ...defaults })
export const filterDraft = ref({ ...defaults })
watch(filters, (value) => {
  filterDraft.value = { ...value }
})
export const gameNames = computed(() => ({
  disabled: tr('Выключен', 'Off'),
  all: 'TCP + UDP',
  tcp: 'TCP',
  udp: 'UDP',
}))
export const ipNames = computed(() => ({
  none: tr('Выключен', 'Off'),
  loaded: tr('По списку', 'By list'),
  personal: tr('Только мои', 'Personal only'),
  any: tr('Все адреса', 'All addresses'),
}))
type Database = { entries: number; updated: number; hash: string }
export const database = ref<Database>({ entries: 0, updated: 0, hash: '' })
export const loadingDatabase = ref(false)
export const databaseError = ref('')
export async function readDatabase(update: boolean) {
  if (loadingDatabase.value) return
  loadingDatabase.value = true
  databaseError.value = ''
  try {
    database.value = await invoke<Database>('engine_ipset', { update })
  } catch (e) {
    databaseError.value = String(e)
  } finally {
    loadingDatabase.value = false
  }
}
const revision = ref('')
type Status = {
  filters: Filters
  revision: string
  database: string
  phase: string
  strategy: string
  error: string
  diagnostic: boolean
  driver_conflict: string | null
}
type Preferences = {
  filters: Filters
  autoStart: boolean
  strategy: string
  lists: Record<string, string>
}
export const engine = ref<Status>({
  filters: { ...defaults },
  revision: '',
  database: '',
  phase: '',
  strategy: '',
  error: '',
  diagnostic: false,
  driver_conflict: null,
})
export const ready = ref(false)
export const pendingRestart = computed(
  () =>
    ready.value &&
    engine.value.phase === 'running' &&
    !engine.value.diagnostic &&
    (engine.value.revision !== revision.value ||
      (engine.value.filters.ipset === 'loaded' &&
        !loadingDatabase.value &&
        engine.value.database !== database.value.hash)),
)
export const busy = ref(false)
export const engineError = ref('')
export const autoEngine = ref(false)
export type ProbeRow = {
  host: string
  method: string
  outcome: 'ok' | 'failed' | 'timeout' | 'skipped'
  milliseconds: number
  status: number | null
}
export type DiagnosticResult = { strategy: string; rows: ProbeRow[]; error?: string }
export const diagnosis = reactive({
  key: '',
  total: 0,
  methods: [] as string[],
  results: [] as DiagnosticResult[],
})
export function diagnosticKey(
  strategies: string[],
  hosts: string[],
  methods: string[],
  timeout: number,
) {
  return JSON.stringify([
    strategies,
    hosts,
    methods,
    timeout,
    revision.value,
    filters.value.ipset === 'loaded' ? database.value.hash : '',
  ])
}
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
    await queued
    const key = diagnosticKey(strategies, hosts, methods, timeout)
    await invoke('engine_diagnose', {
      stopCurrent,
      plan: { strategies, hosts, methods, timeout },
    })
    diagnosis.key = key
    diagnosis.total = strategies.length
    diagnosis.methods = methods
    diagnosis.results = []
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
    filters: { ...filters.value },
    strategy: selectedStrategy.value?.id ?? '',
    autoStart: autoEngine.value,
    lists: { ...lists },
  }
}
function save(
  change?: { file: ListFile; value: string },
  next?: Filters,
  patch?: Partial<Pick<Preferences, 'strategy' | 'autoStart'>>,
) {
  const result = queued
    .catch(() => undefined)
    .then(async () => {
      // Include lists committed by earlier writes, never their unconfirmed drafts.
      const choice = { ...engineChoice(), ...patch }
      if (change) choice.lists[change.file] = change.value
      if (next) choice.filters = next
      const checkIpset =
        change?.file === 'ipset-all.txt' || next?.ipset === 'personal' || next?.ipset === 'loaded'
      revision.value = await invoke<string>('engine_configure', { choice, checkIpset })
      if (patch?.strategy !== undefined) {
        selected.value = patch.strategy
        if (selectedStrategy.value) addLog('strategy', selectedStrategy.value.name)
      }
      if (patch?.autoStart !== undefined) autoEngine.value = patch.autoStart
      if (next) filters.value = next
      if (change) lists[change.file] = change.value
    })
  queued = result
  void result.catch((e) => {
    const message = String(e)
    engineError.value =
      message === 'Empty personal IPSet'
        ? tr(
            'Сначала отключите режим «Только мои» в настройках Zapret.',
            'Disable Personal only in Zapret settings first.',
          )
        : message.startsWith('Invalid IPSet')
          ? tr(
              'Проверьте IP-адреса и маски CIDR в личном списке IPSet.',
              'Check your personal IPSet addresses and CIDR prefixes.',
            )
          : message
  })
  const clear = () => {
    if (queued === result) queued = Promise.resolve()
  }
  void result.then(clear, clear)
  return result
}
export const savingSelection = ref(false)
async function commitSelection(
  patch: Pick<Preferences, 'strategy'> | Pick<Preferences, 'autoStart'>,
) {
  if (!ready.value || savingSelection.value) return
  savingSelection.value = true
  engineError.value = ''
  try {
    await save(undefined, undefined, patch)
  } catch {
    /* save reports the error and keeps the committed value. */
  } finally {
    savingSelection.value = false
  }
}
export function chooseStrategy(strategy: string) {
  return commitSelection({ strategy })
}
export function changeAutoStart(event: Event) {
  const input = event.target as HTMLInputElement
  const autoStart = input.checked
  input.checked = autoEngine.value
  void commitSelection({ autoStart })
}
export async function saveFilters(next: Filters) {
  engineError.value = ''
  await save(undefined, next)
}
export async function saveList(file: ListFile, value: string) {
  engineError.value = ''
  await save({ file, value })
}
export const loadingEngine = ref(false)
let statusListener: (() => void) | undefined
let diagnosticListener: (() => void) | undefined
export const configurationError = ref(false)
export function initializeEngine() {
  return loadEngine()
}
export async function loadEngine(reset = false) {
  if (!desktop || loadingEngine.value || ready.value) return
  if (
    reset &&
    !window.confirm(
      tr(
        'Сохранить резервную копию zapret.json и сбросить настройки zapret?',
        'Back up zapret.json and reset zapret settings?',
      ),
    )
  )
    return
  loadingEngine.value = true
  engineError.value = ''
  try {
    statusListener ??= await listen<Status>('engine-changed', (e) => {
      engine.value = e.payload
    })
    diagnosticListener ??= await listen<DiagnosticResult>(
      'engine-diagnostic-result',
      ({ payload }) => diagnosis.results.push(payload),
    )
    engine.value = await invoke('engine_status')
    configurationError.value = true
    if (reset) await invoke('engine_reset_preferences')
    const loaded = await invoke<{ choice: Preferences; revision: string }>('engine_preferences')
    configurationError.value = false
    bundledBuild.value = await invoke<Build>('engine_build')
    const prefs = loaded.choice
    if (prefs.strategy && !bundledBuild.value.strategies.some((s) => s.id === prefs.strategy)) {
      prefs.strategy = bundledBuild.value.strategies[0]?.id ?? ''
      loaded.revision = await invoke<string>('engine_configure', { choice: prefs })
    }
    Object.assign(lists, prefs.lists)
    filters.value = prefs.filters
    void readDatabase(false)
    selected.value = prefs.strategy
    autoEngine.value = prefs.autoStart
    revision.value = loaded.revision
    ready.value = true
  } catch (e) {
    engineError.value = String(e)
  } finally {
    loadingEngine.value = false
  }
}
export async function startEngine() {
  if (!ready.value || running.value) return
  await queued
  await invoke('engine_start')
}
export async function applySelectedStrategy() {
  if (!ready.value || busy.value || engine.value.diagnostic) return
  busy.value = true
  engineError.value = ''
  try {
    await queued
    await invoke('engine_start', { stopCurrent: true })
  } catch (e) {
    engineError.value = String(e)
  } finally {
    busy.value = false
  }
}
export async function toggleEngine() {
  if ((!ready.value && !running.value) || busy.value) return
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
