import type { SelectOption } from '@codex-proxy/ui'
import { computed, shallowRef } from 'vue'
import { getAccounts, getUsageRecordInsightsDiagnostics } from '@/api'

export interface FilterOptionsParams {
  startTime: string
  endTime: string
  provider?: string
}

export function useUsageFilterOptions(scopedParams: () => FilterOptionsParams) {
  const rawAccounts = shallowRef<SelectOption[]>([])
  const rawKeys = shallowRef<SelectOption[]>([])
  const rawModels = shallowRef<string[]>([])
  const loading = shallowRef(false)

  const accountOptions = computed<SelectOption[]>(() => rawAccounts.value)

  const keyOptions = computed<SelectOption[]>(() => rawKeys.value)

  const modelOptions = computed<SelectOption[]>(() => {
    return rawModels.value.map(m => ({ label: m, value: m }))
  })

  async function loadFilterOptions() {
    loading.value = true
    try {
      const params = scopedParams()
      const [accRes, diagKeyRes, diagModelRes] = await Promise.allSettled([
        getAccounts({
          page: 1,
          pageSize: 200,
          ...(params.provider
            ? { provider: params.provider }
            : {}),
        }),
        getUsageRecordInsightsDiagnostics({ ...params, dimension: 'apiKey' }),
        getUsageRecordInsightsDiagnostics({ ...params, dimension: 'model' }),
      ])

      // 提取账号：以真实账号 ID 作为筛选值，命中后端精确索引与预聚合表
      const accountItems: Array<{ id: string, display: string, email: string }> = []
      if (accRes.status === 'fulfilled' && accRes.value?.items) {
        const seenIds = new Set<string>()
        for (const acc of accRes.value.items) {
          const id = acc.id?.trim()
          const name = acc.name?.trim() || ''
          const email = acc.email?.trim() || ''
          const display = name || email || id
          if (id && display && !seenIds.has(id)) {
            seenIds.add(id)
            accountItems.push({ id, display, email })
          }
        }
      }
      const displayCounts = new Map<string, number>()
      for (const item of accountItems)
        displayCounts.set(item.display, (displayCounts.get(item.display) ?? 0) + 1)

      rawAccounts.value = accountItems
        .map((item) => {
          const duplicate = (displayCounts.get(item.display) ?? 0) > 1
          const label = duplicate && item.email && item.email !== item.display
            ? `${item.display} (${item.email})`
            : item.display
          return { label, value: item.id }
        })
        .sort((a, b) => a.label.localeCompare(b.label))

      // 提取密钥：以密钥 ID 作为筛选值，展示名称为标签，命中后端精确索引与预聚合表
      const keyMap = new Map<string, string>()
      if (diagKeyRes.status === 'fulfilled' && diagKeyRes.value?.items) {
        for (const item of diagKeyRes.value.items) {
          const keyId = item.key?.trim()
          const label = item.name?.trim() || keyId
          const count = item.requestCount ?? 0
          if (keyId && keyId !== 'unrouted' && label && label !== 'unrouted' && count > 0)
            keyMap.set(keyId, label)
        }
      }
      rawKeys.value = Array.from(keyMap.entries())
        .map(([value, label]) => ({ label, value }))
        .sort((a, b) => a.label.localeCompare(b.label))

      // 提取模型：仅展示当前选定时间范围内实际产生过请求(requestCount > 0)的活跃模型
      const modelSet = new Set<string>()
      if (diagModelRes.status === 'fulfilled' && diagModelRes.value?.items) {
        for (const item of diagModelRes.value.items) {
          const key = item.key?.trim() || item.name?.trim()
          const count = item.requestCount ?? 0
          if (key && key !== 'unrouted' && count > 0)
            modelSet.add(key)
        }
      }
      rawModels.value = Array.from(modelSet).sort()
    }
    finally {
      loading.value = false
    }
  }

  return {
    accountOptions,
    keyOptions,
    modelOptions,
    loadingFilterOptions: loading,
    loadFilterOptions,
  }
}
