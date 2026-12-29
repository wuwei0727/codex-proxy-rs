//! 验证慢结算隔离、待结算额度、幂等重试和后台写入生命周期

use std::{num::NonZeroUsize, sync::Arc, time::Duration};

use gateway_admin::{
    model::client_keys::{
        ClientKeyBudgetMutationOrigin, ClientKeyBudgetPeriod, ResetClientKeyBudget,
    },
    ports::store::ClientKeyStore as _,
};
use gateway_core::{
    engine::budget::ClientBudgetPort,
    lifecycle::CancellationToken,
    task::{DaemonTask, WorkerDaemonContext},
};
use gateway_store::postgres::{
    BufferedClientBudgetStore, ClientBudgetWriter, PgAdminClientKeyStore, PgClientBudgetStore,
};

use super::super::TestDatabase;
use super::{charge, context, initial_revision, key_id, seed, status};

fn buffered(pool: sqlx::PgPool) -> (BufferedClientBudgetStore, Arc<ClientBudgetWriter>) {
    let (store, writer) = BufferedClientBudgetStore::new(
        PgClientBudgetStore::new(pool),
        Arc::new(crate::RecordingDiagnostics::default()),
    );
    (store, Arc::new(writer))
}

async fn wait_for_writes(context: &WorkerDaemonContext, expected: u64) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let completed = context.completed_cycles();
            if completed >= expected {
                break;
            }
            context.progress_since(completed).await;
        }
    })
    .await
    .expect("background budget writes must complete");
}

async fn drain(writer: &ClientBudgetWriter) {
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    writer
        .run(WorkerDaemonContext::new(cancellation))
        .await
        .unwrap();
}

#[tokio::test]
async fn slow_settlement_does_not_block_receipt_or_concurrent_admission() {
    let Some(database) = TestDatabase::create("budget_buffer_slow").await else {
        return;
    };
    let direct = PgClientBudgetStore::new(database.pool.clone());
    for (key, daily) in [("allowed", "10"), ("exhausted", "1")] {
        seed(&database, key, daily, "0").await;
        direct.admit(key_id(key), initial_revision()).await.unwrap();
    }
    // 控制连接独立于数据面连接池，保证测试只阻塞结算所需行锁
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect_with((*database.pool.connect_options()).clone())
        .await
        .unwrap();
    let (store, writer) = buffered(pool.clone());
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("select id from client_api_keys for update")
        .fetch_all(&mut *blocker)
        .await
        .unwrap();
    for key in ["allowed", "exhausted"] {
        let fee = charge(key, key, "1.25");
        tokio::time::timeout(Duration::from_millis(250), async {
            store.settle(fee.clone()).await.unwrap();
            store.settle(fee).await.unwrap();
        })
        .await
        .expect("completion must only enqueue, including duplicate receipts");
    }
    let worker_context = WorkerDaemonContext::new(CancellationToken::new());
    let running_context = worker_context.clone();
    let task = tokio::spawn(async move { writer.run(running_context).await });
    // 行锁直到准入断言结束才释放，等待行锁会被准入自身的一秒期限判为失败
    // 不给整组请求另设更短的期限，避免把连接建立和并发调度耗时误判为锁等待
    for result in futures::future::join_all(
        (0..4).map(|_| store.admit(key_id("allowed"), initial_revision())),
    )
    .await
    {
        result.expect("admission must not wait for settlement row locks");
    }
    let error = store
        .admit(key_id("exhausted"), initial_revision())
        .await
        .unwrap_err();
    assert_eq!(error.client_error_code(), Some("key_daily_budget_exceeded"));
    let before: i64 = sqlx::query_scalar("select count(*) from client_api_key_charge_events")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(before, 0);
    blocker.commit().await.unwrap();
    wait_for_writes(&worker_context, 2).await;
    worker_context.cancellation().cancel();
    task.await.unwrap().unwrap();
    assert_eq!(
        status(&database, "allowed")
            .await
            .daily_used_usd
            .canonical(),
        "1.25"
    );
    assert_eq!(
        status(&database, "exhausted")
            .await
            .daily_used_usd
            .canonical(),
        "1.25"
    );
    pool.close().await;
    database.close().await;
}

