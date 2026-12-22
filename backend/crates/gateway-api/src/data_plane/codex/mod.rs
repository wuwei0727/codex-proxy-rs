//! Codex 客户端的目录投影与请求身份扩展

mod catalog;
mod request;

pub(crate) use catalog::{model_catalog, response_catalog_etag};
pub(crate) use request::CodexRequestHeaders;

pub(super) fn response_header(
    header: &gateway_core::event::ProviderResponseHeader,
    catalog_etag: Option<&str>,
) -> gateway_core::engine::middleware::MiddlewareHeader {
    let value = match catalog_etag {
        Some(etag) if header.name().eq_ignore_ascii_case("x-models-etag") => {
            bytes::Bytes::copy_from_slice(etag.as_bytes())
        }
        _ => header.value().clone(),
    };
    gateway_core::engine::middleware::MiddlewareHeader::new(header.name(), value)
}
