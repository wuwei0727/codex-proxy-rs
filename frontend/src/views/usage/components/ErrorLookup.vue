<script setup lang="ts">
import type { OperationError, OperationErrorOrigin } from '@/api'
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZPagination, ZSelect } from '@codex-proxy/ui'
import { ChevronDown } from '@lucide/vue'
import { computed, onMounted, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getOperationErrors } from '@/api'
import { isInternalCall, usageClientIp } from '@/components/usage-records-table/presenter'
import UsageTimeCell from '@/components/usage-records-table/UsageTimeCell.vue'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'
import { useStablePagedQuery } from '@/composables/useStablePagedQuery'
import { formatDuration } from '@/utils/format'
import { maskAccountText } from '@/utils/mask'

const props = defineProps<{ range: () => UsageTimeRangeParams, keyword: string }>()
const { t } = useI18n({ useScope: 'global' })
const { isFull } = useAccountDisplayMode()
const origin = shallowRef<OperationErrorOrigin>()
const origins = computed(() => [
  {
    value: 'external',
    label: t('usage.lookup.external'),
  },
  {
    value: 'invalidKey',
    label: t('usage.lookup.invalidKey'),
  },
  {
    value: 'internal',
    label: t('usage.lookup.internal'),
  },
  {
    value: 'system',
    label: t('usage.lookup.system'),
  },
])
let query: UsageTimeRangeParams & { search?: string, origin?: OperationErrorOrigin }
const { loading, error, items, execute, reloadFromStart, currentPage, pageSize, total } = useStablePagedQuery({
  initialPageSize: 10,
  load: (page, options) => getOperationErrors({
    ...query,
    ...page,
  }, options),
})

function stageLabel(stage: string | null, operation: string) {
  switch (stage) {
    case 'access': return t('usage.lookup.access')
    case 'ingress': return t('usage.lookup.ingress')
    case 'admission': return t('usage.lookup.admission')
    default: return operation
  }
}

function source(row: OperationError) {
  if (isInternalCall(row))
    return 'internal'
  const entry = (row.kind === 'api' && row.operation === 'http_ingress')
    || (row.kind === 'request_entry' && row.operation === 'reject')
  if (row.requestId || row.kind === 'model_request' || entry)
    return 'external'
  return 'system'
}

function identity(row: OperationError) {
  const system = source(row) === 'system'
  const key = row.clientApiKeyName || row.clientApiKeyId
  const fingerprint = row.metadata.keyFingerprint
  return [
    key,
    fingerprint && t('usage.lookup.fingerprintValue', { value: fingerprint }),
    system && !row.clientIp
      ? t('usage.lookup.system')
      : usageClientIp(row),
  ].filter(Boolean)
}

function detailFields(row: OperationError) {
  const fields: [string, string | number | null][] = [
    [
      t('usage.lookup.source'),
      t(`usage.lookup.${source(row)}`),
    ],
    [
      t('usage.error.failureClassification'),
      row.failureClass,
    ],
    [
      t('usage.error.errorCode'),
      row.providerErrorCode !== row.failureClass
        ? row.providerErrorCode
        : null,
    ],
    [
      t('usage.fields.latency'),
      row.latencyMs == null
        ? null
        : `${row.latencyMs} ms`,
    ],
    [
      t('usage.fields.endpoint'),
      row.route === '—'
        ? null
        : row.route,
    ],
    [
      t('usage.fields.model'),
      row.model,
    ],
    [
      t('usage.lookup.client'),
      row.clientStatusCode,
    ],
    [
      t('usage.error.upstreamStatusCode'),
      row.upstreamStatusCode,
    ],
    [
      t('usage.request.clientIp'),
      row.clientIp,
    ],
    [
      t('usage.lookup.key'),
      row.clientApiKeyName,
    ],
    [
      t('usage.error.clientKeyId'),
      row.clientApiKeyId,
    ],
    [
      t('usage.lookup.fingerprint'),
      row.metadata.keyFingerprint,
    ],
    [
      t('usage.lookup.account'),
      row.accountId && (isFull.value
        ? row.accountName || row.accountId
        : maskAccountText(row.accountName || row.accountId)),
    ],
    [
      t('usage.request.trySerialNumber'),
      row.attemptIndex,
    ],
    [
      row.requestId
        ? t('usage.error.requestId')
        : 'ID',
      row.requestId || row.id,
    ],
    [
      t('usage.error.upstreamRequestId'),
      row.upstreamRequestId,
    ],
    [
      'User-Agent',
      isFull.value ? row.userAgent : null,
    ],
  ]
  return fields.filter(([, value]) => value != null && value !== '')
}

function search() {
  query = {
    ...props.range(),
    search: props.keyword.trim() || undefined,
    origin: origin.value || undefined,
  }
  void reloadFromStart()
}

watch(origin, search)
onMounted(search)
defineExpose({ search, loading })

