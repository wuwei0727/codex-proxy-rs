//! Ops 错误查询族

use super::super::*;

// 列表、导出和搜索共用分类，优先使用结构化关闭帧，不解析任意上游错误文本
macro_rules! upstream_failure_reason {
    () => {
        "case when mr.error_kind = 'upstream_unavailable' then (select case
          when mr.provider_error_code = 'server_is_overloaded' then 'upstream_overloaded'
          when mr.operation = 'search' and mr.provider_error_code = 'server_error' then 'upstream_search_failed'
          when mr.provider_error_code = 'server_error' then 'upstream_server_error'
          when mr.upstream_transport = 'websocket' then case
            when frame.body->>'type' = 'websocket.close' and frame.body->'code' = '1012'::jsonb then 'ws_service_restart'
            when mr.upstream_connection_exit_reason in ('upstream_close','normal_close') then 'ws_closed_before_terminal'
            when mr.upstream_connection_exit_reason in ('reset_without_closing_handshake','tcp_reset') then 'ws_connection_reset'
            when mr.upstream_connection_exit_reason = 'receive_idle_timeout' then 'ws_idle_timeout'
            when mr.upstream_connection_exit_reason = 'unexpected_eof' then
              case when saved.details#>>'{causes,messages}' like '%TLS close_notify%' then 'ws_tls_unexpected_eof'
                else 'ws_unexpected_eof' end
            when mr.upstream_status_code = 503 and mr.upstream_send_state = 'not_sent' then 'ws_handshake_unavailable'
            when mr.provider_kind = 'openai' and frame.body#>>'{error,message}' = 'Unable to verify model access right now. Please retry.'
              then 'model_access_check_unavailable'
          end
          when mr.upstream_transport = 'http_sse' and saved.details#>>'{causes,messages}' ilike '%unexpected EOF%' then 'sse_unexpected_eof'
        end from lateral (
          select case when pg_input_is_valid(mr.error_details, 'jsonb') then mr.error_details::jsonb end as details
        ) saved cross join lateral (
          select case when pg_input_is_valid(saved.details->>'upstream','jsonb') then (saved.details->>'upstream')::jsonb end as body
        ) frame) end"
    };
}

