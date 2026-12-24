<script setup lang="ts">
import type { SelectOption } from '@codex-proxy/ui'
import { ZSelect } from '@codex-proxy/ui'
import { computed, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{ options: SelectOption[], allowCustom?: boolean }>()
const model = defineModel<string>()
const { t } = useI18n({ useScope: 'global' })
const search = shallowRef('')
const choices = computed(() => {
  const value = search.value.trim()
  if (!props.allowCustom || !value || value.length > 128 || props.options.some(option => option.value === value))
    return props.options
  return [
    ...props.options,
    { value, label: value },
  ]
})
</script>

<template>
  <div class="min-w-0 flex-[1_1_7rem] max-w-40">
    <ZSelect
      v-model="model"
      :options="choices"
      filterable
      clearable
      :placeholder="t('usage.fields.model')"
      :aria-label="t('usage.fields.model')"
      class="w-full"
      @query-change="search = $event"
    />
  </div>
</template>
