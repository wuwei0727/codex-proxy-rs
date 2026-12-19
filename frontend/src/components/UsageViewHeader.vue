<script setup lang="ts">
import type { DatePickerValue } from '@codex-proxy/ui'
import { ZDatePicker, ZSegmented } from '@codex-proxy/ui'
import { ChartNoAxesColumn, FileText } from '@lucide/vue'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

defineProps<{
  disabledDate: (date: Date) => boolean
  onCalendarChange: (range: [Date | null, Date | null]) => void
  onPickerVisibility: (visible: boolean) => void
}>()
const activeTab = defineModel<'records' | 'insights'>({ required: true })
const timeRange = defineModel<DatePickerValue>('timeRange')
const { t } = useI18n({ useScope: 'global' })
const tabOptions = computed(() => ([
  {
    label: t('usage.page.recordsTab'),
    value: 'records',
    icon: FileText,
  },
  {
    label: t('usage.page.insightsTab'),
    value: 'insights',
    icon: ChartNoAxesColumn,
  },
]))
</script>

<template>
  <header class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <h1 class="m-0 text-base font-bold tracking-tight text-z-text">
        {{ t('navigation.usage') }}
      </h1>
      <div class="h-3.5 w-px bg-z-border" />
      <ZSegmented
        v-model="activeTab"
        :options="tabOptions"
        :aria-label="t('usage.page.viewModeLabel')"
        size="small"
      />
    </div>

    <!-- 图表洞察视图下，时间选择器靠右展示 -->
    <div v-if="activeTab === 'insights'" class="flex flex-wrap items-center gap-2">
      <ZDatePicker
        v-model="timeRange"
        type="daterange"
        :clearable="false"
        :editable="false"
        :disabled-date="disabledDate" single-panel :aria-label="t('usage.page.dateRangeLabel')"
        class="w-56"
        @calendar-change="onCalendarChange"
        @visible-change="onPickerVisibility"
      />
      <slot />
    </div>
  </header>
</template>
