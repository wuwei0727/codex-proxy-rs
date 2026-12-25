<script setup lang="ts">
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZButton, ZPagination } from '@codex-proxy/ui'
import { Activity, ChevronDown } from '@lucide/vue'
import { computed, shallowRef, watch } from 'vue'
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
  t('usage.sessions.aggregateRule'),
])
const columns = computed(() => [
  t('usage.sessions.time'),
  t('usage.sessions.model'),
  t('usage.sessions.tokens'),
  t('usage.sessions.cached'),
  t('usage.sessions.cache'),
  t('usage.sessions.effect'),
  t('usage.sessions.signal'),
  t('usage.sessions.request'),
])
const labels = computed(() => ({
  uncached: t('usage.sessions.uncached'),
  lowHit: t('usage.sessions.lowHit'),
  sustained: t('usage.sessions.sustained'),
  growth: t('usage.sessions.growth'),
  drop: t('usage.sessions.drop'),
  miss: t('usage.sessions.miss'),
  frequent: t('usage.sessions.frequent'),
  weak: t('usage.sessions.weak'),
}))
const report = shallowRef<ReturnType<typeof analyzeSessions>>()
const truncated = shallowRef(false)
const page = shallowRef(1)
const size = shallowRef(10)
const selected = shallowRef('')
const limit = shallowRef(30)
const onlyFlagged = shallowRef(false)
const request = useRequestState()
const { loading, error } = request
const rows = computed(() => report.value?.rows.slice((page.value - 1) * size.value, page.value * size.value))
const visibleTurns = computed(() => {
  const row = rows.value?.find(item => item.latest.id === selected.value)
  return (onlyFlagged.value ? row?.flaggedTurns : row?.turns) ?? []
})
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
  onlyFlagged.value = false
}