#[tokio::test]
async fn pending_cost_respects_committed_ids_and_manual_reset_boundaries() {
    let Some(database) = TestDatabase::create("budget_buffer_reset").await else {
        return;
    };
    seed(&database, "key", "2", "0").await;
    let direct = PgClientBudgetStore::new(database.pool.clone());
    let (store, writer) = buffered(database.pool.clone());
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    let committed = charge("key", "committed", "1.25");
    store.settle(committed.clone()).await.unwrap();
    direct.settle(committed).await.unwrap();
    // 模拟提交成功、队列尚未移除，金额不能按 2.5 重复计算
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    store
        .settle(charge("key", "before-reset", "3"))
        .await
        .unwrap();
    assert_eq!(
        store
            .admit(key_id("key"), initial_revision())
            .await
            .unwrap_err()
            .client_error_code(),
        Some("key_daily_budget_exceeded")
    );
    PgAdminClientKeyStore::new(database.pool.clone())
        .reset_client_key_budget(
            ResetClientKeyBudget {
                id: key_id("key"),
                period: ClientKeyBudgetPeriod::All,
            },
            ClientKeyBudgetMutationOrigin::Admin,
            &context(),
        )
        .await
        .unwrap();
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    store
        .settle(charge("key", "after-reset", "2.5"))
        .await
        .unwrap();
    assert_eq!(
        store
            .admit(key_id("key"), initial_revision())
            .await
            .unwrap_err()
            .client_error_code(),
        Some("key_daily_budget_exceeded")
    );
    drain(&writer).await;
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "2.5"
    );
    assert_eq!(
        status(&database, "key").await.weekly_used_usd.canonical(),
        "2.5"
    );
    database.close().await;
}

#[tokio::test]
async fn failed_write_retains_cost_and_retries_without_another_request() {
    let Some(database) = TestDatabase::create("budget_buffer_retry").await else {
        return;
    };
    seed(&database, "key", "1", "0").await;
    let (store, writer) = buffered(database.pool.clone());
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    sqlx::raw_sql(
        "create sequence write_attempts;
        create function reject_budget_update() returns trigger language plpgsql as $$ begin
            perform nextval('write_attempts');
            raise exception 'injected settlement failure';
        end $$;
        create trigger reject_budget_update before update on client_api_key_budget_windows
            for each row execute function reject_budget_update();",
    )
    .execute(&database.pool)
    .await
    .unwrap();
    for (request, amount) in [("retry-a", "0.25"), ("retry-b", "0.5"), ("retry-c", "0.5")] {
        store.settle(charge("key", request, amount)).await.unwrap();
    }
    writer
        .run(WorkerDaemonContext::new(CancellationToken::new()))
        .await
        .unwrap_err();
    for result in
        futures::future::join_all((0..4).map(|_| store.admit(key_id("key"), initial_revision())))
            .await
    {
        assert_eq!(
            result.unwrap_err().client_error_code(),
            Some("key_daily_budget_exceeded")
        );
    }
    let attempts: i64 = sqlx::query_scalar("select last_value from write_attempts")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(attempts, 1, "admission never retries writes");
    let rows: i64 = sqlx::query_scalar("select count(*) from client_api_key_charge_events")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "the entire batch rolls back");
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "0"
    );
    sqlx::query("drop trigger reject_budget_update on client_api_key_budget_windows")
        .execute(&database.pool)
        .await
        .unwrap();
    let worker_context = WorkerDaemonContext::new(CancellationToken::new());
    let running_context = worker_context.clone();
    let task = tokio::spawn(async move { writer.run(running_context).await });
    wait_for_writes(&worker_context, 1).await;
    worker_context.cancellation().cancel();
    task.await.unwrap().unwrap();
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "1.25"
    );
    database.close().await;
}

