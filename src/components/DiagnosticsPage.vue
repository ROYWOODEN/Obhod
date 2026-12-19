<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import AppIcon from './AppIcon.vue'
import { localizedError, tr } from '../i18n'
import {
  desktop,
  diagnosis,
  diagnose,
  diagnosticKey,
  chooseStrategy,
  savingSelection,
  engine,
  engineError,
  running,
  busy,
  toggleEngine,
  statusText,
  ready,
} from '../engine'
import {
  strategies as available,
  strategyLabel,
  selectedStrategy,
  isFavorite,
  setFavorite,
} from '../zapret'

const props = defineProps<{ strategy: string | null }>()
const strategy = ref(props.strategy ?? '*')
const methods = ['DNS', 'ICMP', 'TCP', 'HTTPS']
const previousBuiltIn = ['www.cloudflare.com', 'discord.com', 'www.youtube.com', 'www.google.com']
const builtIn = [
  ...previousBuiltIn,
  'gateway.discord.gg',
  'cdn.discordapp.com',
  'updates.discord.com',
  'youtu.be',
  'i.ytimg.com',
  'redirector.googlevideo.com',
  'www.gstatic.com',
  'cdnjs.cloudflare.com',
]
const maxTargets = 264
const preferenceKey = 'obhod.diagnostics.v3'
const defaults = {
  custom: [] as string[],
  selected: [...builtIn],
  methods: ['HTTPS'],
  timeout: 3000,
}
function readPreferences(): typeof defaults {
  try {
    const current = localStorage.getItem(preferenceKey)
    const previous = localStorage.getItem('obhod.diagnostics.v2')
    const legacy = localStorage.getItem('obhod.diagnostics')
    const saved = { ...defaults, ...JSON.parse(current ?? previous ?? legacy ?? '{}') }
    if (
      !current &&
      (previous ? previousBuiltIn.every((host) => saved.selected.includes(host)) : legacy)
    ) {
      saved.selected = [...new Set([...builtIn, ...saved.selected])]
    }
    return {
      ...saved,
      selected: saved.selected.filter(
        (host: string) => builtIn.includes(host) || saved.custom.includes(host),
      ),
      custom: saved.custom.filter((host: string) => !builtIn.includes(host)),
    }
  } catch {
    return defaults
  }
}

const preferences = readPreferences()
const customTargets = ref(preferences.custom)
const selected = ref(preferences.selected)
const selectedMethods = ref(preferences.methods)
const timeout = ref(preferences.timeout)
const preferencesSaved = ref(true)
const customHost = ref('')
const invalidHost = ref(false)
const targets = computed(() => [...builtIn, ...customTargets.value])
const pending = ref(false)
const stopDialog = ref<HTMLDialogElement>()
const testing = computed(() => running.value && engine.value.diagnostic)
const chosenHosts = computed(() => targets.value.filter((host) => selected.value.includes(host)))
const onlyNumericDns = computed(
  () =>
    selectedMethods.value.length === 1 &&
    selectedMethods.value[0] === 'DNS' &&
    chosenHosts.value.length > 0 &&
    chosenHosts.value.every((host) => host.includes(':') || /^\d+\.\d+\.\d+\.\d+$/.test(host)),
)
const valid = computed(
  () =>
    ready.value &&
    !onlyNumericDns.value &&
    !testing.value &&
    !busy.value &&
    !['starting', 'stopping'].includes(engine.value.phase) &&
    !pending.value &&
    available.value.length &&
    chosenHosts.value.length &&
    selectedMethods.value.length &&
    Number.isInteger(timeout.value) &&
    timeout.value >= 50 &&
    timeout.value <= 30000,
)
const profiles = computed(() =>
  available.value
    .filter((item) => strategy.value === '*' || item.id === strategy.value)
    .map((item) => item.id),
)
const stale = computed(
  () =>
    diagnosis.results.length > 0 &&
    diagnosis.key !==
      diagnosticKey(profiles.value, chosenHosts.value, selectedMethods.value, timeout.value),
)
const primaryMethod = computed(() =>
  ['HTTPS', 'TCP', 'ICMP', 'DNS'].find((method) => diagnosis.methods.includes(method)),
)
const ranked = computed(() =>
  diagnosis.results
    .map((result) => {
      const successful = result.rows.filter((row) => row.outcome === 'ok')
      const primary = successful.filter((row) => row.method === primaryMethod.value)
      const average = primary.length
        ? primary.reduce((sum, row) => sum + row.milliseconds, 0) / primary.length
        : Infinity
      return {
        result,
        applicable: result.rows.filter((row) => row.outcome !== 'skipped').length,
        primary: primary.length,
        passed: successful.length,
        average,
      }
    })
    .sort((a, b) => b.primary - a.primary || b.passed - a.passed || a.average - b.average),
)
const completed = computed(
  () =>
    !stale.value &&
    !testing.value &&
    diagnosis.total > 0 &&
    diagnosis.results.length === diagnosis.total,
)
const recommendation = computed(() =>
  completed.value ? ranked.value.find((item) => item.primary > 0 && !item.result.error) : undefined,
)
const recommendedStrategy = computed(() => recommendation.value?.result.strategy ?? '')
const recommendedSelected = computed(() => selectedStrategy.value?.id === recommendedStrategy.value)
function chooseRecommendation() {
  if (!recommendedStrategy.value) return
  void chooseStrategy(recommendedStrategy.value)
}
function label(id: string) {
  const item = available.value.find((entry) => entry.id === id)
  return item ? strategyLabel(item) : id
}
async function run(stopCurrent = false) {
  if (!valid.value) return
  if (running.value && !stopCurrent) {
    stopDialog.value?.showModal()
    return
  }
  stopDialog.value?.close()
  if (!profiles.value.length) return
  pending.value = true
  try {
    await diagnose(
      profiles.value,
      chosenHosts.value,
      [...selectedMethods.value],
      timeout.value,
      running.value && stopCurrent,
    )
  } finally {
    pending.value = false
  }
}

