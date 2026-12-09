use crate::cups::validate_cups_queue;
use crate::error::PrintError;
use crate::runtime::PrintRuntime;
use std::collections::BTreeMap;
use std::fmt;
use std::io::Cursor;

/// Verified Konica Minolta authentication and output-method CUPS option keys
/// from `/Library/Printers/KONICAMINOLTA/C759/Plist/FilterCustomize.plist`.
pub const KM_AUTH_OPTION_KEYS: &[&str] = &[
    // Output method
    "OutputMethod",
    "EasySecurePrint",
    "EasySecureName",
    "EasySecureKey",
    "SecureName",
    "SecureKey",
    "BoxName",
    "BoxNumber",
    // User Authentication
    "KMAuthentication",
    "UserType",
    "UserName",
    "UserKey",
    "UserPublicKey",
    "CertServerType",
    "CertServerNum",
    "CertSimpleAuthReq",
    "CertDomainName",
    "CertDeptCode",
    "CertDeptKey",
    // Account Track
    "KMSection",
    "SectionName",
    "SectionKey",
    // Enhanced / Name Server Auth
    "NameServerEnable",
    "NameCertServerType",
    "NameServerPublic",
    "NameServerName",
    "NameServerUserName",
    "NameServerPassword",
    "NameServerProjectCode",
    "NameServerProjectPassword",
    // Login name
    "jp.konicaminolta.printers.loginName",
];

/// Encrypted / sensitive Konica Minolta keys (`JobTicketAesType`) that must NEVER
/// be logged or printed in Debug or error output.
pub const REDACTED_OPTION_KEYS: &[&str] = &[
    "SecureKey",
    "UserKey",
    "SectionKey",
    "UserPublicKey",
    "CertDeptKey",
    "NameServerPassword",
    "NameServerProjectPassword",
    "PwdCopyKey",
    "EasySecureKey",
];

/// Opaque Konica Minolta authentication and output-method options extracted from a macOS Print Preset.
///
/// Its [`fmt::Debug`] implementation redacts all encrypted/sensitive values (`[REDACTED]`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PresetAuthOptions {
    options: BTreeMap<String, String>,
}

impl PresetAuthOptions {
    /// Creates an empty set of auth options.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Creates a `PresetAuthOptions` from an iterator of `(key, value)` pairs.
    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut options = BTreeMap::new();
        for (k, v) in pairs {
            options.insert(k.into(), v.into());
        }
        Self { options }
    }

    /// Returns true if no auth/output options were extracted.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// Returns the extracted `(key, value)` pairs in deterministic sorted order.
    pub fn cups_option_pairs(&self) -> Vec<(String, String)> {
        self.options
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Returns the option keys present (without values) for safe diagnostics/probing.
    pub fn keys(&self) -> Vec<String> {
        self.options.keys().cloned().collect()
    }

    /// Formats the options as redacted `(key, value_or_redacted)` pairs safe for logging.
    pub fn redacted_pairs(&self) -> Vec<(String, String)> {
        self.options
            .iter()
            .map(|(k, v)| {
                let safe_val = if is_sensitive_key(k) {
                    "[REDACTED]".to_string()
                } else {
                    v.clone()
                };
                (k.clone(), safe_val)
            })
            .collect()
    }
}

impl fmt::Debug for PresetAuthOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        for (k, v) in &self.options {
            if is_sensitive_key(k) {
                map.entry(k, &"[REDACTED]");
            } else {
                map.entry(k, v);
            }
        }
        map.finish()
    }
}

/// Returns true if `key` is a sensitive/encrypted Konica Minolta credential key.
pub fn is_sensitive_key(key: &str) -> bool {
    REDACTED_OPTION_KEYS
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
}

fn is_km_auth_key(key: &str) -> bool {
    KM_AUTH_OPTION_KEYS.iter().any(|k| *k == key)
}