#[tokio::test]
async fn shutdown_keeps_draining_other_keys_after_one_key_fails() {
    let Some(database) = TestDatabase::create("budget_buffer_drain").await else {
        return;
    };
    let (store, writer) = buffered(database.pool.clone());
    for key in ["broken", "healthy"] {
        seed(&database, key, "1", "0").await;
        store.admit(key_id(key), initial_revision()).await.unwrap();
        store.settle(charge(key, key, "0.25")).await.unwrap();
    }
    sqlx::raw_sql(
        "create function reject_one_budget() returns trigger language plpgsql as $$ begin
            raise exception 'injected settlement failure';
        end $$;
        create trigger reject_one_budget before update on client_api_key_budget_windows
            for each row when (new.client_api_key_id = 'broken') execute function reject_one_budget();",
    )
    .execute(&database.pool)
    .await
    .unwrap();
    let stop = CancellationToken::new();
    stop.cancel();
    writer
        .run(WorkerDaemonContext::new(stop))
        .await
        .unwrap_err();
    assert_eq!(
        status(&database, "healthy")
            .await
            .daily_used_usd
            .canonical(),
        "0.25"
    );
    assert_eq!(
        status(&database, "broken").await.daily_used_usd.canonical(),
        "0"
    );

    sqlx::query("drop trigger reject_one_budget on client_api_key_budget_windows")
        .execute(&database.pool)
        .await
        .unwrap();
    drain(&writer).await;
    assert_eq!(
        status(&database, "broken").await.daily_used_usd.canonical(),
        "0.25"
    );
    assert_eq!(
        status(&database, "healthy")
            .await
            .daily_used_usd
            .canonical(),
        "0.25"
    );
    database.close().await;
}

#[tokio::test]
async fn cancelled_writer_requeues_inflight_cost_for_shutdown_drain() {
    let Some(database) = TestDatabase::create("budget_buffer_cancel").await else {
        return;
    };
    seed(&database, "key", "0", "0").await;
    let name = format!("budget_cancel_{}", uuid::Uuid::new_v4().simple());
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with(
            (*database.pool.connect_options())
                .clone()
                .application_name(&name),
        )
        .await
        .unwrap();
    let (store, writer) = buffered(pool.clone());
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("select id from client_api_keys for update")
        .fetch_all(&mut *blocker)
        .await
        .unwrap();
    store
        .settle(charge("key", "cancelled", "0.75"))
        .await
        .unwrap();
    let running = writer.clone();
    let task = tokio::spawn(async move {
        running
            .run(WorkerDaemonContext::new(CancellationToken::new()))
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let blocked: bool = sqlx::query_scalar("select exists(select 1 from pg_stat_activity where application_name=$1 and wait_event_type='Lock')")
                .bind(&name).fetch_one(&database.pool).await.unwrap();
            if blocked { break; }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    blocker.commit().await.unwrap();
    drain(&writer).await;
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "0.75"
    );
    pool.close().await;
    database.close().await;
}

#[tokio::test]
async fn full_queue_rejects_new_admission_but_keeps_already_completed_costs() {
    let Some(database) = TestDatabase::create("budget_buffer_full").await else {
        return;
    };
    for key in ["key", "other"] {
        seed(&database, key, "0", "0").await;
    }
    let (store, writer) = BufferedClientBudgetStore::with_capacity(
        PgClientBudgetStore::new(database.pool.clone()),
        NonZeroUsize::new(2).unwrap(),
        Arc::new(crate::RecordingDiagnostics::default()),
    );
    for (i, (key, amount)) in [("key", "1"), ("other", "0.25"), ("key", "2")]
        .into_iter()
        .enumerate()
    {
        store
            .settle(charge(key, &format!("fee-{i}"), amount))
            .await
            .unwrap();
    }
    assert_eq!(
        store
            .admit(key_id("key"), initial_revision())
            .await
            .unwrap_err()
            .client_error_code(),
        Some("key_budget_unavailable")
    );
    drain(&writer).await;
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "3"
    );
    assert_eq!(
        status(&database, "other").await.daily_used_usd.canonical(),
        "0.25"
    );
    database.close().await;
}

#[tokio::test]
async fn stalled_budget_read_has_a_total_admission_deadline() {
    let Some(database) = TestDatabase::create("budget_buffer_deadline").await else {
        return;
    };
    seed(&database, "key", "0", "0").await;
    let (store, _writer) = buffered(database.pool.clone());
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("lock table client_api_keys in access exclusive mode")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let error = tokio::time::timeout(
        Duration::from_millis(1_500),
        store.admit(key_id("key"), initial_revision()),
    )
    .await
    .expect("budget query must have a total deadline")
    .unwrap_err();
    assert_eq!(error.client_error_code(), Some("key_budget_unavailable"));
    let mut recovery = store.admit(key_id("key"), initial_revision());
    assert!(futures::poll!(&mut recovery).is_pending());
    let denied = store.register(
        key_id("key"),
        charge("key", "probe", "0").request_id,
        initial_revision(),
    );
    let std::task::Poll::Ready(Err(error)) = futures::poll!(denied) else {
        panic!("new registration must not wait behind a stalled recovery");
    };
    assert_eq!(error.client_error_code(), Some("key_budget_unavailable"));
    drop(recovery);
    blocker.rollback().await.unwrap();
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    for result in
        futures::future::join_all((0..4).map(|_| store.admit(key_id("key"), initial_revision())))
            .await
    {
        result.unwrap();
    }
    database.close().await;
}

