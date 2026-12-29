//! 账号目录的批量恢复、变更通知和限速刷新

use super::*;

// 账号清单在锁外读取；清理时保留扫描之后才完成的同账号版本交接
fn keep_scanned_scope<T>(
    scope: &CodexCatalogScope,
    scanned: &BTreeMap<CodexCatalogScope, T>,
) -> bool {
    scanned.contains_key(scope)
        || scanned.range(..scope).next_back().is_some_and(|(old, _)| {
            old.account_id == scope.account_id && old.revision < scope.revision
        })
}

fn has_newer_entry(scope: &CodexCatalogScope, entries: &Entries) -> bool {
    use std::ops::Bound::{Excluded, Unbounded};
    entries
        .range((Excluded(scope), Unbounded))
        .map(|(key, _)| key)
        .take_while(|key| key.account_id == scope.account_id)
        .any(|key| key.revision > scope.revision)
}

impl CodexCredentialCatalogService {
    /// 启动及跨实例同步只恢复已成功落库、仍匹配账号身份的目录
    pub async fn restore(&self) -> Result<(), CodexCredentialCatalogError> {
        let revision = self.state_revision()?;
        let previous = self.cached()?;
        let provider =
            ProviderKind::new("openai").map_err(|_| CodexCredentialCatalogError::Cache)?;
        let groups = self
            .repository
            .store()
            .load_account_catalogs(&provider)
            .await?;
        let entries = decode_catalogs(groups, previous.as_deref());
        let _writer = self
            .publication
            .lock()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        // 读取期间可能已手动刷新或交接了凭据，迟到的批次交给下一轮重读
        if previous.as_ref().map(Arc::as_ptr) != self.cached()?.as_ref().map(Arc::as_ptr) {
            return Ok(());
        }
        let unchanged = previous.as_ref().is_some_and(|snapshot| {
            snapshot.entries.len() == entries.len()
                && snapshot
                    .entries
                    .iter()
                    .zip(&entries)
                    .all(|((left, a), (right, b))| left == right && Arc::ptr_eq(a, b))
        });
        if !unchanged {
            self.publish(revision, entries)?;
        }
        self.cache
            .write()
            .map_err(|_| CodexCredentialCatalogError::Cache)?
            .restored_at = Some(tokio::time::Instant::now());
        Ok(())
    }

    pub(crate) fn restored_at(
        &self,
    ) -> Result<Option<tokio::time::Instant>, CodexCredentialCatalogError> {
        self.cache
            .read()
            .map(|cache| cache.restored_at)
            .map_err(|_| CodexCredentialCatalogError::Cache)
    }

    pub(super) fn state_revision(&self) -> Result<u64, CodexCredentialCatalogError> {
        self.cache
            .read()
            .map(|c| c.revision)
            .map_err(|_| CodexCredentialCatalogError::Cache)
    }

    pub async fn invalidate_accounts(
        &self,
        accounts: &[ProviderAccountId],
    ) -> Result<(), CodexCredentialCatalogError> {
        let ids = accounts.iter().collect::<BTreeSet<_>>();
        let current = self
            .repository
            .list_for_accounts(accounts)
            .await
            .inspect_err(|_| self.schedule_refresh())?;
        let previous = self.snapshot_after_cookies(&current).await?;
        let now = SystemTime::now();
        let current = current
            .iter()
            .filter(|account| eligible_catalog_account(account, now))
            .map(|account| (CodexCatalogScope::for_account(account), ()))
            .collect::<BTreeMap<_, _>>();
        let replacements = self
            .load_missing_entries(previous.as_deref(), current.keys())
            .await
            .inspect_err(|_| self.schedule_refresh())?;
        let _writer = self
            .publication
            .lock()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        let revision = {
            let mut cache = self
                .cache
                .write()
                .map_err(|_| CodexCredentialCatalogError::Cache)?;
            cache.revision = cache.revision.wrapping_add(1);
            cache.refreshes.retain(|scope, _| {
                !ids.contains(&scope.account_id) || keep_scanned_scope(scope, &current)
            });
            cache.revision
        };
        self.reconcile_entries(revision, replacements, |scope| {
            !ids.contains(&scope.account_id) || keep_scanned_scope(scope, &current)
        })?;
        self.schedule_refresh();
        Ok(())
    }

