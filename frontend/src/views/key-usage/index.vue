<script setup lang="ts">
import { ZButton, ZCard, ZDatePicker, ZInput, ZScrollbar, ZSegmented } from '@codex-proxy/ui'
import { ChartNoAxesColumn, FileText, RotateCcw, Search } from '@lucide/vue'
import { useLocalStorage } from '@vueuse/core'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import ApiKeyConfigModal from '@/components/api-key-config-modal/index.vue'
import KeyUsageBudget from '@/components/KeyUsageBudget.vue'
import UsageInsightsGrid from '@/components/usage-insights/index.vue'
import UsageSummaryCards from '@/components/UsageSummaryCards.vue'
import KeyUsageHeader from './components/KeyUsageHeader.vue'
import KeyUsageRecords from './components/KeyUsageRecords.vue'
import { useKeyConfig } from './composables/useKeyConfig'
import { useKeyUsage } from './composables/useKeyUsage'

const { t } = useI18n({ useScope: 'global' })
const activeTab = useLocalStorage<'records' | 'insights'>('codex-proxy-key-usage-active-tab', 'records')
const tabs = computed(() => [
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
])
const { timeRange, disabledDate, resetTimeRange, isDefaultTimeRange, model, kind, refreshInterval, overview, overviewLoading, refreshing, records, refresh, changePageSize, changePage, summary, health, performance, cost, diagnostics, diagnosticDimension, performanceMetric, costMetric } = useKeyUsage()
const { items, currentPage, pageSize, total, loading: recordsLoading, error: recordsError } = records
const { showConfig, configKey, configuring, openConfig, copyConfig } = useKeyConfig()
const estimatedCost = computed(() => summary.value.data?.attempts?.costs.find(item => item.currency === 'USD')?.estimatedAmount ?? null)
function resetFilters() {
  model.value = ''
  kind.value = 'success'
  resetTimeRange()
}
</script>

<template>
  <main class="h-dvh overflow-hidden bg-z-bg-layout text-z-text">
    <ZScrollbar>
      <div class="@container mx-auto flex min-h-full w-full flex-col gap-3 p-4 min-[961px]:p-6">
        <KeyUsageHeader v-model:refresh-interval="refreshInterval" :name="overview?.key.name" :prefix="overview?.key.prefix" :refreshing="refreshing || overviewLoading" :configuring="configuring" @refresh="refresh" @configure="openConfig" />
        <div class="flex flex-wrap items-center justify-between gap-3">
          <ZSegmented v-model="activeTab" :options="tabs" size="small" :aria-label="t('usage.page.viewModeLabel')" />
          <span v-if="overview" class="text-z-sm text-z-text-tertiary">{{ t('usage.page.updated', { asOfDisplay: overview.asOfDisplay }) }}</span>
        </div>
        <UsageSummaryCards
          :summary="summary.data"
          :estimated-cost="estimatedCost"
          :status="kind"
          :filtered-error-count="total || (recordsLoading || recordsError ? null : 0)"
          :error="summary.error"
        />
        <div v-if="activeTab === 'insights'" class="flex flex-wrap items-center gap-2">
          <ZDatePicker v-model="timeRange" type="daterange" :clearable="false" :editable="false" :disabled-date="disabledDate" single-panel :aria-label="t('usage.page.dateRangeLabel')" class="w-56" />
          <ZInput v-model="model" :placeholder="t('usage.filters.modelPlaceholder')" :aria-label="t('usage.filters.modelPlaceholder')" :maxlength="128" class="w-60" />
        </div>
        <UsageInsightsGrid v-if="activeTab === 'insights'" v-model:diagnostic-dimension="diagnosticDimension" v-model:performance-metric="performanceMetric" v-model:cost-metric="costMetric" :health="health" :performance="performance" :cost="cost" :diagnostics="diagnostics" :allowed-dimensions="['model', 'transport']" />
        <KeyUsageRecords v-else v-model:kind="kind" :rows="items" :pagination="{ currentPage, pageSize, total }" :loading="recordsLoading" @page-change="changePage" @page-size-change="changePageSize">
          <template #filters>
            <div class="flex flex-wrap items-center gap-2">
              <ZDatePicker v-model="timeRange" type="daterange" :clearable="false" :editable="false" :disabled-date="disabledDate" single-panel :aria-label="t('usage.page.dateRangeLabel')" class="w-56" />
              <ZInput v-model="model" class="w-60" :placeholder="t('usage.filters.modelPlaceholder')" :aria-label="t('usage.filters.modelPlaceholder')" :maxlength="128">
                <template #prefix>
                  <Search class="size-4" />
                </template>
              </ZInput>
              <ZButton v-if="model || !isDefaultTimeRange || kind !== 'success'" :aria-label="t('usage.filters.reset')" @click="resetFilters">
                <RotateCcw class="size-4" />
              </ZButton>
            </div>
          </template>
        </KeyUsageRecords>
        <ZCard v-if="overview" :header="t('usage.budget.quotaOverview')">
          <KeyUsageBudget :budget="overview.key" />
        </ZCard>
      </div>
    </ZScrollbar>
    <ApiKeyConfigModal v-model="showConfig" :title="t('usage.header.keyConfiguration')" :api-key="configKey" @copy="copyConfig" @closed="configKey = null" />
  </main>
</template>
