//! Layered TOML configuration loader and validator for `HER`.
//!
//! Precedence: bundled `config/*.toml` -> global `~/.her/*.toml` (with `~/.config/her/*.toml` fallback)
//! -> project `./.her/*.toml` -> environment variables (`HER_*`, with `AANYA_*`/`FAM_*` fallback) -> CLI overrides.

use her_types::Tier;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors produced while loading or validating `HER` configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file {file}: {source}")]
    Io {
        file: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("TOML parse error in {file} ({location}): {message}")]
    TomlParse {
        file: PathBuf,
        location: String,
        message: String,
    },
    #[error("config validation error: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralConfig {
    pub default_model: String,
    pub default_role: String,
    pub fallback_model: String,
    pub log_level: String,
    pub data_dir: String,
    pub max_steps: u32,
    pub max_wall_time_ms: u64,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            default_model: "ollama:qwen3.5:4b".to_owned(),
            default_role: "assistant".to_owned(),
            fallback_model: "gemini:gemini-2.5-flash".to_owned(),
            log_level: "info".to_owned(),
            data_dir: "~/.her".to_owned(),
            max_steps: 30,
            max_wall_time_ms: 300_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
#[allow(clippy::struct_excessive_bools)]
pub struct ModelCapsConfig {
    pub tools: bool,
    pub parallel_tools: bool,
    pub vision: bool,
    pub json_schema_format: bool,
    pub max_ctx: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelProfile {
    pub provider: String,
    pub model: String,
    pub placement: String,
    pub num_ctx: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_gpu: Option<i32>,
    pub keep_alive: String,
    pub temperature: f64,
    pub caps: ModelCapsConfig,
}

impl Default for ModelProfile {
    fn default() -> Self {
        Self {
            provider: "ollama".to_owned(),
            model: "qwen3.5:4b".to_owned(),
            placement: "gpu".to_owned(),
            num_ctx: 8192,
            num_gpu: None,
            keep_alive: "10m".to_owned(),
            temperature: 0.7,
            caps: ModelCapsConfig {
                tools: true,
                parallel_tools: false,
                vision: false,
                json_schema_format: true,
                max_ctx: 8192,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModelsConfig {
    pub models: BTreeMap<String, ModelProfile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PolicyConfig {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub command_prefix_allowlist: Vec<String>,
    pub tool_tier_overrides: BTreeMap<String, Tier>,
}

impl Default for PolicyConfig {
    fn default() -> Self {
        Self {
            allow: Vec::new(),
            deny: Vec::new(),
            command_prefix_allowlist: vec![
                "git status".to_owned(),
                "git diff".to_owned(),
                "git log".to_owned(),
                "pnpm test".to_owned(),
                "npm test".to_owned(),
                "cargo test".to_owned(),
            ],
            tool_tier_overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacyConfig {
    pub local_only_paths: Vec<String>,
    pub secret_regexes: Vec<String>,
    pub fail_closed: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            local_only_paths: vec![
                "**/.env*".to_owned(),
                "**/secrets/**".to_owned(),
                "**/*.pem".to_owned(),
                "**/*.key".to_owned(),
            ],
            secret_regexes: vec![
                "(?:AIza[0-9A-Za-z\\-_]{35})".to_owned(),
                "(?:sk-[a-zA-Z0-9]{48})".to_owned(),
                "(?:ghp_[0-9a-zA-Z]{36})".to_owned(),
            ],
            fail_closed: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerEntryConfig {
    pub transport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub auto_start: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_group: Option<String>,
}

impl Default for ServerEntryConfig {
    fn default() -> Self {
        Self {
            transport: "stdio".to_owned(),
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
            url: None,
            headers: BTreeMap::new(),
            auto_start: false,
            enabled: true,
            tool_group: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ServersConfig {
    pub servers: BTreeMap<String, ServerEntryConfig>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutingRuleConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_complexity: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_complexity: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<String>,
    pub chain: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutingConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub default_chain: Vec<String>,
    pub rules: Vec<RoutingRuleConfig>,
}

impl Default for RoutingConfig {
    fn default() -> Self {
        Self {
            mode: Some("local".to_owned()),
            default_chain: vec![
                "ollama:qwen3.5:4b".to_owned(),
                "gemini:gemini-2.5-flash".to_owned(),
            ],
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SystemPolicyConfig {
    pub denylist_apps: Vec<String>,
    pub denylist_window_classes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct HerConfig {
    pub general: GeneralConfig,
    pub models: ModelsConfig,
    pub policy: PolicyConfig,
    pub privacy: PrivacyConfig,
    pub servers: ServersConfig,
    pub routing: RoutingConfig,
    pub system: SystemPolicyConfig,
}

/// Options controlling layered config loading.
#[derive(Debug, Clone, Default)]
pub struct LoadConfigOptions {
    pub defaults_dir: Option<PathBuf>,
    pub global_dir: Option<PathBuf>,
    pub project_dir: Option<PathBuf>,
    pub cli_default_model: Option<String>,
    pub cli_default_role: Option<String>,
    pub cli_log_level: Option<String>,
}

fn line_col_from_span(src: &str, offset: usize) -> (usize, usize) {
    let prefix = src.get(..offset).unwrap_or(src);
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |s| s.chars().count() + 1);
    (line, col)
}

fn merge_toml_tables(
    base: &mut toml::map::Map<String, toml::Value>,
    overlay: toml::map::Map<String, toml::Value>,
) {
    for (k, v) in overlay {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(base_tbl)), toml::Value::Table(overlay_tbl)) => {
                merge_toml_tables(base_tbl, overlay_tbl);
            }
            (_, val) => {
                base.insert(k, val);
            }
        }
    }
}

fn load_dir_into_table(
    dir: &Path,
    acc: &mut toml::map::Map<String, toml::Value>,
) -> Result<(), ConfigError> {
    if !dir.exists() {
        return Ok(());
    }
    let files = [
        "default.toml",
        "models.toml",
        "policy.toml",
        "privacy.toml",
        "servers.toml",
        "routing.toml",
    ];
    for name in files {
        let path = dir.join(name);
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&path).map_err(|source| ConfigError::Io {
            file: path.clone(),
            source,
        })?;
        let parsed: toml::Value = toml::from_str(&raw).map_err(|err| {
            let location = err.span().map_or_else(
                || "line ?".to_owned(),
                |span| {
                    let (line, col) = line_col_from_span(&raw, span.start);
                    format!("line {line}, col {col}")
                },
            );
            ConfigError::TomlParse {
                file: path.clone(),
                location,
                message: err.message().to_owned(),
            }
        })?;
        if let toml::Value::Table(tbl) = parsed {
            // `models.toml` has `[models.<name>]`, `servers.toml` has `[servers.<name>]`, etc.
            // Wrap `models.toml` if needed? Existing config files already have top-level `[models.*]`, `[general]`, `[policy]`, `[privacy]`, `[servers.*]`, `[routing]`.
            merge_toml_tables(acc, tbl);
        }
    }
    Ok(())
}

const EMBEDDED_DEFAULTS: &[(&str, &str)] = &[
    ("default.toml", include_str!("../../../config/default.toml")),
    ("models.toml", include_str!("../../../config/models.toml")),
    ("policy.toml", include_str!("../../../config/policy.toml")),
    ("privacy.toml", include_str!("../../../config/privacy.toml")),
    ("servers.toml", include_str!("../../../config/servers.toml")),
    ("routing.toml", include_str!("../../../config/routing.toml")),
];

fn merge_toml_str(
    name: &str,
    raw: &str,
    acc: &mut toml::map::Map<String, toml::Value>,
) -> Result<(), ConfigError> {
    let parsed: toml::Value = toml::from_str(raw).map_err(|err| {
        let location = err.span().map_or_else(
            || "line ?".to_owned(),
            |span| {
                let (line, col) = line_col_from_span(raw, span.start);
                format!("line {line}, col {col}")
            },
        );
        ConfigError::TomlParse {
            file: PathBuf::from(name),
            location,
            message: err.message().to_owned(),
        }
    })?;
    if let toml::Value::Table(tbl) = parsed {
        merge_toml_tables(acc, tbl);
    }
    Ok(())
}

/// Loads layered configuration and validates it into `HerConfig`.
pub fn load_config(opts: &LoadConfigOptions) -> Result<HerConfig, ConfigError> {
    let mut merged = toml::map::Map::new();

    match &opts.defaults_dir {
        Some(dir) if dir.exists() => load_dir_into_table(dir, &mut merged)?,
        _ => {
            for &(name, raw) in EMBEDDED_DEFAULTS {
                merge_toml_str(name, raw, &mut merged)?;
            }
        }
    }
    if let Some(dir) = &opts.global_dir {
        load_dir_into_table(dir, &mut merged)?;
    }
    if let Some(dir) = &opts.project_dir {
        load_dir_into_table(dir, &mut merged)?;
    }

    // `models.toml` and `servers.toml` use `[models.<k>]` / `[servers.<k>]`, which match
    // `ModelsConfig { models: ... }` and `ServersConfig { servers: ... }` when wrapped under
    // `models.models` / `servers.servers`, OR we normalize top-level `models` / `servers` tables.
    if let Some(toml::Value::Table(models_tbl)) = merged.get("models").cloned()
        && !models_tbl.contains_key("models")
    {
        let mut wrapper = toml::map::Map::new();
        wrapper.insert("models".to_owned(), toml::Value::Table(models_tbl));
        merged.insert("models".to_owned(), toml::Value::Table(wrapper));
    }
    if let Some(toml::Value::Table(servers_tbl)) = merged.get("servers").cloned()
        && !servers_tbl.contains_key("servers")
    {
        let mut wrapper = toml::map::Map::new();
        wrapper.insert("servers".to_owned(), toml::Value::Table(servers_tbl));
        merged.insert("servers".to_owned(), toml::Value::Table(wrapper));
    }

    let mut cfg: HerConfig = toml::Value::Table(merged)
        .try_into()
        .map_err(|e: toml::de::Error| ConfigError::Validation(e.to_string()))?;

    // Environment variable overrides (`HER_*` primary, `AANYA_*` / `FAM_*` compatibility fallback)
    if let Ok(v) = std::env::var("HER_DEFAULT_MODEL")
        .or_else(|_| std::env::var("AANYA_DEFAULT_MODEL"))
        .or_else(|_| std::env::var("FAM_DEFAULT_MODEL"))
    {
        cfg.general.default_model = v;
    }
    if let Ok(v) = std::env::var("HER_DEFAULT_ROLE")
        .or_else(|_| std::env::var("AANYA_DEFAULT_ROLE"))
        .or_else(|_| std::env::var("FAM_DEFAULT_ROLE"))
    {
        cfg.general.default_role = v;
    }
    if let Ok(v) = std::env::var("HER_LOG_LEVEL")
        .or_else(|_| std::env::var("AANYA_LOG_LEVEL"))
        .or_else(|_| std::env::var("FAM_LOG_LEVEL"))
    {
        cfg.general.log_level = v;
    }
    if let Ok(v) = std::env::var("HER_FALLBACK_MODEL")
        .or_else(|_| std::env::var("AANYA_FALLBACK_MODEL"))
        .or_else(|_| std::env::var("FAM_FALLBACK_MODEL"))
    {
        cfg.general.fallback_model = v;
    }
    if let Ok(v) = std::env::var("HER_DATA_DIR")
        .or_else(|_| std::env::var("AANYA_DATA_DIR"))
        .or_else(|_| std::env::var("FAM_DATA_DIR"))
    {
        cfg.general.data_dir = v;
    }

    // CLI overrides
    if let Some(v) = &opts.cli_default_model {
        cfg.general.default_model.clone_from(v);
    }
    if let Some(v) = &opts.cli_default_role {
        cfg.general.default_role.clone_from(v);
    }
    if let Some(v) = &opts.cli_log_level {
        cfg.general.log_level.clone_from(v);
    }

    validate_config(&cfg)?;
    Ok(cfg)
}

fn validate_config(cfg: &HerConfig) -> Result<(), ConfigError> {
    if cfg.general.max_steps == 0 {
        return Err(ConfigError::Validation(
            "general.maxSteps must be > 0".to_owned(),
        ));
    }
    if !matches!(
        cfg.general.log_level.as_str(),
        "debug" | "info" | "warn" | "error"
    ) {
        return Err(ConfigError::Validation(format!(
            "invalid general.logLevel '{}'",
            cfg.general.log_level
        )));
    }
    Ok(())
}

/// Formats the effective merged config as pretty JSON (`her config show --effective`).
pub fn show_effective_json(cfg: &HerConfig) -> Result<String, ConfigError> {
    serde_json::to_string_pretty(cfg).map_err(|e| ConfigError::Validation(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_oracle_config_dir() {
        let oracle_cfg =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/data/config");
        let cfg = load_config(&LoadConfigOptions {
            defaults_dir: Some(oracle_cfg),
            ..Default::default()
        });
        assert!(cfg.is_ok(), "failed to load oracle config: {cfg:?}");
        if let Ok(c) = cfg {
            assert_eq!(c.general.default_model, "ollama:qwen3.5:4b");
            assert!(c.models.models.contains_key("ollama:qwen3.5:4b"));
            assert!(c.servers.servers.contains_key("fs"));
        }
    }

    #[test]
    fn project_layer_overrides_global_and_reports_line_numbers_on_bad_toml() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let global_dir = tmp.path().join("global");
        let proj_dir = tmp.path().join("project");
        let _ = std::fs::create_dir_all(&global_dir);
        let _ = std::fs::create_dir_all(&proj_dir);
        let _ = std::fs::write(
            global_dir.join("default.toml"),
            "[general]\nmaxSteps = 20\n",
        );
        let _ = std::fs::write(proj_dir.join("default.toml"), "[general]\nmaxSteps = 42\n");

        let cfg = load_config(&LoadConfigOptions {
            global_dir: Some(global_dir),
            project_dir: Some(proj_dir.clone()),
            ..Default::default()
        });
        assert!(cfg.is_ok());
        if let Ok(c) = cfg {
            assert_eq!(c.general.max_steps, 42);
        }

        let _ = std::fs::write(
            proj_dir.join("default.toml"),
            "[general]\nmaxSteps = [broken\n",
        );
        let err = load_config(&LoadConfigOptions {
            project_dir: Some(proj_dir),
            ..Default::default()
        });
        assert!(err.is_err());
        if let Err(e) = err {
            assert!(e.to_string().contains("line 2"), "unexpected error: {e}");
        }
    }
}
