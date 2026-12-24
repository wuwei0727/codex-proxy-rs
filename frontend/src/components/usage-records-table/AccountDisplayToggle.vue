<script setup lang="ts">
import { Eye, EyeOff } from '@lucide/vue'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import IconHintPopover from '@/components/IconHintPopover.vue'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'

const props = defineProps<{ userAgentOnly?: boolean }>()
const { t } = useI18n({ useScope: 'global' })
const { isFull, toggle } = useAccountDisplayMode()
const hint = computed(() => props.userAgentOnly
  ? isFull.value
    ? t('usage.accountDisplay.hideAgent')
    : t('usage.accountDisplay.showAgent')
  : isFull.value
    ? t('usage.accountDisplay.showMaskedHint')
    : t('usage.accountDisplay.showFullHint'))
</script>

<template>
  <IconHintPopover :label="hint">
    <template #reference>
      <button
        type="button"
        class="inline-flex size-z-control shrink-0 touch-manipulation items-center justify-center rounded-z-sm text-z-sm leading-none transition-all duration-150 select-none motion-safe:active:scale-[0.985] focus-visible:ring-2 focus-visible:ring-z-control-outline focus-visible:ring-offset-2 focus-visible:ring-offset-z-bg-container cursor-pointer"
        :class="[
          isFull
            ? 'border border-z-primary-border bg-z-primary-container font-bold text-z-primary-on-container hover:bg-z-primary-container-hover active:bg-z-primary-container-hover'
            : 'border border-z-border bg-z-fill-tertiary font-medium text-z-text-secondary hover:bg-z-fill-hover hover:text-z-text active:bg-z-fill-secondary',
        ]"
        :aria-label="hint"
        :aria-pressed="isFull"
        @click="toggle"
      >
        <component :is="isFull ? Eye : EyeOff" class="size-4 shrink-0" />
      </button>
    </template>
  </IconHintPopover>
</template>
