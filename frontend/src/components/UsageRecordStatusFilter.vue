<script setup lang="ts">
import type { UsageRecordStatus } from '@/api'
import { CircleAlert } from '@lucide/vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n({ useScope: 'global' })
const recordView = defineModel<UsageRecordStatus>({ required: true })

function toggleRecordStatus() {
  recordView.value = recordView.value === 'error'
    ? 'success'
    : 'error'
}
</script>

<template>
  <button
    type="button"
    class="inline-flex h-z-control shrink-0 touch-manipulation items-center justify-center gap-1.5 rounded-z-sm px-2.5 text-z-sm leading-none transition-all duration-150 select-none motion-safe:active:scale-[0.985] focus-visible:ring-2 focus-visible:ring-z-control-outline focus-visible:ring-offset-2 focus-visible:ring-offset-z-bg-container cursor-pointer"
    :class="[
      recordView === 'error'
        ? 'border border-z-error-border bg-z-error-container font-bold text-z-error-on-container hover:bg-z-error-container-hover active:bg-z-error-container-hover'
        : 'border border-z-border bg-z-fill-tertiary font-medium text-z-text-secondary hover:bg-z-fill-hover hover:text-z-text active:bg-z-fill-secondary',
    ]"
    :aria-pressed="recordView === 'error'"
    :aria-label="recordView === 'error' ? t('usage.filters.viewSuccess') : t('usage.filters.viewFailed')"
    @click="toggleRecordStatus"
  >
    <CircleAlert class="size-4 shrink-0" :class="recordView === 'error' ? 'text-z-error-on-container' : 'text-z-text-secondary'" />
    <span>{{ t('usage.filters.failed') }}</span>
  </button>
</template>
