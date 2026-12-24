<script setup lang="ts">
import type { DatePickerValue } from '@codex-proxy/ui'
import { ZDatePicker, ZIconButton } from '@codex-proxy/ui'
import { RefreshCw, RotateCcw } from '@lucide/vue'

import { useI18n } from 'vue-i18n'
import IconHintPopover from '@/components/IconHintPopover.vue'

defineProps<{
  disabledDate?: (date: Date) => boolean
  onCalendarChange: (range: [Date | null, Date | null]) => void
  onPickerVisibility: (visible: boolean) => void
  hasActiveFilters?: boolean
  refreshing: boolean
  loading: boolean
}>()

const emit = defineEmits<{
  refresh: []
  reset: []
}>()

const { t } = useI18n({ useScope: 'global' })

const timeRange = defineModel<DatePickerValue>('timeRange')
</script>

<template>
  <div class="flex w-full flex-wrap items-center justify-between gap-2.5" role="group" :aria-label="t('usage.filters.label')">
    <!-- 左侧多个独立筛选框 -->
    <div class="flex min-w-0 flex-auto flex-wrap items-center gap-2">
      <!-- 时间范围选择 -->
      <div class="w-56 max-w-full">
        <ZDatePicker
          v-model="timeRange"
          type="daterange"
          :clearable="false"
          :editable="false"
          :disabled-date="disabledDate" single-panel :aria-label="t('usage.page.dateRangeLabel')"
          class="w-full"
          @calendar-change="onCalendarChange"
          @visible-change="onPickerVisibility"
        />
      </div>

      <slot />
    </div>

    <div class="ml-auto flex max-w-full flex-wrap items-center justify-end gap-1 sm:gap-2">
      <IconHintPopover :label="t('usage.filters.reset')">
        <template #reference="{ label }">
          <ZIconButton :aria-label="label" :disabled="!hasActiveFilters" @click="emit('reset')">
            <RotateCcw class="size-4" />
          </ZIconButton>
        </template>
      </IconHintPopover>
      <slot name="actions" />
      <IconHintPopover :label="t('usage.filters.refreshUsageHistory')">
        <template #reference="{ label }">
          <ZIconButton
            text
            size="default"
            :aria-label="label"
            :loading="refreshing"
            :disabled="loading || refreshing"
            @click="emit('refresh')"
          >
            <template #loading>
              <RefreshCw class="size-4.5 animate-spin motion-reduce:animate-none" />
            </template>
            <RefreshCw class="size-4.5" />
          </ZIconButton>
        </template>
      </IconHintPopover>
    </div>
  </div>
</template>