#[tokio::test]
async fn a_locked_budget_window_does_not_block_other_keys_after_timeout() {
    let Some(database) = TestDatabase::create("budget_window_blocked").await else {
        return;
    };
    for key in ["locked", "free"] {
        seed(&database, key, "1", "0").await;
    }
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(4)
        .connect_with((*database.pool.connect_options()).clone())
        .await
        .unwrap();
    let (store, _writer) = buffered(pool.clone());
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("select id from client_api_keys where id='locked' for update")
        .fetch_one(&mut *blocker)
        .await
        .unwrap();
    let blocked = || store.admit(key_id("locked"), initial_revision());
    assert_eq!(
        blocked().await.unwrap_err().client_error_code(),
        Some("key_budget_unavailable")
    );
    let mut retry = blocked();
    assert!(futures::poll!(&mut retry).is_pending());
    store
        .admit(key_id("free"), initial_revision())
        .await
        .unwrap();
    blocker.rollback().await.unwrap();
    retry.await.unwrap();
    pool.close().await;
    database.close().await;
}

#[tokio::test]
async fn journal_restores_pending_and_ignores_already_committed_cost() {
    let Some(database) = TestDatabase::create("budget_journal").await else {
        return;
    };
    seed(&database, "key", "1", "0").await;
    let dir = tempfile::tempdir().unwrap();
    let (mut first, writer) = buffered(database.pool.clone());
    first.restore_journal(dir.path().to_owned()).await.unwrap();
    first
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    let paid = charge("key", "paid", "0.45");
    first.settle(paid.clone()).await.unwrap();
    first.settle(charge("key", "pending", "0.6")).await.unwrap();
    PgClientBudgetStore::new(database.pool.clone())
        .settle(paid)
        .await
        .unwrap();
    drop(first);
    drop(writer);
    let (mut restored, writer) = buffered(database.pool.clone());
    restored
        .restore_journal(dir.path().to_owned())
        .await
        .unwrap();
    assert_eq!(
        restored
            .admit(key_id("key"), initial_revision())
            .await
            .unwrap_err()
            .client_error_code(),
        Some("key_daily_budget_exceeded")
    );
    drain(&writer).await;
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "1.05"
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while dir.path().read_dir().unwrap().next().is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    database.close().await;
}

#[tokio::test]
async fn lock_timeout_and_split_retry_share_one_recovered_incident() {
    let Some(database) = TestDatabase::create("budget_incident").await else {
        return;
    };
    seed(&database, "key", "10", "0").await;
    let diagnostics = Arc::new(crate::RecordingDiagnostics::default());
    let (store, writer) = BufferedClientBudgetStore::new(
        PgClientBudgetStore::new(database.pool.clone()),
        diagnostics.clone(),
    );
    store
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("select id from client_api_keys for update")
        .fetch_all(&mut *blocker)
        .await
        .unwrap();
    for name in ["a", "b", "c"] {
        store.settle(charge("key", name, "0.25")).await.unwrap();
    }
    let error = writer
        .run(WorkerDaemonContext::new(CancellationToken::new()))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "budget_settlement_failed");
    blocker.rollback().await.unwrap();
    drain(&writer).await;
    let events = std::mem::take(&mut *diagnostics.0.lock().unwrap());
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].incident_id, events[1].incident_id);
    let failed: serde_json::Value = serde_json::from_str(&events[0].message).unwrap();
    assert_eq!(failed["reason"], "budget_lock_timeout");
    assert_eq!(failed["stage"], "lock_key");
    assert_eq!(failed["batchSize"], 3);
    assert_eq!(failed["amountUsd"], "0.75");
    assert!(failed["recoveredAt"].is_null());
    let success: serde_json::Value = serde_json::from_str(&events[1].message).unwrap();
    assert!(success["recoveredAt"].is_string());
    assert_eq!(success["retryCount"], 2);
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "0.75"
    );
    use gateway_core::diagnostics::OperationalDiagnostics;
    let repo = crate::postgres::execution_store(&database.pool);
    for event in events.into_iter().rev() {
        repo.record_failure(event).await.unwrap();
    }
    let messages: Vec<String> = sqlx::query_scalar(
        "select message from ops_events where failure_kind='budget_unavailable'",
    )
    .fetch_all(&database.pool)
    .await
    .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&messages[0]).unwrap(),
        success
    );
    database.close().await;
}

