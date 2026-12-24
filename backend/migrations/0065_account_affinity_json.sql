-- 亲和配置改用 JSON，保留当前模式
alter table runtime_settings
  drop constraint runtime_settings_account_affinity_check,
  alter column account_affinity drop default;

alter table runtime_settings
  alter column account_affinity type jsonb
    using jsonb_build_object('mode', account_affinity);

alter table runtime_settings rename column account_affinity to account_affinity_json;

alter table runtime_settings
  alter column account_affinity_json set default '{"mode":"strict"}'::jsonb,
  add constraint runtime_settings_account_affinity_check check (
    (jsonb_typeof(account_affinity_json) = 'object'
      and account_affinity_json ->> 'mode' in ('strict', 'preferred', 'relaxed')) is true
  );
