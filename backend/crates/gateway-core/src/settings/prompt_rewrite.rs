//! 按目标上游索引并共享已编译规则，按配置顺序匹配系统提示词开头

use crate::identity::ProviderKind;
use gateway_protocol::prompt_rewrite::{SizeLimitExceeded, encoded_size};
use regex_automata::{
    Anchored, Input,
    meta::{BuildError, Regex},
    util::interpolate,
};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptMatchMode {
    Prefix,
    Regex,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptRewriteRule {
    #[serde(deserialize_with = "nonempty_name")]
    name: String,
    #[serde(default)]
    providers: BTreeSet<ProviderKind>,
    match_mode: PromptMatchMode,
    pattern: PromptPattern,
    replacement: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
struct PromptPattern {
    #[serde(deserialize_with = "nonempty_pattern")]
    text: String,
    // API、管理用例和持久化边界校验同一份不可变规则时，共用编译结果
    #[serde(skip)]
    regex: OnceLock<Result<Arc<Regex>, Box<BuildError>>>,
}

impl PromptPattern {
    fn regex(&self) -> Result<&Arc<Regex>, Box<BuildError>> {
        self.regex
            .get_or_init(|| Regex::new(&self.text).map(Arc::new).map_err(Box::new))
            .as_ref()
            .map_err(Clone::clone)
    }
}

impl PartialEq for PromptPattern {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for PromptPattern {}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptRewritePreviewRequest {
    pub rule: PromptRewriteRule,
    pub text: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PromptRewritePreviewResult {
    pub matched: bool,
    pub output: String,
}

pub const DEFAULT_OUTPUT_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PromptRewritePreviewError {
    #[error(transparent)]
    InvalidRegex(#[from] Box<BuildError>),
    #[error(transparent)]
    TooLarge(#[from] SizeLimitExceeded),
}

impl PromptRewriteRule {
    fn compile(&self) -> Result<CompiledRule, Box<BuildError>> {
        Ok(CompiledRule {
            matcher: match self.match_mode {
                PromptMatchMode::Prefix => Matcher::Prefix(self.pattern.text.clone()),
                PromptMatchMode::Regex if self.replacement.contains('$') => {
                    Matcher::RegexCaptures(Arc::clone(self.pattern.regex()?))
                }
                PromptMatchMode::Regex => Matcher::Regex(Arc::clone(self.pattern.regex()?)),
            },
            replacement: self.replacement.clone(),
        })
    }

    pub fn validate(&self) -> Result<(), Box<BuildError>> {
        if self.match_mode == PromptMatchMode::Regex {
            self.pattern.regex()?;
        }
        Ok(())
    }

    pub fn preview(
        &self,
        text: &str,
    ) -> Result<PromptRewritePreviewResult, PromptRewritePreviewError> {
        let compiled = self.compile()?;
        let changed = compiled.replace_prefix(text, DEFAULT_OUTPUT_LIMIT)?;
        let matched = changed.is_some();
        let output = changed.unwrap_or(Cow::Borrowed(text));
        encoded_size(&output, DEFAULT_OUTPUT_LIMIT)?;
        Ok(PromptRewritePreviewResult {
            matched,
            output: output.into_owned(),
        })
    }
}

enum Matcher {
    Prefix(String),
    Regex(Arc<Regex>),
    RegexCaptures(Arc<Regex>),
}

struct CompiledRule {
    matcher: Matcher,
    replacement: String,
}

// 编译后的表达式和替换内容同样可能包含敏感提示词，不输出到诊断日志
impl fmt::Debug for CompiledRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompiledRule").finish_non_exhaustive()
    }
}

impl CompiledRule {
    fn replace_prefix<'a>(
        &self,
        text: &'a str,
        limit: usize,
    ) -> Result<Option<Cow<'a, str>>, SizeLimitExceeded> {
        let (end, replacement) = match &self.matcher {
            Matcher::Prefix(pattern) if text.starts_with(pattern) => {
                (pattern.len(), Cow::Borrowed(self.replacement.as_str()))
            }
            Matcher::Prefix(_) => return Ok(None),
            Matcher::RegexCaptures(regex) => {
                // 使用引擎的起始位置约束，不拼接表达式，避免分组与注释改变边界
                let mut captures = regex.create_captures();
                regex.captures(Input::new(text).anchored(Anchored::Yes), &mut captures);
                let Some(matched) = captures.get_match() else {
                    return Ok(None);
                };
                let tail_bytes = text.len() - matched.end();
                let mut expanded = String::new();
                // 第一遍只收集模板字面量并计算捕获长度，避免先分配捕获展开结果。
                let mut capture_bytes = Some(0usize);
                interpolate::string(
                    &self.replacement,
                    |index, _| {
                        if let Some(span) = captures.get_group(index) {
                            capture_bytes = capture_bytes.and_then(|n| n.checked_add(span.len()));
                        }
                    },
                    |name| captures.group_info().to_index(captures.pattern()?, name),
                    &mut expanded,
                );
                let capacity = capture_bytes
                    .and_then(|n| n.checked_add(expanded.len()))
                    .and_then(|n| n.checked_add(tail_bytes))
                    .filter(|&n| n <= limit)
                    .ok_or(SizeLimitExceeded)?;
                expanded.clear();
                expanded.reserve_exact(capacity);
                captures.interpolate_string_into(text, &self.replacement, &mut expanded);
                (matched.end(), Cow::Owned(expanded))
            }
            Matcher::Regex(regex) => {
                let Some(matched) = regex.find(Input::new(text).anchored(Anchored::Yes)) else {
                    return Ok(None);
                };
                (matched.end(), Cow::Borrowed(self.replacement.as_str()))
            }
        };
        let tail = &text[end..];
        if text[..end] == *replacement {
            return Ok(Some(Cow::Borrowed(text)));
        }
        let capacity = replacement
            .len()
            .checked_add(tail.len())
            .filter(|&n| n <= limit)
            .ok_or(SizeLimitExceeded)?;
        let mut updated = match replacement {
            Cow::Owned(expanded) => expanded,
            Cow::Borrowed(literal) => {
                let mut updated = String::with_capacity(capacity);
                updated.push_str(literal);
                updated
            }
        };
        updated.push_str(tail);
        Ok(Some(Cow::Owned(updated)))
    }
}

impl fmt::Debug for PromptRewriteRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PromptRewriteRule")
            .field("providers", &self.providers)
            .finish_non_exhaustive()
    }
}

