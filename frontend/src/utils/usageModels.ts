import type { UsageDiagnosticItem } from '@/api'

export function activeUsageModels(items: UsageDiagnosticItem[]) {
  const models = new Set<string>()
  for (const item of items) {
    const model = item.key?.trim() || item.name?.trim()
    if (model && model !== 'unrouted' && model !== '__none__' && item.requestCount > 0)
      models.add(model)
  }
  return [...models].sort()
}