// 旧记录只使用第一次失败和唯一匹配原账号的候选快照，不跨请求猜测原因
macro_rules! continuation_diagnostic {
    () => {
        "case when mr.error_kind = 'continuation_recovery_required' then (
          select jsonb_build_object(
            'reason', case
              when cause in ('account_capacity_unavailable','concurrency_queue_full','concurrency_queue_timeout') then 'continuation_account_busy'
              when cause in ('quota_exhausted','account_pool_quota_exhausted') then 'continuation_quota_exhausted'
              when mr.continuation_unavailable_reason = 'reused_connection_lost' then
                case when mr.upstream_connection_exit_reason = 'max_age_expired' then 'continuation_connection_expired' else 'continuation_connection_lost' end
              when mr.continuation_unavailable_reason = 'credential_changed' then 'continuation_credential_changed'
              when mr.continuation_unavailable_reason = 'account_changed' then 'continuation_account_changed'
              when mr.continuation_unavailable_reason = 'scope_unavailable' then 'continuation_scope_unavailable'
              else coalesce(mr.continuation_unavailable_reason,'continuation_recovery_required') end,
            'firstError', cause, 'owner', coalesce(details#>>'{continuation,owner}',candidate->>'accountId',case when mr.continuation_unavailable_reason = 'reused_connection_lost' then mr.provider_account_ref end),
            'usedSlots', coalesce(details#>'{accountCapacity,usedSlots}',candidate->'inFlight'),
            'totalSlots', coalesce(details#>'{accountCapacity,totalSlots}',candidate->'concurrencyLimit'))
          from lateral (select
            (case when pg_input_is_valid(mr.error_details,'jsonb') then mr.error_details end)::jsonb details,
            jsonb_path_query_first(mr.diagnostic_trace_json, '$.events[*] ? (@.stage == \"account.selection\").data') sel,
            jsonb_path_query_first(mr.diagnostic_trace_json, '$.events[*] ? (@.stage == \"attempt.failed\").data.kind') #>> '{}' initial_kind
          ) evidence cross join lateral (select
            coalesce(details#>>'{continuation,firstError}',case when mr.continuation_unavailable_reason='scope_unavailable'
              and initial_kind in ('account_capacity_unavailable','quota_exhausted','account_pool_quota_exhausted','no_eligible_account','concurrency_queue_full','concurrency_queue_timeout') then initial_kind end) cause,
            case when sel->>'candidateCount'='1' and sel->>'preferredAccountId'=sel#>>'{candidates,0,accountId}'
              and sel->>'selectedAccountId' is null
              and (details->'continuation' is null or details#>>'{continuation,owner}'=sel->>'preferredAccountId')
              then sel#>'{candidates,0}' end candidate
          ) origin
        ) end"
    };
}

// 只投影固定分类和受控字段，不把上游正文、文件地址或音频内容转入搜索
macro_rules! invalid_request_diagnostic {
    () => {
        "case when mr.error_kind = 'invalid_request' then (
          select jsonb_build_object(
            'reason', case
              when mr.upstream_send_state='not_sent' and mr.endpoint='/v1/messages' and
                (mr.error_message like 'This route does not support Anthropic tool search%'
                 or mr.error_message like 'Client tool search requires a matching ToolSearch call%'
                 or details#>>'{causes,messages,0}' like 'Client tool search requires a matching ToolSearch call%') then 'tool_search_unsupported'
              when mr.provider_error_code='invalid_value' and param='url' and msg='Error while downloading file. Upstream status code: 403.' then 'upstream_file_download_forbidden'
              when mr.provider_error_code='audio_too_short'
                and mr.client_transport='internal_plugin' and mr.request_kind='plugin_bound_model'
                and exists (select 1 from plugin_instances i join plugin_artifacts a on a.sha256=i.artifact_sha256
                  where i.id::text=mr.subagent_kind and a.plugin_id='personal.modeltrace-health')
                then 'plugin_audio_probe'
              when mr.provider_error_code='audio_too_short' then 'audio_too_short'
              when mr.provider_error_code='unsupported_value' and param='reasoning.effort' then 'reasoning_effort_unsupported'
              when mr.provider_error_code='misalignment_policy_violation' then 'upstream_policy_violation'
              when mr.provider_error_code in ('invalid_parameter','unsupported_parameter') and param='prompt_cache_options'
                and msg like 'prompt_cache_options is not supported%' then 'prompt_cache_unsupported'
              when mr.provider_error_code='websocket_connection_limit_reached' then 'ws_connection_limit_reached'
            end,
            'parameter',case when param in ('url','input','reasoning.effort','prompt_cache_options') then param end,
            'pluginName',case when mr.request_kind in ('plugin_bound_model','plugin_child_model') then
               (select p.name from plugin_instances p where p.id::text=mr.subagent_kind) end,
            'stage',case when mr.upstream_send_state='not_sent' then 'local'
              when decision->>'replayBarrierReached'='true' then 'stream'
              when mr.upstream_send_state='sent' then 'upstream' end,
            'retrySafe',details#>'{retry,safe}',
            'retryStopReason',coalesce(details#>>'{retry,reason}',case
              when decision->>'retryable'='false' and decision->>'replayBarrierReached'='true' then 'delivery_started'
              when decision->>'retryable'='false' and decision->>'retryProhibited'='true' then 'retry_prohibited' end),
            'reused',conn->'reused','connectionAgeMs',conn->'connectionAgeMs','connectionIdleMs',conn->'connectionIdleMs')
          from lateral (select
            (case when pg_input_is_valid(mr.error_details,'jsonb') then mr.error_details end)::jsonb details,
            jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"retry.decided\").data')->-1 decision,
            jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"upstream.connection\").data')->-1 conn
          ) saved cross join lateral (select
            (case when pg_input_is_valid(details->>'upstream','jsonb') then details->>'upstream' end)::jsonb body
          ) wire cross join lateral (select coalesce(body->'error', body#>'{response,error}') err) upstream
          cross join lateral (select err->>'param' param,err->>'message' msg) fields
        ) end"
    };
}

// 历史 429 仅在未发送且错误链明确指向整个可选池时归为额度耗尽
macro_rules! request_failure_kind {
    () => {
        "case when mr.error_kind='rate_limited' and mr.attempt_count=0 and mr.upstream_send_state='not_sent'
            and (case when pg_input_is_valid(mr.error_details,'jsonb') then mr.error_details end)::jsonb
                #>>'{causes,messages,0}'='all eligible Codex accounts have exhausted their quota'
            then 'account_pool_quota_exhausted' else mr.error_kind end"
    };
}

// 仅根据收尾任务写入的消息判断租约状态，不能据此推断进程崩溃
macro_rules! interruption_reason {
    () => {
        "case when mr.error_kind='process_interrupted' then case mr.error_message
           when 'request recovery lease is missing' then 'recovery_lease_missing'
           when 'request did not reach a terminal state' then 'recovery_lease_expired'
           else 'process_interrupted' end end"
    };
}

macro_rules! queue_reason {
    () => {
        "case when mr.error_kind='concurrency_queue_timeout' then case
           when mr.upstream_send_state='not_sent' and mr.attempt_count=0
             and mr.error_details like '%session account binding cannot be bypassed: concurrency wait deadline elapsed%'
             then 'bound_account_queue_timeout' else 'concurrency_queue_timeout' end end"
    };
}

const REQUEST_ERROR_SELECT: &str = concat!("select 'model_request'::text as source,
       mr.id as event_id, mr.id as request_id,
       nullif(mr.attempt_count, 0) as attempt_index,
       mr.client_api_key_ref, mr.client_api_key_name_snapshot as client_api_key_name, 'model_request'::text as component, mr.operation,
       mr.protocol, mr.client_transport, mr.requested_model_id, mr.service_tier,
       mr.endpoint, mr.provider_kind, mr.provider_account_ref,
       mr.provider_account_name_snapshot as provider_account_name,
       mr.provider_account_email_snapshot as provider_account_email,
       mr.provider_account_plan_type_snapshot as provider_account_plan_type,
       mr.provider_account_plan_type_display_snapshot as provider_account_plan_type_display,
       mr.provider_account_authentication_kind_snapshot
         as provider_account_authentication_kind,
       mr.upstream_model_id, mr.upstream_transport,
       ",request_failure_kind!()," as failure_kind,
       mr.upstream_send_state,
       mr.client_status_code, mr.upstream_status_code,
       mr.provider_error_code, mr.client_response_id, mr.upstream_request_id,
       mr.latency_ms,
       case when mr.error_kind='process_interrupted' then
           jsonb_build_object('message',mr.error_message,'reason',",interruption_reason!(),",
               'downstreamCommitted',mr.downstream_committed_at is not null,
               'leaseExpiredAt',case when mr.error_message='request did not reach a terminal state'
                   then mr.recovery_lease_expires_at end,
               'recoveryLagMs',case when mr.error_message='request did not reach a terminal state'
                   and mr.completed_at >= mr.recovery_lease_expires_at
                   then floor(extract(epoch from (mr.completed_at - mr.recovery_lease_expires_at))*1000) end)::text
         when mr.error_kind='concurrency_queue_timeout' then
            jsonb_build_object('message',mr.error_message,'reason',",queue_reason!(),")::text
         when mr.error_kind='no_available_provider' then (
          select jsonb_build_object('message',coalesce(mr.error_message,mr.error_kind),
             'groups',mr.routing_group_names_snapshot, 'admissionMs',mr.admission_decision_ms,
             'reason',case when filters->>'scoped'='0' then 'account_scope_empty'
                when selection->>'candidateCount'='0' then 'no_eligible_account'
                when mr.error_details like '%no eligible Codex account%' then 'no_eligible_account'
                else 'no_available_provider' end,
             'filter',filters,'candidateCount',selection->'candidateCount','blocked',blockers->'blocked',
             'catalogRejected',catalog->'rejectedCount','accessRejected',access->'rejectedCount')::text
          from lateral (select
             jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.selection\").data')->-1 selection,
             jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.filter\").data')->-1 filters,
             jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.blockers\").data')->-1 blockers,
             jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.model_catalog\").data')->-1 catalog,
             jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.model_access\").data')->-1 access
          ) facts
       ) when mr.error_kind in ('rate_limited','account_pool_quota_exhausted','quota_exhausted') then
           jsonb_build_object('message',mr.error_message,'groups',mr.routing_group_names_snapshot,
             'retryAfterMs',mr.retry_after_ms,'admissionMs',mr.admission_decision_ms,
             'reason',case when mr.error_kind='rate_limited' and mr.provider_error_code in
                 ('turn_rate_limit_exceeded','tool_rate_limit_exceeded') then mr.provider_error_code
                 else ",request_failure_kind!()," end,
             'candidateCount',jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.selection\").data')->-1->'candidateCount',
             'blocked',jsonb_path_query_array(mr.diagnostic_trace_json,'$.events[*] ? (@.stage == \"account.blockers\").data')->-1->'blocked')::text
         else coalesce(mr.error_message, mr.error_kind) end as message,
       mr.error_details, mr.first_text_ms, mr.downstream_committed_at is not null as downstream_committed,
       ",upstream_failure_reason!()," as upstream_failure_reason,
       ",continuation_diagnostic!()," as continuation_diagnostic,
       ",invalid_request_diagnostic!()," as invalid_request_diagnostic,
       host(mr.client_ip) as client_ip, mr.user_agent,
       mr.reasoning_effort, mr.reasoning_preset, mr.request_kind,
       mr.subagent_kind, mr.compact,
       mr.continuation_affinity_hash, mr.continuation_previous_response_id_hash,
       mr.continuation_unavailable_reason,
       mr.upstream_connection_id, mr.upstream_connection_exit_reason,
       mr.upstream_connection_age_ms, mr.upstream_connection_idle_ms,
       mr.recovery_request_id, mr.recovered_at, mr.recovery_attempt_count,
       mr.recovery_retry_delay_ms, mr.recovery_total_latency_ms,
       mr.completed_at as occurred_at,
       'model_request:' || mr.id as stable_sort_id
from model_request_observations mr
where true");

// 旧版入口事件将协议摘要序列化在 message 内。只取已知字段，不合并任意嵌套属性
macro_rules! legacy_ingress {
    () => {
        "case when oe.component='api' and oe.operation='http_ingress' and oe.message like '%correlationId%'
           and pg_input_is_valid(oe.message,'jsonb') then (
          select jsonb_build_object('requestId',outer_log->>'correlationId','method',inner_log->>'method',
              'endpoint',inner_log->>'endpoint','status',inner_log->'status','code',oe.failure_kind)
          from (select oe.message::jsonb outer_log) envelope
          cross join lateral (select case when pg_input_is_valid(outer_log->>'message','jsonb')
              then (outer_log->>'message')::jsonb end inner_log) nested
          where not outer_log ? 'status' and inner_log->>'code'=oe.failure_kind
            and jsonb_typeof(inner_log->'status')='number' and inner_log->>'status' ~ '^[45][0-9]{2}$'
        ) end"
    };
}

macro_rules! event_request_id {
    () => {
        "coalesce(oe.model_request_id, case when oe.message is json object then case
          when oe.operation in ('http_ingress','reject') then coalesce(oe.message::json->>'requestId',oe.message::json->>'correlationId')
          when (oe.component='admin' and oe.operation='http_request') or
               (oe.component in ('store','core') and oe.operation in ('settle_client_budget','release_client_admission'))
            then oe.message::json->>'correlationId' end end)"
    };
}

macro_rules! event_reason {
    () => {
        "case when oe.component='request_entry' and oe.operation='reject' and oe.provider_error_code='key_budget_unavailable'
            then case when oe.error_details like '%deadline has elapsed%' then 'budget_admission_timeout' else 'budget_admission_unavailable' end
          when oe.component='admin' and oe.operation='http_request' then case
            when oe.failure_kind='conflict' and oe.message like '%凭据已更新，请刷新账号列表%' and oe.error_details like '%provider quota%' then 'quota_revision_conflict'
            when oe.failure_kind='unavailable' and oe.error_details like '%timed out%' then case
              when oe.error_details like '%Redis store is unavailable: load authentication session%' then 'redis_session_timeout'
              when oe.error_details like '%Redis store is unavailable: read scoped account cooldown index%' then 'redis_cooldown_timeout'
            end end end"
    };
}

// 老版本只保存批首请求 ID，流水只能证明这一笔，不能推断整批已恢复
macro_rules! budget_summary {
    () => {
        "case when oe.operation='settle_client_budget' and
          ((oe.component='store' and oe.failure_kind='budget_unavailable') or
           (oe.component='core' and oe.failure_kind='resource_unavailable')) and pg_input_is_valid(oe.message,'jsonb') then (
          select (data || jsonb_build_object(
            'clientKeyId',key_id,
            'headChargeUsd',(select amount_usd::text from client_api_key_charge_events where request_id=data->>'correlationId'),
            'headRequestLogged',case when data->>'correlationId' is not null then
                exists(select 1 from model_requests where id=data->>'correlationId') end,
            'clientKeyName',(select name from client_api_keys where id=key_id),
            'reason',coalesce(data->>'reason',case
              when oe.component='core' then 'budget_acceptance_unconfirmed'
              when oe.error_details like '%canceling statement due to lock timeout%' then 'budget_lock_timeout'
              when oe.error_details like '%pool timed out while waiting for an open connection%' then 'budget_pool_timeout'
              when oe.error_details like '%deadline has elapsed%' then 'budget_write_timeout'
              else 'budget_write_failed' end)))::text
          from lateral (select oe.message::jsonb data) raw
          cross join lateral (select coalesce(data->>'clientKeyId',
            (select client_api_key_id from client_api_key_charge_events where request_id=data->>'correlationId')) key_id) receipt
        ) end"
    };
}

// 历史入口拒绝没有记录具体的 Key 限制时，不从当前配置推断 RPM 或并发
macro_rules! admission_kind {
    () => {
        "case when oe.component='request_entry' and oe.operation='reject' and oe.failure_kind='no_available_provider'
          and oe.error_details like '%Redis store is unavailable: admit client request%'
          then 'admission_unavailable'
          when oe.component='request_entry' and oe.operation='reject' and oe.failure_kind='rate_limited'
            and (case when oe.message is json object then oe.message end)::json->>'message'='Request exceeds client API key limits.'
          then 'key_limit_unspecified' else oe.failure_kind end"
    };
}

const OPS_EVENT_SELECT: &str = concat!("select 'ops_event'::text as source,
       oe.id as event_id, coalesce(oe.model_request_id,case when oe.component='store'
         and oe.operation='release_client_admission' and oe.message is json object
         then oe.message::json->>'correlationId' end) as request_id, oe.attempt_index,
       mr.client_api_key_ref, mr.client_api_key_name_snapshot as client_api_key_name, oe.component, oe.operation,
       mr.protocol, mr.client_transport, mr.requested_model_id, mr.service_tier,
       mr.endpoint, oe.provider_kind, oe.provider_account_ref,
       oe.provider_account_name_snapshot as provider_account_name,
       oe.provider_account_email_snapshot as provider_account_email,
       oe.provider_account_plan_type_snapshot as provider_account_plan_type,
       oe.provider_account_plan_type_display_snapshot as provider_account_plan_type_display,
       oe.provider_account_authentication_kind_snapshot
         as provider_account_authentication_kind,
       oe.upstream_model_id, null::text as upstream_transport, ",admission_kind!()," as failure_kind,
       oe.upstream_send_state,
       null::integer as client_status_code, oe.status_code as upstream_status_code,
       oe.provider_error_code, mr.client_response_id, oe.upstream_request_id,
       oe.latency_ms, coalesce(",legacy_ingress!(),"::text,",budget_summary!(),",
         case when (",event_reason!(),") is not null and pg_input_is_valid(oe.message,'jsonb')
           then (oe.message::jsonb || jsonb_build_object('reason',",event_reason!(),"))::text end,
         case when oe.component='request_entry' and oe.operation='reject' and oe.failure_kind='no_available_provider'
            and oe.error_details like '%Redis store is unavailable: admit client request%'
            and pg_input_is_valid(oe.message,'jsonb') then
            (oe.message::jsonb || jsonb_build_object('reason',case when oe.error_details like '%timed out%'
             then 'redis_admission_timeout' else 'redis_admission_failed' end))::text end,oe.message) as message, oe.error_details,
       null::bigint as first_text_ms, null::boolean as downstream_committed, null::text as upstream_failure_reason, null::jsonb as continuation_diagnostic, null::jsonb as invalid_request_diagnostic,
       host(mr.client_ip) as client_ip, mr.user_agent,
       mr.reasoning_effort, mr.reasoning_preset, mr.request_kind,
       mr.subagent_kind, mr.compact,
       mr.continuation_affinity_hash, mr.continuation_previous_response_id_hash,
       null::text as continuation_unavailable_reason,
       null::text as upstream_connection_id,
       null::text as upstream_connection_exit_reason,
       null::bigint as upstream_connection_age_ms,
       null::bigint as upstream_connection_idle_ms,
       mr.recovery_request_id, mr.recovered_at,
       coalesce(mr.recovery_attempt_count, 0) as recovery_attempt_count,
       mr.recovery_retry_delay_ms, mr.recovery_total_latency_ms,
       oe.created_at as occurred_at,
       'ops_event:' || oe.id as stable_sort_id
from ops_events oe
left join model_request_observations mr on mr.id = oe.model_request_id
where true");

pub(crate) async fn list_ops_errors(
    connection: &mut ObservabilityConnection,
    query: OpsErrorQuery,
) -> StoreResult<OpsErrorPage> {
    validate_ops_error_filter(&query.filter)?;
    let mut transaction = analytics::begin_snapshot(connection).await?;
    let offset = observability_page_offset(query.current_page, query.page_size)?;
    let (total, page) = if query.current_page == 1 {
        let total = count_ops_errors(&mut transaction, query.range, &query.filter).await?;
        (
            total,
            (total > 0).then_some(TimePage {
                range: query.range,
                offset,
                total: Some(total),
            }),
        )
    } else {
        ops_time_page(&mut transaction, &query, offset).await?
    };
    let items = match page {
        Some(page) => list_ops_error_items_at(&mut transaction, &query, page).await?,
        None => Vec::new(),
    };
    transaction
        .commit()
        .await
        .map_err(|error| postgres_unavailable("complete Ops page snapshot", error))?;
    Ok(OpsErrorPage {
        items,
        current_page: query.current_page,
        page_size: query.page_size.get(),
        total,
    })
}

/// 精确故障导出复用错误投影，不经过列表时间窗口或聚合缓存
pub(crate) async fn diagnostic_errors(
    connection: &mut PgConnection,
    target: &gateway_admin::model::diagnostics::DiagnosticTarget,
    limit: u16,
) -> StoreResult<Vec<OpsErrorRecord>> {
    use gateway_admin::model::diagnostics::DiagnosticTarget;
    require_nonempty("diagnostic target", "id", target.id())?;
    validate_text(target.id(), MAX_FILTER_BYTES, "diagnostic target ID")?;
    let mut statement = QueryBuilder::<Postgres>::new("select * from (");
    match target {
        DiagnosticTarget::Request(id) => {
            statement
                .push(REQUEST_ERROR_SELECT)
                .push(" and mr.id = ")
                .push_bind(id)
                .push(" and mr.error_kind is not null union all ")
                .push(OPS_EVENT_SELECT)
                .push(" and ")
                .push(event_request_id!())
                .push(" = ")
                .push_bind(id);
        }
        DiagnosticTarget::Operation(id) => {
            statement
                .push(OPS_EVENT_SELECT)
                .push(" and oe.id = ")
                .push_bind(id);
        }
    }
    statement
        .push(") errors order by (source = 'model_request') desc, occurred_at desc, stable_sort_id desc limit ")
        .push_bind(i64::from(limit));
    let rows = statement
        .build()
        .fetch_all(connection)
        .await
        .map_err(|source| postgres_unavailable("export diagnostic errors", source))?;
    rows.iter().map(ops_error_from_row).collect()
}

async fn list_ops_error_items_at(
    connection: &mut PgConnection,
    query: &OpsErrorQuery,
    page: TimePage,
) -> StoreResult<Vec<OpsErrorRecord>> {
    let total =
        i64::try_from(page.total.unwrap_or(0)).map_err(|_| invalid("Ops count overflows i64"))?;
    let limit = i64::from(query.page_size.get()).min(total - page.offset);
    let reverse_offset = total - page.offset - limit;
    let ascending = reverse_offset < page.offset;
    let offset = if ascending {
        reverse_offset
    } else {
        page.offset
    };
    let branch_limit = offset + limit;
    let order = if ascending { " asc" } else { " desc" };
    let mut statement =
        QueryBuilder::<Postgres>::new("with candidate_page as materialized (select * from ((");
    statement.push("select 'model_request'::text as source, mr.id as event_id, mr.completed_at as occurred_at, 'model_request:' || mr.id as stable_sort_id from model_request_observations mr where true");
    push_request_error_predicates(&mut statement, page.range, &query.filter);
    statement
        .push(" order by mr.completed_at")
        .push(order)
        .push(", mr.id")
        .push(order);
    statement.push(" limit ").push_bind(branch_limit);
    statement.push(") union all (");
    statement.push("select 'ops_event'::text as source, oe.id as event_id, oe.created_at as occurred_at, 'ops_event:' || oe.id as stable_sort_id from ops_events oe left join model_request_observations mr on mr.id=oe.model_request_id where true");
    push_ops_event_predicates(&mut statement, page.range, &query.filter);
    statement
        .push(" order by oe.created_at")
        .push(order)
        .push(", oe.id")
        .push(order);
    statement.push(" limit ").push_bind(branch_limit);
    statement
        .push(")) e order by occurred_at")
        .push(order)
        .push(", stable_sort_id")
        .push(order);
    statement
        .push(" limit ")
        .push_bind(limit)
        .push(" offset ")
        .push_bind(offset);
    statement.push(") select details.* from candidate_page page cross join lateral (");
    statement.push(REQUEST_ERROR_SELECT);
    statement.push(" and page.source='model_request' and mr.id=page.event_id union all ");
    statement.push(OPS_EVENT_SELECT);
    statement.push(" and page.source='ops_event' and oe.id=page.event_id) details order by page.occurred_at desc,page.stable_sort_id desc");
    let rows = statement
        .build()
        .fetch_all(connection)
        .await
        .map_err(|source| postgres_unavailable("list ops errors", source))?;
    rows.iter().map(ops_error_from_row).collect()
}

async fn ops_time_page(
    connection: &mut PgConnection,
    query: &OpsErrorQuery,
    offset: i64,
) -> StoreResult<(u64, Option<TimePage>)> {
    // 两个来源先各自精确分段，合并分钟计数后再定位同一个全局页码
    let mut statement = QueryBuilder::<Postgres>::new(
        "select bucket_start, sum(request_count)::bigint as request_count from (
         select date_bin(interval '1 minute', mr.completed_at, timestamptz 'epoch') as bucket_start,
                count(*)::bigint as request_count
         from model_request_observations mr where true",
    );
    push_request_error_predicates(&mut statement, query.range, &query.filter);
    statement.push(" group by bucket_start union all ");
    statement.push(
        "select date_bin(interval '1 minute', oe.created_at, timestamptz 'epoch') as bucket_start,
                count(*)::bigint as request_count
         from ops_events oe left join model_request_observations mr on mr.id=oe.model_request_id where true",
    );
    push_ops_event_predicates(&mut statement, query.range, &query.filter);
    statement
        .push(" group by bucket_start) counts group by bucket_start order by bucket_start desc");
    let rows = statement
        .build()
        .fetch_all(connection)
        .await
        .map_err(|source| postgres_unavailable("locate Ops page", source))?;
    time_page_from_counts(&rows, query.range, offset, query.page_size)
}

pub(crate) async fn count_ops_errors(
    connection: &mut sqlx::PgConnection,
    range: ObservabilityRange,
    filter: &OpsErrorFilter,
) -> StoreResult<u64> {
    let mut statement = QueryBuilder::<Postgres>::new(
        "select coalesce(sum(source_count), 0)::bigint from (select count(*)::bigint as source_count from model_request_observations mr where true",
    );
    push_request_error_predicates(&mut statement, range, filter);
    statement.push(
        " union all select count(*)::bigint as source_count from ops_events oe left join model_request_observations mr on mr.id = oe.model_request_id where true",
    );
    push_ops_event_predicates(&mut statement, range, filter);
    statement.push(") counts");
    let total = statement
        .build_query_scalar::<i64>()
        .fetch_one(connection)
        .await
        .map_err(|source| postgres_unavailable("count ops errors", source))?;
    to_u64(total)
}

// 独立入口拒绝没有模型记录，仍属于外部请求。缺失 IP 不能用作来源判据。
const ENTRY: &str = "((oe.component = 'admin' and oe.operation = 'http_request') or (oe.component = 'api' and oe.operation = 'http_ingress') or (oe.component = 'request_entry' and oe.operation = 'reject'))";
const INTERNAL: &str = "(mr.client_transport = 'internal_plugin' or mr.endpoint = 'host.model')";

fn push_origin(statement: &mut QueryBuilder<Postgres>, filter: &OpsErrorFilter, event: bool) {
    use admin_observability::OpsErrorOrigin;
    let Some(origin) = filter.origin else { return };
    match origin {
        OpsErrorOrigin::Internal => {
            statement.push(" and ").push(INTERNAL);
        }
        OpsErrorOrigin::External => {
            if event {
                statement
                    .push(" and (oe.model_request_id is not null or ")
                    .push(ENTRY)
                    .push(")");
            }
            statement.push(" and ").push(INTERNAL).push(" is not true");
        }
        OpsErrorOrigin::System if event => {
            statement
                .push(" and oe.model_request_id is null and not ")
                .push(ENTRY);
        }
        OpsErrorOrigin::InvalidKey if event => {
            statement
                .push(" and ")
                .push(ENTRY)
                .push(" and oe.failure_kind = 'invalid_key'");
        }
        OpsErrorOrigin::System | OpsErrorOrigin::InvalidKey => {
            statement.push(" and false");
        }
    }
}

fn push_request_error_predicates(
    statement: &mut QueryBuilder<Postgres>,
    range: ObservabilityRange,
    filter: &OpsErrorFilter,
) {
    // 错误事实独立于请求结束状态；主动取消不属于需要排查的错误
    // 列表和总数共用此条件，避免流式响应中的错误因 outcome 被漏掉
    statement.push(" and mr.error_kind is not null and mr.error_kind <> 'cancelled'");
    push_range(statement, "mr.completed_at", range);
    push_origin(statement, filter, false);
    for (column, value) in [
        ("mr.client_api_key_ref", &filter.client_api_key_ref),
        ("mr.id", &filter.request_id),
        ("mr.provider_account_ref", &filter.provider_account_ref),
        ("mr.provider_kind", &filter.provider_kind),
        ("mr.operation", &filter.operation),
        ("mr.upstream_transport", &filter.transport),
        ("mr.upstream_request_id", &filter.upstream_request_id),
    ] {
        push_text_equality(statement, column, value);
    }
    push_response_id_filter(statement, "mr.client_response_id", filter);
    push_text_equality(statement, "mr.upstream_model_id", &filter.model);
    if let Some(index) = filter.attempt_index {
        statement.push(" and nullif(mr.attempt_count, 0) = ");
        statement.push_bind(i32::try_from(index).unwrap_or(i32::MAX));
    }
    if let Some(status) = filter.status_code {
        statement.push(" and coalesce(mr.upstream_status_code, mr.client_status_code) = ");
        statement.push_bind(i32::from(status));
    }
    if let Some(search) = &filter.search {
        push_contains_search(
            statement,
            &[
                "host(mr.client_ip)",
                "mr.user_agent",
                "mr.endpoint",
                "mr.error_kind",
                request_failure_kind!(),
                interruption_reason!(),
                queue_reason!(),
                "case when mr.error_kind in ('no_available_provider','rate_limited','quota_exhausted','account_pool_quota_exhausted') then mr.routing_group_names_snapshot::text end",
                upstream_failure_reason!(),
                concat!("(",continuation_diagnostic!(),")->>'reason'"),
                "mr.continuation_unavailable_reason",
                concat!("(select concat_ws(' ', d->>'reason',d->>'parameter',d->>'pluginName') from (select ",invalid_request_diagnostic!()," as d) invalid)"),
                "case when mr.error_kind = 'account_capacity_unavailable' then
                    (select case when facts is not null then concat_ws(' ', facts->>'reason',
                       case when jsonb_typeof(facts->'frozenCount') = 'number' and facts->'frozenCount' > '0'::jsonb then 'account_overload_cooldown' end,
                       case when facts->'queueLimit' = '0'::jsonb and facts->'queueRejected' = 'false'::jsonb then 'account_queue_disabled' end) end
                     from (select (case when pg_input_is_valid(mr.error_details,'jsonb') then mr.error_details end)::jsonb->'accountCapacity' as facts) capacity)
                 end",
                "mr.upstream_connection_exit_reason",
                "mr.requested_model_id",
                "mr.upstream_model_id",
                "mr.provider_account_name_snapshot",
                "mr.id",
                "mr.client_api_key_ref",
                "mr.provider_account_ref",
                "mr.upstream_request_id",
                "mr.provider_error_code",
            ],
            search,
        );
    }
}

fn push_ops_event_predicates(
    statement: &mut QueryBuilder<Postgres>,
    range: ObservabilityRange,
    filter: &OpsErrorFilter,
) {
    push_range(statement, "oe.created_at", range);
    push_origin(statement, filter, true);
    for (column, value) in [
        (
            concat!(
                "coalesce(mr.client_api_key_ref, case when oe.operation in ('http_ingress','reject') and oe.message is json object then oe.message::json->>'clientKeyId' end, (",
                budget_summary!(),
                ")::json->>'clientKeyId')"
            ),
            &filter.client_api_key_ref,
        ),
        (event_request_id!(), &filter.request_id),
        ("oe.provider_account_ref", &filter.provider_account_ref),
        ("oe.provider_kind", &filter.provider_kind),
        ("oe.operation", &filter.operation),
        ("oe.upstream_request_id", &filter.upstream_request_id),
    ] {
        push_text_equality(statement, column, value);
    }
    // 运维事件不持久化上游传输类型
    // 按传输类型筛选时排除此来源，避免借用无关的请求事实
    if filter.transport.is_some() {
        statement.push(" and false");
    }
    push_response_id_filter(statement, "mr.client_response_id", filter);
    push_text_equality(statement, "oe.upstream_model_id", &filter.model);
    if let Some(index) = filter.attempt_index {
        statement.push(" and oe.attempt_index = ");
        statement.push_bind(i32::try_from(index).unwrap_or(i32::MAX));
    }
    if let Some(status) = filter.status_code {
        statement.push(concat!(" and coalesce(case when (oe.operation='http_ingress' or (oe.component='admin' and oe.operation='http_request')) and pg_input_is_valid(oe.message,'jsonb')
            then case when oe.message::jsonb->>'status' ~ '^[1-5][0-9]{2}$' then (oe.message::jsonb->>'status')::integer
                 else ((",legacy_ingress!(),")->>'status')::integer end end, oe.status_code) = "));
        statement.push_bind(i32::from(status));
    }
    if let Some(search) = &filter.search {
        push_contains_search(
            statement,
            &[
                "host(mr.client_ip)",
                "mr.user_agent",
                "mr.endpoint",
                "oe.failure_kind",
                admission_kind!(),
                event_reason!(),
                "mr.requested_model_id",
                "oe.upstream_model_id",
                "oe.provider_account_name_snapshot",
                "case when oe.operation in ('http_ingress','reject') or oe.component in ('worker','health') or oe.operation='platform_billing_sync' or (oe.component='admin' and oe.operation='http_request') then oe.message end",
                budget_summary!(),
                "oe.id",
                "oe.model_request_id",
                "case when oe.component='store' and oe.operation='release_client_admission' and oe.message is json object then oe.message::json->>'correlationId' end",
                "mr.client_api_key_ref",
                "oe.provider_account_ref",
                "oe.upstream_request_id",
                "oe.provider_error_code",
            ],
            search,
        );
    }
}

fn push_range(statement: &mut QueryBuilder<Postgres>, column: &str, range: ObservabilityRange) {
    statement.push(format!(" and {column} >= "));
    statement.push_bind(range.start);
    statement.push(format!(" and {column} < "));
    statement.push_bind(range.end);
}

fn push_text_equality(
    statement: &mut QueryBuilder<Postgres>,
    column: &str,
    value: &Option<String>,
) {
    if let Some(value) = value {
        statement.push(format!(" and {column} = "));
        statement.push_bind(value.clone());
    }
}

fn push_response_id_filter(
    statement: &mut QueryBuilder<Postgres>,
    column: &str,
    filter: &OpsErrorFilter,
) {
    if let Some(value) = &filter.response_id {
        statement.push(format!(" and {column} = "));
        statement.push_bind(value.as_bytes().to_vec());
    }
}

fn push_contains_search(statement: &mut QueryBuilder<Postgres>, columns: &[&str], value: &str) {
    let pattern = literal_contains_pattern(value);
    statement.push(" and (");
    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            statement.push(" or ");
        }
        statement.push(format!("{column} like "));
        statement.push_bind(pattern.clone());
        statement.push(" escape '\\'");
    }
    statement
        .push(" or mr.client_api_key_name_snapshot ilike ")
        .push_bind(pattern)
        .push(" escape '\\'");
    statement.push(")");
}