#[tokio::test]
async fn pool_and_write_timeouts_keep_the_same_charge_until_commit() {
    let Some(database) = TestDatabase::create("budget_deadlines").await else {
        return;
    };
    seed(&database, "key", "10", "0").await;
    let diagnostics = Arc::new(crate::RecordingDiagnostics::default());
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(1))
        .connect_with((*database.pool.connect_options()).clone())
        .await
        .unwrap();
    let (store, writer) =
        BufferedClientBudgetStore::new(PgClientBudgetStore::new(pool.clone()), diagnostics.clone());
    let held = pool.acquire().await.unwrap();
    store.settle(charge("key", "slow", "0.25")).await.unwrap();
    writer
        .run(WorkerDaemonContext::new(CancellationToken::new()))
        .await
        .unwrap_err();
    drop(held);
    sqlx::raw_sql("create function slow_insert() returns trigger language plpgsql as $$ begin perform pg_sleep(6); return new; end $$;
        create trigger slow_insert before insert on client_api_key_charge_events for each row execute function slow_insert();").execute(&database.pool).await.unwrap();
    writer
        .run(WorkerDaemonContext::new(CancellationToken::new()))
        .await
        .unwrap_err();
    sqlx::query("drop trigger slow_insert on client_api_key_charge_events")
        .execute(&database.pool)
        .await
        .unwrap();
    drain(&writer).await;
    let events = std::mem::take(&mut *diagnostics.0.lock().unwrap());
    let facts = events
        .iter()
        .map(|e| serde_json::from_str::<serde_json::Value>(&e.message).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(facts.len(), 3);
    assert_eq!(facts[0]["reason"], "budget_pool_timeout");
    assert_eq!(facts[1]["reason"], "budget_write_timeout");
    assert_eq!(facts[1]["stage"], "insert_charges");
    assert_eq!(facts[2]["retryCount"], 2);
    assert_eq!(facts[2]["failureCount"], 2);
    assert!(facts[2]["recoveredAt"].is_string());
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "0.25"
    );
    pool.close().await;
    database.close().await;
}

