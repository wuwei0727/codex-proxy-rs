<script setup lang="ts">
import type { UsageAccountIdentity } from './presenter'
import { ZPopover } from '@codex-proxy/ui'
import { computed } from 'vue'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'
import { usageAccountDisplay } from './presenter'

const props = defineProps<{ record: UsageAccountIdentity }>()
const { accountDisplayMode } = useAccountDisplayMode()
const display = computed(() => usageAccountDisplay(props.record, accountDisplayMode.value))
</script>

<template>
  <ZPopover class="block! min-w-0" :trigger="['hover', 'click']" placement="top-start" role="tooltip">
    <template #reference="{ id, open }">
      <button
        type="button"
        class="block w-full min-w-0 cursor-help rounded-z-sm border-0 bg-transparent p-0 text-left focus-visible:ring-2 focus-visible:ring-z-control-outline"
        :aria-expanded="open"
        :aria-describedby="open ? id : undefined"
      >
        <span class="block max-w-full truncate font-mono text-z-sm leading-none font-bold text-z-text">
          {{ display.primary }}
        </span>
        <span v-if="display.secondary" class="mt-1 block max-w-full truncate font-mono text-z-xs text-z-text-secondary">
          {{ display.secondary }}
        </span>
      </button>
    </template>
    <div class="grid max-w-[min(26rem,calc(100vw-2rem))] gap-1 px-3 py-2 font-mono text-z-xs wrap-anywhere">
      <span>{{ display.primary }}</span>
      <span v-if="display.secondary">{{ display.secondary }}</span>
    </div>
  </ZPopover>
</template>
