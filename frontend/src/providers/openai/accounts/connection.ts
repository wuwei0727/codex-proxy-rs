import type { Account, AccountConnectionUpdate } from '@/api'

export interface ApiKeyConfiguration {
  base_url: string
  protocol: NonNullable<AccountConnectionUpdate['protocol']>
  transport: NonNullable<AccountConnectionUpdate['transport']>
  has_platform_refresh_token?: boolean
  platform_organization_id?: string | null
}

export function connectionKind(account: Account | null) {
  if (account?.provider === 'openai' && (account.authenticationKind === 'api_key' || account.authenticationKind === 'oauth'))
    return account.authenticationKind
}

export interface ApiKeyAccountForm extends Omit<ApiKeyConfiguration, 'transport' | 'has_platform_refresh_token' | 'platform_organization_id'> {
  apiKey: string
  transport: ApiKeyConfiguration['transport'] | ''
  platformRefreshToken: string
  platformOrganizationId: string
  hasPlatformRefreshToken: boolean
  clearPlatformRefreshToken: boolean
}

export function emptyApiKeyAccountForm(): ApiKeyAccountForm {
  return {
    base_url: '',
    apiKey: '',
    protocol: 'responses',
    transport: 'http',
    platformRefreshToken: '',
    platformOrganizationId: '',
    hasPlatformRefreshToken: false,
    clearPlatformRefreshToken: false,
  }
}

export function parseApiKeyConfiguration(value: Record<string, unknown> | undefined): ApiKeyConfiguration | undefined {
  if (!value || typeof value.base_url !== 'string' || (value.transport !== 'http' && value.transport !== 'prefer_websocket'))
    return undefined
  if (value.protocol !== 'responses' && value.protocol !== 'messages')
    return undefined
  if (value.protocol === 'messages' && value.transport !== 'http')
    return undefined
  return {
    base_url: value.base_url,
    protocol: value.protocol,
    transport: value.transport,
    has_platform_refresh_token: value.has_platform_refresh_token === true,
    platform_organization_id: typeof value.platform_organization_id === 'string'
      ? value.platform_organization_id
      : null,
  }
}
