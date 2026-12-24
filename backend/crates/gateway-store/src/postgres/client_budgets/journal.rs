//! 单副本运行时的待结算凭据，按部署隔离，仅保存正费用和补写请求记录所需的最小事实

use gateway_core::{
    engine::{ModelRequestId, budget::ClientBudgetCharge},
    policy::ClientApiKeyId,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

#[derive(serde::Serialize, serde::Deserialize)]
struct Receipt {
    #[serde(default)]
    observation: Option<std::sync::Arc<gateway_core::engine::budget::ChargeObservation>>,
    key: String,
    request: String,
    amount: String,
    completed_at: SystemTime,
}

pub(super) fn save(dir: &Path, charge: &ClientBudgetCharge) -> io::Result<PathBuf> {
    let id = Uuid::now_v7();
    let tmp = dir.join(format!("{id}.tmp"));
    let path = dir.join(format!("{id}.json"));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        serde_json::to_writer(
            &mut file,
            &Receipt {
                observation: charge.observation.clone(),
                key: charge.key_id.as_str().to_owned(),
                request: charge.request_id.as_str().to_owned(),
                amount: charge.amount_usd.canonical(),
                completed_at: charge.completed_at,
            },
        )?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &path)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    Ok(path)
}

pub(super) fn load(dir: &Path) -> io::Result<Vec<(ClientBudgetCharge, PathBuf)>> {
    fs::create_dir_all(dir)?;
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|e| e == "json") {
            paths.push(entry.path());
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let invalid = || io::Error::from(io::ErrorKind::InvalidData);
            let receipt: Receipt = serde_json::from_reader(fs::File::open(&path)?)?;
            let charge = ClientBudgetCharge {
                observation: receipt.observation,
                key_id: ClientApiKeyId::new(receipt.key).map_err(|_| invalid())?,
                request_id: ModelRequestId::new(receipt.request).map_err(|_| invalid())?,
                amount_usd: receipt.amount.parse().map_err(|_| invalid())?,
                completed_at: receipt.completed_at,
            };
            Ok((charge, path))
        })
        .collect()
}

pub(super) fn committed(paths: Vec<(PathBuf, bool)>) {
    if !paths.is_empty() {
        tokio::task::spawn_blocking(move || {
            for (path, has_snapshot) in paths {
                // 只有预算提交确认后才转入对账，进程中断留下的 json 仍由原有幂等结算接管
                let result = if has_snapshot {
                    fs::rename(&path, path.with_extension("repair"))
                } else {
                    fs::remove_file(path)
                };
                if let Err(error) = result {
                    tracing::warn!(%error,"已结算的本地凭据清理失败，重启时将按请求 ID 去重");
                }
            }
        });
    }
}

fn repair_io(error: impl std::error::Error + Send + Sync + 'static) -> crate::StoreError {
    crate::StoreError::InvalidData {
        entity: "request recovery journal",
        message: "cannot access charge observations".into(),
        source: Some(gateway_core::error::ErrorSource::new(error)),
    }
}

fn read_batch(batch: Vec<PathBuf>) -> io::Result<Vec<(PathBuf, String, serde_json::Value)>> {
    let mut entries = Vec::new();
    for path in batch {
        let file = fs::File::open(&path)?;
        let receipt: Receipt = match serde_json::from_reader(file) {
            Ok(receipt) => receipt,
            Err(e) if e.is_io() => return Err(e.into()),
            Err(_) => {
                fs::rename(&path, path.with_extension("invalid"))?;
                tracing::error!(file=?path.file_name(),"对账凭据损坏，已隔离保留");
                continue;
            }
        };
        let Some(facts) = receipt.observation else {
            fs::rename(&path, path.with_extension("invalid"))?;
            tracing::error!(file=?path.file_name(),"对账凭据缺少终态，已隔离保留");
            continue;
        };
        // 与 SQLx 绑定 SystemTime 时的 PostgreSQL 微秒精度一致
        let timestamp = |time: SystemTime| {
            chrono::DateTime::<chrono::Utc>::from(time)
                .to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
        };
        let row = serde_json::json!({
            "id": receipt.request, "key_id": receipt.key, "amount": receipt.amount,
            "completed": timestamp(receipt.completed_at),
            "started": timestamp(facts.started_at), "facts": facts
        });
        entries.push((path, receipt.request, row));
    }
    Ok(entries)
}

/// 每轮有界扫描，正常终态只清理凭据，SQL 失败或任务中断保留文件供下轮重试
pub(in crate::postgres) async fn repair_requests(
    pool: &sqlx::PgPool,
    dir: &Path,
    now: chrono::DateTime<chrono::Utc>,
) -> crate::StoreResult<()> {
    let dir = dir.to_owned();
    let paths = tokio::task::spawn_blocking(move || -> io::Result<_> {
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "repair")
                && entry.file_type()?.is_file()
            {
                paths.push(entry.path());
            }
        }
        paths.sort_unstable();
        paths.truncate(4096);
        Ok(paths)
    })
    .await
    .map_err(repair_io)?
    .map_err(repair_io)?;
    for chunk in paths.chunks(128) {
        let batch = chunk.to_vec();
        let entries = tokio::task::spawn_blocking(move || read_batch(batch))
            .await
            .map_err(repair_io)?
            .map_err(repair_io)?;
        if entries.is_empty() {
            continue;
        }
        let rows = entries.iter().map(|(_, _, row)| row).collect::<Vec<_>>();
        let confirmed = sqlx::query_as::<_, (String, bool)>(include_str!("repair.sql"))
            .bind(sqlx::types::Json(rows))
            .bind(now)
            .fetch_all(pool)
            .await
            .map_err(|source| {
                crate::postgres_unavailable("restore charged model requests", source)
            })?;
        let ids = confirmed
            .into_iter()
            .map(|(id, repaired)| {
                if repaired {
                    tracing::warn!(request_id=%id,"已按结算凭据补写请求终态");
                }
                id
            })
            .collect::<std::collections::BTreeSet<_>>();
        tokio::task::spawn_blocking(move || -> io::Result<()> {
            for (path, id, _) in entries {
                if ids.contains(&id) {
                    fs::remove_file(path)?;
                } else if path
                    .metadata()?
                    .modified()?
                    .elapsed()
                    .is_ok_and(|age| age >= std::time::Duration::from_secs(3600))
                {
                    // 判定窗口内的正常延迟继续等待，长期不匹配不能永久挤占前一批
                    fs::rename(&path, path.with_extension("unmatched"))?;
                    tracing::error!(request_id=%id,"流水与补写凭据无法核对，已隔离等待核查");
                }
            }
            Ok(())
        })
        .await
        .map_err(repair_io)?
        .map_err(repair_io)?;
    }
    Ok(())
}
