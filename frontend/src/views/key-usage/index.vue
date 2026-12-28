<script setup lang="ts">
import { ZCard, ZScrollbar, ZTableColumnSettings } from '@codex-proxy/ui'
import { useLocalStorage } from '@vueuse/core'
import { computed, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import ApiKeyConfigModal from '@/components/api-key-config-modal/index.vue'
import KeyUsageBudget from '@/components/KeyUsageBudget.vue'
import UsageInsightsGrid from '@/components/usage-insights/index.vue'
import AccountDisplayToggle from '@/components/usage-records-table/AccountDisplayToggle.vue'
import UsageFilters from '@/components/UsageFilters.vue'
import UsageModelFilter from '@/components/UsageModelFilter.vue'
import UsageRecordStatusFilter from '@/components/UsageRecordStatusFilter.vue'
import UsageSummaryCards from '@/components/UsageSummaryCards.vue'
import UsageViewHeader from '@/components/UsageViewHeader.vue'
import { provideKeyUsageDisplayMode } from '@/composables/useAccountDisplayMode'
import { activeUsageModels } from '@/utils/usageModels'
import ConfigActions from './components/ConfigActions.vue'
import KeyUsageHeader from './components/KeyUsageHeader.vue'
import KeyUsageRecords from './components/KeyUsageRecords.vue'
import { useKeyConfig } from './composables/useKeyConfig'
import { useKeyUsage } from './composables/useKeyUsage'

provideKeyUsageDisplayMode()
const { t } = useI18n({ useScope: 'global' })
const activeTab = useLocalStorage<'records' | 'insights'>('codex-proxy-key-usage-active-tab', 'records')
const { timeRange, disabledDate, handleCalendarChange, handlePickerVisibility, resetTimeRange, isDefaultTimeRange, model, kind, refreshInterval, overview, overviewLoading, refreshing, records, refresh, changePageSize, changePage, summary, health, performance, cost, diagnostics, diagnosticDimension, performanceMetric, costMetric } = useKeyUsage()
const { items, currentPage, pageSize, total, loading: recordsLoading, error: recordsError } = records
const { showConfig, configKey, configuring, openConfig, copyConfig } = useKeyConfig()
const estimatedCost = computed(() => summary.value.data?.attempts?.costs.find(item => item.currency === 'USD')?.estimatedAmount ?? null)
const availableModels = shallowRef<string[]>([])
watch(timeRange, () => {
  availableModels.value = []
})
watch(diagnostics, ({ data }) => {
  if (data?.dimension === 'model' && !model.value)
    availableModels.value = activeUsageModels(data.items)
})
const modelOptions = computed(() => {
  const names = new Set([
    ...availableModels.value,
    ...items.value.map(row => row.model),
    model.value,
  ])
  return [...names].filter((name): name is string => Boolean(name)).sort().map(value => ({ value, label: value }))
})

function resetFilters() {
  model.value = undefined
  kind.value = 'success'
  resetTimeRange()
}
</script>

<template>
  <main class="h-dvh overflow-hidden bg-z-bg-layout text-z-text">
    <ZScrollbar>
      <div class="@container mx-auto min-h-full w-full p-4 min-[961px]:p-6">
        <KeyUsageHeader v-model:refresh-interval="refreshInterval" class="mb-3" :updated="overview?.asOfDisplay" :show-refresh="activeTab === 'insights'" :name="overview?.key.name" :prefix="overview?.key.prefix" :refreshing="refreshing || overviewLoading" :configuring="configuring" @refresh="refresh" @configure="openConfig" />
        <UsageViewHeader v-model="activeTab" v-model:time-range="timeRange" :disabled-date="disabledDate" :on-calendar-change="handleCalendarChange" :on-picker-visibility="handlePickerVisibility">
          <UsageModelFilter v-model="model" :options="modelOptions" allow-custom />
        </UsageViewHeader>
        <UsageSummaryCards
          class="mt-3"
          :summary="summary.data"
          :estimated-cost="estimatedCost"
          :status="kind"
          :filtered-error-count="total || (recordsLoading || recordsError ? null : 0)"
          :error="summary.error"
        />
        <UsageInsightsGrid v-if="activeTab === 'insights'" v-model:diagnostic-dimension="diagnosticDimension" v-model:performance-metric="performanceMetric" v-model:cost-metric="costMetric" :health="health" :performance="performance" :cost="cost" :diagnostics="diagnostics" :allowed-dimensions="['model', 'transport']" />
        <KeyUsageRecords v-else :rows="items" :pagination="{ currentPage, pageSize, total }" :loading="recordsLoading" @page-change="changePage" @page-size-change="changePageSize">
          <template #filters="{ columnOptions, setColumnVisible, setColumnOrder, resetColumns }">
            <UsageFilters v-model:time-range="timeRange" :disabled-date="disabledDate" :on-calendar-change="handleCalendarChange" :on-picker-visibility="handlePickerVisibility" :has-active-filters="Boolean(model) || !isDefaultTimeRange || kind !== 'success'" :loading="recordsLoading || overviewLoading" :refreshing="refreshing" @refresh="refresh" @reset="resetFilters">
              <UsageModelFilter v-model="model" :options="modelOptions" allow-custom />
              <template #actions>
                <AccountDisplayToggle user-agent-only />
                <UsageRecordStatusFilter v-model="kind" />
                <ZTableColumnSettings :options="columnOptions" @change="setColumnVisible" @reorder="setColumnOrder" @reset="resetColumns" />
              </template>
            </UsageFilters>
          </template>
        </KeyUsageRecords>
        <ZCard v-if="overview" class="mt-4" :header="t('usage.budget.quotaOverview')">
          <KeyUsageBudget :budget="overview.key" />
        </ZCard>
      </div>
    </ZScrollbar>
    <ApiKeyConfigModal v-model="showConfig" force-websocket :title="t('usage.header.keyConfiguration')" :api-key="configKey" @closed="configKey = null">
      <template #actions="{ provider, text }">
        <ConfigActions v-if="configKey?.key" :key="provider" :codex="provider === 'openai'" :text="text" @copy="copyConfig" />
      </template>
    </ApiKeyConfigModal>
  </main>
</template>
