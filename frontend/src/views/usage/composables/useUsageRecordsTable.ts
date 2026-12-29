import type { Ref } from 'vue'
import type { UsageErrorOrigin, UsageRecordStatus } from '@/api'
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'

import { computed, onMounted, shallowRef, watch } from 'vue'
import { getUsageRecords } from '@/api'
import { useStablePagedQuery } from '@/composables/useStablePagedQuery'
import { useUsageInsights } from '@/composables/useUsageInsights'
import { withMinimumDuration } from '@/utils/operation'
import { useUsageFilterOptions } from './useUsageFilterOptions'

interface UseUsageRecordsTableOptions {
  timeRangeParams: Readonly<Ref<UsageTimeRangeParams>>
  latestTimeRangeParams: () => UsageTimeRangeParams
  status: Readonly<Ref<UsageRecordStatus>>
  errorOrigin: Readonly<Ref<UsageErrorOrigin | 'all'>>
}

export function useUsageRecordsTable(options: UseUsageRecordsTableOptions) {
  const filterAccount = shallowRef<string | undefined>(undefined)
  const filterKey = shallowRef<string | undefined>(undefined)
  const filterModel = shallowRef<string | undefined>(undefined)

  const hasActiveFilters = computed(() => {
    return Boolean(filterAccount.value || filterKey.value || filterModel.value)
  })

  function resetFilters() {
    filterAccount.value = undefined
    filterKey.value = undefined
    filterModel.value = undefined
  }

  const filterParams = computed(() => {
    return {
      accountId: filterAccount.value?.trim() || undefined,
      clientApiKeyId: filterKey.value?.trim() || undefined,
      exactModel: filterModel.value?.trim() || undefined,
    }
  })

  const providerQuery = shallowRef<string | undefined>(undefined)
  let tableParams = snapshot()
  const table = useStablePagedQuery({
    tableId: 'usage-records',
    initialPageSize: 10,
    load: (pagination, requestOptions) => getUsageRecords({
      ...pagination,
      ...tableParams,
    }, requestOptions),
  })
  const { currentPage, pageSize, loading, error, items: records, total: totalRecords } = table
  const refreshingList = shallowRef(false)

  // 下拉选项只按时间与平台拉取，避免选中某个密钥/账号后丢失其他候选项
  const filterOptionParams = () => ({
    ...options.timeRangeParams.value,
    ...(providerQuery.value
      ? { provider: providerQuery.value }
      : {}),
  })

  // 顶部汇总与洞察传入精确维度筛选，直接命中后端预聚合表（request_analytics_1h / 15m）
  const analyticsScopedParams = () => ({
    ...options.latestTimeRangeParams(),
    ...(providerQuery.value
      ? { provider: providerQuery.value }
      : {}),
    ...(filterAccount.value?.trim()
      ? {
          accountId: filterAccount.value.trim(),
        }
      : {}),
    ...(filterKey.value?.trim()
      ? {
          clientApiKeyId: filterKey.value.trim(),
        }
      : {}),
    ...(filterModel.value?.trim()
      ? {
          model: filterModel.value.trim(),
        }
      : {}),
  })

  const { loadUsageSummary, loadUsageAnalytics, ...insights } = useUsageInsights(analyticsScopedParams)
  const { accountOptions, keyOptions, modelOptions, loadingFilterOptions, loadFilterOptions } = useUsageFilterOptions(filterOptionParams)

  const usagePagination = computed(() => ({
    currentPage: currentPage.value,
    pageSize: pageSize.value,
    total: totalRecords.value,
  }))

  function snapshot() {
    return {
      ...options.latestTimeRangeParams(),
      provider: providerQuery.value || undefined,
      ...filterParams.value,
      status: options.status.value,
      errorOrigin: options.status.value === 'error' && options.errorOrigin.value !== 'all'
        ? options.errorOrigin.value
        : undefined,
    }
  }

  function filterChanged() {
    const filter = filterParams.value
    return tableParams.clientApiKeyId !== filter.clientApiKeyId
      || tableParams.accountId !== filter.accountId
      || tableParams.exactModel !== filter.exactModel
  }

  const displaySummary = computed(() => insights.summary.value.data)

  const displayCost = computed(() => {
    const summaryData = insights.summary.value.data
    if (summaryData?.attempts?.costs) {
      const usd = summaryData.attempts.costs.find(item => item.currency === 'USD')
      return usd?.estimatedAmount ?? '0'
    }
    return insights.cost.value.data?.data.summary.estimatedCost ?? null
  })

  function reloadTable() {
    tableParams = snapshot()
    return table.reloadFromStart()
  }

  async function loadUsageRecords() {
    await Promise.all([
      reloadTable(),
      loadUsageAnalytics(analyticsScopedParams()),
      loadFilterOptions(),
    ])
  }

  async function refreshUsageRecords() {
    if (refreshingList.value || loading.value)
      return
    refreshingList.value = true
    try {
      await withMinimumDuration(refreshCurrentPage)
    }
    finally {
      refreshingList.value = false
    }
  }

  async function refreshCurrentPage() {
    if (filterChanged())
      return reloadLatestTable()

    const previous = tableParams
    const latest = snapshot()
    tableParams = latest
    const refreshed = await table.execute(currentPage.value, { background: true })
    // 刷新失败后翻页仍沿用原时间范围，已接管查询的筛选或翻页不回退。
    if (!refreshed && !loading.value && tableParams === latest)
      tableParams = previous
  }

  async function reloadLatestTable() {
    await Promise.all([
      reloadTable(),
      loadUsageSummary(analyticsScopedParams()),
    ])
  }

  function handlePageChange(nextPage: number) {
    if (filterChanged()) {
      void reloadLatestTable()
      return
    }
    void table.execute(nextPage)
  }

  function handlePageSizeChange(nextPageSize: number) {
    pageSize.value = nextPageSize
    if (filterChanged()) {
      void reloadLatestTable()
      return
    }
    void table.reloadFromStart()
  }

  onMounted(() => {
    loadUsageRecords()
  })

  watch(providerQuery, () => {
    void loadUsageRecords()
  })

  watch([options.status, options.errorOrigin], () => {
    void reloadTable()
  })

  watch(filterParams, (_value, _previous, onCleanup) => {
    const timer = setTimeout(() => {
      if (filterChanged())
        void reloadLatestTable()
    }, 150)
    onCleanup(() => clearTimeout(timer))
  })

  return {
    currentPage,
    pageSize,
    filterAccount,
    filterKey,
    filterModel,
    hasActiveFilters,
    resetFilters,
    accountOptions,
    keyOptions,
    modelOptions,
    loadingFilterOptions,
    loadFilterOptions,
    providerQuery,
    usagePagination,
    loading,
    error,
    records,
    ...insights,
    displaySummary,
    displayCost,
    refreshingList,
    loadUsageRecords,
    refreshUsageRecords,
    handlePageChange,
    handlePageSizeChange,
  }
}
