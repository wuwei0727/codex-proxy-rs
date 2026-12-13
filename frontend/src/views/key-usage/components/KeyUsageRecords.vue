<script setup lang="ts">
import type { PaginationState as Pagination } from '@codex-proxy/ui'

import type { KeyUsageRecord, KeyUsageRecordKind } from '@/api'
import { defineTableColumns, useTableColumns, ZCard, ZDialog, ZIconButton, ZPagination, ZTable, ZTableColumnSettings } from '@codex-proxy/ui'
import { Eye } from '@lucide/vue'
import { computed, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { usageDataColumns } from '@/components/usage-records-table/columns'
import UsageBillingCell from '@/components/usage-records-table/UsageBillingCell.vue'
import UsageClientIpCell from '@/components/usage-records-table/UsageClientIpCell.vue'
import UsageLatencyCell from '@/components/usage-records-table/UsageLatencyCell.vue'
import UsageModelCell from '@/components/usage-records-table/UsageModelCell.vue'
import UsagePerformanceCell from '@/components/usage-records-table/UsagePerformanceCell.vue'
import UsagePerformanceHeader from '@/components/usage-records-table/UsagePerformanceHeader.vue'
import UsageReasoningEffortCell from '@/components/usage-records-table/UsageReasoningEffortCell.vue'
import UsageRouteCell from '@/components/usage-records-table/UsageRouteCell.vue'
import UsageTimeCell from '@/components/usage-records-table/UsageTimeCell.vue'
import UsageTokenCell from '@/components/usage-records-table/UsageTokenCell.vue'
import UsageTransportBadge from '@/components/usage-records-table/UsageTransportBadge.vue'
import UsageRecordStatusFilter from '@/components/UsageRecordStatusFilter.vue'

defineProps<{ rows: KeyUsageRecord[], pagination: Pagination, loading: boolean }>()

defineEmits<{ pageChange: [page: number], pageSizeChange: [size: number] }>()

const { t } = useI18n({ useScope: 'global' })

const kind = defineModel<KeyUsageRecordKind>('kind', { required: true })
const selectedRecord = shallowRef<KeyUsageRecord>()
const showDetail = shallowRef(false)
function viewDetail(row: KeyUsageRecord) {
  selectedRecord.value = row
  showDetail.value = true
}
const columns = computed(() => defineTableColumns<KeyUsageRecord>([
  ...usageDataColumns.value,
  {
    key: 'actions',
    label: t('common.fields.actions'),
    kind: 'actions',
    width: 44,
    minWidth: 38,
    fixedWidth: true,
    hideable: false,
  },
]))
const { visibleColumns, columnOptions, setColumnVisible, setColumnOrder, resetColumns } = useTableColumns(columns, 'key-usage-records')
</script>

<template>
  <ZCard>
    <template #header>
      <div class="flex flex-wrap items-center justify-between gap-2.5">
        <slot name="filters" />
        <div class="flex items-center gap-2">
          <UsageRecordStatusFilter v-model="kind" />
          <ZTableColumnSettings :options="columnOptions" @change="setColumnVisible" @reorder="setColumnOrder" @reset="resetColumns" />
        </div>
      </div>
    </template>
    <div class="flex h-120 min-h-0 overflow-hidden">
      <ZTable table-id="key-usage-records" class="min-w-0 flex-1" :columns="visibleColumns" :data="rows" :loading="loading" :empty-text="t('usage.records.noRecordsMatchTheseFilters')">
        <template #actions="{ row }">
          <ZIconButton size="small" :aria-label="t('usage.page.viewUsageRecordDetails')" @click="viewDetail(row)">
            <Eye class="size-3.5" />
          </ZIconButton>
        </template>
        <template #model="{ row }">
          <UsageModelCell :record="row" />
        </template>
        <template #reasoningEffort="{ row }">
          <UsageReasoningEffortCell :record="row" />
        </template>
        <template #route="{ row }">
          <UsageRouteCell :record="row" />
        </template>
        <template #transport="{ row }">
          <UsageTransportBadge
            :client-transport="row.clientTransport"
            :upstream-transport="row.upstreamTransport"
          />
        </template>
        <template #tokenDetails="{ row }">
          <UsageTokenCell v-if="row.tokenDetails" :record="{ tokenDetails: row.tokenDetails }" />
          <span v-else class="text-z-text-tertiary">—</span>
        </template>
        <template #billing="{ row }">
          <UsageBillingCell :record="row" />
        </template>
        <template #latency="{ row }">
          <UsageLatencyCell :record="row" />
        </template>
        <template #header-performance>
          <UsagePerformanceHeader />
        </template>
        <template #performance="{ row }">
          <UsagePerformanceCell :record="row" />
        </template>
        <template #createdAtDisplay="{ row }">
          <UsageTimeCell :value="row.createdAtDisplay" :datetime="row.createdAt" />
        </template>
        <template #clientIp="{ row }">
          <UsageClientIpCell :record="row" />
        </template>
        <template #userAgent="{ row }">
          <span class="block max-w-full wrap-break-word whitespace-normal font-mono text-z-sm leading-[1.4] font-emphasis text-z-text-secondary">{{ row.userAgent || '—' }}</span>
        </template>
      </ZTable>
    </div>
    <ZPagination v-bind="pagination" :disabled="loading" @update:current-page="$emit('pageChange', $event)" @size-change="$emit('pageSizeChange', $event)" />
  </ZCard>
  <ZDialog v-model="showDetail" :title="t('usage.page.viewUsageRecordDetails')" @closed="selectedRecord = undefined">
    <dl v-if="selectedRecord" class="grid grid-cols-[auto_minmax(0,1fr)] items-start gap-x-5 gap-y-4 text-z-sm">
      <dt>{{ t('usage.fields.model') }}</dt><dd class="m-0">
        <UsageModelCell :record="selectedRecord" />
      </dd>
      <dt>{{ t('usage.fields.endpoint') }}</dt><dd class="m-0">
        <UsageRouteCell :record="selectedRecord" />
      </dd>
      <dt>{{ t('usage.fields.time') }}</dt><dd class="m-0">
        {{ selectedRecord.createdAtDisplay }}
      </dd>
      <dt>{{ t('usage.fields.latency') }}</dt><dd class="m-0">
        <UsageLatencyCell :record="selectedRecord" />
      </dd>
      <dt>{{ t('usage.tokens.totalTokens') }}</dt><dd class="m-0">
        <UsageTokenCell v-if="selectedRecord.tokenDetails" :record="{ tokenDetails: selectedRecord.tokenDetails }" /><span v-else>—</span>
      </dd>
      <dt>{{ t('usage.summary.totalCost') }}</dt><dd class="m-0">
        <UsageBillingCell :record="selectedRecord" />
      </dd>
      <dt>{{ t('usage.request.clientIp') }}</dt><dd class="m-0">
        <UsageClientIpCell :record="selectedRecord" />
      </dd>
    </dl>
  </ZDialog>
</template>
