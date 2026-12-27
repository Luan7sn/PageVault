use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const PLUGINS_ROOT_FOLDER: &str = "PageVault";
const PLUGINS_SUBFOLDER: &str = "plugins";
const MANIFEST_FILE: &str = "manifest.json";
const HTTP_TIMEOUT_SECS: u64 = 15;
const MAX_CAPTURE_LEN: usize = 128;
const MAX_BATCH_LIMIT: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginRequestSpec {
    #[serde(default = "default_method")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub body_template: Option<serde_json::Value>,
    #[serde(default)]
    pub batch_limit: Option<usize>,
    #[serde(default)]
    pub batch_field: Option<String>,
    #[serde(default)]
    pub response_root: Option<String>,
}

fn default_method() -> String {
    "GET".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginMappingSpec {
    pub title: Option<String>,
    pub fallback_title: Option<String>,
    pub clean_decorated_title: bool,
    pub error_field: Option<String>,
    pub summary: Option<String>,
    pub status: Option<String>,
    pub category_language_field: Option<String>,
    pub category_language_map: HashMap<String, String>,
    pub tags_format: Option<String>,
    pub tags_field: Option<String>,
    pub tag_name_field: Option<String>,
    pub tag_namespace_field: Option<String>,
    pub default_namespace: Option<i64>,
    pub namespace_map: HashMap<String, String>,
    pub allowed_languages: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginProvider {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub hosts: Vec<String>,
    pub url_pattern: String,
    pub request: PluginRequestSpec,
    #[serde(default)]
    pub mapping: PluginMappingSpec,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginTagRulesSpec {
    pub valid_tags_file: Option<String>,
    pub invalid_tags_file: Option<String>,
    pub substitutions_file: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub providers: Vec<PluginProvider>,
    #[serde(default)]
    pub tag_rules: Option<PluginTagRulesSpec>,
}

fn default_category() -> String {
    "metadata".to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoadedTagRules {
    pub valid_tags: Vec<String>,
    pub invalid_tags: Vec<String>,
    pub substitutions: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    pub tag_rules: Option<LoadedTagRules>,
    pub plugin_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginsState {
    pub plugins_dir: String,
    pub plugins: Vec<LoadedPlugin>,
}

#[derive(Deserialize)]
struct SubstitutionFile {
    substitutions: Vec<(String, String)>,
}

pub fn resolve_plugins_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .data_dir()
        .map_err(|e| format!("Failed to resolve AppData directory: {}", e))?;
    Ok(base.join(PLUGINS_ROOT_FOLDER).join(PLUGINS_SUBFOLDER))
}

fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn is_valid_capture(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CAPTURE_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

fn resolve_safe_plugin_file(plugin_dir: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err("Empty relative path in plugin manifest.".to_string());
    }

    let rel = Path::new(trimmed);
    if rel.is_absolute() {
        return Err(format!("Absolute path not allowed in plugin: {}", trimmed));
    }

    for component in rel.components() {
        match component {
            Component::Normal(_) => {}
            _ => {
                return Err(format!(
                    "Disallowed path component in plugin file '{}'",
                    trimmed
                ))
            }
        }
    }

    let joined = plugin_dir.join(rel);
    if let (Ok(canon_dir), Ok(canon_file)) = (plugin_dir.canonicalize(), joined.canonicalize()) {
        if !canon_file.starts_with(&canon_dir) {
            return Err(format!("Plugin path escapes plugin directory: {}", trimmed));
        }
    }

    Ok(joined)
}

fn read_tag_list_file(path: &Path) -> Result<Vec<String>, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read '{}': {}", path.display(), e))?;
    Ok(content
        .lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|l| !l.is_empty())
        .collect())
}

fn load_tag_rules(plugin_dir: &Path, spec: &PluginTagRulesSpec) -> Result<LoadedTagRules, String> {
    let valid_tags = match &spec.valid_tags_file {
        Some(rel) => read_tag_list_file(&resolve_safe_plugin_file(plugin_dir, rel)?)?,
        None => Vec::new(),
    };

    let invalid_tags = match &spec.invalid_tags_file {
        Some(rel) => read_tag_list_file(&resolve_safe_plugin_file(plugin_dir, rel)?)?,
        None => Vec::new(),
    };

    let substitutions = match &spec.substitutions_file {
        Some(rel) => {
            let sub_path = resolve_safe_plugin_file(plugin_dir, rel)?;
            let raw = fs::read_to_string(&sub_path)
                .map_err(|e| format!("Failed to read '{}': {}", sub_path.display(), e))?;
            let parsed: SubstitutionFile = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid substitutions JSON '{}': {}", sub_path.display(), e))?;
            parsed.substitutions
        }
        None => Vec::new(),
    };

    Ok(LoadedTagRules {
        valid_tags,
        invalid_tags,
        substitutions,
    })
}

fn validate_manifest(manifest: &PluginManifest) -> Result<(), String> {
    if !is_valid_plugin_id(&manifest.id) {
        return Err(format!("Invalid plugin id '{}'", manifest.id));
    }
    for provider in &manifest.providers {
        if !is_valid_plugin_id(&provider.id) {
            return Err(format!("Invalid provider id '{}'", provider.id));
        }
        if !provider.request.url.starts_with("https://") {
            return Err(format!(
                "Provider '{}' URL must use https://",
                provider.id
            ));
        }
        let method = provider.request.method.trim().to_ascii_uppercase();
        if method != "GET" && method != "POST" {
            return Err(format!(
                "Provider '{}' unsupported HTTP method '{}'",
                provider.id, provider.request.method
            ));
        }
    }
    Ok(())
}

pub fn load_plugins_from_dir(plugins_dir: &Path) -> Vec<LoadedPlugin> {
    if !plugins_dir.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(plugins_dir) else {
        return Vec::new();
    };

    let mut plugins = Vec::new();

    for entry in entries.filter_map(Result::ok) {
        let plugin_dir = entry.path();
        if !entry.file_type().map(|k| k.is_dir()).unwrap_or(false) {
            continue;
        }

        let manifest_path = plugin_dir.join(MANIFEST_FILE);
        if !manifest_path.is_file() {
            continue;
        }

        let raw = match fs::read_to_string(&manifest_path) {
            Ok(text) => text,
            Err(err) => {
                log::warn!("Skipping plugin '{}': {}", manifest_path.display(), err);
                continue;
            }
        };

        let manifest: PluginManifest = match serde_json::from_str(&raw) {
            Ok(m) => m,
            Err(err) => {
                log::warn!(
                    "Skipping invalid plugin manifest '{}': {}",
                    manifest_path.display(),
                    err
                );
                continue;
            }
        };

        if let Err(err) = validate_manifest(&manifest) {
            log::warn!(
                "Skipping plugin '{}' due to validation error: {}",
                manifest_path.display(),
                err
            );
            continue;
        }

        let tag_rules = match &manifest.tag_rules {
            Some(spec) => match load_tag_rules(&plugin_dir, spec) {
                Ok(rules) => Some(rules),
                Err(err) => {
                    log::warn!(
                        "Skipping plugin '{}' due to tagRules error: {}",
                        manifest.id,
                        err
                    );
                    continue;
                }
            },
            None => None,
        };

        plugins.push(LoadedPlugin {
            manifest,
            tag_rules,
            plugin_dir: plugin_dir.to_string_lossy().to_string(),
        });
    }

    plugins.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    plugins
}

pub fn substitute_url(template: &str, captures: &[String]) -> String {
    let mut out = template.to_string();
    for idx in (1..=captures.len()).rev() {
        let placeholder = format!("${}", idx);
        out = out.replace(&placeholder, &captures[idx - 1]);
    }
    out
}

pub fn substitute_json_value(
    template: &serde_json::Value,
    captures: &[String],
) -> Result<serde_json::Value, String> {
    match template {
        serde_json::Value::String(s) => {
            if let Some(rest) = s.strip_prefix('$') {
                if let Some(num_str) = rest.strip_suffix(":int") {
                    if let Ok(index) = num_str.parse::<usize>() {
                        let value = captures
                            .get(index.saturating_sub(1))
                            .ok_or_else(|| format!("Missing capture ${}", index))?;
                        let parsed = value.parse::<i64>().map_err(|_| {
                            format!("Capture ${} ('{}') is not a valid integer", index, value)
                        })?;
                        return Ok(serde_json::Value::Number(parsed.into()));
                    }
                }
            }

            let mut out = s.clone();
            for idx in (1..=captures.len()).rev() {
                let placeholder = format!("${}", idx);
                out = out.replace(&placeholder, &captures[idx - 1]);
            }
            Ok(serde_json::Value::String(out))
        }
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(substitute_json_value(item, captures)?);
            }
            Ok(serde_json::Value::Array(out))
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), substitute_json_value(v, captures)?);
            }
            Ok(serde_json::Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}