    async fn load_missing_entries<'a>(
        &self,
        previous: Option<&CodexCredentialCatalogSnapshot>,
        current: impl Iterator<Item = &'a CodexCatalogScope>,
    ) -> Result<Entries, CodexCredentialCatalogError> {
        let ids = current
            .filter(|scope| previous.is_none_or(|snapshot| !snapshot.entries.contains_key(scope)))
            .map(|scope| scope.account_id.clone())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(Entries::new());
        }
        let provider =
            ProviderKind::new("openai").map_err(|_| CodexCredentialCatalogError::Cache)?;
        self.load_scoped_entries(&provider, &ids).await
    }

    // 发布失效前，先补入数据库已验证的新版本，避免路由发现看见缺少账号模型的目录。
    fn reconcile_entries(
        &self,
        revision: u64,
        replacements: Entries,
        keep: impl Fn(&CodexCatalogScope) -> bool,
    ) -> Result<Option<Arc<CodexCredentialCatalogSnapshot>>, CodexCredentialCatalogError> {
        if self.state_revision()? != revision {
            return Err(CodexCredentialCatalogError::ConcurrentUpdate);
        }
        let latest = self.cached()?;
        if replacements.is_empty()
            && latest
                .as_ref()
                .is_none_or(|snapshot| snapshot.entries.keys().all(&keep))
        {
            return Ok(latest);
        }
        let mut entries = latest
            .as_ref()
            .map(|s| s.entries.clone())
            .unwrap_or_default();
        entries.retain(|scope, _| keep(scope));
        for (scope, entry) in replacements {
            if keep(&scope) {
                entries.entry(scope).or_insert(entry);
            }
        }
        self.publish(revision, entries)?;
        self.cached()
    }

    pub fn observe_response_etag(
        &self,
        account: &ProviderAccount,
        etag: &str,
    ) -> Result<bool, CodexCredentialCatalogError> {
        validate_response_etag(etag)?;
        let scope = CodexCatalogScope::for_account(account);
        let mut state = self
            .cache
            .write()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        let pending = state
            .refreshes
            .get(&scope)
            .and_then(|work| work.etag.as_deref());
        if pending == Some(etag) {
            return Ok(false);
        }
        if let Some(entry) = state.snapshot.as_ref().and_then(|s| s.entries.get(&scope))
            && entry.recognizes_etag(etag)
        {
            // 已收到变更时，迟到的旧标记不能覆盖待刷新版本
            if pending.is_none() && entry.etag.as_deref() == Some(etag) {
                *entry
                    .etag_confirmed_at
                    .lock()
                    .map_err(|_| CodexCredentialCatalogError::Cache)? =
                    Some(tokio::time::Instant::now());
                if state.refreshes.remove(&scope).is_some() {
                    self.retry_changed.notify_one();
                }
            }
            return Ok(false);
        }
        let work = state.refreshes.entry(scope).or_default();
        work.etag = Some(etag.to_owned());
        if work.retry.is_none() {
            self.schedule_refresh();
        }
        Ok(true)
    }

    pub(crate) fn schedule_refresh(&self) {
        self.refresh_notification.notify_one();
    }

    pub async fn wait_for_refresh(&self) {
        loop {
            // 周期任务可能正在批量登记失败，等本轮结束再读取最早期限
            let deadline = {
                let _scan = self.refresh_lock.lock().await;
                self.cache
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .refreshes
                    .values()
                    .filter_map(|work| work.retry.as_ref().map(|retry| retry.at))
                    .min()
            };
            let timer = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = self.refresh_notification.notified() => return,
                () = timer => return,
                () = self.retry_changed.notified() => {},
            }
        }
    }

    /// 只合并成功的账号；手动刷新和后台任务同时完成时，保留较新的观测
    pub(super) fn merge_observations(
        &self,
        revision: u64,
        batch: Vec<(CatalogWrite<'_>, AccountEntry)>,
    ) -> Result<(), CodexCredentialCatalogError> {
        let _writer = self
            .publication
            .lock()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        if self.state_revision()? != revision {
            return Err(CodexCredentialCatalogError::ConcurrentUpdate);
        }
        let mut entries = self
            .cached()?
            .map(|snapshot| snapshot.entries.clone())
            .unwrap_or_default();
        for (write, entry) in batch {
            let scope = write.publication_scope()?;
            if has_newer_entry(&scope, &entries) {
                continue;
            }
            if entries
                .get(&scope)
                .is_none_or(|old| old.observed_at < entry.observed_at)
            {
                entries.insert(scope, Arc::new(entry));
            }
        }
        self.publish(revision, entries)
    }

    fn publish(&self, revision: u64, entries: Entries) -> Result<(), CodexCredentialCatalogError> {
        let next =
            (!entries.is_empty()).then(|| Arc::new(CodexCredentialCatalogSnapshot::new(entries)));
        let old = self.cached()?;
        let changed = match (&old, &next) {
            (Some(a), Some(b)) => {
                a.entries.len() != b.entries.len()
                    || a.entries.iter().zip(&b.entries).any(|((sa, a), (sb, b))| {
                        sa != sb
                            || (!Arc::ptr_eq(&a.content, &b.content)
                                && a.content.digest != b.content.digest)
                    })
            }
            _ => old.is_some() != next.is_some(),
        };
        let mut cache = self
            .cache
            .write()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        if cache.revision != revision {
            return Err(CodexCredentialCatalogError::ConcurrentUpdate);
        }
        if let Some(snapshot) = &next {
            cache.refreshes.retain(|scope, work| {
                let Some(entry) = snapshot.entries.get(scope) else {
                    return true;
                };
                if old
                    .as_ref()
                    .and_then(|s| s.entries.get(scope))
                    .is_some_and(|previous| previous.observed_at >= entry.observed_at)
                {
                    return true;
                }
                // 只有该账号更新的观测能解除退避，期间到达的新 ETag 仍需对账
                let pending = work
                    .etag
                    .as_deref()
                    .is_some_and(|tag| !entry.recognizes_etag(tag));
                if work.retry.take().is_some() {
                    self.retry_changed.notify_one();
                }
                if pending {
                    self.schedule_refresh();
                }
                pending
            });
        }
        cache.snapshot = next;
        if changed {
            cache.generation = cache.generation.wrapping_add(1);
        }
        Ok(())
    }

    /// 对到期账号限速探测，逐批发布成功结果并按账号安排重试
    pub async fn refresh_catalogs(&self) -> Result<(), CodexCredentialCatalogError> {
        let _writer = self.refresh_lock.lock().await;
        // 启动时数据库暂不可用，应先重试恢复，不能把整池误判为没有历史
        if self.restored_at()?.is_none() {
            self.restore().await?;
        }
        let revision = self.state_revision()?;
        let now = SystemTime::now();
        let accounts = self.repository.list_for_provider(false).await?;
        let mut snapshot = self.snapshot_after_cookies(&accounts).await?;
        let current: BTreeMap<_, _> = accounts
            .into_iter()
            .filter(|a| eligible_catalog_account(a, now))
            .map(|a| (CodexCatalogScope::for_account(&a), a))
            .collect();
        let replacements = self
            .load_missing_entries(snapshot.as_deref(), current.keys())
            .await?;
        if !replacements.is_empty()
            || snapshot.as_ref().is_some_and(|previous| {
                previous
                    .entries
                    .keys()
                    .any(|scope| !keep_scanned_scope(scope, &current))
            })
        {
            let _writer = self
                .publication
                .lock()
                .map_err(|_| CodexCredentialCatalogError::Cache)?;
            snapshot = self.reconcile_entries(revision, replacements, |scope| {
                keep_scanned_scope(scope, &current)
            })?;
        }
        let entries = snapshot.as_ref().map(|s| &s.entries);
        let mut contents: BTreeMap<_, _> = entries
            .into_iter()
            .flat_map(BTreeMap::values)
            .map(|e| (e.content.digest, e.content.clone()))
            .collect();
        let due = {
            let mut cache = self
                .cache
                .write()
                .map_err(|_| CodexCredentialCatalogError::Cache)?;
            if cache.revision != revision {
                return Err(CodexCredentialCatalogError::ConcurrentUpdate);
            }
            cache
                .refreshes
                .retain(|scope, _| keep_scanned_scope(scope, &current));
            let instant = tokio::time::Instant::now();
            current
                .into_iter()
                .filter_map(|(scope, account)| {
                    if entries.is_some_and(|entries| has_newer_entry(&scope, entries)) {
                        return None;
                    }
                    let work = cache.refreshes.get(&scope);
                    let mode = match work {
                        Some(AccountCatalogRefresh {
                            retry: Some(retry), ..
                        }) => (retry.at <= instant).then_some(CatalogFetchMode::Recovery)?,
                        None if entries
                            .and_then(|entries| entries.get(&scope))
                            .is_some_and(|entry| entry.is_fresh(now)) =>
                        {
                            return None;
                        }
                        _ => CatalogFetchMode::Discovery,
                    };
                    let etag = work.and_then(|work| work.etag.clone());
                    Some((scope, account, etag, mode))
                })
                .collect::<Vec<_>>()
        };
        if due.is_empty() {
            return Ok(());
        }
        let client = self.discovery_client().await?;
        let mut pace = tokio::time::interval(REFRESH_SPACING);
        pace.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let starts = stream::unfold(pace, |mut clock| async move {
            clock.tick().await;
            Some(((), clock))
        });
        let fetches = stream::iter(due)
            .zip(starts)
            .map(|((scope, account, etag, mode), ())| {
                let client = &client;
                async move {
                    let result = self
                        .fetch_observation(client, &account, &scope, etag, mode)
                        .await;
                    (scope, result)
                }
            })
            .buffer_unordered(REFRESH_CONCURRENCY);
        tokio::pin!(fetches);
        let mut batch = Vec::with_capacity(PUBLICATION_BATCH);
        let mut completed = 0_usize;
        let mut cycle_error = None;
        while let Some((scope, result)) = fetches.next().await {
            match result {
                Ok((_, write, mut entry)) => {
                    entry.content = contents
                        .entry(entry.content.digest)
                        .or_insert_with(|| entry.content.clone())
                        .clone();
                    batch.push((write, entry));
                    completed += 1;
                    if completed == 1 || completed.is_multiple_of(PUBLICATION_BATCH) {
                        self.merge_observations(revision, std::mem::take(&mut batch))?;
                    }
                }
                Err(error) if error.is_account_failure() => {
                    self.defer_account(
                        revision,
                        &scope,
                        entries.and_then(|entries| entries.get(&scope)),
                        &error,
                    )?;
                }
                Err(error) => {
                    cycle_error = Some(error);
                }
            }
        }
        if !batch.is_empty() {
            self.merge_observations(revision, batch)?;
        }
        cycle_error.map_or(Ok(()), Err)
    }

    fn defer_account(
        &self,
        revision: u64,
        scope: &CodexCatalogScope,
        previous: Option<&Arc<AccountEntry>>,
        error: &CodexCredentialCatalogError,
    ) -> Result<(), CodexCredentialCatalogError> {
        let mut cache = self
            .cache
            .write()
            .map_err(|_| CodexCredentialCatalogError::Cache)?;
        if cache.revision != revision {
            return Err(CodexCredentialCatalogError::ConcurrentUpdate);
        }
        // 手动刷新可能在后台请求期间发布了新目录，迟到的失败不能恢复旧退避
        if cache
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| has_newer_entry(scope, &snapshot.entries))
        {
            return Ok(());
        }
        let latest = cache.snapshot.as_ref().and_then(|s| s.entries.get(scope));
        if latest.map(|e| e.observed_at) != previous.map(|e| e.observed_at) {
            return Ok(());
        }
        // 普通响应也能在探测期间确认旧目录仍有效
        if !cache.refreshes.contains_key(scope)
            && latest.is_some_and(|entry| entry.is_fresh(SystemTime::now()))
        {
            return Ok(());
        }
        let work = cache.refreshes.entry(scope.clone()).or_default();
        let delay = work
            .retry
            .as_ref()
            .map_or(CATALOG_FAILURE_BACKOFF_BASE, |retry| {
                (retry.delay * 2).min(CATALOG_FAILURE_BACKOFF_MAX)
            });
        work.retry = Some(CatalogRetry {
            at: tokio::time::Instant::now() + delay,
            delay,
        });
        drop(cache);
        self.retry_changed.notify_one();
        tracing::warn!(account_id = %scope.account_id, retry_after_secs = delay.as_secs(), %error, "OpenAI account catalog refresh deferred");
        Ok(())
    }
}

