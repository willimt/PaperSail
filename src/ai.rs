use crate::{
    dpapi,
    i18n::tr,
    preferences::{AiPreferences, AiTargetLanguage, data_dir, write_atomic},
};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, fs, io::ErrorKind, path::Path, sync::Arc, time::Instant};

pub(crate) mod http;
pub(crate) mod text;

use http::{
    CancelToken, HttpError, PostResponse, extract_api_error_message, parse_non_stream_response,
};

pub(crate) const AI_SECRET_FILE: &str = "ai-secret.bin";
const AI_SECRET_ENTROPY: &[u8] = b"papersail-ai-api-key-v1";
const CACHE_CAPACITY: usize = 32;

pub(crate) const DEFAULT_SYSTEM_PROMPT: &str = "You are an accurate academic and technical document translator. Translate the user's selected text into the requested target language faithfully and naturally. Preserve technical terms, symbols, formulas, and list structure where appropriate. Output only the translation without extra commentary.";
pub(crate) const DEFAULT_VISION_OCR_PROMPT: &str = "You are an accurate OCR assistant for academic and technical documents. Transcribe all visible text, lists, tables, and formulas from the screenshot faithfully in reading order. Output only the transcribed text without extra commentary.";
pub(crate) const DEFAULT_VISION_TRANSLATE_PROMPT: &str = "You are an accurate academic and technical document OCR and translation assistant. Read all text, formulas, tables, and captions in the screenshot and translate them faithfully into the requested target language while preserving technical terms, symbols, and list structure. Output only the translation without extra commentary.";

pub(crate) fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(crate) fn effective_vision_model(prefs: &AiPreferences) -> &str {
    let vision = prefs.vision_model.trim();
    if vision.is_empty() {
        prefs.model.trim()
    } else {
        vision
    }
}

pub(crate) fn build_vision_messages(
    png_bytes: &[u8],
    translate_target: Option<AiTargetLanguage>,
    custom_prompt: &str,
) -> serde_json::Value {
    let data_url = format!("data:image/png;base64,{}", encode_base64(png_bytes));
    let (system_prompt, instruction) = match translate_target {
        None => (
            DEFAULT_VISION_OCR_PROMPT,
            "Transcribe all visible text from this screenshot accurately.",
        ),
        Some(target) => {
            let system = if custom_prompt.trim().is_empty() {
                DEFAULT_VISION_TRANSLATE_PROMPT
            } else {
                custom_prompt.trim()
            };
            let inst = match target {
                AiTargetLanguage::En => {
                    "Read the text in this screenshot and translate it into clear, idiomatic English."
                }
                AiTargetLanguage::ZhCn => {
                    "Read the text in this screenshot and translate it into natural, accurate Simplified Chinese (简体中文)."
                }
                AiTargetLanguage::Auto => {
                    "Read the text in this screenshot. If the text is mainly Chinese, translate it into clear, idiomatic English; otherwise translate it into natural, accurate Simplified Chinese (简体中文)."
                }
            };
            (system, inst)
        }
    };
    serde_json::json!([
        {
            "role": "system",
            "content": system_prompt,
        },
        {
            "role": "user",
            "content": [
                { "type": "text", "text": instruction },
                { "type": "image_url", "image_url": { "url": data_url } }
            ]
        }
    ])
}

pub(crate) fn decorate_vision_error(err: String) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("image_url")
        || lower.contains("vision")
        || lower.contains("multimodal")
        || lower.contains("does not support image")
        || lower.contains("unknown variant")
    {
        format!(
            "{err}\n{}",
            tr({
                #[cfg(windows)]
                {
                    "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Windows 本地 OCR」。"
                }
                #[cfg(target_os = "macos")]
                {
                    "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Apple Vision 本地 OCR」。"
                }
                #[cfg(target_os = "linux")]
                {
                    "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Tesseract 本地 OCR」。"
                }
            })
        )
    } else {
        err
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ProviderPreset {
    pub label: &'static str,
    pub base_url: &'static str,
    pub model: &'static str,
}

pub(crate) const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        model: "gpt-4o-mini",
    },
    ProviderPreset {
        label: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        model: "deepseek-chat",
    },
    ProviderPreset {
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        model: "openai/gpt-4o-mini",
    },
    ProviderPreset {
        label: "Ollama (本地)",
        base_url: "http://127.0.0.1:11434/v1",
        model: "qwen2.5:7b",
    },
];

