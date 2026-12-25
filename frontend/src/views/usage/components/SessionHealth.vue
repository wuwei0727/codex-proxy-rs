<script setup lang="ts">
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZButton, ZDialog, ZPagination } from '@codex-proxy/ui'
import { computed, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSessionSamples } from '@/api'
import { useRequestState } from '@/composables/useRequestState'
import { analyzeSessions } from '../utils/sessionHealth'

const props = defineProps<{
  range: () => UsageTimeRangeParams
  clientApiKeyId?: string
  provider?: string
  accountId?: string
  model?: string
}>()
defineEmits<{ detail: [id: string] }>()
const { t } = useI18n({ useScope: 'global' })
const rules = computed(() => [
  t('usage.sessions.contextRule'),
  t('usage.sessions.comparisonRule'),
  t('usage.sessions.volumeRule'),
  t('usage.sessions.dropRule'),
  t('usage.sessions.compactRule'),
  t('usage.sessions.coverageRule'),
])
const columns = computed(() => [
  t('usage.sessions.time'),
  t('usage.sessions.tokens'),
  t('usage.sessions.cached'),
  t('usage.sessions.cache'),
  t('usage.sessions.effect'),
  t('usage.sessions.signal'),
  t('usage.sessions.request'),
])
const labels = computed(() => ({
  sustained: t('usage.sessions.sustained'),
  growth: t('usage.sessions.growth'),
  drop: t('usage.sessions.drop'),
  miss: t('usage.sessions.miss'),
  frequent: t('usage.sessions.frequent'),
  weak: t('usage.sessions.weak'),
}))
const visible = shallowRef(false)
const report = shallowRef<ReturnType<typeof analyzeSessions>>()
const truncated = shallowRef(false)
const page = shallowRef(1)
const size = shallowRef(10)
const selected = shallowRef('')
const limit = shallowRef(30)
const request = useRequestState()
const { loading, error } = request
const rows = computed(() => report.value?.rows.slice((page.value - 1) * size.value, page.value * size.value))
function count(n: number | null) {
  return n === null
    ? '—'
    : n.toLocaleString()
}
function percent(n: number | null) {
  return n === null
    ? '—'
    : new Intl.NumberFormat(undefined, { style: 'percent', maximumFractionDigits: 1 }).format(n)
}
const time = (n: number) => new Date(n).toLocaleString()

function select(id: string) {
  selected.value = selected.value === id
    ? ''
    : id
  limit.value = 30
}

async function open() {
  visible.value = true
  report.value = undefined
  page.value = 1
  selected.value = ''
  const sequence = request.start()
  try {
    const data = await getSessionSamples({
      ...props.range(),
      clientApiKeyId: props.clientApiKeyId,
      accountId: props.accountId,
      provider: props.provider,
      model: props.model,
    }, { signal: request.signal, silent: true })
    if (request.isCurrent(sequence)) {
      truncated.value = data.truncated
      report.value = analyzeSessions(data.items)
    }
  }
  catch (cause) {
    request.fail(sequence, cause)
  }
  finally {
    request.finish(sequence)
  }
}
</script>

