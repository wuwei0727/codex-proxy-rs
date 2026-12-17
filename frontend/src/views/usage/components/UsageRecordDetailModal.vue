<script setup lang="ts">
import type { UsageAttempt, UsageRecordDetail } from '@/api'
import { defineTableColumns, ZButton, ZDialog, ZTable } from '@codex-proxy/ui'

import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { usageDisplayOutcome } from '@/components/usage-records-table/errors'
import UsageAccountCell from '@/components/usage-records-table/UsageAccountCell.vue'
import UsageRecordOverview from '@/components/UsageRecordOverview.vue'
import { formatDuration } from '@/utils/format'
import { attemptOutcomeClass, attemptOutcomeText, visibleRequestText, visibleResponseText } from '../utils/detail'
import DiagnosticsDownloadButton from './DiagnosticsDownloadButton.vue'
import UsageDetailCodePanel from './UsageDetailCodePanel.vue'
import UsageDetailState from './UsageDetailState.vue'
import UsageStatusCodeBadge from './UsageStatusCodeBadge.vue'

const props = defineProps<{
  record: UsageRecordDetail | null
  loading?: boolean
  error?: string
}>()

const emit = defineEmits<{ retry: [], close: [] }>()

const { t } = useI18n({ useScope: 'global' })

const open = defineModel<boolean>({ default: false })

const requestText = computed(() => props.record
  ? visibleRequestText(props.record)
  : '')
const responseText = computed(() => props.record
  ? visibleResponseText(props.record)
  : '')
const panelClass = 'min-w-0 rounded-z-card bg-z-fill-quaternary px-4 py-3.5'
const panelTitleClass = 'm-0 text-z-sm leading-none font-heavy text-z-text-secondary'

interface AttemptRow {
  id: string
  attemptIndex: number
  outcome: string
  provider: string
  model: string | null
  transport: string
  statusCode: number | null
  account: UsageAttempt
  latencyMs: number | null
}

const attemptColumns = computed(() => (defineTableColumns<AttemptRow>([
  {
    key: 'attemptIndex',
    label: t('usage.request.serialNumber'),
    kind: 'index',
  },
  {
    key: 'outcome',
    label: t('usage.request.result'),
    kind: 'status',
    size: 'sm',
  },
  {
    key: 'provider',
    label: t('usage.error.platform'),
    kind: 'meta',
    size: 'sm',
  },
  {
    key: 'model',
    label: t('usage.fields.model'),
    kind: 'mono',
    size: 'lg',
  },
  {
    key: 'transport',
    label: t('usage.diagnostics.transport'),
    kind: 'status',
    size: 'md',
  },
  {
    key: 'statusCode',
    label: t('common.fields.status'),
    kind: 'status',
    size: 'sm',
  },
  {
    key: 'account',
    label: t('accounts.account'),
    kind: 'mono',
    size: '2xl',
  },
  {
    key: 'latencyMs',
    label: t('usage.error.duration'),
    kind: 'numeric',
    size: 'sm',
  },
])))

const attemptRows = computed<AttemptRow[]>(() =>
  (props.record?.attempts ?? []).map(attempt => ({
    id: attempt.id,
    attemptIndex: attempt.attemptIndex,
    outcome: usageDisplayOutcome(attempt.outcome, attempt.providerErrorCode, attempt.failureClass),
    provider: attempt.provider,
    model: attempt.model,
    transport: attempt.transport,
    statusCode: attempt.statusCode,
    account: attempt,
    latencyMs: attempt.latencyMs,
  })),
)
</script>

<template>
  <ZDialog
    v-model="open"
    destroy-on-close
    :title="t('usage.request.usageRecordDetails')"
    :description="t('usage.request.description')"
    type="info"
    width="64rem"
    @close="emit('close')"
  >
    <UsageDetailState v-if="loading || error" :loading="!!loading" :error="error" @retry="emit('retry')" />
    <div v-else-if="record" class="grid min-w-0 gap-3">
      <UsageRecordOverview :record="record" />

      <section v-if="attemptRows.length" :class="panelClass">
        <h3 :class="panelTitleClass">
          {{ t('usage.error.attempts') }}
        </h3>
        <ZTable
          class="attempt-table mt-2.5 h-auto! min-w-0 font-mono tabular-nums"
          :columns="attemptColumns"
          :data="attemptRows"
          size="small"
          row-key="id"
        >
          <template #outcome="{ row }">
            <span :class="attemptOutcomeClass(row.outcome)">
              {{ attemptOutcomeText(row.outcome) }}
            </span>
          </template>
          <template #statusCode="{ row }">
            <UsageStatusCodeBadge
              :status-code="typeof row.statusCode === 'number' ? row.statusCode : null"
            />
          </template>
          <template #account="{ row }">
            <UsageAccountCell :record="row.account" />
          </template>
          <template #latencyMs="{ row }">
            <span class="font-mono font-bold tabular-nums text-z-text">
              {{ formatDuration(row.latencyMs) }}
            </span>
          </template>
        </ZTable>
      </section>

      <section
        v-if="requestText || responseText"
        class="grid min-h-0 grid-cols-1 gap-3 lg:grid-cols-2"
      >
        <div v-if="requestText" class="min-h-0" :class="[panelClass]">
          <UsageDetailCodePanel :title="t('usage.request.requestContent')" max-height="180px" :content="requestText" />
        </div>

        <div v-if="responseText" class="min-h-0" :class="[panelClass]">
          <UsageDetailCodePanel :title="t('usage.error.responseContent')" max-height="180px" :content="responseText" />
        </div>
      </section>

      <section v-if="record.metadata" class="min-h-0" :class="[panelClass]">
        <UsageDetailCodePanel
          :title="t('usage.error.metadata')"
          max-height="min(32dvh, 340px)"
          :content="JSON.stringify(record.metadata, null, 2)"
        />
      </section>
    </div>

    <template #footer>
      <DiagnosticsDownloadButton :request-id="record?.requestId" :active="open && !loading" />
      <ZButton type="primary" @click="open = false">
        {{ t('common.actions.close') }}
      </ZButton>
    </template>
  </ZDialog>
</template>

<style scoped>
.attempt-table :deep(thead th) {
  background-color: transparent;
  box-shadow: none;
}

.attempt-table :deep(tbody tr) {
  background-color: transparent;
}

.attempt-table :deep(tbody td) {
  background-color: var(--z-color-fill-tertiary);
}
</style>
