<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  applySelectedStrategy,
  busy,
  database,
  databaseError,
  defaults,
  desktop,
  engine,
  engineError,
  filters,
  filterDraft as draft,
  gameNames,
  ipNames,
  loadingDatabase,
  pendingRestart,
  readDatabase,
  ready,
  saveFilters,
} from '../engine'
import { locale, tr } from '../i18n'
import { bundledBuild, countEntries, getList } from '../zapret'
import AppIcon from './AppIcon.vue'

const saving = ref(false)
const saved = ref(false)
const later = ref(false)
const personal = computed(() => countEntries(getList('ipset-all.txt')))
const changed = computed(() => JSON.stringify(draft.value) !== JSON.stringify(filters.value))
const protocols = ['tcp', 'udp'] as const
function valid(value: string) {
  return value.split(',').every((item) => {
    if (!/^[1-9]\d{0,4}(-[1-9]\d{0,4})?$/.test(item)) return false
    const [low, high = low] = item.split('-').map(Number)
    return low <= high && high <= 65535
  })
}
const invalid = computed(() => protocols.some((key) => !valid(draft.value[key])))
const missing = computed(
  () =>
    (draft.value.ipset === 'loaded' && !database.value.entries) ||
    (draft.value.ipset === 'personal' && !personal.value),
)
const hint = computed(
  () =>
    ({
      none: tr(
        'Правила по IP отключены. Правила для доменов сохраняются.',
        'IP rules are off. Domain rules still apply.',
      ),
      any: tr(
        'Правила IPSet применяются ко всем адресам с учётом исключений.',
        'IPSet rules apply to all addresses except exclusions.',
      ),
      loaded: tr(
        'Используются база Flowseal и ваши адреса.',
        'Uses the Flowseal database and your addresses.',
      ),
      personal: tr(
        'Используются только адреса из вашего списка.',
        'Uses only your personal addresses.',
      ),
    })[draft.value.ipset],
)
function resetGame() {
  draft.value = { ...defaults, ipset: draft.value.ipset }
}
function updateList() {
  later.value = false
  void readDatabase(true)
}
function cancel() {
  draft.value = { ...filters.value }
  saved.value = false
}
async function save() {
  saving.value = true
  saved.value = false
  try {
    await saveFilters({ ...draft.value })
    saved.value = true
    later.value = false
  } catch {
    /* engineError is shown below */
  } finally {
    saving.value = false
  }
}
</script>
<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Настройки Zapret', 'Zapret settings') }}</h1>
    <p>
      Flowseal {{ bundledBuild?.version }} ·
      {{
        tr(
          'Общие настройки для всех стратегий и диагностики',
          'Shared by all strategies and diagnostics',
        )
      }}
    </p>
  </div>
  <form class="filters" @submit.prevent="save">
    <section class="surface panel">
      <div class="panel-title">
        <h2>{{ tr('Игровой фильтр', 'Game filter') }}</h2>
        <button type="button" class="text-action" :disabled="saving" @click="resetGame">
          {{ tr('Сбросить', 'Reset') }}
        </button>
      </div>
      <p class="panel-description">
        {{
          tr(
            'Дополнительные порты для выбранных протоколов. Фильтр использует правила IPSet.',
            'Additional ports for selected protocols. The filter uses IPSet rules.',
          )
        }}
      </p>
      <div class="modes" role="group" aria-label="Game Filter">
        <button
          v-for="(name, key) in gameNames"
          :key="key"
          type="button"
          :disabled="saving"
          :aria-pressed="draft.game === key"
          @click="draft.game = key"
        >
          {{ name }}
        </button>
      </div>
      <div class="ports">
        <label v-for="key in protocols" :key="key" class="field">
          {{ key.toUpperCase() }}
          <input
            v-model.trim="draft[key]"
            class="input"
            maxlength="512"
            :aria-invalid="!valid(draft[key])"
            :disabled="saving"
            placeholder="1024-65535"
          />
        </label>
      </div>
      <p :class="invalid ? 'form-error' : 'panel-description'">
        {{
          tr(
            'Порты от 1 до 65535 через запятую, например 3074,5000-5100.',
            'Use ports from 1 to 65535, e.g. 3074,5000-5100.',
          )
        }}
      </p>
      <p v-if="draft.game !== 'disabled' && draft.ipset === 'none'" class="warning" role="status">
        {{
          tr(
            'Чтобы игровые правила по IP работали, выберите список или все адреса.',
            'Select a list or all addresses to enable IP-based game rules.',
          )
        }}
      </p>
    </section>
    <section class="surface panel">
      <div class="panel-title">
        <h2>IPSet</h2>
        <a class="text-action" href="#/lists?file=ipset"
          >{{ tr('Мои адреса', 'My addresses') }} · {{ personal }} <AppIcon name="arrow" :size="15"
        /></a>
      </div>
      <div class="modes" role="group" aria-label="IPSet">
        <button
          v-for="(name, key) in ipNames"
          :key="key"
          type="button"
          :disabled="saving"
          :aria-pressed="draft.ipset === key"
          @click="draft.ipset = key"
        >
          {{ name }}
        </button>
      </div>
      <p class="panel-description">{{ hint }}</p>
      <div class="panel-title base">
        <div>
          <strong>{{ tr('База Flowseal', 'Flowseal database') }}</strong>
          <p class="panel-description">
            {{
              database.entries
                ? database.entries.toLocaleString(locale) +
                  ' ' +
                  tr('записей', 'entries') +
                  ' · ' +
                  new Date(database.updated * 1000).toLocaleString(locale)
                : tr('Не загружена', 'Not downloaded')
            }}
          </p>
        </div>
        <button
          class="button"
          type="button"
          :disabled="!ready || loadingDatabase || saving"
          @click="updateList"
        >
          {{
            loadingDatabase
              ? tr('Загрузка…', 'Loading…')
              : database.entries
                ? tr('Обновить базу', 'Update list')
                : tr('Загрузить базу', 'Download list')
          }}
        </button>
      </div>
      <p v-if="databaseError" class="form-error" role="alert">
        {{ tr('Ошибка базы IPSet', 'IPSet database error') }} · {{ databaseError }}
      </p>
      <p v-if="missing" class="warning">
        {{
          draft.ipset === 'loaded'
            ? tr('Сначала загрузите базу Flowseal.', 'Download the Flowseal database first.')
            : tr(
                'Сначала добавьте адреса в разделе «Списки».',
                'Add personal addresses in Lists first.',
              )
        }}
      </p>
    </section>
    <div class="actions">
      <button
        class="button primary"
        :disabled="!ready || !changed || invalid || missing || saving || loadingDatabase"
      >
        {{ tr('Сохранить', 'Save') }}
      </button>
      <button v-if="changed" class="button" type="button" :disabled="saving" @click="cancel">
        {{ tr('Отменить', 'Cancel') }}
      </button>
      <span class="panel-description" role="status">{{
        !desktop
          ? tr('Сохранение доступно в настольном приложении.', 'Save in the desktop app.')
          : changed
            ? tr('Есть несохранённые изменения', 'Unsaved changes')
            : saved
              ? tr('Настройки сохранены', 'Settings saved')
              : ''
      }}</span>
    </div>
    <div v-if="pendingRestart && !later" class="surface panel panel-title">
      <span>{{
        tr('Перезапустите Zapret, чтобы применить изменения.', 'Restart Zapret to apply changes.')
      }}</span>
      <div class="actions">
        <button
          class="button primary"
          type="button"
          :disabled="busy || changed || saving || loadingDatabase"
          @click="applySelectedStrategy"
        >
          {{ tr('Перезапустить', 'Restart') }}
        </button>
        <button type="button" class="text-action" @click="later = true">
          {{ tr('Позже', 'Later') }}
        </button>
      </div>
    </div>
    <p v-if="engineError || engine.error" role="alert" class="form-error">
      {{ engineError || engine.error }}
    </p>
  </form>