watch(
  [customTargets, selected, selectedMethods, timeout],
  () => {
    try {
      localStorage.setItem(
        preferenceKey,
        JSON.stringify({
          custom: customTargets.value,
          selected: selected.value,
          methods: selectedMethods.value,
          timeout: timeout.value,
        }),
      )
      preferencesSaved.value = true
    } catch {
      preferencesSaved.value = false
    }
  },
  { deep: true },
)
watch(
  () => props.strategy,
  (value) => {
    strategy.value = value ?? '*'
  },
)

function addTarget() {
  const raw = customHost.value.trim()
  try {
    const url = new URL(raw.includes('://') ? raw : `https://${raw}`)
    const host = url.hostname.replace(/^\[|\]$/g, '').replace(/\.$/, '')
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || !host)
      throw new Error()
    if (!builtIn.includes(host) && !customTargets.value.includes(host)) {
      if (targets.value.length >= maxTargets) throw new Error()
      customTargets.value.push(host)
    }
    if (!selected.value.includes(host)) selected.value.push(host)
    customHost.value = ''
    invalidHost.value = false
  } catch {
    invalidHost.value = true
  }
}

function removeTarget(host: string) {
  if (builtIn.includes(host)) return
  customTargets.value = customTargets.value.filter((entry) => entry !== host)
  selected.value = selected.value.filter((entry) => entry !== host)
}
</script>

