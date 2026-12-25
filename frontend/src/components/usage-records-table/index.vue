<script setup lang="ts" generic="T extends UsageListRecord | KeyUsageRecord">
import type { TableColumn } from '@codex-proxy/ui'

import type { KeyUsageRecord, UsageListRecord } from '@/api'
import { ZTable } from '@codex-proxy/ui'

import { Copy } from '@lucide/vue'
import { useElementSize } from '@vueuse/core'
import { computed, useTemplateRef } from 'vue'
import { useI18n } from 'vue-i18n'
import AccountPlanBadge from '@/components/account-plan-badge/index.vue'
import ProviderIconGroup from '@/components/ProviderIconGroup.vue'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'
import { useCopyText } from '@/composables/useCopyText'
import { maskAccountText } from '@/utils/mask'
import { usageUserAgent } from './presenter'
import UsageAccountCell from './UsageAccountCell.vue'
import UsageBillingCell from './UsageBillingCell.vue'
import UsageClientIpCell from './UsageClientIpCell.vue'
import UsageErrorCell from './UsageErrorCell.vue'
import UsageLatencyCell from './UsageLatencyCell.vue'
import UsageModelCell from './UsageModelCell.vue'
import UsagePerformanceCell from './UsagePerformanceCell.vue'
import UsagePerformanceHeader from './UsagePerformanceHeader.vue'
import UsageReasoningEffortCell from './UsageReasoningEffortCell.vue'
import UsageRouteCell from './UsageRouteCell.vue'
import UsageTimeCell from './UsageTimeCell.vue'
import UsageTokenCell from './UsageTokenCell.vue'
import UsageTransportBadge from './UsageTransportBadge.vue'

// 使用记录表只负责该领域的单元格呈现；筛选与分页由页面组合。
const props = withDefaults(
  defineProps<{
    columns: TableColumn<T>[]
    rows: T[]
    tableId?: string
    loading?: boolean
    emptyText?: string
  }>(),
  {
    loading: false,
    tableId: 'usage-records',
  },
)

const { width: viewportWidth } = useElementSize(useTemplateRef('table'))
const fillKeys = new Set([
  'accountEmail',
  'tokenDetails',
  'latency',
  'clientIp',
])

// 只在容器或可见列变化时计算默认宽度。表头和标尺随后按 key 覆盖各自的列，
// 不把拖动差值分摊给其他数据列。缩窄时余量留在操作列前，放宽时横向滚动。
const tableColumns = computed(() => {
  const columns = props.columns.map(column => ({ ...column, width: column.width ?? column.minWidth ?? 0 }))
  const flexible = columns.filter(column => fillKeys.has(column.key))
  const total = columns.reduce((sum, column) => sum + column.width, 0)
  let extra = Math.max(0, Math.floor(viewportWidth.value) - total - 1)
  for (const [index, column] of flexible.entries()) {
    const share = Math.floor(extra / (flexible.length - index))
    column.width += share
    extra -= share
  }

  // 只有留白占位列参与组件库的弹性布局，不参与列设置或宽度存储。
  const space: TableColumn<T> = {
    key: 'remainingSpace',
    minWidth: 1,
    paddingClass: 'p-0',
    resizable: false,
    emptyText: '',
  }
  const actions = columns.findIndex(column => column.kind === 'actions')
  return actions < 0
    ? [...columns, space]
    : [
        ...columns.slice(0, actions),
        space,
        ...columns.slice(actions),
      ]
})

const { t } = useI18n({ useScope: 'global' })
const copyText = useCopyText()
const { accountDisplayMode, isFull } = useAccountDisplayMode()

// 联动脱敏：完整模式展开所有有 UA 的记录；脱敏模式全部收起隐藏，不占任何多余空间
const expandedRowKeys = computed(() => {
  if (!isFull.value)
    return []
  return props.rows.filter(r => Boolean(r.userAgent?.trim())).map(r => r.id)
})

function handleCopyUserAgent(ua?: string | null) {
  if (!ua)
    return
  copyText(ua)
}

function accountNoteDisplay(note: string) {
  return accountDisplayMode.value === 'masked'
    ? maskAccountText(note)
    : note
}
</script>