fn nonempty_name<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let name = String::deserialize(de)?;
    if name.trim().is_empty() {
        return Err(serde::de::Error::custom("规则名称不能为空"));
    }
    Ok(name)
}

fn nonempty_pattern<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let pattern = String::deserialize(de)?;
    if pattern.is_empty() {
        return Err(serde::de::Error::custom("匹配文本不能为空"));
    }
    Ok(pattern)
}

#[derive(Debug)]
pub struct ProviderPromptRules {
    rules: Arc<[CompiledRule]>,
    global: Arc<BTreeSet<usize>>,
    scoped: BTreeSet<usize>,
}

impl ProviderPromptRules {
    pub fn replace_prefix(
        &self,
        text: &str,
        limit: usize,
    ) -> Result<Option<String>, SizeLimitExceeded> {
        // 命中但内容未变化也必须终止，不能落到后续规则
        for &index in self.global.union(&self.scoped) {
            if let Some(updated) = self.rules[index].replace_prefix(text, limit)? {
                return Ok(match updated {
                    Cow::Borrowed(_) => None,
                    Cow::Owned(updated) => Some(updated),
                });
            }
        }
        Ok(None)
    }
}

#[derive(Debug, Default)]
pub struct CompiledPromptRewrite {
    all: Option<Arc<ProviderPromptRules>>,
    by_provider: BTreeMap<ProviderKind, Arc<ProviderPromptRules>>,
}

impl CompiledPromptRewrite {
    pub fn new(rules: Arc<[PromptRewriteRule]>) -> Result<Self, Box<BuildError>> {
        let mut global = BTreeSet::new();
        let mut scoped = BTreeMap::<_, BTreeSet<_>>::new();
        for (index, rule) in rules.iter().enumerate() {
            if rule.providers.is_empty() {
                global.insert(index);
            } else {
                for provider in &rule.providers {
                    scoped.entry(provider.clone()).or_default().insert(index);
                }
            }
        }
        let rules: Arc<[CompiledRule]> = rules
            .iter()
            .map(PromptRewriteRule::compile)
            .collect::<Result<_, _>>()?;
        let global = Arc::new(global);
        let selection = |scoped| {
            Arc::new(ProviderPromptRules {
                rules: Arc::clone(&rules),
                global: Arc::clone(&global),
                scoped,
            })
        };
        Ok(Self {
            all: (!global.is_empty()).then(|| selection(BTreeSet::new())),
            by_provider: scoped
                .into_iter()
                .map(|(id, indices)| (id, selection(indices)))
                .collect(),
        })
    }

    pub fn for_provider(&self, provider: &ProviderKind) -> Option<Arc<ProviderPromptRules>> {
        self.by_provider
            .get(provider)
            .or(self.all.as_ref())
            .cloned()
    }
}
