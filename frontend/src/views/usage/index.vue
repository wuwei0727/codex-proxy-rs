<script setup lang="ts">
import type { UsageErrorOrigin, UsageRecordStatus } from '@/api'
import { ZButton, ZCard, ZInput, ZTableColumnSettings } from '@codex-proxy/ui'
import { Activity, ArrowLeft } from '@lucide/vue'
import { useElementSize, useLocalStorage } from '@vueuse/core'

import { computed, shallowRef, useTemplateRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import UsageInsightsGrid from '@/components/usage-insights/index.vue'
import AccountDisplayToggle from '@/components/usage-records-table/AccountDisplayToggle.vue'
import UsageFilters from '@/components/UsageFilters.vue'
import UsageRecordsPage from '@/components/UsageRecordsPage.vue'
import UsageRecordStatusFilter from '@/components/UsageRecordStatusFilter.vue'
import UsageSummaryCards from '@/components/UsageSummaryCards.vue'
import UsageViewHeader from '@/components/UsageViewHeader.vue'
import { useUsageTimeRange } from '@/composables/useUsageTimeRange'
import ErrorLookup from './components/ErrorLookup.vue'
import SessionHealth from './components/SessionHealth.vue'
import UsageAdminFilters from './components/UsageAdminFilters.vue'
import UsageDetailModal from './components/UsageDetailModal.vue'
import { useUsageRecordColumns } from './composables/useUsageRecordColumns'
import { useUsageRecordsTable } from './composables/useUsageRecordsTable'

const { t } = useI18n({ useScope: 'global' })

type UsageTab = 'records' | 'insights'
const activeTab = useLocalStorage<UsageTab>('codex-proxy-usage-active-tab', 'records')
const recordView = shallowRef<UsageRecordStatus>('success')
const showHealth = shallowRef(false)
const sessionHealth = useTemplateRef<InstanceType<typeof SessionHealth>>('sessionHealth')
const showLogs = shallowRef(false)
const keyword = shallowRef('')
const errorLookup = useTemplateRef<InstanceType<typeof ErrorLookup>>('errorLookup')
const errorOrigin = shallowRef<UsageErrorOrigin | 'all'>('all')
const { width } = useElementSize(useTemplateRef<HTMLElement>('tableArea'))
watch(recordView, () => {
  errorOrigin.value = 'all'
}, { flush: 'sync' })
const { timeRange, timeRangeParams, disabledDate, handleCalendarChange, handlePickerVisibility, refreshTimeRangeEnd, latestTimeRangeParams, resetTimeRange, isDefaultTimeRange }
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

// 加载时沿用当前记录的列和设置，避免把旧行套进另一套布局。
const displayedView = computed<UsageRecordStatus>(previous => loading.value && previous
  ? previous
  : recordView.value)
const { tableId, columnSettings } = useUsageRecordColumns(displayedView, width)
const visibleColumns = computed(() => columnSettings.value.visibleColumns.value)
const columnOptions = computed(() => columnSettings.value.columnOptions.value)

const activeLookup = computed(() => showHealth.value ? sessionHealth.value : errorLookup.value)

function refreshView() {
  if (showHealth.value || showLogs.value)
    void activeLookup.value?.search()
  else
    void refreshUsageRecords()
}

function handleResetAllFilters() {
  showLogs.value = false
  keyword.value = ''
  resetFilters()
  resetTimeRange()
  providerQuery.value = undefined
  recordView.value = 'success'
  errorOrigin.value = 'all'
}

const detailModal = useTemplateRef('detailModal')

watch(timeRange, () => {
  refreshTimeRangeEnd()
  errorLookup.value?.search()
  void loadUsageRecords()
})
</script>

<template>
  <div class="@container w-full">
    <UsageViewHeader v-model="activeTab" v-model:time-range="timeRange" :disabled-date="disabledDate" :on-calendar-change="handleCalendarChange" :on-picker-visibility="handlePickerVisibility" />

    <!-- 核心指标汇总紧凑卡片 -->
    <UsageSummaryCards
      v-if="!showLogs || activeTab === 'insights'"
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
          <!-- 统一筛选工具栏：时间、平台（默认全部）、账号、密钥、模型 + 操作按钮 -->
          <UsageFilters
            v-model:time-range="timeRange"
            :disabled-date="disabledDate" :on-calendar-change="handleCalendarChange" :on-picker-visibility="handlePickerVisibility"
            :has-active-filters="showLogs || hasActiveFilters || !isDefaultTimeRange || Boolean(providerQuery) || recordView !== 'success'"
            :loading="showLogs || showHealth ? Boolean(activeLookup?.loading) : loading"
            :refreshing="showLogs || showHealth ? Boolean(activeLookup?.loading) : refreshingList"
            @refresh="refreshView"
            @reset="handleResetAllFilters"
          >
            <UsageAdminFilters
              v-if="!showLogs"
              v-model:provider="providerQuery"
              v-model:account="filterAccount"
              v-model:api-key="filterKey"
              v-model:model="filterModel"
              :account-options="accountOptions"
              :key-options="keyOptions"
              :model-options="modelOptions"
            />
            <form v-else class="flex min-w-0 max-w-xl flex-[1_1_20rem] gap-2" @submit.prevent="errorLookup?.search()">
              <ZInput v-model="keyword" :placeholder="t('usage.lookup.hint')" :aria-label="t('usage.lookup.hint')" clearable class="min-w-0 flex-1" />
              <ZButton :loading="errorLookup?.loading" @click.prevent="errorLookup?.search()">
                {{ t('usage.lookup.search') }}
              </ZButton>
            </form>
            <template #actions>
              <ZButton v-if="!showLogs" @click="showHealth = !showHealth">
                <ArrowLeft v-if="showHealth" class="size-4" />
                <Activity v-else class="size-4" />
                {{ showHealth ? t('usage.page.recordsTab') : t('usage.sessions.title') }}
              </ZButton>
              <AccountDisplayToggle v-if="!showHealth" />
              <UsageRecordStatusFilter v-if="!showHealth" v-model="recordView" v-model:logs="showLogs" v-model:origin="errorOrigin" allow-logs />
              <ZTableColumnSettings
                v-if="!showLogs && !showHealth"
                :options="columnOptions"
                @change="columnSettings.setColumnVisible"
                @reorder="columnSettings.setColumnOrder"
                @reset="columnSettings.resetColumns"
              />
            </template>
          </UsageFilters>

          <div ref="tableArea" class="flex min-h-0 min-w-0 flex-col">
            <SessionHealth
              v-if="showHealth"
              ref="sessionHealth"
              :range="latestTimeRangeParams"
              :provider="providerQuery"
              :account-id="filterAccount"
              :client-api-key-id="filterKey"
              :model="filterModel"
              @detail="detailModal?.open($event)"
            />
            <ErrorLookup v-else-if="showLogs" ref="errorLookup" :range="latestTimeRangeParams" :keyword="keyword" />
            <UsageRecordsPage
              v-else
              :table-id="tableId"
              :columns="visibleColumns"
              :rows="records"
              :loading="loading"
              :pagination="usagePagination"
              @detail="detailModal?.open($event)"
              @page-change="handlePageChange"
              @page-size-change="handlePageSizeChange"
            />
          </div>
        </div>
      </template>
    </ZCard>

    <UsageDetailModal ref="detailModal" />
  </div>
</template>