pub fn build_batch_body(
    body_template: &serde_json::Value,
    batch_field: &str,
    captures_chunk: &[Vec<String>],
) -> Result<serde_json::Value, String> {
    let mut obj = body_template
        .as_object()
        .cloned()
        .ok_or_else(|| "Batch bodyTemplate must be a JSON object.".to_string())?;

    let item_template = obj
        .get(batch_field)
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .cloned()
        .ok_or_else(|| {
            format!(
                "Batch field '{}' must be a non-empty template array.",
                batch_field
            )
        })?;

    let mut expanded = Vec::with_capacity(captures_chunk.len());
    for captures in captures_chunk {
        expanded.push(substitute_json_value(&item_template, captures)?);
    }
    obj.insert(batch_field.to_string(), serde_json::Value::Array(expanded));
    Ok(serde_json::Value::Object(obj))
}

fn extract_response_items(
    body: serde_json::Value,
    response_root: Option<&str>,
) -> Result<Vec<serde_json::Value>, String> {
    let target = match response_root {
        Some(key) if !key.is_empty() => body
            .get(key)
            .cloned()
            .ok_or_else(|| format!("Plugin response missing '{}' field.", key))?,
        _ => body,
    };

    match target {
        serde_json::Value::Array(items) => Ok(items),
        other => Ok(vec![other]),
    }
}

