<script setup lang="ts">
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZButton, ZPagination } from '@codex-proxy/ui'
import { Activity, ChevronDown } from '@lucide/vue'
import { computed, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSessionSamples } from '@/api'
import { useRequestState } from '@/composables/useRequestState'
import { analyzeKeys } from '../utils/sessionHealth'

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
const reasons = computed(() => ({
  context: t('usage.sessions.reasons.context'),
  compression: t('usage.sessions.reasons.compression'),
  cache: t('usage.sessions.reasons.cache'),
  unverified: t('usage.sessions.reasons.unverified'),
}))
const actions = computed(() => ({
  context: t('usage.sessions.actions.context'),
  compression: t('usage.sessions.actions.compression'),
  cache: t('usage.sessions.actions.cache'),
  unverified: t('usage.sessions.actions.unverified'),
}))
const report = shallowRef<ReturnType<typeof analyzeKeys>>()
const truncated = shallowRef(false)
const page = shallowRef(1)
const size = shallowRef(10)
const selected = shallowRef('')
const limit = shallowRef(30)
const onlyFlagged = shallowRef(false)
const request = useRequestState()
const { loading, error } = request
const showAll = shallowRef(false)
const filtered = computed(() => report.value?.rows.filter(row => showAll.value || row.severity) ?? [])
const rows = computed(() => filtered.value.slice((page.value - 1) * size.value, page.value * size.value))
const visibleTurns = computed(() => {
  const row = rows.value?.find(item => item.latest.keyId === selected.value)
  return (onlyFlagged.value && row?.flaggedTurns.length
    ? row.flaggedTurns
    : row?.turns) ?? []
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
function toggleAll() {
  showAll.value = !showAll.value
  page.value = 1
  selected.value = ''
}
const time = (n: number) => new Date(n).toLocaleString()

function select(id: string) {
  selected.value = selected.value === id
    ? ''
    : id
  limit.value = 30
  onlyFlagged.value = true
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
      report.value = analyzeKeys(data.items)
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
          <ZButton size="small" :aria-pressed="showAll" @click="toggleAll">
            {{ showAll ? t('usage.sessions.onlyIssues') : t('usage.sessions.showAll') }}
          </ZButton>
          <span v-if="report.identified < report.total" class="text-z-warning-text">
            {{ t('usage.sessions.identified', { n: report.identified, total: report.total }) }}
          </span>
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
        <p v-if="!filtered.length" class="py-12 text-center text-z-text-secondary">
          {{ report.rows.length ? t('usage.sessions.clear') : t('usage.lookup.empty') }}
        </p>
        <div v-else class="health-grid hidden items-center rounded-z-sm bg-z-fill-secondary px-3 py-2.5 text-z-xs font-semibold text-z-text-secondary @min-[54rem]:grid">
          <span>{{ t('usage.sessions.user') }}</span>
          <span>{{ t('usage.sessions.reason') }}</span>
          <span>{{ t('usage.sessions.impact') }}</span>
          <span>{{ t('usage.sessions.action') }}</span>
          <span>{{ t('usage.sessions.lastIssue') }}</span>
          <span class="sr-only">{{ t('usage.sessions.turns') }}</span>
        </div>
        <div v-for="row in rows" :key="row.latest.keyId" class="min-w-0 rounded-z-sm even:bg-z-fill-tertiary" :class="{ 'bg-z-fill-tertiary': selected === row.latest.keyId }">
          <button
            type="button"
            class="health-grid grid w-full cursor-pointer grid-cols-[minmax(0,1fr)_auto] items-center gap-y-2 rounded-z-sm px-3 py-3 text-left hover:bg-z-fill-hover focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-z-control-outline"
            :aria-expanded="selected === row.latest.keyId"
            @click="select(row.latest.keyId)"
          >
            <strong class="wrap-anywhere">{{ row.latest.keyName || row.latest.keyId }}</strong>
            <span class="col-span-2 grid gap-1 @min-[54rem]:col-span-1">
              <span v-for="issue in row.issues" :key="issue">{{ reasons[issue] }}</span>
              <span v-if="!row.severity" class="text-z-text-secondary">{{ t('usage.sessions.noIssue') }}</span>
            </span>
            <span class="col-start-2 row-start-1 grid justify-items-end gap-1 text-z-xs @min-[54rem]:col-auto @min-[54rem]:row-auto @min-[54rem]:justify-items-start">
              <strong v-if="row.severity" class="rounded-z-sm bg-z-fill-secondary px-2 py-1" :class="row.severity === 2 ? 'text-z-error-text' : 'text-z-warning-text'">
                {{ row.severity === 2 ? t('usage.sessions.high') : t('usage.sessions.medium') }}
              </strong>
              <span class="text-z-text-secondary">{{ t('usage.sessions.affected', { n: row.flaggedTurns.length, total: row.turns.length }) }}</span>
            </span>
            <span class="col-span-2 grid gap-1 text-z-text-secondary @min-[54rem]:col-span-1">
              <span v-for="issue in row.issues" :key="issue">{{ actions[issue] }}</span>
              <span v-if="!row.severity">—</span>
            </span>
            <span class="text-z-xs text-z-text-secondary tabular-nums">
              <span class="@min-[54rem]:hidden">{{ t('usage.sessions.lastIssue') }} </span>
              {{ row.lastIssue == null ? '—' : time(row.lastIssue) }}
            </span>
            <ChevronDown class="size-4 justify-self-end text-z-text-secondary" :class="{ 'rotate-180': selected === row.latest.keyId }" />
          </button>
          <div v-if="selected === row.latest.keyId" class="grid min-w-0 gap-3 border-t border-z-border p-3 text-z-xs">
            <div v-if="row.severity" class="flex flex-wrap items-center gap-3 text-z-text-secondary">
              <ZButton size="small" :aria-pressed="onlyFlagged" @click="onlyFlagged = !onlyFlagged; limit = 30">
                {{ onlyFlagged ? t('usage.sessions.allTurns') : t('usage.sessions.showMarked') }}
              </ZButton>
              <span>{{ t('usage.sessions.marked', { n: row.flaggedTurns.length }) }}</span>
              <span>{{ t('usage.sessions.volume', { n: count(row.measured ? row.uncached : null), measured: row.measured }) }}</span>
              <span>{{ t('usage.sessions.cost') }} {{ row.costs.size ? [...row.costs].map(([currency, amount]) => `${currency} ${amount.toFixed(5)}`).join(' / ') : '—' }}</span>
              <span>{{ t('usage.sessions.costHint') }}</span>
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
                      {{ turn.model || '—' }}
                      <div class="text-z-text-secondary">
                        {{ turn.subagent ? t('usage.sessions.agents') : turn.session ? t('usage.sessions.main') : t('usage.sessions.unknown') }}
                        <span v-if="turn.session">#{{ turn.session.slice(0, 8) }}</span>
                      </div>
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
                      <div v-for="issue in turn.issues" :key="issue" class="text-z-warning-text">
                        {{ reasons[issue] }}
                        <span v-if="issue === 'context'">{{ count(turn.threshold ?? (turn.window ? turn.window * 0.95 : null)) }}</span>
                      </div>
                      <span v-for="signal in turn.signals.filter(signal => !turn.issues.size || signal === 'drop' || signal === 'weak' || signal === 'lowHit' || signal === 'miss')" :key="signal" class="mr-1 text-z-warning-text">{{ labels[signal] }}</span>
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
    <ZPagination v-if="filtered.length > 10" v-model:current-page="page" :page-size="size" :total="filtered.length" @size-change="size = $event; page = 1" />
  </div>
</template>

<style scoped>
.health-grid {
  column-gap: 0.5rem;
  @container (min-width: 54rem) {
    grid-template-columns: minmax(0, 1fr) 1.3fr 1fr 1.7fr 9rem 1rem;
  }
}
</style>