<template>
  <ZTable
    :key="tableId"
    ref="table"
    class="usage-table"
    resizable
    :columns="tableColumns"
    :data="rows"
    :loading="loading"
    :expanded-row-keys="expandedRowKeys"
    :empty-text="emptyText ?? t('usage.noUsageRecords')"
  >
    <template #clientApiKeyName="{ displayValue }">
      <span
        class="block max-w-full truncate font-mono text-z-sm leading-none font-bold text-z-text"
        :title="String(displayValue)"
      >
        {{ displayValue }}
      </span>
    </template>

    <template #provider="{ row }">
      <template v-if="'provider' in row">
        <ProviderIconGroup
          icon-hints
          :platform-icon="row.platformIcon" :provider="String(row.provider || '')"
          :authentication-kind="row.authenticationKind"
          hide-authentication-kind
          size="sm"
        />
      </template>
    </template>

    <template #accountEmail="{ row }">
      <template v-if="'provider' in row">
        <UsageAccountCell :record="row" />
        <div
          v-if="row.clientApiKeyName?.trim()"
          class="mt-1 flex max-w-full items-center gap-1.5 text-z-xs text-z-text-secondary"
          :title="`API Key: ${row.clientApiKeyName}`"
        >
          <span class="shrink-0 text-[11px] leading-none select-none">🔑</span>
          <span class="truncate font-medium">{{ row.clientApiKeyName }}</span>
        </div>
        <div
          v-if="row.accountNotes?.trim()"
          class="mt-0.5 flex max-w-full items-center gap-1.5 text-z-xs text-z-text-secondary"
          :title="accountNoteDisplay(row.accountNotes)"
        >
          <span class="shrink-0 text-[11px] leading-none select-none">📝</span>
          <span class="truncate">{{ accountNoteDisplay(row.accountNotes) }}</span>
        </div>
      </template>
    </template>

    <template #accountPlanType="{ row }">
      <template v-if="'provider' in row">
        <div
          v-if="row.accountUpstreamPeer || row.authenticationKind === 'api_key' || row.authenticationKind === 'siwc' || row.accountPlanTypeDisplay"
          class="-mx-2.5 flex min-w-0 justify-center"
        >
          <AccountPlanBadge
            upstream-hint
            wrap
            :authentication-kind="row.authenticationKind ?? undefined"
            :upstream-peer="row.accountUpstreamPeer"
            :plan-type="row.accountPlanType"
            :plan-type-display="row.accountPlanTypeDisplay || ''"
            size="sm"
          />
        </div>
      </template>
    </template>

    <template #createdAtDisplay="{ row }">
      <UsageTimeCell :value="row.createdAtDisplay" :datetime="row.createdAt" />
    </template>

    <template #clientIp="{ row }">
      <UsageClientIpCell :record="row" />
    </template>

    <template #expanded="{ row }">
      <div
        v-if="row.userAgent?.trim()"
        class="flex h-6.5 items-center justify-between gap-3 px-3 font-mono text-[11px] text-z-text-secondary select-text"
      >
        <div class="flex min-w-0 flex-1 items-center gap-2 overflow-hidden">
          <span class="inline-flex shrink-0 items-center rounded bg-z-fill-secondary px-1.5 py-0.5 text-[10px] font-bold text-z-text-tertiary select-none">
            UA
          </span>
          <span
            class="truncate font-mono text-[11px] text-z-text-secondary select-all"
            :title="usageUserAgent(row)"
          >
            {{ usageUserAgent(row) }}
          </span>
        </div>
        <button
          type="button"
          class="inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium text-z-text-tertiary hover:bg-z-fill-hover hover:text-z-text transition-colors select-none cursor-pointer"
          :title="t('common.actions.copy')"
          @click.stop="handleCopyUserAgent(row.userAgent)"
        >
          <Copy class="size-3" />
          <span>{{ t('common.actions.copy') }}</span>
        </button>
      </div>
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

    <template #errorMessage="{ row }">
      <template v-if="'provider' in row">
        <UsageErrorCell :record="row" />
      </template>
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

    <template v-if="$slots.actions" #actions="scope">
      <slot name="actions" v-bind="scope" />
    </template>
  </ZTable>
</template>

<style scoped>
/* 表头右侧始终显示可拖动的分隔线。进入标尺编辑时由底部手柄接管。 */
.usage-table :deep(th > .z-table__resize-handle) {
  --table-resize-hint: 0.38;
}

.usage-table :deep(th > .z-table__resize-handle:hover) {
  --table-resize-hint: 1;
}

/* 留白没有可调宽度，标尺不显示它的数值。 */
.usage-table :deep(.z-table__ruler-cell:not(.is-adjustable, .sticky) > .z-table__ruler-value) {
  visibility: hidden;
}

.usage-table :deep(th > div),
.usage-table :deep(.z-table__cell-content.truncate),
.usage-table :deep(.z-table__cell-content .truncate) {
  white-space: normal;
  overflow-wrap: anywhere;
  text-overflow: clip;
}
</style>
