-- 凭据写入保留访问令牌时沿用模型冷却的版本，空值使用当前凭据版本
alter table provider_accounts
    add column model_cooldown_revision bigint
    check (model_cooldown_revision > 0 and model_cooldown_revision <= credential_revision);
