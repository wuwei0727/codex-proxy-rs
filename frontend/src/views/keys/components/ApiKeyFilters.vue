<script setup lang="ts">
import { ZButton, ZInput, ZMenuItem } from '@codex-proxy/ui'

import { Pencil, Plus, Power, PowerOff, Search, Trash2 } from '@lucide/vue'

import { useI18n } from 'vue-i18n'
import BatchActionMenu from '@/components/BatchActionMenu.vue'

defineProps<{
  batchDeleting: boolean
  batchToggling?: boolean
  selectedCount: number
}>()

const emit = defineEmits<{
  create: []
  deleteSelected: []
  disableSelected: []
  editSelected: []
  enableSelected: []
}>()

const { t } = useI18n({ useScope: 'global' })

const search = defineModel<string>('search', { required: true })
</script>

<template>
  <div
    class="flex w-full flex-wrap items-center gap-3"
    role="group"
    :aria-label="t('keys.filters.apiKeyFilteringAndOperations')"
  >
    <div class="min-w-0 flex-1 md:w-96 md:flex-none">
      <ZInput v-model="search" :placeholder="t('keys.filters.searchPlaceholder')" :aria-label="t('keys.filters.searchLabel')" class="w-full">
        <template #prefix>
          <Search class="size-4.5 text-z-text-tertiary" />
        </template>
      </ZInput>
    </div>

    <div class="flex max-w-full shrink-0 flex-wrap items-center justify-end gap-2 md:ml-auto">
      <BatchActionMenu :count="selectedCount">
        <ZMenuItem :disabled="batchDeleting || batchToggling" @click="emit('enableSelected')">
          <template #icon>
            <Power class="size-4 text-z-success" />
          </template>
          {{ t('common.actions.enable') }} ({{ selectedCount }})
        </ZMenuItem>
        <ZMenuItem :disabled="batchDeleting || batchToggling" @click="emit('disableSelected')">
          <template #icon>
            <PowerOff class="size-4 text-z-warning" />
          </template>
          {{ t('common.actions.disable') }} ({{ selectedCount }})
        </ZMenuItem>
        <ZMenuItem :disabled="batchDeleting || batchToggling" @click="emit('editSelected')">
          <template #icon>
            <Pencil class="size-3.5 text-z-text-quaternary" />
          </template>
          {{ t('common.batch.edit') }}
        </ZMenuItem>
        <ZMenuItem type="danger" :disabled="batchDeleting || batchToggling" @click="emit('deleteSelected')">
          <template #icon>
            <Trash2 class="size-3.5" />
          </template>
          {{ t('common.batch.delete') }}
        </ZMenuItem>
      </BatchActionMenu>
      <ZButton type="primary" @click="emit('create')">
        <template #icon>
          <Plus class="size-4" />
        </template>
        {{ t('common.actions.create') }}
      </ZButton>
    </div>
  </div>
</template>
