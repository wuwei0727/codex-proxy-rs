<script setup lang="ts">
import type { UsageErrorOrigin, UsageRecordStatus } from '@/api'
import { ZCard, ZIconButton, ZPagination, ZSelect, ZTableColumnSettings } from '@codex-proxy/ui'
import { Eye } from '@lucide/vue'
import { useElementSize, useLocalStorage } from '@vueuse/core'

import { computed, shallowRef, useTemplateRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import IconHintPopover from '@/components/IconHintPopover.vue'
import UsageInsightsGrid from '@/components/usage-insights/index.vue'
import AccountDisplayToggle from '@/components/usage-records-table/AccountDisplayToggle.vue'
import UsageRecordsTable from '@/components/usage-records-table/index.vue'
import UsageFilters from '@/components/UsageFilters.vue'
import UsageRecordStatusFilter from '@/components/UsageRecordStatusFilter.vue'
import UsageSummaryCards from '@/components/UsageSummaryCards.vue'
import UsageViewHeader from '@/components/UsageViewHeader.vue'
import { useUsageTimeRange } from '@/composables/useUsageTimeRange'
import UsageAdminFilters from './components/UsageAdminFilters.vue'
import UsageErrorDetailModal from './components/UsageErrorDetailModal.vue'
import UsageRecordDetailModal from './components/UsageRecordDetailModal.vue'
import { useUsageRecordColumns } from './composables/useUsageRecordColumns'
import { useUsageRecordDetail } from './composables/useUsageRecordDetail'
import { useUsageRecordsTable } from './composables/useUsageRecordsTable'
import { isErrorUsageRecord } from './utils/detail'

const { t } = useI18n({ useScope: 'global' })

type UsageTab = 'records' | 'insights'
const activeTab = useLocalStorage<UsageTab>('codex-proxy-usage-active-tab', 'records')
const recordView = shallowRef<UsageRecordStatus>('success')
const errorOrigin = shallowRef<UsageErrorOrigin | 'all'>('all')
const sourceOptions = computed(() => [
  {
    value: 'all',
    label: t('usage.filters.allSources'),
  },
  ...([
    'upstream',
    'proxy',
    'connection',
    'unknown',
  ] as const).map(value => ({
    value,
    label: t(`usage.error.origin.${value}`),
  })),
])
const { width } = useElementSize(useTemplateRef<HTMLElement>('tableArea'))
const { tableId, columnSettings } = useUsageRecordColumns(recordView, width)
const visibleColumns = computed(() => columnSettings.value.visibleColumns.value)
const columnOptions = computed(() => columnSettings.value.columnOptions.value)
watch(recordView, () => {
  errorOrigin.value = 'all'
}, { flush: 'sync' })
const { timeRange, timeRangeParams, disabledDate, refreshTimeRangeEnd, latestTimeRangeParams, resetTimeRange, isDefaultTimeRange }
  = useUsageTimeRange()

const {
  filterAccount,
  filterKey,
  filterModel,
  hasActiveFilters,
  resetFilters,
  accountOptions,
  keyOptions,
  modelOptions,
  providerQuery,
  usagePagination,
  loading,
  error: recordsError,
  records,
  summary,
  displaySummary,
  displayCost,
  health,
  performance,
  cost,
  diagnostics,
  performanceMetric,
  costMetric,
  refreshingList,
  diagnosticDimension,
  loadUsageRecords,
  refreshUsageRecords,
  handlePageChange,
  handlePageSizeChange,
} = useUsageRecordsTable({
  timeRangeParams,
  latestTimeRangeParams,
  status: recordView,
  errorOrigin,
})

function handleResetAllFilters() {
  resetFilters()
  resetTimeRange()
  providerQuery.value = undefined
  recordView.value = 'success'
  errorOrigin.value = 'all'
}

const { showDetailModal, selectedUsageRecord, detailIsError, detailLoading, detailError, handleViewDetail, reloadDetail, cancelDetail } = useUsageRecordDetail()
const detailComponent = computed(() => detailIsError.value
  ? UsageErrorDetailModal
  : UsageRecordDetailModal)

watch(timeRange, () => {
  refreshTimeRangeEnd()
  void loadUsageRecords()
})
</script>

<template>
  <div class="@container w-full">
    <UsageViewHeader v-model="activeTab" v-model:time-range="timeRange" :disabled-date="disabledDate" />

    <!-- 核心指标汇总紧凑卡片 -->
    <UsageSummaryCards
      :summary="displaySummary"
      :estimated-cost="displayCost"
      :status="recordView"
      :filtered-error-count="usagePagination.total || (loading || recordsError ? null : 0)"
      :error="summary.error"
      class="mt-3"
    />

    <!-- 图表洞察视图 -->
    <UsageInsightsGrid
      v-if="activeTab === 'insights'"
      v-model:diagnostic-dimension="diagnosticDimension"
      v-model:performance-metric="performanceMetric"
      v-model:cost-metric="costMetric"
      :health="health"
      :performance="performance"
      :cost="cost"
      :diagnostics="diagnostics"
    />

    <!-- 请求明细卡片：移除冗余大标题，顶部直接融入统一筛选栏 -->
    <ZCard
      v-if="activeTab === 'records'"
      class="mt-4 flex flex-col"
    >
      <template #body>
        <div
          class="grid min-h-130 min-w-0 flex-1 grid-rows-[auto_minmax(0,1fr)] gap-3"
        >
          <!-- 统一筛选工具栏：时间、平台（默认全部）、账号、密钥、模型、重置 + 操作按钮 -->
          <UsageFilters
            v-model:time-range="timeRange"
            :disabled-date="disabledDate"
            :has-active-filters="hasActiveFilters || !isDefaultTimeRange || Boolean(providerQuery) || recordView !== 'success'"
            :loading="loading"
            :refreshing="refreshingList"
            @refresh="refreshUsageRecords"
            @reset="handleResetAllFilters"
          >
            <UsageAdminFilters
              v-model:provider="providerQuery"
              v-model:account="filterAccount"
              v-model:api-key="filterKey"
              v-model:model="filterModel"
              :account-options="accountOptions"
              :key-options="keyOptions"
              :model-options="modelOptions"
            />
            <template #actions>
              <AccountDisplayToggle />
              <UsageRecordStatusFilter v-model="recordView" />
              <ZSelect
                v-if="recordView === 'error'"
                v-model="errorOrigin"
                :options="sourceOptions"
                :aria-label="t('usage.filters.errorSource')"
                class="w-32"
              />
              <ZTableColumnSettings
                :options="columnOptions"
                @change="columnSettings.setColumnVisible"
                @reorder="columnSettings.setColumnOrder"
                @reset="columnSettings.resetColumns"
              />
            </template>
          </UsageFilters>

          <div ref="tableArea" class="flex min-h-0 min-w-0 flex-col">
            <UsageRecordsTable
              :key="tableId"
              class="min-h-0 flex-1"
              :table-id="tableId"
              :columns="visibleColumns"
              :rows="records"
              :loading="loading"
              :empty-text="t('usage.page.noRequestsMatchTheseFilters')"
            >
              <template #actions="{ row }">
                <div class="flex items-center justify-center">
                  <IconHintPopover :label="isErrorUsageRecord(row) ? t('usage.page.viewErrorDetails') : t('usage.page.viewUsageRecordDetails')">
                    <template #reference="{ label }">
                      <ZIconButton
                        size="small"
                        :aria-label="label"
                        @click="handleViewDetail(row)"
                      >
                        <Eye class="size-3.5" />
                      </ZIconButton>
                    </template>
                  </IconHintPopover>
                </div>
              </template>
            </UsageRecordsTable>
            <ZPagination
              v-bind="usagePagination"
              :disabled="loading"
              @update:current-page="handlePageChange"
              @size-change="handlePageSizeChange"
            />
          </div>
        </div>
      </template>
    </ZCard>

    <component :is="detailComponent" v-model="showDetailModal" :record="selectedUsageRecord" :loading="detailLoading" :error="detailError" @retry="reloadDetail" @close="cancelDetail" />
  </div>
</template>
