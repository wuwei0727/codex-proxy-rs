<script setup lang="ts" generic="T extends UsageListRecord | KeyUsageRecord">
import type { PaginationState, TableColumn } from '@codex-proxy/ui'
import type { KeyUsageRecord, UsageListRecord } from '@/api'
import { ZIconButton, ZPagination } from '@codex-proxy/ui'
import { Eye } from '@lucide/vue'
import { useI18n } from 'vue-i18n'
import IconHintPopover from '@/components/IconHintPopover.vue'
import { isErrorUsageRecord } from '@/components/usage-records-table/errors'
import UsageRecordsTable from '@/components/usage-records-table/index.vue'

defineProps<{
  tableId: string
  columns: TableColumn<T>[]
  rows: T[]
  loading: boolean
  pagination: PaginationState
}>()
defineEmits<{ detail: [row: T], pageChange: [page: number], pageSizeChange: [size: number] }>()
const { t } = useI18n({ useScope: 'global' })
</script>

<template>
  <UsageRecordsTable
    :key="tableId"
    class="min-h-0 flex-1"
    :table-id="tableId"
    :columns="columns"
    :rows="rows"
    :loading="loading"
    :empty-text="t('usage.page.noRequestsMatchTheseFilters')"
  >
    <template #actions="{ row }">
      <div class="flex items-center justify-center">
        <IconHintPopover :label="isErrorUsageRecord(row) ? t('usage.page.viewErrorDetails') : t('usage.page.viewUsageRecordDetails')">
          <template #reference="{ label }">
            <ZIconButton
              text
              size="small"
              :aria-label="label"
              @click="$emit('detail', row)"
            >
              <Eye class="size-3.5" />
            </ZIconButton>
          </template>
        </IconHintPopover>
      </div>
    </template>
  </UsageRecordsTable>
  <ZPagination
    v-bind="pagination"
    :disabled="loading"
    @update:current-page="$emit('pageChange', $event)"
    @size-change="$emit('pageSizeChange', $event)"
  />
</template>