pub async fn fetch_plugin_metadata_from_dir(
    plugins_dir: &Path,
    enabled_modules: &[String],
    plugin_id: &str,
    provider_id: &str,
    captures_list: &[Vec<String>],
) -> Result<Vec<serde_json::Value>, String> {
    if captures_list.is_empty() {
        return Ok(Vec::new());
    }

    if !enabled_modules
        .iter()
        .any(|id| id.eq_ignore_ascii_case(plugin_id))
    {
        return Err(format!("Module '{}' is disabled.", plugin_id));
    }

    for captures in captures_list {
        for value in captures {
            if !is_valid_capture(value) {
                return Err(format!("Invalid URL capture value '{}'.", value));
            }
        }
    }

    let plugins = load_plugins_from_dir(plugins_dir);
    let plugin = plugins
        .into_iter()
        .find(|p| p.manifest.id.eq_ignore_ascii_case(plugin_id))
        .ok_or_else(|| format!("Plugin '{}' not found.", plugin_id))?;

    let provider = plugin
        .manifest
        .providers
        .into_iter()
        .find(|prov| prov.id.eq_ignore_ascii_case(provider_id))
        .ok_or_else(|| format!("Provider '{}' not found in plugin '{}'.", provider_id, plugin_id))?;

    let client = tauri_plugin_http::reqwest::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let method = provider.request.method.trim().to_ascii_uppercase();
    let response_root = provider.request.response_root.as_deref();

    if method == "POST" {
        if let (Some(batch_limit), Some(batch_field), Some(body_template)) = (
            provider.request.batch_limit,
            provider.request.batch_field.as_deref(),
            provider.request.body_template.as_ref(),
        ) {
            let chunk_size = batch_limit.clamp(1, MAX_BATCH_LIMIT);
            let mut results = Vec::new();
            for chunk in captures_list.chunks(chunk_size) {
                let payload = build_batch_body(body_template, batch_field, chunk)?;
                let body_str = serde_json::to_string(&payload)
                    .map_err(|e| format!("Failed to serialize plugin request: {}", e))?;
                let mut req = client
                    .post(&provider.request.url)
                    .header("Content-Type", "application/json")
                    .body(body_str);
                for (k, v) in &provider.request.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                let resp = req
                    .send()
                    .await
                    .map_err(|e| format!("Plugin HTTP request failed: {}", e))?;
                if !resp.status().is_success() {
                    return Err(format!(
                        "Plugin provider '{}' answered with status {}.",
                        provider.name,
                        resp.status().as_u16()
                    ));
                }
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| format!("Failed to read plugin response: {}", e))?;
                let body: serde_json::Value = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("Failed to parse plugin JSON response: {}", e))?;
                results.extend(extract_response_items(body, response_root)?);
            }
            return Ok(results);
        }
    }

    let mut results = Vec::with_capacity(captures_list.len());
    for captures in captures_list {
        let url = substitute_url(&provider.request.url, captures);
        if !url.starts_with("https://") {
            return Err("Resolved plugin URL must use https://".to_string());
        }

        let mut req = if method == "POST" {
            let mut builder = client.post(&url);
            if let Some(body_template) = provider.request.body_template.as_ref() {
                let payload = substitute_json_value(body_template, captures)?;
                let body_str = serde_json::to_string(&payload)
                    .map_err(|e| format!("Failed to serialize plugin request: {}", e))?;
                builder = builder
                    .header("Content-Type", "application/json")
                    .body(body_str);
            }
            builder
        } else {
            client.get(&url)
        };

        for (k, v) in &provider.request.headers {
            req = req.header(k.as_str(), v.as_str());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Plugin HTTP request failed: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!(
                "Plugin provider '{}' answered with status {}.",
                provider.name,
                resp.status().as_u16()
            ));
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Failed to read plugin response: {}", e))?;
        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| format!("Failed to parse plugin JSON response: {}", e))?;
        results.extend(extract_response_items(body, response_root)?);
    }

    Ok(results)
}

