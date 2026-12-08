<script setup lang="ts">
import AppIcon from './AppIcon.vue'
import { proxy, proxyAction, proxyPending } from '../telegramProxy'
import { tr } from '../i18n'

defineProps<{ restart?: boolean }>()
</script>

<template>
  <button
    v-if="proxy?.phase === 'running' || proxy?.phase === 'starting' || proxy?.phase === 'stopping'"
    class="button"
    type="button"
    :disabled="proxyPending || proxy.phase === 'stopping'"
    @click="proxyAction('stop')"
  >
    <AppIcon name="stop" :size="16" /> {{ tr('Остановить', 'Stop') }}
  </button>
  <button
    v-else
    class="button primary"
    type="button"
    :disabled="!proxy || proxyPending"
    @click="proxyAction('start')"
  >
    <AppIcon name="play" :size="16" /> {{ tr('Запустить', 'Start') }}
  </button>
  <button
    v-if="restart"
    class="button"
    type="button"
    :disabled="proxy?.phase !== 'running' || proxyPending"
    @click="proxyAction('restart')"
  >
    <AppIcon name="refresh" :size="16" /> {{ tr('Перезапустить', 'Restart') }}
  </button>
</template>
