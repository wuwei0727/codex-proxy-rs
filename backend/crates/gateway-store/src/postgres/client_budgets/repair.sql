-- 仅使用已确认的同一请求、Key、金额和完成时间，不从扣费金额推断请求终态
with receipts as materialized (
    select distinct on (c.request_id) c.request_id, c.client_api_key_id, c.completed_at,
           r.started, r.facts,
           (s.usage_retention_days > 0 and c.completed_at < $2::timestamptz - s.usage_retention_days * interval '1 day') as expired
    from jsonb_to_recordset($1) r(id text, key_id text, amount numeric, completed timestamptz, started timestamptz, facts jsonb)
    join client_api_key_charge_events c on c.request_id = r.id and c.client_api_key_id = r.key_id
        and c.amount_usd = r.amount and c.completed_at = r.completed
    join runtime_settings s on s.id = 1
    where c.completed_at <= $2::timestamptz - interval '30 seconds'
), candidates as materialized (
    select r.*, m.id is not null and m.outcome <> 'running'
        and not (m.outcome = 'incomplete' and m.error_kind is not distinct from 'process_interrupted') as finished
    from receipts r left join model_requests m on m.id = r.request_id
    where m.id is null or m.client_api_key_ref = r.client_api_key_id
), repaired as (
    insert into model_requests as m (
        id,client_api_key_ref,started_at,completed_at,operation,client_transport,requested_model_id,
        request_kind,provider_kind,provider_account_ref,upstream_model_id,upstream_transport,
        attempt_count,upstream_send_state,outcome,client_status_code,upstream_status_code,
        service_tier,error_kind,image_generation_requested,image_generation_succeeded,
        input_tokens,output_tokens,cached_input_tokens,cache_write_input_tokens,reasoning_output_tokens,
        image_input_tokens,image_output_tokens,total_tokens,cost_source,cost_amount,cost_currency,
        request_observation_json
    )
    select request_id,client_api_key_id,started,greatest(started,completed_at),
        facts->>'operation',facts->>'client_transport',facts->>'requested_model',
        facts->>'request_kind',facts->>'provider_kind',facts->>'provider_account_ref',
        facts->>'upstream_model',facts->>'upstream_transport',(facts->>'attempt_count')::int,
        facts->>'send_state',facts->>'outcome',(facts->>'client_status')::int,
        (facts->>'upstream_status')::int,facts->>'service_tier',facts->>'error_kind',
        (facts->>'image_requested')::boolean,(facts->>'image_succeeded')::boolean,
        (facts#>>'{usage,input_tokens}')::bigint,(facts#>>'{usage,output_tokens}')::bigint,
        (facts#>>'{usage,cached_input_tokens}')::bigint,(facts#>>'{usage,cache_write_input_tokens}')::bigint,
        (facts#>>'{usage,reasoning_output_tokens}')::bigint,(facts#>>'{usage,image_input_tokens}')::bigint,
        (facts#>>'{usage,image_output_tokens}')::bigint,(facts#>>'{usage,total_tokens}')::bigint,
        facts->>'cost_source',(facts->>'cost_amount')::numeric,facts->>'cost_currency',
        jsonb_strip_nulls(jsonb_build_object(
            'request',jsonb_build_object('configRevision',facts->'config_revision','protocol',facts->'protocol',
                'endpoint',facts->'endpoint','compact',facts->'compact'),
            'routing',jsonb_build_object('scope',facts->'routing_scope','groupRefs',facts->'group_refs',
                'groupNamesSnapshot',facts->'group_names'),
            'timings',jsonb_build_object('local',jsonb_build_object('latencyMs',facts->'latency_ms'))))
    from candidates where not finished and not expired
    on conflict (id) do update set
        completed_at=greatest(m.started_at,excluded.completed_at), outcome=excluded.outcome,
        provider_kind=excluded.provider_kind,provider_account_ref=excluded.provider_account_ref,
        upstream_model_id=excluded.upstream_model_id,upstream_transport=excluded.upstream_transport,
        attempt_count=excluded.attempt_count,upstream_send_state=excluded.upstream_send_state,
        client_status_code=coalesce(m.client_status_code,excluded.client_status_code),
        upstream_status_code=excluded.upstream_status_code,service_tier=excluded.service_tier,
        error_kind=excluded.error_kind,image_generation_succeeded=excluded.image_generation_succeeded,
        input_tokens=excluded.input_tokens,output_tokens=excluded.output_tokens,
        cached_input_tokens=excluded.cached_input_tokens,cache_write_input_tokens=excluded.cache_write_input_tokens,
        reasoning_output_tokens=excluded.reasoning_output_tokens,image_input_tokens=excluded.image_input_tokens,
        image_output_tokens=excluded.image_output_tokens,total_tokens=excluded.total_tokens,
        cost_source=excluded.cost_source,cost_amount=excluded.cost_amount,cost_currency=excluded.cost_currency,
        request_observation_json=(m.request_observation_json - 'error') ||
            jsonb_build_object('timings',excluded.request_observation_json->'timings')
    where m.client_api_key_ref=excluded.client_api_key_ref and
        (m.outcome='running' or (m.outcome='incomplete' and m.error_kind='process_interrupted'))
    returning id
)
select id,true from repaired
union all select request_id,false from candidates where finished or expired
