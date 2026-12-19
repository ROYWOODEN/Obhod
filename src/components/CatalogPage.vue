<script setup lang="ts">
import { computed, ref } from 'vue'
import AppIcon from './AppIcon.vue'
import { chooseStrategy, engineError, ready, savingSelection } from '../engine'
import { tr } from '../i18n'
import {
  bundledBuild,
  strategies,
  isFavorite,
  setFavorite,
  strategyLabel,
  selectedStrategy,
} from '../zapret'

const search = ref('')
const favoritesOnly = ref(false)
const visibleStrategies = computed(() =>
  strategies.value.filter(
    (item) =>
      (!favoritesOnly.value || isFavorite(item.id)) &&
      strategyLabel(item).toLowerCase().includes(search.value.trim().toLowerCase()),
  ),
)

function toggleFavorite(id: string) {
  setFavorite(id, !isFavorite(id))
}
</script>

<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Стратегии', 'Strategies') }}</h1>
    <p v-if="bundledBuild">Flowseal {{ bundledBuild.version }}</p>
  </div>
  <p v-if="engineError" class="form-error" role="alert">{{ engineError }}</p>
  <section class="surface data-panel" :aria-label="tr('Стратегии', 'Strategies')">
    <div v-if="strategies.length" class="data-toolbar">
      <div class="segments">
        <button type="button" :aria-pressed="!favoritesOnly" @click="favoritesOnly = false">
          {{ tr('Все', 'All') }}
        </button>
        <button type="button" :aria-pressed="favoritesOnly" @click="favoritesOnly = true">
          {{ tr('Избранное', 'Favorites') }}
        </button>
      </div>
      <label class="search-field"
        ><AppIcon name="search" :size="17" /><input
          v-model="search"
          type="search"
          :placeholder="tr('Поиск', 'Search')"
          :aria-label="tr('Поиск', 'Search')"
      /></label>
    </div>
    <div v-if="visibleStrategies.length" class="table-scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">{{ tr('Стратегия', 'Strategy') }}</th>
            <th scope="col">{{ tr('Состояние', 'Status') }}</th>
            <th scope="col" class="align-right">{{ tr('Действия', 'Actions') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="item in visibleStrategies" :key="item.id">
            <td>
              <strong>{{ strategyLabel(item) }}</strong
              ><small>{{ item.file }}</small>
            </td>
            <td>
              <span v-if="selectedStrategy?.id === item.id" class="status healthy"
                ><i></i>{{ tr('Выбрана', 'Selected') }}</span
              >
            </td>
            <td class="row-actions">
              <button
                class="icon-button"
                type="button"
                :aria-pressed="isFavorite(item.id)"
                :aria-label="tr('Избранное', 'Favorite') + ' · ' + item.name"
                @click="toggleFavorite(item.id)"
              >
                <AppIcon name="star" :size="17" />
              </button>
              <a
                class="button small"
                :href="'#/diagnostics?strategy=' + encodeURIComponent(item.id)"
                >{{ tr('Диагностика', 'Diagnostics') }}</a
              >
              <button
                class="button small"
                type="button"
                :disabled="!ready || savingSelection || selectedStrategy?.id === item.id"
                @click="chooseStrategy(item.id)"
              >
                {{ tr('Выбрать', 'Select') }}
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-else class="empty-state">
      <p>
        {{
          bundledBuild
            ? tr('Подходящих стратегий нет', 'No matching strategies')
            : tr(
                'Стратегии доступны в настольном Obhod',
                'Strategies are available in Obhod desktop',
              )
        }}
      </p>
    </div>
  </section>
</template>
