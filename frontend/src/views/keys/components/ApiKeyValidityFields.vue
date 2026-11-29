<script setup lang="ts">
import type { DatePickerValue } from '@codex-proxy/ui'
import type { ApiKeyValidity } from '@/api'
import { ZButton, ZDatePicker, ZFormItem } from '@codex-proxy/ui'
import { computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'

defineProps<{ disabled: boolean }>()
const validity = defineModel<ApiKeyValidity>({ required: true })
const { t } = useI18n({ useScope: 'global' })

const endId = useId()
const startDate = computed(() => validity.value.startsAt
  ? new Date(validity.value.startsAt)
  : null)
const endDate = computed(() => validity.value.expiresAt
  ? new Date(validity.value.expiresAt)
  : null)

function setDate(field: keyof ApiKeyValidity, value: DatePickerValue) {
  validity.value = {
    ...validity.value,
    [field]: value instanceof Date
      ? value.toISOString()
      : null,
  }
}

function setPeriod(days: number) {
  const start = new Date()
  start.setHours(0, 0, 0, 0)
  const end = new Date(start)
  end.setDate(start.getDate() + days)
  validity.value = {
    startsAt: start.toISOString(),
    expiresAt: end.toISOString(),
  }
}
</script>

<template>
  <ZFormItem prop="validity" :label="t('keys.validity.label')">
    <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
      <ZDatePicker
        type="datetime" :editable="false" :disabled="disabled"
        :model-value="startDate"
        :placeholder="t('keys.validity.startDate')" :aria-label="t('keys.validity.startsAt')"
        @update:model-value="setDate('startsAt', $event)"
      />
      <ZDatePicker
        :id="endId" type="datetime" :editable="false" :disabled="disabled"
        :model-value="endDate"
        :placeholder="t('keys.validity.endDate')" :aria-label="t('keys.validity.expiresAt')"
        @update:model-value="setDate('expiresAt', $event)"
      />
    </div>
    <div class="mt-1 flex flex-wrap gap-2">
      <ZButton variant="link" size="small" :disabled="disabled" @click="setPeriod(7)">
        {{ t('keys.validity.week') }}
      </ZButton>
      <ZButton variant="link" size="small" :disabled="disabled" @click="setPeriod(30)">
        {{ t('keys.validity.month') }}
      </ZButton>
    </div>
  </ZFormItem>
</template>
