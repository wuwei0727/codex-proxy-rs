<script setup lang="ts">
import type { SelectOption } from '@codex-proxy/ui'
import { ZSelect } from '@codex-proxy/ui'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import UsageModelFilter from '@/components/UsageModelFilter.vue'
import { formatProviderLabel, PROVIDER_IDS } from '@/providers/catalog'

defineProps<{
  accountOptions: SelectOption[]
  keyOptions: SelectOption[]
  modelOptions: SelectOption[]
}>()

const { t } = useI18n({ useScope: 'global' })
const provider = defineModel<string | undefined>('provider', { default: undefined })
const account = defineModel<string | undefined>('account', { default: undefined })
const apiKey = defineModel<string | undefined>('apiKey', { default: undefined })
const model = defineModel<string | undefined>('model', { default: undefined })

const providerOptions = computed<SelectOption[]>(() =>
  PROVIDER_IDS.map(id => ({
    label: formatProviderLabel(id),
    value: id,
  })),
)
</script>

<template>
  <!-- 平台筛选 (默认全部平台) -->
  <div class="min-w-0 flex-[1_1_5.5rem] max-w-32">
    <ZSelect
      v-model="provider"
      :options="providerOptions"
      clearable
      :placeholder="t('usage.fields.platformType')"
      :aria-label="t('common.providers.filter')"
      class="w-full"
    />
  </div>

  <!-- 账号选择 (可搜索) -->
  <div class="min-w-0 flex-[1_1_6.5rem] max-w-44">
    <ZSelect
      v-model="account"
      :options="accountOptions"
      filterable
      clearable
      :placeholder="t('usage.filters.account')"
      :aria-label="t('usage.filters.account')"
      class="w-full"
    />
  </div>

  <!-- 密钥选择 (可搜索) -->
  <div class="min-w-0 flex-[1_1_5.5rem] max-w-36">
    <ZSelect
      v-model="apiKey"
      :options="keyOptions"
      filterable
      clearable
      :placeholder="t('usage.lookup.key')"
      :aria-label="t('usage.filters.keyName')"
      class="w-full"
    />
  </div>

  <UsageModelFilter v-model="model" :options="modelOptions" />
</template>
