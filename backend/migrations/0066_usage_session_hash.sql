-- 兼容协议只记录按客户端 Key 隔离的显式会话摘要，旧请求保持空值。
alter table model_requests add column usage_session_hash varchar(64);
