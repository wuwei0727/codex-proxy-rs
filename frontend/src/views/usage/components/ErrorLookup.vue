<script setup lang="ts">
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZPagination } from '@codex-proxy/ui'
import { onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { getOperationErrors } from '@/api'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'
import { useStablePagedQuery } from '@/composables/useStablePagedQuery'
import { maskAccountText } from '@/utils/mask'

const props = defineProps<{ range: () => UsageTimeRangeParams, keyword: string }>()
const { t } = useI18n({ useScope: 'global' })
const { isFull } = useAccountDisplayMode()
let query: UsageTimeRangeParams & { search?: string }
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

function search() {
  query = {
    ...props.range(),
    search: props.keyword.trim() || undefined,
  }
  void reloadFromStart()
}

onMounted(search)
defineExpose({ search, loading })

function resize(size: number) {
  pageSize.value = size
  void reloadFromStart()
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-3">
    <p class="text-sm text-z-text-secondary">
      {{ t('usage.lookup.description') }}
    </p>
    <div class="min-h-0 flex-1 overflow-auto text-sm" aria-live="polite">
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
        <article v-for="row in items" :key="row.id" class="grid gap-1 border-b border-z-border py-3 [overflow-wrap:anywhere]">
          <div class="flex flex-wrap gap-x-3 font-semibold">
            <time>{{ row.createdAtDisplay }}</time>
            <span>{{ stageLabel(row.metadata.stage, row.operation) }}</span>
            <span>{{ row.failureClass }} {{ row.providerErrorCode && row.providerErrorCode !== row.failureClass ? row.providerErrorCode : '' }}</span>
            <span v-if="row.clientStatusCode">{{ t('usage.lookup.client') }} {{ row.clientStatusCode }}</span>
            <span v-if="row.upstreamStatusCode">{{ t('usage.lookup.upstream') }} {{ row.upstreamStatusCode }}</span>
            <span v-if="row.latencyMs != null">{{ row.latencyMs }} ms</span>
          </div>
          <div class="flex flex-wrap gap-x-3">
            <span>{{ row.route }} {{ row.model }}</span>
            <span v-if="row.clientIp">IP {{ row.clientIp }}</span>
            <span v-if="row.clientApiKeyName || row.clientApiKeyId || row.metadata.keyFingerprint">{{ t('usage.lookup.key') }} {{ row.clientApiKeyName }} {{ row.clientApiKeyId }} {{ row.metadata.keyFingerprint }}</span>
            <span v-if="row.accountId">{{ t('usage.lookup.account') }} {{ isFull ? row.accountName || row.accountId : maskAccountText(row.accountName || row.accountId) }}</span>
            <span v-if="row.attemptIndex != null && row.attemptIndex > 1">× {{ row.attemptIndex }}</span>
            <span v-if="row.metadata.recoveryAttemptCount">{{ t('usage.lookup.retries') }} {{ row.metadata.recoveryAttemptCount }}</span>
            <span v-if="row.metadata.recoveredAt">{{ t('usage.lookup.recovered') }}</span>
          </div>
          <div class="font-mono text-xs">
            ID {{ row.requestId || row.id }} <span v-if="row.upstreamRequestId"> · {{ t('usage.lookup.upstream') }} {{ row.upstreamRequestId }}</span>
          </div>
          <div v-if="isFull && row.userAgent" class="text-xs">
            {{ row.userAgent }}
          </div>
        </article>
      </template>
    </div>
    <ZPagination :current-page="currentPage" :page-size="pageSize" :total="total" :disabled="loading" @update:current-page="execute($event)" @size-change="resize" />
  </div>
</template>