pub(crate) fn chat_completions_url(base_url: &str) -> Result<url::Url, String> {
    let trimmed = base_url.trim();
    if trimmed.is_empty() {
        return Err(tr("请先填写接口 Base URL。").into());
    }
    let mut url = url::Url::parse(trimmed).map_err(|_| {
        crate::tr_format!(
            "接口地址格式无效，请检查是否包含 http:// 或 https://。",
            "Invalid endpoint URL. Make sure it starts with http:// or https://."
        )
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(crate::tr_format!(
            "接口地址必须为有效的 http 或 https 地址。",
            "Endpoint URL must be a valid http or https address."
        ));
    }
    let clean_path = url.path().trim_end_matches('/').to_owned();
    let final_path = if clean_path.ends_with("/chat/completions") {
        clean_path
    } else if clean_path.is_empty() {
        "/v1/chat/completions".to_owned()
    } else {
        format!("{clean_path}/chat/completions")
    };
    url.set_path(&final_path);
    Ok(url)
}

pub(crate) fn effective_prompt(custom_prompt: &str) -> &str {
    let trimmed = custom_prompt.trim();
    if trimmed.is_empty() {
        DEFAULT_SYSTEM_PROMPT
    } else {
        trimmed
    }
}

pub(crate) fn build_messages(
    cleaned_text: &str,
    target: AiTargetLanguage,
    custom_prompt: &str,
) -> serde_json::Value {
    let target_instruction = match target {
        AiTargetLanguage::En => "Translate the following text into clear, idiomatic English.",
        AiTargetLanguage::ZhCn | AiTargetLanguage::Auto => {
            "Translate the following text into natural, accurate Simplified Chinese (简体中文)."
        }
    };
    serde_json::json!([
        {
            "role": "system",
            "content": effective_prompt(custom_prompt),
        },
        {
            "role": "user",
            "content": format!("{target_instruction}\n\n{cleaned_text}"),
        }
    ])
}

pub(crate) fn load_api_key() -> Result<String, String> {
    let dir = data_dir()?;
    load_api_key_in(&dir)
}

pub(crate) fn save_api_key(key: &str) -> Result<(), String> {
    let dir = data_dir()?;
    save_api_key_in(&dir, key)
}

pub(crate) fn clear_api_key() -> Result<(), String> {
    let dir = data_dir()?;
    clear_api_key_in(&dir)
}

pub(crate) fn has_api_key() -> bool {
    data_dir()
        .map(|dir| dir.join(AI_SECRET_FILE).is_file())
        .unwrap_or(false)
}

fn load_api_key_in(dir: &Path) -> Result<String, String> {
    let path = dir.join(AI_SECRET_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.to_string()),
    };
    if bytes.is_empty() {
        return Ok(String::new());
    }
    let plain = dpapi::decrypt(&bytes, AI_SECRET_ENTROPY)?;
    String::from_utf8(plain).map_err(|e| e.to_string())
}

fn save_api_key_in(dir: &Path, key: &str) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return clear_api_key_in(dir);
    }
    let encrypted = dpapi::encrypt(trimmed.as_bytes(), AI_SECRET_ENTROPY)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(AI_SECRET_FILE), &encrypted).map_err(|e| e.to_string())
}

fn clear_api_key_in(dir: &Path) -> Result<(), String> {
    match fs::remove_file(dir.join(AI_SECRET_FILE)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[derive(Default)]
pub(crate) struct TranslationCache {
    entries: VecDeque<(String, String)>,
}

impl TranslationCache {
    pub(crate) fn key(
        cleaned_text: &str,
        prefs: &AiPreferences,
        target: AiTargetLanguage,
    ) -> String {
        let mut hasher = Sha256::new();
        hasher.update(prefs.base_url.trim().as_bytes());
        hasher.update(b"\0");
        hasher.update(prefs.model.trim().as_bytes());
        hasher.update(b"\0");
        hasher.update(match target {
            AiTargetLanguage::Auto => b"auto" as &[u8],
            AiTargetLanguage::ZhCn => b"zh-CN",
            AiTargetLanguage::En => b"en",
        });
        hasher.update(b"\0");
        hasher.update(effective_prompt(&prefs.system_prompt).as_bytes());
        hasher.update(b"\0");
        hasher.update(cleaned_text.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    pub(crate) fn get(&mut self, key: &str) -> Option<String> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let item = self.entries.remove(pos)?;
        let value = item.1.clone();
        self.entries.push_back(item);
        Some(value)
    }

    pub(crate) fn insert(&mut self, key: String, value: String) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        } else if self.entries.len() >= CACHE_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back((key, value));
    }
}

pub(crate) enum StreamEvent {
    Delta(String),
    Done,
    Cancelled,
    Error(String),
}

pub(crate) enum TestResult {
    Connected(u128),
    Cancelled,
    Failed(String),
}

pub(crate) fn validate_test_response(body: &[u8]) -> Result<(), String> {
    let value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| crate::tr_format!("无法解析 AI 响应：{e}", "Invalid AI response JSON: {e}"))?;
    if let Some(err) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
    {
        return Err(err.to_owned());
    }
    if value
        .get("choices")
        .and_then(|c| c.as_array())
        .is_some_and(|choices| !choices.is_empty())
    {
        return Ok(());
    }
    Err(crate::tr_format!(
        "AI 响应缺少有效的 choices 字段。",
        "AI response is missing a valid choices field."
    ))
}