/// Lists all saved macOS Print Preset names found in a custom presets plist (XML or binary).
pub fn list_preset_names(plist_bytes: &[u8]) -> Result<Vec<String>, PrintError> {
    let root = plist::Value::from_reader(Cursor::new(plist_bytes))
        .map_err(|e| PrintError::Plist(e.to_string()))?;
    let Some(dict) = root.as_dictionary() else {
        return Ok(Vec::new());
    };

    let mut names = Vec::new();
    for (name, _) in collect_preset_entries(dict) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Parses a macOS custom presets plist (XML or binary) and opaquely extracts Konica Minolta
/// authentication and output-method options for `preset_name`.
///
/// Layout keys (`PageSize`, `KMInputSlot`, `SelectColor`, `KMDuplex`, etc.) are intentionally
/// ignored so explicit per-job settings always take precedence.
pub fn extract_preset_auth_options(
    plist_bytes: &[u8],
    cups_queue: &str,
    preset_name: &str,
) -> Result<PresetAuthOptions, PrintError> {
    let root = plist::Value::from_reader(Cursor::new(plist_bytes))
        .map_err(|e| PrintError::Plist(e.to_string()))?;
    let Some(dict) = root.as_dictionary() else {
        return Err(PrintError::PresetNotFound {
            queue: cups_queue.to_string(),
            preset_name: preset_name.to_string(),
        });
    };

    let entries = collect_preset_entries(dict);
    let Some((_, preset_value)) = entries.into_iter().find(|(name, _)| name == preset_name) else {
        return Err(PrintError::PresetNotFound {
            queue: cups_queue.to_string(),
            preset_name: preset_name.to_string(),
        });
    };

    let mut extracted = BTreeMap::new();
    collect_km_auth_options(preset_value, &mut extracted);
    Ok(PresetAuthOptions { options: extracted })
}

/// Lists saved macOS Print Preset names for `cups_queue` via `PrintRuntime`.
pub fn list_macos_presets(
    runtime: &dyn PrintRuntime,
    cups_queue: &str,
) -> Result<Vec<String>, PrintError> {
    validate_cups_queue(cups_queue)?;
    let Some(bytes) = runtime.read_preset_plist(cups_queue)? else {
        return Ok(Vec::new());
    };
    list_preset_names(&bytes)
}

/// Loads and extracts Konica Minolta auth options for `preset_name` on `cups_queue` via `PrintRuntime`.
pub fn load_preset_auth_options(
    runtime: &dyn PrintRuntime,
    cups_queue: &str,
    preset_name: &str,
) -> Result<PresetAuthOptions, PrintError> {
    validate_cups_queue(cups_queue)?;
    let Some(bytes) = runtime.read_preset_plist(cups_queue)? else {
        return Err(PrintError::PresetNotFound {
            queue: cups_queue.to_string(),
            preset_name: preset_name.to_string(),
        });
    };
    extract_preset_auth_options(&bytes, cups_queue, preset_name)
}

fn collect_preset_entries<'a>(root: &'a plist::Dictionary) -> Vec<(String, &'a plist::Value)> {
    let mut entries = Vec::new();

    // Standard macOS format: `com.apple.print.customPresetsList` array of preset dicts.
    if let Some(list) = root
        .get("com.apple.print.customPresetsList")
        .and_then(|v| v.as_array())
    {
        for item in list {
            if let Some(item_dict) = item.as_dictionary() {
                if let Some(name) = preset_name_from_dict(item_dict) {
                    entries.push((name.to_string(), item));
                }
            }
        }
    }

    // Alternate macOS format: `com.apple.print.customPresetInfo` dict keyed by preset name.
    if let Some(info_dict) = root
        .get("com.apple.print.customPresetInfo")
        .and_then(|v| v.as_dictionary())
    {
        for (key, value) in info_dict {
            if !entries.iter().any(|(existing, _)| existing == key) {
                entries.push((key.clone(), value));
            }
        }
    }

    // Fallback: top-level dictionary entries that directly hold preset settings dicts.
    for (key, value) in root {
        if key == "com.apple.print.customPresetsList" || key == "com.apple.print.customPresetInfo" {
            continue;
        }
        if let Some(sub) = value.as_dictionary() {
            if sub.contains_key("com.apple.print.preset.settings")
                || sub.contains_key("PMPrintSettings")
                || sub.contains_key("com.apple.print.PrintSettings")
            {
                let name = preset_name_from_dict(sub)
                    .map(str::to_string)
                    .unwrap_or_else(|| key.clone());
                if !entries.iter().any(|(existing, _)| existing == &name) {
                    entries.push((name, value));
                }
            }
        }
    }

    entries
}

fn preset_name_from_dict(dict: &plist::Dictionary) -> Option<&str> {
    dict.get("PresetName")
        .and_then(|v| v.as_string())
        .or_else(|| {
            dict.get("com.apple.print.preset.id")
                .and_then(|v| v.as_string())
        })
        .or_else(|| dict.get("Name").and_then(|v| v.as_string()))
}

fn collect_km_auth_options(value: &plist::Value, out: &mut BTreeMap<String, String>) {
    match value {
        plist::Value::Dictionary(dict) => {
            for (key, val) in dict {
                if is_km_auth_key(key) {
                    if let Some(formatted) = format_plist_scalar(val) {
                        out.insert(key.clone(), formatted);
                    }
                } else {
                    collect_km_auth_options(val, out);
                }
            }
        }
        plist::Value::Array(items) => {
            for item in items {
                collect_km_auth_options(item, out);
            }
        }
        _ => {}
    }
}

fn format_plist_scalar(value: &plist::Value) -> Option<String> {
    match value {
        plist::Value::String(s) => Some(s.clone()),
        plist::Value::Boolean(b) => Some(if *b { "true" } else { "false" }.to_string()),
        plist::Value::Integer(i) => i
            .as_signed()
            .map(|n| n.to_string())
            .or_else(|| i.as_unsigned().map(|n| n.to_string())),
        plist::Value::Real(r) => Some(r.to_string()),
        _ => None,
    }
}