<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Диагностика', 'Diagnostics') }}</h1>
    <p>
      {{
        tr(
          'Настройте цели и параметры проверки стратегий.',
          'Set targets and options for strategy testing.',
        )
      }}
    </p>
  </div>
  <section
    class="surface panel diagnostic-toolbar"
    :aria-label="tr('Управление диагностикой', 'Diagnostics controls')"
  >
    <div>
      <strong
        >{{ tr('Выбрано целей', 'Targets selected') }} {{ chosenHosts.length }} /
        {{ targets.length }}</strong
      >
      <p v-if="!chosenHosts.length || !selectedMethods.length" class="panel-description">
        {{ tr('Выберите цели и типы проверок.', 'Select targets and probe types.') }}
      </p>
    </div>
    <div class="panel-actions">
      <button
        v-if="testing"
        type="button"
        class="button"
        :disabled="engine.phase === 'stopping'"
        @click="toggleEngine"
      >
        {{ tr('Остановить диагностику', 'Stop diagnostics') }}
      </button>
      <button v-else type="button" class="button primary" :disabled="!valid" @click="run()">
        <AppIcon name="pulse" :size="17" />
        {{
          pending
            ? tr('Подготовка диагностики…', 'Preparing diagnostics…')
            : tr('Запустить диагностику', 'Run diagnostics')
        }}
      </button>
    </div>
    <p v-if="!desktop" class="panel-description">
      {{ tr('Откройте настольное приложение Obhod.', 'Open the Obhod desktop app.') }}
    </p>
    <p v-if="onlyNumericDns" class="warning">
      {{
        tr(
          'Для проверки IP-адресов выберите ICMP, TCP или HTTPS.',
          'Choose ICMP, TCP or HTTPS to test IP addresses.',
        )
      }}
    </p>
    <p v-if="engineError || (engine.diagnostic && engine.error)" class="form-error" role="alert">
      {{ localizedError(engineError || engine.error, 'zapret') }}
    </p>
  </section>
  <dialog
    ref="stopDialog"
    class="confirmation-dialog"
    aria-labelledby="diagnostic-stop-title"
    aria-describedby="diagnostic-stop-description"
  >
    <h2 id="diagnostic-stop-title">
      {{ tr('Остановить zapret для диагностики?', 'Stop zapret to run diagnostics?') }}
    </h2>
    <p id="diagnostic-stop-description">
      {{
        tr(
          'Для проверки стратегий Obhod остановит текущий zapret. После прогона его можно снова запустить с главной.',
          'Obhod will stop the current zapret process to test strategies. You can start it again from Home after the run.',
        )
      }}
    </p>
    <div class="confirmation-dialog-actions">
      <button class="button" type="button" autofocus @click="stopDialog?.close()">
        {{ tr('Отмена', 'Cancel') }}
      </button>
      <button class="button primary" type="button" :disabled="!valid" @click="run(true)">
        {{ tr('Остановить и запустить', 'Stop and run diagnostics') }}
      </button>
    </div>
  </dialog>
  <div class="detail-grid diagnostics-grid">
    <section class="surface panel">
      <h2>{{ tr('Параметры прогона', 'Run settings') }}</h2>
      <div class="diagnostics-controls">
        <label v-if="available.length" class="field"
          ><span>{{ tr('Стратегии', 'Strategies') }}</span>
          <select v-model="strategy" class="input">
            <option value="*">
              {{ tr('Все стратегии', 'All strategies') }} ({{ available.length }})
            </option>
            <option v-for="item in available" :key="item.id" :value="item.id">
              {{ strategyLabel(item) }}
            </option>
          </select>
        </label>
        <div class="diagnostic-methods">
          <span>{{ tr('Типы проверок', 'Probe types') }}</span>
          <div class="method-options">
            <label v-for="method in methods" :key="method"
              ><input v-model="selectedMethods" type="checkbox" :value="method" />{{
                method === 'ICMP' ? 'ICMP (ping)' : method
              }}</label
            >
          </div>
        </div>
        <label class="field"
          ><span>{{ tr('Тайм-аут на проверку, мс', 'Timeout per probe, ms') }}</span
          ><input
            v-model.number="timeout"
            type="number"
            class="input"
            min="50"
            max="30000"
            step="50"
        /></label>
      </div>
      <fieldset class="target-fieldset">
        <legend>{{ tr('Цели', 'Targets') }}</legend>
        <button
          v-if="targets.length"
          class="button small"
          type="button"
          @click="selected = chosenHosts.length === targets.length ? [] : [...targets]"
        >
          {{
            chosenHosts.length === targets.length
              ? tr('Снять выбор', 'Clear selection')
              : tr('Выбрать все цели', 'Select all targets')
          }}
        </button>
        <div v-for="host in targets" :key="host" class="target-item">
          <label class="target-row"
            ><input v-model="selected" type="checkbox" :value="host" /><strong>{{
              host
            }}</strong></label
          >
          <button
            v-if="!builtIn.includes(host)"
            class="icon-button"
            type="button"
            :aria-label="tr('Удалить', 'Remove') + ' ' + host"
            @click="removeTarget(host)"
          >
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
        <form class="target-add" @submit.prevent="addTarget">
          <input
            v-model="customHost"
            class="input"
            :placeholder="tr('Введите свой домен', 'Enter a custom domain')"
            :aria-label="tr('Свой домен', 'Custom domain')"
            :aria-invalid="invalidHost"
            required
            @input="invalidHost = false"
          />
          <button class="button" type="submit">{{ tr('Добавить', 'Add') }}</button>
        </form>
        <p v-if="invalidHost" class="form-error" role="alert">
          {{ tr('Введите корректный домен или IP-адрес.', 'Enter a valid domain or IP address.') }}
        </p>
        <p v-if="!preferencesSaved" class="form-error" role="status">
          {{ tr('Не удалось сохранить параметры.', 'Could not save the preferences.') }}
        </p>
      </fieldset>
    </section>
    <section class="surface panel">
      <h2>{{ tr('Сравнение стратегий', 'Strategy comparison') }}</h2>
      <p v-if="diagnosis.total" class="panel-description" aria-live="polite">
        {{ diagnosis.results.length }} / {{ diagnosis.total }} ·
        {{ testing ? statusText : tr('Результаты', 'Results') }}
        <template v-if="testing && engine.strategy"> · {{ label(engine.strategy) }}</template>
      </p>
      <p v-if="stale && !testing" role="status" class="warning">
        {{
          tr(
            'Параметры изменились. Для новой рекомендации повторите диагностику.',
            'Settings changed. Run diagnostics again for a new recommendation.',
          )
        }}
      </p>
      <section v-if="recommendation" class="diagnostic-recommendation" aria-live="polite">
        <p>{{ tr('Лучшая стратегия', 'Best strategy') }}</p>
        <h3>{{ label(recommendedStrategy) }}</h3>
        <p>
          {{ recommendation.passed }} / {{ recommendation.applicable }}
          {{ tr('проверок пройдено', 'checks passed') }} · {{ primaryMethod }}
        </p>
        <p v-if="recommendation.passed < recommendation.applicable" class="status warning">
          {{ tr('Есть недоступные цели или методы', 'Some targets or probes failed') }}
        </p>
        <div class="panel-actions">
          <button
            class="button primary"
            type="button"
            :disabled="
              savingSelection ||
              recommendedSelected ||
              !available.some((item) => item.id === recommendedStrategy)
            "
            @click="chooseRecommendation"
          >
            {{
              recommendedSelected
                ? tr('Выбрана', 'Selected')
                : tr('Выбрать стратегию', 'Select strategy')
            }}
          </button>
          <button
            class="button"
            type="button"
            :aria-pressed="isFavorite(recommendedStrategy)"
            @click="setFavorite(recommendedStrategy, !isFavorite(recommendedStrategy))"
          >
            <AppIcon name="star" :size="16" />{{
              isFavorite(recommendedStrategy)
                ? tr('В избранном', 'Favorited')
                : tr('Добавить в избранное', 'Add to favorites')
            }}
          </button>
        </div>
        <p class="panel-description">
          {{
            tr(
              'Сравнение по успешным основным проверкам, затем по общему числу успехов и средней задержке.',
              'Ranked by successful primary probes, then total successes and mean latency.',
            )
          }}
        </p>
      </section>
      <p v-else-if="completed" class="status probe-failed">
        {{
          tr('Нет стратегии с успешной основной проверкой', 'No strategy passed a primary probe')
        }}
        · {{ primaryMethod }}
      </p>
      <div v-if="!diagnosis.results.length" class="empty-state compact">
        <span class="component-icon green"><AppIcon name="pulse" /></span
        ><strong>{{
          testing
            ? tr('Ожидаем результаты первой стратегии', 'Waiting for the first strategy')
            : tr(
                'Результаты появятся после запуска',
                'Results will appear after you run diagnostics',
              )
        }}</strong>
      </div>
      <details
        v-for="{ result, passed, applicable } in ranked"
        :key="result.strategy"
        class="diagnostic-result"
        :open="result.strategy === recommendedStrategy"
      >
        <summary>
          <strong>{{ label(result.strategy) }}</strong>
          <span
            class="status"
            :class="{
              healthy: passed > 0 && passed === applicable,
              warning: passed > 0 && passed < applicable,
              'probe-failed': !passed && !!applicable,
            }"
          >
            {{
              result.error
                ? tr('Ошибка', 'Error')
                : applicable
                  ? passed + ' / ' + applicable
                  : tr('Не применимо', 'Not applicable')
            }}
          </span>
        </summary>
        <p v-if="result.error" class="form-error">{{ localizedError(result.error, 'zapret') }}</p>
        <template v-else>
          <div class="table-scroll">
            <table>
              <tbody>
                <tr v-for="row in result.rows" :key="row.host + row.method">
                  <td>{{ row.host }}</td>
                  <td>{{ row.method }}</td>
                  <td>
                    <span v-if="row.outcome === 'skipped'" class="status">{{
                      tr('DNS не нужен для IP', 'DNS not needed for IP')
                    }}</span>
                    <span
                      v-else
                      class="status"
                      :class="row.outcome === 'ok' ? 'healthy' : 'probe-failed'"
                      ><i></i>
                      {{
                        row.outcome === 'ok'
                          ? row.status
                            ? 'HTTP ' + row.status
                            : tr('Успех', 'Passed')
                          : row.outcome === 'timeout'
                            ? tr('Тайм-аут', 'Timed out')
                            : tr('Нет ответа', 'Failed')
                      }}
                    </span>
                    <small v-if="row.outcome !== 'skipped'" class="probe-time"
                      >{{ row.milliseconds }} {{ tr('мс', 'ms') }}</small
                    >
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
      </details>
      <p v-if="diagnosis.results.length" class="panel-description">
        {{
          tr(
            'HTTP-ответ подтверждает доступность сервера. ICMP может блокироваться отдельно от HTTPS.',
            'An HTTP response confirms server reachability. ICMP may be blocked independently of HTTPS.',
          )
        }}
      </p>
    </section>
  </div>
</template>
