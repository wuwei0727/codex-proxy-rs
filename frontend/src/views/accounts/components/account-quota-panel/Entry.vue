<script setup lang="ts">
import type { AccountQuotaWindow } from '@/api'

import { ZDialog } from '@codex-proxy/ui'
import { computed, shallowRef } from 'vue'

import { useI18n } from 'vue-i18n'
import {
  quotaWindowDetails,
  quotaWindowLabel,
  quotaWindowPresentation,
  resolveAccountUsageWindowPresentation,
} from '@/components/account-usage-window/presenter'
import AccountRequestTimeline from '@/components/AccountRequestTimeline.vue'

const props = defineProps<{
  label: string | null
  windows: AccountQuotaWindow[]
}>()

const { t } = useI18n({ useScope: 'global' })

const grouped = computed(() => props.windows.length > 1 && Boolean(props.label))
const items = computed(() => props.windows.map((window) => {
  const presentation = quotaWindowPresentation(window, '4px')
  const view = resolveAccountUsageWindowPresentation({
    window,
    variant: 'detail',
    showLocalValue: true,
  })

  return {
    ...quotaWindowDetails(window),
    key: window.key,
    local: view.mode === 'local',
    localLabel: view.local.label,
    requestDisplay: view.local.requestDisplay,
    requestBars: view.local.requestBars,
    timelineTitle: view.local.timelineTitle,
    durationDisplay: view.local.durationDisplay,
    label: grouped.value
      ? quotaWindowLabel(window, false)
      : quotaWindowLabel(window),
    ariaLabel: quotaWindowLabel(window),
    usedPercent: window.usedPercent,
    percentTextClass: presentation.percentTextClass,
    barClass: presentation.barClass,
    barStyle: presentation.barStyle,
  }
}))
const historyDialogOpen = shallowRef(false)
const activeHistoryItem = shallowRef<(typeof items.value)[number] | null>(null)

function openHistoryDialog(item: (typeof items.value)[number]) {
  activeHistoryItem.value = item
  historyDialogOpen.value = true
}

function formatUsd(amount: number) {
  return `$${amount.toFixed(2)}`
}

function formatEpochDate(epoch?: number | null) {
  if (!epoch)
    return '—'
  return new Date(epoch * 1000).toLocaleDateString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  })
}
</script>