async function search() {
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

watch(() => [
  props.range(),
  props.provider,
  props.accountId,
  props.clientApiKeyId,
  props.model,
], search, { immediate: true })
defineExpose({ search, loading })
</script>

<template>
  <div class="@container flex min-h-0 min-w-0 flex-1 flex-col gap-3 text-z-sm text-z-text">
    <div class="min-h-0 min-w-0 flex-1" aria-live="polite">
      <p v-if="loading">
        {{ t('usage.lookup.loading') }}
      </p>
      <p v-else-if="error" class="text-z-error-text">
        {{ error }}
      </p>
      <template v-else-if="report">
        <div class="mb-3 flex flex-wrap items-center gap-3 text-z-xs text-z-text-secondary">
          <h2 class="flex items-center gap-2 text-z-sm font-semibold text-z-text">
            <Activity class="size-4" />{{ t('usage.sessions.title') }}
          </h2>
          <strong>{{ t('usage.sessions.summary', { count: report.rows.length, flagged: report.flagged }) }}</strong>
          <span v-if="truncated" class="text-z-warning-text">{{ t('usage.sessions.truncated') }}</span>
          <details class="ml-auto max-w-full cursor-pointer open:w-full">
            <summary class="cursor-pointer">
              {{ t('usage.sessions.rules') }}
            </summary>
            <p class="mt-2">
              {{ t('usage.sessions.hint') }}
            </p>
            <ul class="mt-2 grid list-disc gap-1 pl-5">
              <li v-for="rule in rules" :key="rule">
                {{ rule }}
              </li>
            </ul>
          </details>
        </div>
        <p v-if="!report.rows.length">
          {{ t('usage.lookup.empty') }}
        </p>
        <div v-if="report.rows.length" class="health-grid hidden items-center rounded-z-sm bg-z-fill-secondary px-3 py-2.5 text-z-xs font-semibold text-z-text-secondary @min-[54rem]:grid">
          <span>{{ t('usage.lookup.key') }} / {{ t('usage.sessions.model') }}</span>
          <span class="text-right">{{ t('usage.summary.totalRequests') }}</span>
          <span class="text-right">{{ t('usage.sessions.inputs') }}</span>
          <span class="text-right">{{ t('usage.sessions.cache') }}</span>
          <span class="text-center">{{ t('usage.sessions.compact') }}</span>
          <span>{{ t('usage.sessions.signal') }}</span>
          <span class="text-center">{{ t('usage.sessions.time') }}</span>
          <span class="sr-only">{{ t('usage.sessions.turns') }}</span>
        </div>
        <div v-for="row in rows" :key="row.latest.id" class="min-w-0 rounded-z-sm even:bg-z-fill-tertiary" :class="{ 'bg-z-fill-tertiary': selected === row.latest.id }">
          <button
            type="button"
            class="health-grid grid w-full cursor-pointer grid-cols-[minmax(0,1fr)_auto] items-center gap-y-2 rounded-z-sm px-3 py-3 text-left tabular-nums hover:bg-z-fill-hover focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-z-control-outline"
            :aria-expanded="selected === row.latest.id"
            @click="select(row.latest.id)"
          >
            <span class="grid min-w-0 gap-1 wrap-anywhere">
              <strong class="font-semibold">{{ row.latest.keyName || row.latest.keyId }}</strong>
              <span v-if="!row.latest.session" class="text-z-xs text-z-text-secondary">{{ t('usage.sessions.unknown') }}</span>
              <span v-else class="text-z-xs text-z-text-secondary">
                {{ row.latest.subagent ? t('usage.sessions.agents') : t('usage.sessions.main') }} · {{ row.latest.model || '—' }} · #{{ row.latest.session.slice(0, 8) }}
              </span>
            </span>
            <span class="text-right font-medium">
              <span class="@min-[54rem]:hidden">{{ t('usage.sessions.requests', { n: row.turns.length }) }}</span>
              <span class="hidden @min-[54rem]:inline">{{ count(row.turns.length) }}</span>
            </span>
            <span class="grid min-w-0 gap-1 @min-[54rem]:text-right">
              <span class="text-z-xs text-z-text-secondary @min-[54rem]:hidden">{{ t('usage.sessions.inputs') }}</span>
              <span class="font-mono font-semibold">{{ count(row.last) }} <span class="font-normal text-z-text-secondary">/ {{ count(row.peak) }}</span></span>
              <span v-if="!row.aggregate" class="text-z-xs text-z-text-secondary">{{ row.latest.window && row.last !== null ? `${percent(row.last / row.latest.window)} · ${count(row.latest.window)}` : t('usage.sessions.noWindow') }}</span>
            </span>
            <span class="grid gap-1 text-right">
              <span class="text-z-xs text-z-text-secondary @min-[54rem]:hidden">{{ t('usage.sessions.cache') }}</span>
              <strong class="font-mono">{{ percent(row.hit) }}</strong>
              <span v-if="row.aggregate" class="text-z-xs text-z-text-secondary">{{ t('usage.sessions.measured', { n: row.measuredTurns }) }}</span>
            </span>
            <span class="@min-[54rem]:text-center">
              <span class="text-z-xs text-z-text-secondary @min-[54rem]:hidden">{{ t('usage.sessions.compact') }} </span>
              {{ row.aggregate ? '—' : row.compactions }}
            </span>
            <span class="col-span-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-z-xs @min-[54rem]:col-span-1">
              <span v-for="signal in row.signals" :key="signal" class="rounded-z-sm bg-z-fill-secondary px-2 py-1 font-medium text-z-warning-text">
                {{ labels[signal] }}{{ signal === 'uncached' ? ` × ${row.uncached}` : signal === 'lowHit' ? ` × ${row.lowHit}` : '' }}
              </span>
              <span v-if="!row.aggregate && row.latest.window && row.last !== null && row.last >= Math.min(row.latest.window * 0.75, row.latest.threshold ?? Infinity)" class="text-z-text-secondary">{{ row.last >= (row.latest.threshold ?? Infinity) ? t('usage.sessions.observe') : row.last >= row.latest.window * 0.85 ? t('usage.sessions.near') : t('usage.sessions.long') }}</span>
              <span v-else-if="!row.signals.size" class="text-z-text-secondary">—</span>
            </span>
            <span class="flex flex-wrap gap-1 text-z-xs text-z-text-secondary @min-[54rem]:grid @min-[54rem]:justify-items-center">
              <span class="font-mono text-z-text">{{ new Date(row.latest.started).toLocaleTimeString(undefined, { hour12: false }) }}</span>
              <span>{{ new Date(row.latest.started).toLocaleDateString() }}</span>
            </span>
            <ChevronDown class="size-4 justify-self-end text-z-text-secondary" :class="{ 'rotate-180': selected === row.latest.id }" />
          </button>
          <div v-if="selected === row.latest.id" class="grid min-w-0 gap-3 border-t border-z-border p-3 text-z-xs">
            <div class="flex flex-wrap gap-3 text-z-text-secondary">
              <ZButton v-if="row.flaggedTurns.length" size="small" :aria-pressed="onlyFlagged" @click="onlyFlagged = !onlyFlagged; limit = 30">
                {{ onlyFlagged ? t('usage.sessions.allTurns') : t('usage.sessions.showMarked') }}
              </ZButton>
              <span v-if="row.aggregate">{{ t('usage.sessions.marked', { n: row.flaggedTurns.length }) }}</span>
              <span v-else>{{ t('usage.sessions.limits') }} {{ count(row.latest.threshold) }} / {{ count(row.latest.maximum) }}</span>
              <span v-for="[currency, amount] in row.costs" :key="currency">{{ t('usage.sessions.cost') }} {{ currency }} {{ amount.toFixed(5) }}</span>
            </div>
            <div class="max-h-96 overflow-auto">
              <table class="w-full text-left whitespace-nowrap tabular-nums">
                <thead class="sticky top-0 bg-z-fill-secondary text-z-text-secondary">
                  <tr>
                    <th v-for="field in columns" :key="field" class="px-2 py-1">
                      {{ field }}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="turn in visibleTurns.slice(0, limit)" :key="turn.id" class="border-t border-z-border">
                    <td class="p-2">
                      {{ time(turn.started) }}
                    </td>
                    <td class="p-2">
                      {{ turn.model || '—' }} <span v-if="turn.subagent">{{ t('usage.sessions.agents') }}</span>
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
              <ZButton v-if="limit < visibleTurns.length" @click="limit += 30">
                {{ t('usage.sessions.more') }}
              </ZButton>
            </div>
          </div>
        </div>
      </template>
    </div>
    <ZPagination v-if="report && report.rows.length > 10" v-model:current-page="page" :page-size="size" :total="report.rows.length" @size-change="size = $event; page = 1" />
  </div>
</template>

<style scoped>
.health-grid {
  column-gap: 0.5rem;
  @container (min-width: 54rem) {
    grid-template-columns: minmax(0, 1.35fr) 4rem 10rem 6rem 3rem minmax(0, 1.2fr) 5.5rem 1rem;
  }
  @container (min-width: 66rem) {
    column-gap: 1rem;
    grid-template-columns: minmax(0, 1.35fr) 5rem minmax(11rem, 1fr) 7rem 4rem minmax(0, 1.2fr) 6rem 1rem;
  }
}
</style>
