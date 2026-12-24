<script setup lang="ts">
import type { UsageErrorOrigin, UsageRecordStatus } from '@/api'
import { ZDropdown, ZMenuItem } from '@codex-proxy/ui'
import { Check, ChevronDown, CircleAlert } from '@lucide/vue'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

defineProps<{ allowLogs?: boolean }>()

const { t } = useI18n({ useScope: 'global' })
const recordView = defineModel<UsageRecordStatus>({ required: true })

const logs = defineModel<boolean>('logs')
const active = computed(() => logs.value || recordView.value === 'error')

type Source = UsageErrorOrigin | 'all'
const origin = defineModel<Source>('origin')
const sources: Source[] = [
  'all',
  'upstream',
  'proxy',
  'connection',
  'unknown',
]
const label = computed(() => {
  if (logs.value)
    return t('usage.lookup.title')
  if (recordView.value === 'error' && origin.value && origin.value !== 'all')
    return t(`usage.error.origin.${origin.value}`)
  return t('usage.filters.failed')
})

function selectView(showLogs: boolean, source: Source = 'all') {
  logs.value = showLogs
  if (!showLogs) {
    recordView.value = 'error'
    origin.value = source
  }
}

function toggleRecordStatus() {
  if (logs.value) {
    logs.value = false
    recordView.value = 'success'
    return
  }
  recordView.value = recordView.value === 'error'
    ? 'success'
    : 'error'
}
</script>

<template>
  <div
    class="inline-flex h-z-control shrink-0 items-stretch rounded-z-sm border text-z-sm transition-colors"
    :class="active
      ? 'border-z-error-border bg-z-error-container font-bold text-z-error-on-container'
      : 'border-z-border bg-z-fill-tertiary font-medium text-z-text-secondary'"
  >
    <button
      type="button"
      class="inline-flex cursor-pointer items-center gap-1.5 rounded-[inherit] px-2.5 hover:bg-black/5 dark:hover:bg-white/5"
      :class="{ 'min-w-[calc(4em+2.625rem)] justify-center': allowLogs }"
      :aria-pressed="active"
      :aria-label="active ? t('usage.filters.viewSuccess') : t('usage.filters.viewFailed')"
      @click="toggleRecordStatus"
    >
      <CircleAlert class="size-4" aria-hidden="true" />
      {{ label }}
    </button>
    <ZDropdown v-if="allowLogs" placement="bottom-end" menu-class="grid min-w-36 gap-1 p-1.5">
      <template #reference="{ trigger }">
        <button
          v-bind="trigger"
          type="button"
          class="inline-flex h-full cursor-pointer items-center border-l border-current/20 px-1.5 hover:bg-black/5 dark:hover:bg-white/5"
          :aria-label="t('usage.lookup.selectView')"
        >
          <ChevronDown class="size-3.5" aria-hidden="true" />
        </button>
      </template>
      <div class="px-2 py-1 text-z-xs text-z-text-secondary">
        {{ t('usage.filters.errorSource') }}
      </div>
      <ZMenuItem
        v-for="source in sources"
        :key="source"
        :aria-current="!logs && recordView === 'error' && origin === source"
        @click="selectView(false, source)"
      >
        <span class="flex items-center justify-between gap-3">
          {{ source === 'all' ? t('usage.filters.allSources') : t(`usage.error.origin.${source}`) }}
          <Check v-if="!logs && recordView === 'error' && origin === source" class="size-4" aria-hidden="true" />
        </span>
      </ZMenuItem>
      <ZMenuItem :aria-current="logs" @click="selectView(true)">
        <span class="flex items-center justify-between gap-3">
          {{ t('usage.lookup.title') }}
          <Check v-if="logs" class="size-4" aria-hidden="true" />
        </span>
      </ZMenuItem>
    </ZDropdown>
  </div>
</template>