pub(super) fn decode_catalogs(
    groups: Vec<StoredAccountCatalog>,
    previous: Option<&CodexCredentialCatalogSnapshot>,
) -> Entries {
    use sha2::{Digest, Sha256};
    let known: BTreeMap<_, _> = previous
        .iter()
        .flat_map(|snapshot| snapshot.sources.iter())
        .map(|(content, _)| (content.digest, content))
        .collect();
    let mut entries = Entries::new();
    for group in groups {
        let digest: [u8; 32] = Sha256::digest(&group.document).into();
        let content = match known.get(&digest) {
            Some(existing) => Arc::clone(existing),
            None => match CodexModelCatalogSnapshot::restore(&group.document) {
                Ok(decoded) => Arc::new(CatalogContent::new(decoded)),
                Err(error) => {
                    tracing::warn!(%error,"OpenAI stored model catalog is invalid");
                    continue;
                }
            },
        };
        for source in group.accounts {
            let api_key =
                source.authentication_kind == crate::credential::CODEX_AUTHENTICATION_KIND_API_KEY;
            let a = source.observation;
            let scope = CodexCatalogScope {
                account_id: a.account_id,
                revision: a.revision,
                plan: a
                    .plan
                    .map(|p| p.trim().to_ascii_lowercase())
                    .filter(|p| !p.is_empty()),
            };
            // PG 保留微秒精度，同一次观测需保留进程内的 ETag 确认时间和去重标记
            let entry = match previous.and_then(|s| s.entries.get(&scope)) {
                Some(old)
                    if old.api_key == api_key
                        && old.observed_at >= a.observed_at
                        && old.content.digest == digest
                        && old.etag == a.etag =>
                {
                    Arc::clone(old)
                }
                _ => Arc::new(AccountEntry {
                    api_key,
                    observed_at: a.observed_at,
                    content: content.clone(),
                    etag: a.etag,
                    trigger_etag: None,
                    etag_confirmed_at: Default::default(),
                }),
            };
            entries.insert(scope, entry);
        }
    }
    entries
}