pub fn open_plugins_directory(plugins_dir: &Path) -> Result<String, String> {
    fs::create_dir_all(plugins_dir)
        .map_err(|e| format!("Failed to create plugins directory: {}", e))?;

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer")
            .arg(plugins_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open plugins folder: {}", e))?;
    }

    Ok(plugins_dir.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_utils::fixture;

    fn sample_manifest_json(url: &str, valid_file: &str) -> String {
        format!(
            r#"{{
              "id": "demo-plugin",
              "name": "Demo Plugin",
              "version": "1.0.0",
              "description": "Demo",
              "category": "nsfw",
              "providers": [{{
                "id": "demo",
                "name": "Demo Provider",
                "hosts": ["example.com"],
                "urlPattern": "(?:g)/(\\\\d+)/([0-9a-f]+)",
                "request": {{
                  "method": "POST",
                  "url": "{}",
                  "bodyTemplate": {{ "gidlist": [["$1:int", "$2"]] }},
                  "batchLimit": 25,
                  "batchField": "gidlist",
                  "responseRoot": "gmetadata"
                }},
                "mapping": {{
                  "title": "title",
                  "tagsFormat": "colon-namespace",
                  "tagsField": "tags"
                }}
              }}],
              "tagRules": {{
                "validTagsFile": "{}",
                "invalidTagsFile": "invalid.txt",
                "substitutionsFile": "subs.json"
              }}
            }}"#,
            url, valid_file
        )
    }

    #[test]
    fn loads_valid_plugin_and_tag_rules_from_directory() {
        let root = fixture("plugins-valid");
        let plugin_dir = root.join("demo-plugin");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(
            plugin_dir.join("manifest.json"),
            sample_manifest_json("https://api.example.com/api", "valid.txt"),
        )
        .unwrap();
        fs::write(plugin_dir.join("valid.txt"), "Tag One\n tag two \n").unwrap();
        fs::write(plugin_dir.join("invalid.txt"), "bad tag\n").unwrap();
        fs::write(
            plugin_dir.join("subs.json"),
            r#"{"substitutions":[["old","new"]]}"#,
        )
        .unwrap();

        let loaded = load_plugins_from_dir(&root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].manifest.id, "demo-plugin");
        let rules = loaded[0].tag_rules.as_ref().unwrap();
        assert_eq!(rules.valid_tags, vec!["tag one", "tag two"]);
        assert_eq!(rules.invalid_tags, vec!["bad tag"]);
        assert_eq!(
            rules.substitutions,
            vec![("old".to_string(), "new".to_string())]
        );
    }

    #[test]
    fn rejects_path_traversal_non_https_and_malformed_manifests() {
        let root = fixture("plugins-security");

        // 1. Path traversal in tagRules
        let p1 = root.join("p1");
        fs::create_dir_all(&p1).unwrap();
        fs::write(
            p1.join("manifest.json"),
            sample_manifest_json("https://api.example.com/api", "../secret.txt"),
        )
        .unwrap();

        // 2. Non-HTTPS URL
        let p2 = root.join("p2");
        fs::create_dir_all(&p2).unwrap();
        fs::write(
            p2.join("manifest.json"),
            sample_manifest_json("http://insecure.example.com/api", "valid.txt"),
        )
        .unwrap();

        // 3. Malformed JSON
        let p3 = root.join("p3");
        fs::create_dir_all(&p3).unwrap();
        fs::write(p3.join("manifest.json"), "{ broken json").unwrap();

        let loaded = load_plugins_from_dir(&root);
        assert!(loaded.is_empty());
    }

    #[test]
    fn substitutes_urls_json_integers_and_batch_bodies() {
        assert_eq!(
            substitute_url("https://api.example.com/$1/$2", &["123".into(), "abc".into()]),
            "https://api.example.com/123/abc"
        );

        let template = serde_json::json!({
            "method": "gdata",
            "gidlist": [["$1:int", "$2"]],
            "namespace": 1
        });
        let batch = build_batch_body(
            &template,
            "gidlist",
            &[
                vec!["100".into(), "aaa".into()],
                vec!["200".into(), "bbb".into()],
            ],
        )
        .unwrap();

        assert_eq!(
            batch,
            serde_json::json!({
                "method": "gdata",
                "gidlist": [[100, "aaa"], [200, "bbb"]],
                "namespace": 1
            })
        );
    }

    #[test]
    fn rejects_fetch_when_module_is_disabled() {
        let root = fixture("plugins-disabled");
        let rt = tauri::async_runtime::handle();
        let err = rt.block_on(fetch_plugin_metadata_from_dir(
            &root,
            &[],
            "nsfw-metadata",
            "ehentai",
            &[vec!["123".into(), "abc".into()]],
        ));
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("disabled"));
    }
}
