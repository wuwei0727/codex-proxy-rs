<script setup lang="ts">
import type { PaginationState as Pagination } from '@codex-proxy/ui'

import type { KeyUsageRecord } from '@/api'
import { defineTableColumns, useTableColumns, ZButton, ZCard, ZDialog } from '@codex-proxy/ui'
import { computed, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { usageDetailColumns } from '@/components/usage-records-table/columns'
import UsageRecordOverview from '@/components/UsageRecordOverview.vue'
import UsageRecordsPage from '@/components/UsageRecordsPage.vue'

defineProps<{ rows: KeyUsageRecord[], pagination: Pagination, loading: boolean }>()

defineEmits<{ pageChange: [page: number], pageSizeChange: [size: number] }>()

const { t } = useI18n({ useScope: 'global' })

const selectedRecord = shallowRef<KeyUsageRecord>()
const showDetail = shallowRef(false)
function viewDetail(row: KeyUsageRecord) {
  selectedRecord.value = row
  showDetail.value = true
}
const columns = computed(() => defineTableColumns<KeyUsageRecord>(usageDetailColumns.value))
const { visibleColumns, columnOptions, setColumnVisible, setColumnOrder, resetColumns } = useTableColumns(columns, 'key-usage-records')
</script>

<template>
  <ZCard class="mt-4 flex flex-col">
    <template #body>
      <div class="grid min-h-130 min-w-0 flex-1 grid-rows-[auto_minmax(0,1fr)] gap-3">
        <slot name="filters" v-bind="{ columnOptions, setColumnVisible, setColumnOrder, resetColumns }" />
        <div class="flex min-h-0 min-w-0 flex-col">
          <UsageRecordsPage
            table-id="key-usage-records"
            :columns="visibleColumns"
            :rows="rows"
            :loading="loading"
            :pagination="pagination"
            @detail="viewDetail"
            @page-change="$emit('pageChange', $event)"
            @page-size-change="$emit('pageSizeChange', $event)"
          />
        </div>
      </div>
    </template>
  </ZCard>
  <ZDialog v-model="showDetail" destroy-on-close :title="t('usage.request.usageRecordDetails')" type="info" width="64rem" @closed="selectedRecord = undefined">
    <div v-if="selectedRecord" class="grid min-w-0 gap-3">
      <UsageRecordOverview :record="selectedRecord" />
    </div>
    <template #footer>
      <ZButton type="primary" @click="showDetail = false">
        {{ t('common.actions.close') }}
      </ZButton>
    </template>
  </ZDialog>
</template>
