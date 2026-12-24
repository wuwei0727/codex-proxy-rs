<script setup lang="ts">
import type { ApiKey } from '@/api'
import { ZPopover, ZTag } from '@codex-proxy/ui'
import { ChevronDown, Loader2 } from '@lucide/vue'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps<{ apiKey: ApiKey, loading?: boolean, disabled?: boolean }>()
const emit = defineEmits<{ toggle: [] }>()

const { t } = useI18n({ useScope: 'global' })

const badge = computed(() => {
  switch (props.apiKey.validityStatus) {
    case 'scheduled': return {
      label: t('keys.validity.scheduled'),
      tone: 'info',
    } as const
    case 'expired': return {
      label: t('keys.validity.expired'),
      tone: 'default',
    } as const
    default: return {
      label: t('keys.validity.timeLimited'),
      tone: 'success',
    } as const
  }
})
</script>

<template>
  <div class="flex flex-wrap items-center gap-1.5">
    <button
      type="button"
      class="inline-flex h-6 min-w-14 items-center justify-center gap-1 rounded-full px-2.5 text-z-sm leading-none font-bold transition-all focus-visible:ring-2 focus-visible:ring-z-primary focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-60"
      :class="[
        apiKey.enabled
          ? 'bg-z-success-container text-z-success-on-container hover:ring-1 hover:ring-z-success/40 hover:brightness-110'
          : 'bg-z-fill-quaternary text-z-text-secondary hover:bg-z-fill-tertiary hover:text-z-text hover:ring-1 hover:ring-z-border-primary',
        loading ? 'cursor-wait opacity-75' : 'cursor-pointer',
      ]"
      :disabled="disabled || loading"
      :title="apiKey.enabled ? t('keys.actions.disableKey') : t('keys.actions.enableKey')"
      :aria-label="apiKey.enabled ? t('keys.actions.disableKey') : t('keys.actions.enableKey')"
      @click.stop="emit('toggle')"
    >
      <Loader2 v-if="loading" class="size-3 animate-spin" />
      {{ apiKey.enabled ? t('common.status.enabled') : t('common.status.disabled') }}
    </button>
    <ZPopover v-if="apiKey.validity.expiresAt" :trigger="['hover', 'click']" placement="top" :show-after="240">
      <template #reference="{ id, open }">
        <button
          type="button"
          class="inline-flex cursor-pointer items-center rounded-full border-0 bg-transparent p-0 leading-none outline-none focus-visible:ring-2 focus-visible:ring-z-control-outline"
          :aria-controls="open ? id : undefined" :aria-expanded="open" aria-haspopup="dialog"
        >
          <ZTag :type="badge.tone" round>
            <span class="flex items-center gap-1 whitespace-nowrap">
              {{ badge.label }}
              <ChevronDown class="size-3" aria-hidden="true" />
            </span>
          </ZTag>
        </button>
      </template>

      <section role="dialog" :aria-label="t('keys.validity.label')" class="grid max-w-[calc(100vw-1rem)] gap-2 px-3 py-2.5 text-z-sm">
        <h3 class="m-0 text-z-sm font-emphasis text-z-text">
          {{ t('keys.validity.label') }}
        </h3>
        <dl class="m-0 grid grid-cols-[auto_auto] items-baseline gap-x-4 gap-y-1">
          <dt class="text-z-text-secondary">
            {{ t('keys.validity.startsAt') }}
          </dt>
          <dd class="m-0 text-right tabular-nums">
            <time :datetime="apiKey.validity.startsAt ?? undefined">{{ apiKey.startsAtDisplay }}</time>
          </dd>
          <dt class="text-z-text-secondary">
            {{ t('keys.validity.expiresAt') }}
          </dt>
          <dd class="m-0 text-right tabular-nums">
            <time :datetime="apiKey.validity.expiresAt">{{ apiKey.expiresAtDisplay }}</time>
          </dd>
        </dl>
      </section>
    </ZPopover>
  </div>
</template>