<template>
  <ZButton @click="open">
    {{ t('usage.sessions.title') }}
  </ZButton>
  <ZDialog v-model="visible" :title="t('usage.sessions.title')" :description="t('usage.sessions.hint')" width="70rem" destroy-on-close @close="request.invalidate()">
    <div class="grid min-w-0 gap-3 text-sm text-z-text">
      <p v-if="loading">
        {{ t('usage.lookup.loading') }}
      </p>
      <p v-else-if="error" class="text-z-error-text">
        {{ error }}
      </p>
      <template v-else-if="report">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <strong>{{ t('usage.sessions.summary', { count: report.rows.length, flagged: report.flagged }) }}</strong>
          <span v-if="truncated" class="text-z-warning-text">{{ t('usage.sessions.truncated') }}</span>
        </div>
        <details class="text-z-text-secondary">
          <summary class="cursor-pointer">
            {{ t('usage.sessions.rules') }}
          </summary>
          <ul class="mt-2 grid list-disc gap-1 pl-5">
            <li v-for="rule in rules" :key="rule">
              {{ rule }}
            </li>
          </ul>
        </details>
        <p v-if="report.unknown.length" class="wrap-anywhere text-z-text-secondary">
          {{ t('usage.sessions.unknown') }} {{ report.unknown.map(item => `${item.name} × ${item.count}`).join(' · ') }}
        </p>
        <p v-if="!report.rows.length && !report.unknown.length">
          {{ t('usage.lookup.empty') }}
        </p>
        <div v-for="row in rows" :key="row.latest.id" class="min-w-0 rounded-lg border border-z-border">
          <button type="button" class="grid w-full cursor-pointer gap-2 p-3 text-left sm:grid-cols-2 lg:grid-cols-4" :aria-expanded="selected === row.latest.id" @click="select(row.latest.id)">
            <span class="grid gap-1 wrap-anywhere">
              <strong>{{ row.latest.keyName || row.latest.keyId }}</strong>
              <span class="text-z-text-secondary">{{ row.latest.model || '—' }} · #{{ row.latest.session?.slice(0, 8) }}</span>
              <span>{{ time(row.latest.started) }}</span>
            </span>
            <span class="grid gap-1">
              <span>{{ t('usage.sessions.inputs') }}</span>
              <strong>{{ count(row.last) }} / {{ count(row.peak) }}</strong>
              <span class="text-z-text-secondary">{{ row.latest.window && row.last !== null ? `${percent(row.last / row.latest.window)} · ${count(row.latest.window)}` : t('usage.sessions.noWindow') }}</span>
            </span>
            <span class="grid gap-1">
              <span>{{ t('usage.sessions.requests', { n: row.turns.length }) }}</span>
              <strong>{{ t('usage.sessions.cache') }} {{ percent(row.hit) }}</strong>
              <span>{{ t('usage.sessions.compact') }} × {{ row.compactions }}</span>
            </span>
            <span class="flex flex-wrap items-center gap-2">
              <strong v-for="signal in row.signals" :key="signal" class="text-z-warning-text">{{ labels[signal] }}</strong>
              <span v-if="row.latest.window && row.last !== null && row.last >= Math.min(row.latest.window * 0.75, row.latest.threshold ?? Infinity)">{{ row.last >= (row.latest.threshold ?? Infinity) ? t('usage.sessions.observe') : row.last >= row.latest.window * 0.85 ? t('usage.sessions.near') : t('usage.sessions.long') }}</span>
              <span class="text-z-text-secondary">{{ selected === row.latest.id ? '−' : '+' }} {{ t('usage.sessions.turns') }}</span>
            </span>
          </button>
          <div v-if="selected === row.latest.id" class="grid min-w-0 gap-3 px-3 pb-3">
            <div class="flex flex-wrap gap-3 text-z-text-secondary">
              <span>{{ t('usage.sessions.limits') }} {{ count(row.latest.threshold) }} / {{ count(row.latest.maximum) }}</span>
              <span v-for="[currency, amount] in row.costs" :key="currency">{{ t('usage.sessions.cost') }} {{ currency }} {{ amount.toFixed(5) }}</span>
            </div>
            <div class="max-h-96 overflow-auto">
              <table class="w-full text-left whitespace-nowrap tabular-nums">
                <thead>
                  <tr>
                    <th v-for="field in columns" :key="field" class="px-2 py-1">
                      {{ field }}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="turn in row.turns.slice(0, limit)" :key="turn.id" class="border-t border-z-border">
                    <td class="p-2">
                      {{ time(turn.started) }}
                    </td>
                    <td class="p-2">
                      {{ count(turn.input) }} / {{ count(turn.output) }}
                    </td>
                    <td class="p-2">
                      {{ count(turn.cached) }} / {{ count(turn.hit !== null && turn.input !== null && turn.cached !== null ? turn.input - turn.cached : null) }}
                    </td>
                    <td class="p-2">
                      {{ percent(turn.hit) }}
                    </td>
                    <td class="p-2">
                      {{ percent(turn.reduction) }}
                    </td>
                    <td class="p-2">
                      <span v-if="turn.compact">{{ t('usage.sessions.compact') }}</span>
                      <span v-if="!turn.success">{{ t('usage.sessions.skipped') }}</span>
                      <span v-for="signal in turn.signals" :key="signal" class="mr-1 text-z-warning-text">{{ labels[signal] }}</span>
                    </td>
                    <td class="p-2">
                      <ZButton size="small" @click="$emit('detail', turn.id)">
                        {{ turn.id }}
                      </ZButton>
                    </td>
                  </tr>
                </tbody>
              </table>
              <ZButton v-if="limit < row.turns.length" @click="limit += 30">
                {{ t('usage.sessions.more') }}
              </ZButton>
            </div>
          </div>
        </div>
        <ZPagination v-if="report.rows.length > 10" v-model:current-page="page" :page-size="size" :total="report.rows.length" @size-change="size = $event; page = 1" />
      </template>
    </div>
  </ZDialog>
</template>