pub(crate) fn stream_translate(
    prefs: &AiPreferences,
    api_key: &str,
    cleaned_text: &str,
    target: AiTargetLanguage,
    cancel: &Arc<CancelToken>,
    emit: &mut dyn FnMut(StreamEvent),
) {
    let model = prefs.model.trim();
    if model.is_empty() {
        emit(StreamEvent::Error(tr("请先填写模型名称。").into()));
        return;
    }
    let messages = build_messages(cleaned_text, target, &prefs.system_prompt);
    stream_chat_request(prefs, api_key, model, messages, false, cancel, emit);
}

pub(crate) fn stream_vision(
    prefs: &AiPreferences,
    api_key: &str,
    png_bytes: &[u8],
    translate_target: Option<AiTargetLanguage>,
    cancel: &Arc<CancelToken>,
    emit: &mut dyn FnMut(StreamEvent),
) {
    let model = effective_vision_model(prefs);
    if model.is_empty() {
        emit(StreamEvent::Error(
            tr("请先填写模型名称或视觉模型名称。").into(),
        ));
        return;
    }
    let messages = build_vision_messages(png_bytes, translate_target, &prefs.system_prompt);
    stream_chat_request(prefs, api_key, model, messages, true, cancel, emit);
}

fn stream_chat_request(
    prefs: &AiPreferences,
    api_key: &str,
    model: &str,
    messages: serde_json::Value,
    vision: bool,
    cancel: &Arc<CancelToken>,
    emit: &mut dyn FnMut(StreamEvent),
) {
    let url = match chat_completions_url(&prefs.base_url) {
        Ok(url) => url,
        Err(err) => {
            emit(StreamEvent::Error(err));
            return;
        }
    };
    let payload = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": true,
    });
    let Ok(body) = serde_json::to_vec(&payload) else {
        emit(StreamEvent::Error(tr("无法序列化翻译请求。").into()));
        return;
    };

    let format_err = |err: String| {
        if vision {
            decorate_vision_error(err)
        } else {
            err
        }
    };

    let mut received_any = false;
    match http::post_json(
        &url,
        api_key,
        &body,
        true,
        prefs.timeout_secs,
        cancel,
        &mut |delta| {
            if cancel.is_cancelled() {
                return false;
            }
            received_any = true;
            emit(StreamEvent::Delta(delta.to_owned()));
            true
        },
    ) {
        Ok(PostResponse::Streamed {
            raw_sample,
            saw_sse,
        }) => {
            if cancel.is_cancelled() {
                emit(StreamEvent::Cancelled);
            } else if received_any {
                emit(StreamEvent::Done);
            } else if !saw_sse
                && let Ok(text) = parse_non_stream_response(&raw_sample)
                && !text.is_empty()
            {
                emit(StreamEvent::Delta(text));
                emit(StreamEvent::Done);
            } else if !saw_sse && let Some(msg) = extract_api_error_message(&raw_sample) {
                emit(StreamEvent::Error(format_err(msg)));
            } else {
                emit(StreamEvent::Error(tr("AI 未返回任何译文内容。").into()));
            }
        }
        Ok(PostResponse::Json(bytes)) => match parse_non_stream_response(&bytes) {
            Ok(text) if !text.is_empty() => {
                emit(StreamEvent::Delta(text));
                emit(StreamEvent::Done);
            }
            Ok(_) => emit(StreamEvent::Error(tr("AI 未返回任何译文内容。").into())),
            Err(err) => emit(StreamEvent::Error(format_err(err))),
        },
        Err(HttpError::Cancelled) => emit(StreamEvent::Cancelled),
        Err(HttpError::Failed(err)) => emit(StreamEvent::Error(format_err(err))),
    }
}

