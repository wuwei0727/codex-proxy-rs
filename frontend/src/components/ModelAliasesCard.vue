<script setup lang="ts">
import type { FormRule } from '@codex-proxy/ui'
import type { ModelOptionGroup } from './GroupedModelSelect.vue'
import type { PricingCatalog } from '@/api'
import { ZButton, ZCard, ZEmpty, ZFormItem, ZIconButton } from '@codex-proxy/ui'

import { Plus, Trash2, Workflow } from '@lucide/vue'

import { computed, onMounted, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { getAccountModels, getAccounts, getPricing } from '@/api'
import { formatProviderLabel } from '@/providers/catalog'
import GroupedModelSelect from './GroupedModelSelect.vue'

const props = withDefaults(defineProps<{
  mappings: Array<{ requestedModel: string, upstreamModel: string }>
  loading?: boolean
  compact?: boolean
}>(), {
  loading: false,
  compact: false,
})

const emit = defineEmits<{
  addMapping: []
  updateMapping: [index: number, key: 'requestedModel' | 'upstreamModel', value: string]
  removeMapping: [index: number]
}>()

const { t } = useI18n({ useScope: 'global' })

const claudeModels = shallowRef<string[]>([])
const providerModelsFromDev = shallowRef<Map<string, string[]>>(new Map())
const pricingCatalog = shallowRef<PricingCatalog | null>(null)
const accountModelsByProvider = shallowRef<Map<string, string[]>>(new Map())
const loadingCatalog = shallowRef(false)

interface ModelsDevModelMeta {
  release_date?: string
  status?: string
  tool_call?: boolean
  modalities?: {
    input?: string[]
    output?: string[]
  }
}

const NON_CLI_MODEL_PATTERN = /(?:^|-)(?:embedding|tts|whisper|transcribe|moderation|realtime|audio|image|imagine|lyria|sora|veo|dall-e|search|computer-use|deep-research|robotics|native-audio)(?:-|$)/i
const DATE_SNAPSHOT_PATTERN = /-\d{8}$/

function parseModelVersion(modelId: string): { major: number, minor: number } | null {
  const match = modelId.match(/(?:^|-)(\d+)(?:[.-](\d+))?(?:-|$)/)
  if (!match)
    return null
  return {
    major: Number(match[1]),
    minor: Number(match[2] ?? 0),
  }
}

function isCliChatModel(providerKey: string, modelId: string, meta?: ModelsDevModelMeta): boolean {
  if (meta?.status === 'deprecated' || meta?.tool_call === false)
    return false
  if (Array.isArray(meta?.modalities?.output) && !meta.modalities.output.includes('text'))
    return false
  if (NON_CLI_MODEL_PATTERN.test(modelId) || DATE_SNAPSHOT_PATTERN.test(modelId))
    return false

  switch (providerKey) {
    case 'anthropic':
      return modelId.startsWith('claude-')
    case 'openai':
      return /^(?:gpt-|codex-|o[34])/.test(modelId)
    case 'google':
      return modelId.startsWith('gemini-')
    case 'xai':
      return modelId.startsWith('grok-')
    default:
      return true
  }
}

function filterRecentMajorModels(
  providerKey: string,
  entries: Array<[string, ModelsDevModelMeta]>,
): string[] {
  const candidates = entries.filter(([id, meta]) => isCliChatModel(providerKey, id, meta))
  if (!candidates.length)
    return []

  const versions = candidates
    .map(([id]) => parseModelVersion(id))
    .filter((v): v is { major: number, minor: number } => v !== null)

  let maxMajor = 0
  let maxMinor = 0
  for (const v of versions) {
    if (v.major > maxMajor || (v.major === maxMajor && v.minor > maxMinor)) {
      maxMajor = v.major
      maxMinor = v.minor
    }
  }

  let latestReleaseMs = 0
  for (const [, meta] of candidates) {
    const ms = meta?.release_date
      ? Date.parse(meta.release_date)
      : Number.NaN
    if (!Number.isNaN(ms) && ms > latestReleaseMs)
      latestReleaseMs = ms
  }
  const releaseCutoffMs = latestReleaseMs > 0
    ? latestReleaseMs - 300 * 24 * 60 * 60 * 1000
    : 0

  return candidates
    .filter(([id, meta]) => {
      if (id.endsWith('-latest'))
        return true

      const ver = parseModelVersion(id)
      if (ver && maxMajor > 0) {
        if (ver.major < maxMajor - 1)
          return false
        if (ver.major === maxMajor && maxMinor >= 3 && ver.minor < maxMinor - 3)
          return false
        if (ver.major === maxMajor - 1 && maxMinor >= 3 && ver.minor < 5)
          return false
      }

      if (releaseCutoffMs > 0 && meta?.release_date) {
        const ms = Date.parse(meta.release_date)
        if (!Number.isNaN(ms) && ms < releaseCutoffMs)
          return false
      }
      return true
    })
    .map(([id]) => id)
    .sort((a, b) => b.localeCompare(a))
}

async function fetchModelsDevProviders(): Promise<{ claude: string[], providers: Map<string, string[]> }> {
  const response = await fetch('https://models.dev/api.json')
  if (!response.ok) {
    return {
      claude: [],
      providers: new Map(),
    }
  }

  const data = await response.json() as Record<string, { models?: Record<string, ModelsDevModelMeta> }>
  const providers = new Map<string, string[]>()
  for (const providerKey of ['anthropic', 'openai', 'google', 'xai']) {
    const models = data?.[providerKey]?.models
    if (!models || typeof models !== 'object')
      continue
    const filtered = filterRecentMajorModels(providerKey, Object.entries(models))
    if (filtered.length)
      providers.set(providerKey, filtered)
  }

  return {
    claude: providers.get('anthropic') ?? [],
    providers,
  }
}

async function fetchAccountModels(): Promise<Map<string, string[]>> {
  const res = await getAccounts({ page: 1, pageSize: 200 })
  const activeAccounts = (res.items ?? []).filter(acc => acc.enabled)
  const candidates = activeAccounts.length
    ? activeAccounts
    : (res.items ?? [])
  const sample = candidates.slice(0, 20)
  const byProvider = new Map<string, Set<string>>()
  const results = await Promise.allSettled(
    sample.map(async acc => ({
      provider: acc.provider,
      res: await getAccountModels({ accountId: acc.id }),
    })),
  )
  for (const item of results) {
    if (item.status !== 'fulfilled')
      continue
    const provider = item.value.provider || 'other'
    let set = byProvider.get(provider)
    if (!set) {
      set = new Set<string>()
      byProvider.set(provider, set)
    }
    for (const model of item.value.res.models ?? []) {
      const id = model.id?.trim()
      if (id)
        set.add(id)
    }
  }
  const sorted = new Map<string, string[]>()
  for (const [provider, models] of byProvider.entries()) {
    if (models.size)
      sorted.set(provider, [...models].sort())
  }
  return sorted
}

onMounted(async () => {
  loadingCatalog.value = true
  try {
    const [pricing, modelsDev, accounts] = await Promise.allSettled([
      getPricing(),
      fetchModelsDevProviders(),
      fetchAccountModels(),
    ])
    if (pricing.status === 'fulfilled')
      pricingCatalog.value = pricing.value
    if (modelsDev.status === 'fulfilled') {
      claudeModels.value = modelsDev.value.claude
      providerModelsFromDev.value = modelsDev.value.providers
    }
    if (accounts.status === 'fulfilled')
      accountModelsByProvider.value = accounts.value
  }
  finally {
    loadingCatalog.value = false
  }
})

const catalogModelsByProvider = computed(() => {
  const catalog = pricingCatalog.value
  const map = new Map<string, Set<string>>()
  if (!catalog)
    return map
  for (const source of [catalog.defaults, catalog.synced, catalog.overrides]) {
    for (const [provider, models] of Object.entries(source)) {
      let set = map.get(provider)
      if (!set) {
        set = new Set<string>()
        map.set(provider, set)
      }
      for (const model of Object.keys(models))
        set.add(model)
    }
  }
  return map
})

const upstreamGroups = computed<ModelOptionGroup[]>(() => {
  const groups: ModelOptionGroup[] = []
  const seen = new Set<string>()

  for (const [provider, models] of accountModelsByProvider.value.entries()) {
    const unique = models.filter(model => !seen.has(model))
    for (const model of unique)
      seen.add(model)
    if (unique.length) {
      groups.push({
        key: `account:${provider}`,
        label: `账号可用 · ${formatProviderLabel(provider)}`,
        models: unique,
      })
    }
  }

  for (const [provider, models] of catalogModelsByProvider.value.entries()) {
    const sorted = [...models].sort().filter(model => !seen.has(model))
    for (const model of sorted)
      seen.add(model)
    if (sorted.length) {
      groups.push({
        key: `pricing:${provider}`,
        label: `定价表 · ${formatProviderLabel(provider)}`,
        models: sorted,
      })
    }
  }

  const customModels: string[] = []
  for (const row of props.mappings) {
    const value = row.upstreamModel.trim()
    if (value && !seen.has(value)) {
      seen.add(value)
      customModels.push(value)
    }
  }
  if (customModels.length) {
    groups.push({
      key: 'custom',
      label: '已保存',
      models: customModels,
    })
  }

  return groups
})

const requestedGroups = computed<ModelOptionGroup[]>(() => {
  const groups: ModelOptionGroup[] = []
  const seen = new Set<string>()

  if (claudeModels.value.length) {
    for (const model of claudeModels.value)
      seen.add(model)
    groups.push({
      key: 'anthropic',
      label: 'Claude (Anthropic)',
      models: claudeModels.value,
    })
  }

  const devProviders = [
    ['openai', 'OpenAI'],
    ['google', 'Google'],
    ['xai', 'xAI'],
  ] as const
  for (const [providerKey, label] of devProviders) {
    const models = (providerModelsFromDev.value.get(providerKey) ?? []).filter(model => !seen.has(model))
    for (const model of models)
      seen.add(model)
    if (models.length) {
      groups.push({
        key: `dev:${providerKey}`,
        label,
        models,
      })
    }
  }

  const customModels: string[] = []
  for (const row of props.mappings) {
    const value = row.requestedModel.trim()
    if (value && !seen.has(value)) {
      seen.add(value)
      customModels.push(value)
    }
  }
  if (customModels.length) {
    groups.push({
      key: 'custom',
      label: '已保存',
      models: customModels,
    })
  }

  return groups
})

const requiredRule = computed<FormRule>(() => ({
  required: true,
  whitespace: true,
  trigger: ['blur', 'change'],
  message: t('settings.form.fillInModelMappingCompletely'),
}))
const uniqueModelRule = computed<FormRule>(() => ({
  trigger: ['blur', 'change'],
  validator: (_rule, value: string) => {
    const requested = value.trim()
    return !requested || props.mappings.filter(row => row.requestedModel.trim() === requested).length < 2
      || new Error(t('settings.form.duplicateClientModel', { requested }))
  },
}))
</script>

<template>
  <div v-if="compact" class="@container grid gap-2 rounded-z-card border border-z-border-secondary/60 bg-z-fill-quaternary/50 p-3">
    <div class="flex items-center justify-between gap-2">
      <div class="min-w-0">
        <div class="text-z-sm font-semibold text-z-text">
          {{ t('settings.modelMapping') }}
        </div>
        <p class="m-0 text-z-xs text-z-text-tertiary">
          {{ t('settings.routing.modelMapHelp') }}
        </p>
      </div>
      <ZButton size="small" :disabled="loading" @click="emit('addMapping')">
        <template #icon>
          <Plus class="size-3.5" />
        </template>
        {{ t('settings.addMapping') }}
      </ZButton>
    </div>

    <p
      v-if="loading"
      role="status"
      class="m-0 py-2 text-center text-z-xs text-z-text-tertiary"
    >
      {{ t('settings.loadingModelMapping') }}
    </p>
    <p
      v-else-if="!mappings.length"
      role="status"
      class="m-0 rounded-z border border-dashed border-z-border-secondary/70 py-2.5 text-center text-z-xs text-z-text-quaternary"
    >
      {{ t('settings.emptyModelMapping') }}
    </p>
    <div v-else class="grid gap-2">
      <div
        v-for="(row, index) in mappings"
        :key="index"
        class="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 gap-y-2 rounded-z bg-z-bg-container/70 p-2 @lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)_auto]"
      >
        <ZFormItem :prop="`modelMappings.${index}.requestedModel`" :rules="[requiredRule, uniqueModelRule]">
          <GroupedModelSelect
            size="small"
            :loading="loadingCatalog"
            :groups="requestedGroups"
            :model-value="row.requestedModel"
            :placeholder="t('settings.requestModel')"
            :aria-label="t('settings.requestModel')"
            @update:model-value="emit('updateMapping', index, 'requestedModel', $event)"
          />
        </ZFormItem>
        <Workflow class="hidden size-4 text-z-text-quaternary @lg:block" aria-hidden="true" />
        <ZFormItem :prop="`modelMappings.${index}.upstreamModel`" :rules="requiredRule" class="col-start-1 row-start-2 @lg:col-start-auto @lg:row-start-auto">
          <GroupedModelSelect
            size="small"
            :loading="loadingCatalog"
            :groups="upstreamGroups"
            :model-value="row.upstreamModel"
            :placeholder="t('settings.upstreamModel')"
            :aria-label="t('settings.upstreamModelName')"
            @update:model-value="emit('updateMapping', index, 'upstreamModel', $event)"
          />
        </ZFormItem>
        <ZIconButton
          text
          size="small"
          class="col-start-2 row-span-2 row-start-1 @lg:col-start-auto @lg:row-span-1 @lg:row-start-auto"
          :aria-label="t('settings.deleteMapping')"
          @click="emit('removeMapping', index)"
        >
          <Trash2 class="size-3.5 text-z-error" />
        </ZIconButton>
      </div>
    </div>
  </div>

  <ZCard
    v-else
    class="@container"
    :title="t('settings.modelMapping')"
    :description="t('settings.routing.modelMapHelp')"
  >
    <template #actions>
      <ZButton :disabled="loading" @click="emit('addMapping')">
        <template #icon>
          <Plus class="size-4" />
        </template>
        {{ t('settings.addMapping') }}
      </ZButton>
    </template>
    <template #body>
      <p
        v-if="loading"
        role="status"
        class="m-0 px-4 py-4 text-center text-z-sm text-z-text-tertiary"
      >
        {{ t('settings.loadingModelMapping') }}
      </p>
      <ZEmpty v-else-if="!mappings.length" :title="t('settings.emptyModelMapping')" size="small" surface="none" role="status" class="flex-1 content-center py-3!" />
      <div v-else class="grid min-w-0 grid-cols-1 gap-3 @5xl:grid-cols-2">
        <div
          v-for="(row, index) in mappings"
          :key="index"
          class="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-4.5 rounded-z-card bg-z-fill-quaternary p-3 @lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)_auto]"
        >
          <ZFormItem :prop="`modelMappings.${index}.requestedModel`" :rules="[requiredRule, uniqueModelRule]">
            <GroupedModelSelect
              :loading="loadingCatalog"
              :groups="requestedGroups"
              :model-value="row.requestedModel"
              :placeholder="t('settings.requestModel')"
              :aria-label="t('settings.requestModel')"
              @update:model-value="emit('updateMapping', index, 'requestedModel', $event)"
            />
          </ZFormItem>
          <Workflow class="hidden size-4 text-z-text-quaternary @lg:block" aria-hidden="true" />
          <ZFormItem :prop="`modelMappings.${index}.upstreamModel`" :rules="requiredRule" class="col-start-1 row-start-2 @lg:col-start-auto @lg:row-start-auto">
            <GroupedModelSelect
              :loading="loadingCatalog"
              :groups="upstreamGroups"
              :model-value="row.upstreamModel"
              :placeholder="t('settings.upstreamModel')"
              :aria-label="t('settings.upstreamModelName')"
              @update:model-value="emit('updateMapping', index, 'upstreamModel', $event)"
            />
          </ZFormItem>
          <ZIconButton
            text
            class="col-start-2 row-span-2 row-start-1 @lg:col-start-auto @lg:row-span-1 @lg:row-start-auto"
            :aria-label="t('settings.deleteMapping')"
            @click="emit('removeMapping', index)"
          >
            <Trash2 class="size-4 text-z-error" />
          </ZIconButton>
        </div>
      </div>
    </template>
  </ZCard>
</template>