#[tokio::test]
async fn charged_requests_repair_missing_and_interrupted_logs_without_rebilling() {
    use gateway_core::engine::{ExecutionStore, budget::ChargeObservation};
    use std::time::SystemTime;
    let Some(database) = TestDatabase::create("charged_repair").await else {
        return;
    };
    seed(&database, "key", "10", "0").await;
    let dir = tempfile::tempdir().unwrap();
    let (mut first, writer) = buffered(database.pool.clone());
    first.restore_journal(dir.path().to_owned()).await.unwrap();
    first
        .admit(key_id("key"), initial_revision())
        .await
        .unwrap();
    let repo =
        crate::postgres::execution_store(&database.pool).with_charge_journal(dir.path().to_owned());
    let now = SystemTime::now();
    for name in ["absent", "running", "interrupted", "mismatch", "complete"] {
        let mut fee = charge("key", name, "0.75");
        fee.completed_at = now;
        fee.observation = Some(Arc::new(ChargeObservation {
            started_at: now - Duration::from_secs(1),
            config_revision: 1,
            protocol: "openai".into(),
            endpoint: "/v1/responses".into(),
            operation: "generate".into(),
            client_transport: "http_sse".into(),
            requested_model: Some("coding".into()),
            request_kind: None,
            compact: false,
            routing_scope: "all".into(),
            group_refs: vec![],
            group_names: vec![],
            provider_kind: "openai".into(),
            provider_account_ref: Some("acct".into()),
            upstream_model: Some("model".into()),
            upstream_transport: "websocket".into(),
            attempt_count: 2,
            send_state: "sent".into(),
            outcome: "succeeded".into(),
            client_status: Some(200),
            upstream_status: Some(200),
            service_tier: None,
            error_kind: None,
            image_requested: false,
            image_succeeded: None,
            latency_ms: Some(1000),
            usage: gateway_core::metering::Usage {
                total_tokens: Some(80),
                ..Default::default()
            },
            cost_source: "provider_reported".into(),
            cost_amount: Some("0.5".into()),
            cost_currency: Some("USD".into()),
        }));
        if matches!(name, "running" | "interrupted" | "complete") {
            let mut request = super::super::execution::accepted_request(fee.request_id.as_str());
            request.client_api_key_ref = key_id("key");
            request.started_at = now - Duration::from_secs(1);
            request.deadline_at = (now + Duration::from_secs(3600)).into();
            repo.create_model_request(request.clone()).await.unwrap();
            if name == "complete" {
                repo.finalize_model_request(super::super::execution::early_failure(&request))
                    .await
                    .unwrap();
            }
        }
        first.settle(fee).await.unwrap();
    }
    // 首次进程退出时只有待结算凭据，恢复时不依赖原内存队列
    drop(first);
    drop(writer);
    let (mut restored, writer) = buffered(database.pool.clone());
    restored
        .restore_journal(dir.path().to_owned())
        .await
        .unwrap();
    drain(&writer).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while dir
            .path()
            .read_dir()
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|e| e == "repair"))
            .count()
            != 5
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    sqlx::raw_sql("update model_request_leases set lease_expires_at=(select started_at from model_requests where id='req_interrupted') where request_id='req_interrupted';
        update client_api_key_charge_events set amount_usd=0.74 where request_id='req_mismatch'").execute(&database.pool).await.unwrap();
    repo.recover_expired(now).await.unwrap();
    let before: i64 =
        sqlx::query_scalar("select count(*) from model_requests where id='req_absent'")
            .fetch_one(&database.pool)
            .await
            .unwrap();
    assert_eq!(before, 0);
    // 模拟对账本身写库失败，整批需要保留，已结算金额不得再次累计
    sqlx::raw_sql("create function fail_repair() returns trigger language plpgsql as $$ begin raise exception 'temporary failure'; end $$;
        create trigger fail_repair before insert on model_requests for each row execute function fail_repair();")
        .execute(&database.pool).await.unwrap();
    assert!(
        repo.recover_expired(now + Duration::from_secs(60))
            .await
            .is_err()
    );
    assert_eq!(dir.path().read_dir().unwrap().count(), 5);
    sqlx::query("drop trigger fail_repair on model_requests")
        .execute(&database.pool)
        .await
        .unwrap();
    for _ in 0..2 {
        repo.recover_expired(now + Duration::from_secs(60))
            .await
            .unwrap();
    }
    let rows:Vec<String>=sqlx::query_scalar(
        "select id from model_request_observations where outcome='succeeded' and total_tokens=80
         and cost_amount=0.5 and provider_account_ref='acct' and attempt_count=2 and client_status_code=200 order by id"
    ).fetch_all(&database.pool).await.unwrap();
    assert_eq!(rows, ["req_absent", "req_interrupted", "req_running"]);
    let outcome: String =
        sqlx::query_scalar("select outcome from model_requests where id='req_complete'")
            .fetch_one(&database.pool)
            .await
            .unwrap();
    assert_eq!(outcome, "failed");
    assert_eq!(
        status(&database, "key").await.daily_used_usd.canonical(),
        "3.75"
    );
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    // 匹配失败时保留凭据。即使此后修正了流水，也不能恢复保留期外的记录
    sqlx::raw_sql(
        "update client_api_key_charge_events set amount_usd=0.75 where request_id='req_mismatch';
                   update runtime_settings set usage_retention_days=7 where id=1",
    )
    .execute(&database.pool)
    .await
    .unwrap();
    repo.recover_expired(now + Duration::from_secs(8 * 86400))
        .await
        .unwrap();
    let missing: bool = sqlx::query_scalar(
        "select not exists(select 1 from model_requests where id='req_mismatch')",
    )
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert!(missing);
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    database.close().await;
}
