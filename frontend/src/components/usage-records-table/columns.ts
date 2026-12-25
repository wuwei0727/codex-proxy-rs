import type { TableColumn } from '@codex-proxy/ui'
import type { UsageListRecord } from '@/api'
import { defineTableColumns } from '@codex-proxy/ui'
import { computed } from 'vue'
import { t } from '@/i18n'
import { formatProviderLabel } from '@/providers/catalog'

export const usageDetailColumns = computed(() => ([
  {
    key: 'model',
    label: t('usage.fields.model'),
    kind: 'custom',
    width: 125,
    minWidth: 125,
    paddingClass: 'px-1',
  },
  {
    key: 'reasoningEffort',
    label: t('usage.fields.reasoningEffort'),
    kind: 'status',
    align: 'left',
    width: 75,
    minWidth: 75,
    paddingClass: 'px-1',
  },
  {
    key: 'route',
    label: t('usage.fields.endpoint'),
    kind: 'mono',
    width: 120,
    minWidth: 120,
    paddingClass: 'px-1',
  },
  {
    key: 'transport',
    label: t('usage.fields.transport'),
    kind: 'status',
    width: 104,
    minWidth: 104,
    paddingClass: 'px-1',
  },
  {
    key: 'tokenDetails',
    label: 'TOKEN',
    kind: 'numeric',
    width: 150,
    minWidth: 144,
  },
  {
    key: 'billing',
    label: t('usage.fields.cost'),
    kind: 'numeric',
    width: 112,
    minWidth: 108,
    paddingClass: 'px-1',
  },
  {
    key: 'latency',
    label: t('usage.fields.latency'),
    kind: 'numeric',
    width: 146,
    minWidth: 140,
    paddingClass: 'px-1',
  },
  {
    key: 'performance',
    label: t('usage.outputThroughput'),
    kind: 'numeric',
    width: 104,
    minWidth: 104,
    paddingClass: 'px-1',
  },
  {
    key: 'createdAtDisplay',
    label: t('usage.fields.time'),
    kind: 'datetime',
    align: 'center',
    width: 85,
    minWidth: 85,
    paddingClass: 'px-1',
  },
  {
    key: 'clientIp',
    label: 'IP',
    kind: 'custom',
    align: 'center',
    width: 144,
    minWidth: 138,
  },
  {
    key: 'actions',
    label: t('common.fields.actions'),
    kind: 'actions',
    hideable: false,
    width: 52,
    minWidth: 52,
    resizable: false,
    paddingClass: 'px-1',
  },
] satisfies TableColumn[]))

export const usageRecordColumns = computed(() => (defineTableColumns<UsageListRecord>([
  {
    key: 'accountEmail',
    hideable: false,
    label: `${t('accounts.account')} / 密钥`,
    kind: 'identity',
    width: 240,
    minWidth: 210,
  },
  {
    key: 'accountPlanType',
    label: t('usage.fields.subscription'),
    kind: 'status',
    width: 84,
    minWidth: 78,
    paddingClass: 'px-1',
  },
  {
    key: 'provider',
    label: t('usage.fields.platformType'),
    kind: 'status',
    width: 48,
    minWidth: 48,
    paddingClass: 'px-1',
    formatter: (value: unknown) => formatProviderLabel(typeof value === 'string'
      ? value
      : null),
  },
  ...usageDetailColumns.value,
])))