<template>
  <section class="grid min-w-0 gap-2">
    <h4
      v-if="grouped && label && windows[0]?.limitId !== 'codex'"
      class="m-0 truncate text-z-xs leading-4 font-heavy text-z-text-secondary"
    >
      {{ label }}
    </h4>

    <div
      class="grid min-w-0 gap-3"
      :class="grouped ? 'grid-cols-2' : 'grid-cols-1'"
    >
      <div v-for="item in items" :key="item.key" class="grid min-w-0 content-start gap-1.5">
        <template v-if="item.local">
          <div class="flex min-w-0 items-baseline justify-between gap-2 text-z-xs leading-3.5">
            <span class="min-w-0 truncate font-bold text-z-text-quaternary">
              {{ item.localLabel }}
            </span>
            <strong
              class="shrink-0 font-mono font-heavy tabular-nums text-z-text"
            >
              {{ t('accounts.quota.requestCount', { requestDisplay: item.requestDisplay }) }}
            </strong>
          </div>

          <AccountRequestTimeline
            class="h-1.5 w-full"
            :bars="item.requestBars"
            :label="item.timelineTitle"
          />

          <p class="m-0 flex min-w-0 items-center justify-between gap-2 text-[10px] leading-3.5 text-z-text-tertiary">
            <span class="shrink-0 font-emphasis">{{ t('accounts.quota.statisticalRange') }}</span>
            <span
              class="min-w-0 truncate font-mono font-emphasis tabular-nums"
            >
              {{ t('accounts.quota.rolling', { duration: item.durationDisplay }) }}
            </span>
          </p>
        </template>
        <template v-else>
          <div class="flex min-w-0 items-baseline justify-between gap-2 text-z-xs leading-3.5">
            <button
              v-if="item.platformMonthlyUsage.length > 0 || item.platformGrants.length > 0"
              type="button"
              class="flex min-w-0 cursor-pointer items-center border-0 bg-transparent p-0 text-left font-bold text-z-primary hover:underline"
              @click="openHistoryDialog(item)"
            >
              <span class="truncate">{{ item.label }}</span>
            </button>
            <span v-else class="min-w-0 truncate font-bold text-z-text-quaternary">
              {{ item.label }}
            </span>
            <span class="flex shrink-0 items-baseline gap-1.5 font-mono font-heavy tabular-nums">
              <template v-if="item.amountUsedDisplay">
                <strong class="text-z-text-quaternary">
                  {{ item.amountUsedDisplay }}<template v-if="item.amountTotalDisplay && (item.isPlatformBilling || item.usedPercent === null)"> / {{ item.isPlatformBilling ? item.amountTotalDisplay : item.quotaValueDisplay }}</template>
                </strong>
                <span v-if="item.localUsageDisplay" class="font-normal text-z-text-quaternary" aria-hidden="true">·</span>
              </template>
              <strong
                v-if="item.localUsageDisplay"
                class="text-z-text-quaternary"
              >
                {{ item.localUsageDisplay }}
              </strong>
              <strong
                v-if="!item.amountUsedDisplay || item.usedPercent !== null"
                :class="item.percentTextClass"
              >
                {{ item.quotaValueDisplay }}
              </strong>
            </span>
          </div>

          <div
            class="h-1.5 w-full overflow-hidden rounded-full bg-z-border-secondary"
            role="progressbar"
            :aria-label="item.ariaLabel"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="item.stale ? undefined : item.usedPercent ?? undefined"
            :aria-valuetext="item.ariaValueText"
          >
            <div
              class="h-full rounded-full transition-[width,background-color] duration-200 motion-reduce:transition-none"
              :class="item.barClass"
              :style="item.barStyle"
            />
          </div>

          <p v-if="item.isPlatformBilling" class="m-0 flex min-w-0 items-center justify-between gap-2 text-[10px] leading-3.5 text-z-text-tertiary">
            <span class="shrink-0 font-heavy text-z-text-secondary">
              剩余 {{ item.amountRemainingDisplay ?? '—' }}
            </span>
            <span class="min-w-0 truncate font-mono font-emphasis tabular-nums">
              {{ item.rawResetAtDisplay !== '—' ? `到期 ${item.rawResetAtDisplay}` : '历史累计' }}
            </span>
          </p>
          <p v-else class="m-0 flex min-w-0 items-center justify-between gap-2 text-[10px] leading-3.5 text-z-text-tertiary">
            <span class="shrink-0 font-emphasis">{{ t('common.actions.reset') }}</span>
            <span class="min-w-0 truncate font-mono font-emphasis tabular-nums">
              {{ item.resetAtDisplay }}
            </span>
          </p>
        </template>
      </div>
    </div>
  </section>

  <ZDialog v-model="historyDialogOpen" title="官方账单与月度花费" width="32rem">
    <div v-if="activeHistoryItem" class="grid gap-4">
      <section v-if="activeHistoryItem.platformMonthlyUsage.length" class="grid gap-2">
        <div class="flex items-center justify-between gap-2">
          <h4 class="m-0 text-z-sm font-heavy text-z-text">
            每月花费（近 6 个月）
          </h4>
          <span class="font-mono text-z-xs font-bold text-z-text-secondary">
            实耗合计 {{ formatUsd(activeHistoryItem.platformActualUsedTotal) }}
          </span>
        </div>
        <div class="grid divide-y divide-z-border-secondary rounded-z bg-z-fill-quaternary px-3 py-1">
          <div
            v-for="row in activeHistoryItem.platformMonthlyUsage"
            :key="row.month"
            class="flex items-center justify-between py-2 text-z-sm"
          >
            <span class="font-mono text-z-text-secondary">{{ row.month }}</span>
            <strong class="font-mono font-heavy tabular-nums text-z-text">{{ formatUsd(row.total_usd) }}</strong>
          </div>
        </div>
      </section>

      <section v-if="activeHistoryItem.platformGrants.length" class="grid gap-2">
        <div class="flex items-center justify-between gap-2">
          <h4 class="m-0 text-z-sm font-heavy text-z-text">
            赠金 / 额度批次明细
          </h4>
          <span v-if="activeHistoryItem.platformTotalGranted != null" class="font-mono text-z-xs text-z-text-tertiary">
            累计发放 {{ formatUsd(activeHistoryItem.platformTotalGranted) }}
          </span>
        </div>
        <div class="grid divide-y divide-z-border-secondary rounded-z bg-z-fill-quaternary px-3 py-1">
          <div
            v-for="(grant, idx) in activeHistoryItem.platformGrants"
            :key="idx"
            class="grid grid-cols-[1fr_auto] gap-x-3 gap-y-0.5 py-2 text-z-xs"
          >
            <span class="font-mono font-bold text-z-text">
              总额 {{ formatUsd(grant.grant_amount) }} · {{ grant.available_amount > 0 ? `已用 ${formatUsd(grant.used_amount)}` : '已失效 / 核销' }}
            </span>
            <strong class="font-mono font-heavy tabular-nums" :class="grant.available_amount > 0 ? 'text-z-success-text' : 'text-z-text-tertiary'">
              剩余 {{ formatUsd(grant.available_amount) }}
            </strong>
            <span class="text-z-text-tertiary">
              领取：{{ formatEpochDate(grant.effective_at) }} · 到期：{{ formatEpochDate(grant.expires_at) }}
            </span>
            <span v-if="grant.period_used_usd != null" class="font-mono text-z-text-secondary">
              周期实耗 {{ formatUsd(grant.period_used_usd) }}
            </span>
          </div>
        </div>
      </section>
    </div>
  </ZDialog>
</template>