</template>
<style scoped>
.filters {
  display: grid;
  gap: 16px;
  max-width: 880px;
}
.modes,
.ports {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 4px;
  margin: 14px 0 8px;
}
.modes {
  background: var(--subtle);
  padding: 4px;
  border-radius: 10px;
}
.modes button,
button.text-action {
  background: transparent;
  border: none;
}
.modes button {
  padding: 8px 4px;
  border-radius: 7px;
  color: var(--muted);
  font-size: 13px;
  font-weight: 600;
}
.modes button[aria-pressed='true'] {
  background: var(--green);
  color: var(--on-green);
}
.modes button[aria-pressed='false']:hover {
  background: var(--surface);
}
.ports {
  grid-template-columns: 1fr 1fr;
  gap: 14px;
}
input[aria-invalid='true'] {
  border-color: var(--error);
}
.base {
  border-top: 1px solid var(--border);
  margin-top: 16px;
  padding-top: 14px;
}
.actions {
  display: flex;
  gap: 12px;
  align-items: center;
  flex-wrap: wrap;
}
.warning {
  color: var(--warning);
  background: var(--warning-soft);
  border-radius: 7px;
  padding: 8px 12px;
  margin-top: 12px;
  font-size: 13px;
}
@media (max-width: 680px) {
  .modes {
    grid-template-columns: 1fr 1fr;
  }
}
</style>