pub(crate) fn test_connection(
    base_url: &str,
    api_key: &str,
    model: &str,
    timeout_secs: u16,
    cancel: &Arc<CancelToken>,
) -> TestResult {
    let url = match chat_completions_url(base_url) {
        Ok(url) => url,
        Err(err) => return TestResult::Failed(err),
    };
    let model = model.trim();
    if model.is_empty() {
        return TestResult::Failed(tr("请先填写模型名称。").into());
    }
    let payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "user", "content": "Hi" }
        ],
        "stream": false,
    });
    let body = match serde_json::to_vec(&payload) {
        Ok(body) => body,
        Err(err) => return TestResult::Failed(err.to_string()),
    };
    let started = Instant::now();
    match http::post_json(
        &url,
        api_key,
        &body,
        false,
        timeout_secs.clamp(5, 30),
        cancel,
        &mut |_| true,
    ) {
        Ok(PostResponse::Json(bytes)) => match validate_test_response(&bytes) {
            Ok(()) => TestResult::Connected(started.elapsed().as_millis()),
            Err(err) => TestResult::Failed(err),
        },
        Ok(PostResponse::Streamed { .. }) => TestResult::Connected(started.elapsed().as_millis()),
        Err(HttpError::Cancelled) => TestResult::Cancelled,
        Err(HttpError::Failed(err)) => TestResult::Failed(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_openai_compatible_chat_completions_urls() {
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1/")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://api.openai.com/v1/chat/completions")
                .unwrap()
                .as_str(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("http://127.0.0.1:11434/v1")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://example.com")
                .unwrap()
                .as_str(),
            "https://example.com/v1/chat/completions"
        );
        assert_eq!(
            chat_completions_url("https://proxy.example.com/custom/openai")
                .unwrap()
                .as_str(),
            "https://proxy.example.com/custom/openai/chat/completions"
        );
        assert!(chat_completions_url("").is_err());
        assert!(chat_completions_url("ftp://example.com/v1").is_err());
    }

    #[test]
    fn dpapi_api_key_round_trips_and_clears_inside_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_api_key_in(dir.path()).unwrap(), "");
        save_api_key_in(dir.path(), "  sk-secret-value  ").unwrap();
        let raw = fs::read(dir.path().join(AI_SECRET_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("sk-secret-value"));
        assert_eq!(load_api_key_in(dir.path()).unwrap(), "sk-secret-value");
        save_api_key_in(dir.path(), "   ").unwrap();
        assert!(!dir.path().join(AI_SECRET_FILE).exists());
        assert_eq!(load_api_key_in(dir.path()).unwrap(), "");
    }

    #[test]
    fn translation_cache_evicts_oldest_and_refreshes_on_hit() {
        let mut cache = TranslationCache::default();
        for i in 0..CACHE_CAPACITY {
            cache.insert(format!("k{i}"), format!("v{i}"));
        }
        assert_eq!(cache.get("k0").as_deref(), Some("v0"));
        cache.insert("k_new".into(), "v_new".into());
        // k0 was refreshed by get(), so k1 should have been evicted instead.
        assert_eq!(cache.get("k0").as_deref(), Some("v0"));
        assert_eq!(cache.get("k1"), None);
        assert_eq!(cache.get("k_new").as_deref(), Some("v_new"));
    }

    #[test]
    fn test_response_validation_supports_reasoning_models_and_rejects_errors() {
        assert!(validate_test_response(br#"{"choices":[{"message":{"content":"OK"}}]}"#).is_ok());
        assert!(
            validate_test_response(
                br#"{"choices":[{"message":{"content":null,"reasoning_content":"..."}}]}"#
            )
            .is_ok()
        );
        assert!(validate_test_response(br#"{"error":{"message":"invalid model"}}"#).is_err());
        assert!(validate_test_response(br#"{"choices":[]}"#).is_err());
    }

    #[test]
    fn base64_vision_messages_and_model_fallback_work() {
        assert_eq!(encode_base64(b"Man"), "TWFu");
        assert_eq!(encode_base64(b"Ma"), "TWE=");
        assert_eq!(encode_base64(b"M"), "TQ==");

        let mut prefs = AiPreferences {
            model: "deepseek-chat".into(),
            vision_model: "".into(),
            ..AiPreferences::default()
        };
        assert_eq!(effective_vision_model(&prefs), "deepseek-chat");
        prefs.vision_model = " gpt-4o-mini ".into();
        assert_eq!(effective_vision_model(&prefs), "gpt-4o-mini");

        let ocr_msg = build_vision_messages(b"\x89PNG", None, "");
        assert_eq!(ocr_msg[0]["content"], DEFAULT_VISION_OCR_PROMPT);
        assert_eq!(
            ocr_msg[1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,iVBORw=="
        );

        let tr_msg = build_vision_messages(b"\x89PNG", Some(AiTargetLanguage::ZhCn), "Custom");
        assert_eq!(tr_msg[0]["content"], "Custom");
        assert!(
            tr_msg[1]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Simplified Chinese")
        );

        let decorated = decorate_vision_error("unknown variant `image_url`".into());
        assert!(decorated.contains(crate::preferences::AiOcrEngine::WindowsLocal.source_label()));
    }
}
