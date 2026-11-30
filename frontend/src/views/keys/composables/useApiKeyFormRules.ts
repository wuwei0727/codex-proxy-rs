import type { FormRule, FormRules } from '@codex-proxy/ui'
import type { ApiKeyFormValue } from './useApiKeyEditor'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

export const apiKeyLimitFields = [
  'dailyLimitUsd',
  'weeklyLimitUsd',
  'maxConcurrency',
  'requestsPerMinute',
] as const
export type ApiKeyLimitField = typeof apiKeyLimitFields[number]

export function useApiKeyLimitRules() {
  const { t } = useI18n({ useScope: 'global' })

  function amountRule(label: string): FormRule {
    return {
      trigger: ['blur', 'change'],
      transform: value => String(value ?? '').trim(),
      pattern: /^\d{1,10}(?:\.\d{1,10})?$/,
      message: t('keys.editor.validation.amount', { label }),
    }
  }

  function integerRule(label: string): FormRule {
    return {
      trigger: ['blur', 'change'],
      type: 'integer',
      transform: value => String(value ?? '').trim()
        ? Number(value)
        : undefined,
      min: 0,
      max: Number.MAX_SAFE_INTEGER,
      message: t('keys.editor.validation.integer', { label }),
    }
  }

  return computed(() => ({
    dailyLimitUsd: amountRule(t('keys.editor.dailyLimit')),
    weeklyLimitUsd: amountRule(t('keys.editor.weeklyLimit')),
    maxConcurrency: integerRule(t('keys.editor.maximumConcurrency')),
    requestsPerMinute: integerRule(t('keys.editor.requestsPerMinute')),
  }))
}

// 保留 API 返回的毫秒以下精度，避免日期未改动时阻止更新其他字段。
function subMillisecond(value: string) {
  const fraction = /\.(\d+)/.exec(value)?.[1] ?? ''
  return fraction.padEnd(9, '0').slice(3)
}

export function useApiKeyFormRules(form: () => ApiKeyFormValue) {
  const { t } = useI18n({ useScope: 'global' })
  const limitRules = useApiKeyLimitRules()
  return computed<FormRules<ApiKeyFormValue>>(() => ({
    validity: {
      type: 'object',
      validator: () => {
        const { startsAt, expiresAt } = form().validity
        if (!startsAt || !expiresAt)
          return !startsAt && !expiresAt
        const startMs = Date.parse(startsAt)
        const endMs = Date.parse(expiresAt)
        return startMs < endMs || (startMs === endMs && subMillisecond(startsAt) < subMillisecond(expiresAt))
      },
      message: t('keys.validity.invalidRange'),
      trigger: ['change'],
    },
    groupIds: {
      type: 'array',
      validator: (_rule, value) => !form().peerSharing.enabled || (Array.isArray(value) && value.length > 0),
      message: t('keys.editor.peerGroupRequired'),
      trigger: ['change'],
    },
    name: {
      required: true,
      whitespace: true,
      message: t('keys.editor.enterApiKeyName'),
      trigger: ['blur', 'change'],
    },
    customKey: {
      trigger: ['blur', 'change'],
      pattern: /^[\x21-\x7E]+$/,
      message: t('keys.editor.invalidKey'),
    },
    ...limitRules.value,
  }))
}