function resize(size: number) {
  pageSize.value = size
  void reloadFromStart()
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <ZSelect v-model="origin" class="w-40" :options="origins" clearable :aria-label="t('usage.lookup.source')" :placeholder="t('usage.lookup.allSources')" />
      <p class="text-z-xs text-z-text-secondary">
        {{ t('usage.lookup.description') }}
      </p>
    </div>
    <div class="@container min-h-0 flex-1 overflow-auto text-z-sm" aria-live="polite">
      <p v-if="loading">
        {{ t('usage.lookup.loading') }}
      </p>
      <p v-else-if="error">
        {{ error }}
      </p>
      <p v-else-if="!items.length">
        {{ t('usage.lookup.empty') }}
      </p>
      <template v-else>
        <div class="log-grid sticky top-0 z-10 hidden rounded-z-sm bg-z-fill-secondary px-3 py-2 text-z-xs font-semibold text-z-text-secondary @min-[54rem]:grid">
          <span class="text-center">{{ t('usage.fields.time') }}</span>
          <span>{{ t('usage.filters.error') }}</span>
          <span>{{ t('usage.diagnostics.request') }}</span>
          <span>{{ t('usage.lookup.key') }} / IP</span>
          <span>{{ t('usage.request.statusCode') }}</span>
          <span class="text-right">{{ t('usage.fields.latency') }}</span>
        </div>
        <details v-for="row in items" :key="row.id" class="group rounded-z-sm even:bg-z-fill-tertiary open:bg-z-fill-tertiary open:pb-3">
          <summary class="log-grid grid cursor-pointer list-none grid-cols-[minmax(0,1fr)_auto] items-center gap-y-2 rounded-z-sm px-3 py-3 hover:bg-z-fill-hover focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-z-control-outline">
            <span class="hidden @min-[54rem]:block">
              <UsageTimeCell :value="row.createdAtDisplay" />
            </span>
            <span class="grid min-w-0 gap-1">
              <code class="wrap-anywhere text-z-xs font-semibold" :class="row.metadata.recoveredAt ? 'text-z-success-text' : 'text-z-error-text'">{{ row.providerErrorCode || row.failureClass }}</code>
              <span class="flex flex-wrap items-center gap-x-2 text-z-xs text-z-text-secondary">
                <span class="wrap-anywhere">{{ stageLabel(row.metadata.stage, row.operation) }}</span>
                <span v-if="row.metadata.recoveryAttemptCount">{{ t('usage.diagnostics.retries', { count: row.metadata.recoveryAttemptCount }) }}</span>
                <span v-if="row.metadata.recoveredAt" class="text-z-success-text">{{ t('usage.lookup.recovered') }}</span>
              </span>
            </span>
            <span class="hidden min-w-0 gap-1 @min-[54rem]:grid">
              <span class="truncate font-medium">{{ row.model || row.route || '—' }}</span>
              <span v-if="row.model && row.route && row.route !== '—'" class="truncate text-z-xs text-z-text-secondary">{{ row.route }}</span>
            </span>
            <span class="hidden min-w-0 gap-1 @min-[54rem]:grid">
              <span v-for="(value, index) in identity(row)" :key="index" class="wrap-anywhere" :class="index > 0 && 'font-mono text-z-xs text-z-text-secondary'">{{ value }}</span>
            </span>
            <span class="hidden gap-1 text-z-xs tabular-nums @min-[54rem]:grid">
              <span v-if="row.clientStatusCode">{{ t('usage.lookup.client') }} {{ row.clientStatusCode }}</span>
              <span v-if="row.upstreamStatusCode" class="text-z-text-secondary">{{ t('usage.lookup.upstream') }} {{ row.upstreamStatusCode }}</span>
              <span v-if="!row.clientStatusCode && !row.upstreamStatusCode" class="text-z-text-secondary">—</span>
            </span>
            <span class="hidden text-right tabular-nums @min-[54rem]:block">{{ formatDuration(row.latencyMs) }}</span>
            <ChevronDown class="size-4 text-z-text-secondary transition-transform group-open:rotate-180" aria-hidden="true" />
            <span class="col-span-full flex flex-wrap gap-x-3 text-z-xs text-z-text-secondary wrap-anywhere @min-[54rem]:hidden">
              <time>{{ row.createdAtDisplay }}</time>
              <span v-for="(value, index) in identity(row)" :key="index">{{ value }}</span>
              <span v-if="row.model">{{ row.model }}</span>
              <span v-if="row.latencyMs != null">{{ formatDuration(row.latencyMs) }}</span>
            </span>
          </summary>
          <dl class="mx-3 grid gap-x-6 gap-y-2 rounded-z-sm bg-z-bg-container p-3 text-z-xs wrap-anywhere @min-[40rem]:grid-cols-2">
            <div v-for="[label, value] in detailFields(row)" :key="label" class="grid grid-cols-[7rem_minmax(0,1fr)] gap-2">
              <dt class="text-z-text-secondary">
                {{ label }}
              </dt>
              <dd class="font-mono select-text">
                {{ value }}
              </dd>
            </div>
          </dl>
        </details>
      </template>
    </div>
    <ZPagination :current-page="currentPage" :page-size="pageSize" :total="total" :disabled="loading" @update:current-page="execute($event)" @size-change="resize" />
  </div>
</template>

<style scoped>
.log-grid {
  column-gap: 1rem;
  @container (min-width: 54rem) {
    grid-template-columns: 6rem minmax(0, 1.6fr) minmax(0, 1.2fr) minmax(0, 1fr) 7rem 5rem 1rem;
  }
}
</style>
