use crate::cups::validate_cups_queue;
use crate::error::PrintError;
use crate::runtime::PrintRuntime;
use crate::types::{
    DriverDialect, MacOsPresetInfo, PresetAuthInspection, PresetAuthStatus, PrinterConfig,
    PrinterPreflightDiagnostics,
};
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

    /// Looks up a raw option value by key (exact match first, then case-insensitive).
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.options.get(key).map(String::as_str).or_else(|| {
            self.options
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.as_str())
        })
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

fn is_truthy_km_flag(val: &str) -> bool {
    let trimmed = val.trim();
    trimmed.eq_ignore_ascii_case("true")
        || trimmed == "1"
        || trimmed.eq_ignore_ascii_case("on")
        || trimmed.eq_ignore_ascii_case("yes")
}

fn is_disabled_km_value(val: &str) -> bool {
    let trimmed = val.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("false")
        || trimmed.eq_ignore_ascii_case("off")
        || trimmed == "0"
}

fn preset_display_label(preset_name: Option<&str>) -> String {
    match preset_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => format!("Preset '{name}'"),
        None => "Selected preset".to_string(),
    }
}

/// Inspects extracted Konica Minolta authentication/output options and returns a safe,
/// secret-free [`PresetAuthInspection`] with status classification and actionable fix hints.
///
/// Never includes encrypted credential values (`UserKey`, `SectionKey`, `SecureKey`, etc.).
pub fn inspect_preset_auth_options(
    preset_name: Option<&str>,
    auth: &PresetAuthOptions,
) -> PresetAuthInspection {
    let preset_name_owned = preset_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let label = preset_display_label(preset_name_owned.as_deref());
    let detected_auth_keys = auth.keys();

    let has_non_login_km_keys = detected_auth_keys
        .iter()
        .any(|k| k != "jp.konicaminolta.printers.loginName");

    let has_user_auth = auth.get("KMAuthentication").is_some_and(is_truthy_km_flag);
    let is_public_user = auth
        .get("UserType")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("public"));
    let has_private_user_name = auth.get("UserName").is_some_and(|v| !v.trim().is_empty());
    let has_user_key = auth.get("UserKey").is_some_and(|v| !v.trim().is_empty());

    let has_account_track = auth.get("KMSection").is_some_and(is_truthy_km_flag);
    let has_section_name = auth
        .get("SectionName")
        .is_some_and(|v| !v.trim().is_empty());
    let has_section_key = auth.get("SectionKey").is_some_and(|v| !v.trim().is_empty());

    let has_name_server_auth = auth
        .get("NameServerEnable")
        .is_some_and(|v| !is_disabled_km_value(v));

    let output_method = auth
        .get("OutputMethod")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    let is_auth_print = output_method
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("AuthPrint"));
    let is_secure_print = output_method
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("Secure"))
        || auth.get("EasySecurePrint").is_some_and(is_truthy_km_flag);
    let has_secure_name = auth
        .get("SecureName")
        .is_some_and(|v| !v.trim().is_empty())
        || auth
            .get("EasySecureName")
            .is_some_and(|v| !v.trim().is_empty());

    let make_report = |status: PresetAuthStatus, summary: String, fix_hints: Vec<String>| {
        PresetAuthInspection {
            preset_name: preset_name_owned.clone(),
            status,
            summary,
            fix_hints,
            has_user_auth,
            has_account_track,
            has_name_server_auth,
            output_method: output_method.clone(),
            has_private_user_name,
            has_user_key,
            detected_auth_keys: detected_auth_keys.clone(),
        }
    };

    // 1. No Konica Minolta auth/output keys at all (e.g. a layout-only preset like KMDuplex=Single).
    if !has_non_login_km_keys {
        return make_report(
            PresetAuthStatus::NoAuthSettings,
            format!(
                "{label} has no Konica Minolta authentication or ID&Print settings (it looks like a layout-only preset). School copiers requiring authentication will silently discard jobs sent with it."
            ),
            vec![
                "Choose a macOS preset in Printer Settings that has User Authentication / ID&Print enabled."
                    .to_string(),
                "To create one: open any PDF in Preview -> File -> Print -> select this printer -> Printer Options -> Output Method & User Authentication -> turn ON User Authentication (and ID&Print if used), enter your login, then click Presets -> Save Current Settings as Preset."
                    .to_string(),
                "Avoid picking layout-only presets (like one-sided or duplex presets) here — Cubby sets copies, color, duplex, and paper size per document automatically."
                    .to_string(),
            ],
        );
    }

    // 2. OutputMethod=AuthPrint (ID&Print) requires KMAuthentication=True (enforced by PPD UIConstraint).
    if is_auth_print && !has_user_auth {
        return make_report(
            PresetAuthStatus::IncompleteCredentials,
            format!(
                "{label} enables ID&Print (OutputMethod=AuthPrint), but User Authentication is turned off. The Konica Minolta driver rejects this combination and jobs will be silently dropped."
            ),
            vec![
                "Open any PDF in Preview -> File -> Print -> Printer Options -> User Authentication, turn ON User Authentication and enter your credentials, then re-save the preset."
                    .to_string(),
                "Or choose a different working preset in Cubby Printer Settings.".to_string(),
            ],
        );
    }

    // 3. Private User Authentication enabled but missing UserName or UserKey.
    if has_user_auth && !is_public_user && (!has_private_user_name || !has_user_key) {
        let missing = match (has_private_user_name, has_user_key) {
            (false, false) => "both Username and Password",
            (false, true) => "a Username",
            (true, false) => "a saved Password (encrypted UserKey)",
            (true, true) => unreachable!(),
        };
        return make_report(
            PresetAuthStatus::IncompleteCredentials,
            format!(
                "{label} enables User Authentication, but is missing {missing}. The printer will silently reject jobs without valid credentials."
            ),
            vec![
                "Open any PDF in Preview -> File -> Print -> Printer Options -> User Authentication, enter your Username and Password, click OK, and re-save the preset (Presets -> Save Current Settings as Preset)."
                    .to_string(),
            ],
        );
    }

    // 4. Account Track enabled with neither SectionName nor SectionKey.
    if has_account_track && !has_section_name && !has_section_key {
        return make_report(
            PresetAuthStatus::IncompleteCredentials,
            format!(
                "{label} enables Account Track, but has no department name or password saved."
            ),
            vec![
                "Open the macOS Print dialog -> Printer Options -> Account Track, enter your department credentials, and re-save the preset."
                    .to_string(),
            ],
        );
    }

    // 5. Secure Print enabled without a Secure Print ID.
    if is_secure_print && !has_secure_name {
        return make_report(
            PresetAuthStatus::IncompleteCredentials,
            format!(
                "{label} enables Secure Print, but is missing a Secure Print ID."
            ),
            vec![
                "Open the macOS Print dialog -> Printer Options -> Output Method -> Secure Print, enter your Secure Print ID & password, and re-save the preset."
                    .to_string(),
            ],
        );
    }

    // 6. Verify at least one valid active authentication / secure output mode is enabled.
    let valid_user_auth =
        has_user_auth && (is_public_user || (has_private_user_name && has_user_key));
    let valid_account_track = has_account_track && (has_section_name || has_section_key);
    let valid_secure_print = is_secure_print && has_secure_name;

    if valid_user_auth || valid_account_track || valid_secure_print || has_name_server_auth {
        let mut active_parts = Vec::new();
        if valid_user_auth {
            if is_auth_print {
                active_parts.push("User Auth & ID&Print");
            } else {
                active_parts.push("User Auth");
            }
        }
        if valid_account_track {
            active_parts.push("Account Track");
        }
        if valid_secure_print {
            active_parts.push("Secure Print");
        }
        if has_name_server_auth {
            active_parts.push("Server Auth");
        }
        return make_report(
            PresetAuthStatus::Ready,
            format!("{} ready", active_parts.join(" + ")),
            Vec::new(),
        );
    }

    // 7. KM keys are present, but all auth & secure output modes are disabled.
    make_report(
        PresetAuthStatus::AuthDisabled,
        format!(
            "{label} has Konica Minolta User Authentication and ID&Print turned OFF. Printers requiring authentication will silently discard jobs sent with it."
        ),
        vec![
            "Select a preset with active User Authentication / ID&Print in Printer Settings."
                .to_string(),
            "Or open any PDF in Preview -> File -> Print -> select this printer -> Printer Options -> turn ON User Authentication (and ID&Print if used), enter your credentials, then save via Presets -> Save Current Settings as Preset."
                .to_string(),
        ],
    )
}

/// Parses all saved macOS Print Presets in `plist_bytes` along with their Konica Minolta
/// authentication inspections.
pub fn list_presets_with_auth(plist_bytes: &[u8]) -> Result<Vec<MacOsPresetInfo>, PrintError> {
    let root = plist::Value::from_reader(Cursor::new(plist_bytes))
        .map_err(|e| PrintError::Plist(e.to_string()))?;
    let Some(dict) = root.as_dictionary() else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    let mut seen = Vec::new();
    for (name, value) in collect_preset_entries(dict) {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        let mut extracted = BTreeMap::new();
        collect_km_auth_options(value, &mut extracted);
        let auth_opts = PresetAuthOptions { options: extracted };
        let auth = inspect_preset_auth_options(Some(&name), &auth_opts);
        out.push(MacOsPresetInfo { name, auth });
    }
    Ok(out)
}

/// Lists saved macOS Print Presets for `cups_queue` with Konica Minolta auth inspection via `PrintRuntime`.
pub fn list_macos_presets_with_auth(
    runtime: &dyn PrintRuntime,
    cups_queue: &str,
) -> Result<Vec<MacOsPresetInfo>, PrintError> {
    validate_cups_queue(cups_queue)?;
    let Some(bytes) = runtime.read_preset_plist(cups_queue)? else {
        return Ok(Vec::new());
    };
    list_presets_with_auth(&bytes)
}

/// Inspects a configured [`PrinterConfig`]'s macOS Print Preset authentication readiness.
pub fn inspect_printer_auth(
    runtime: &dyn PrintRuntime,
    printer: &PrinterConfig,
) -> Result<PresetAuthInspection, PrintError> {
    validate_cups_queue(&printer.cups_queue)?;

    let configured_preset = printer
        .macos_preset_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if printer.driver_dialect != DriverDialect::KonicaMinoltaC458 {
        if let Some(preset_name) = configured_preset {
            let presets = list_macos_presets_with_auth(runtime, &printer.cups_queue)?;
            if !presets.iter().any(|p| p.name == preset_name) {
                return Ok(PresetAuthInspection {
                    preset_name: Some(preset_name.to_string()),
                    status: PresetAuthStatus::PresetNotFound,
                    summary: format!(
                        "macOS print preset '{preset_name}' was not found for printer queue '{}'.",
                        printer.cups_queue
                    ),
                    fix_hints: vec![
                        "Open Printer Settings and clear the macOS Driver Auth Setup or choose an existing preset."
                            .to_string(),
                    ],
                    has_user_auth: false,
                    has_account_track: false,
                    has_name_server_auth: false,
                    output_method: None,
                    has_private_user_name: false,
                    has_user_key: false,
                    detected_auth_keys: Vec::new(),
                });
            }
            return Ok(PresetAuthInspection {
                preset_name: Some(preset_name.to_string()),
                status: PresetAuthStatus::NotRequired,
                summary: format!("Standard CUPS printer (preset '{preset_name}' found)."),
                fix_hints: Vec::new(),
                has_user_auth: false,
                has_account_track: false,
                has_name_server_auth: false,
                output_method: None,
                has_private_user_name: false,
                has_user_key: false,
                detected_auth_keys: Vec::new(),
            });
        }

        return Ok(PresetAuthInspection {
            preset_name: None,
            status: PresetAuthStatus::NotRequired,
            summary: "Standard CUPS printer — macOS auth preset not required.".to_string(),
            fix_hints: Vec::new(),
            has_user_auth: false,
            has_account_track: false,
            has_name_server_auth: false,
            output_method: None,
            has_private_user_name: false,
            has_user_key: false,
            detected_auth_keys: Vec::new(),
        });
    }

    // DriverDialect::KonicaMinoltaC458
    let available = list_macos_presets_with_auth(runtime, &printer.cups_queue)?;
    let ready_names: Vec<String> = available
        .iter()
        .filter(|p| p.auth.status == PresetAuthStatus::Ready)
        .map(|p| p.name.clone())
        .collect();

    let Some(preset_name) = configured_preset else {
        let mut fix_hints = Vec::new();
        if !ready_names.is_empty() {
            let quoted = ready_names
                .iter()
                .map(|n| format!("'{n}'"))
                .collect::<Vec<_>>()
                .join(", ");
            fix_hints.push(format!(
                "Open Printer Settings and select a working preset for this printer (ready preset found on this Mac: {quoted})."
            ));
        } else {
            fix_hints.push(
                "Open Printer Settings and select a saved macOS Print Preset that has User Authentication / ID&Print enabled."
                    .to_string(),
            );
            fix_hints.push(
                "To create one: open any PDF in Preview -> File -> Print -> select this Konica Minolta printer -> Printer Options -> enable User Authentication (and ID&Print if used) -> Presets -> Save Current Settings as Preset."
                    .to_string(),
            );
        }
        fix_hints.push(
            "If this copier does not require User Authentication, you can override this check to print anyway."
                .to_string(),
        );

        return Ok(PresetAuthInspection {
            preset_name: None,
            status: PresetAuthStatus::MissingPreset,
            summary: "No macOS Driver Auth Setup preset is selected for this Konica Minolta C458. School copiers requiring User Authentication or ID&Print silently discard unauthenticated jobs without returning an error.".to_string(),
            fix_hints,
            has_user_auth: false,
            has_account_track: false,
            has_name_server_auth: false,
            output_method: None,
            has_private_user_name: false,
            has_user_key: false,
            detected_auth_keys: Vec::new(),
        });
    };

    let Some(found) = available.into_iter().find(|p| p.name == preset_name) else {
        let mut fix_hints = Vec::new();
        if !ready_names.is_empty() {
            let quoted = ready_names
                .iter()
                .map(|n| format!("'{n}'"))
                .collect::<Vec<_>>()
                .join(", ");
            fix_hints.push(format!(
                "Open Printer Settings and switch to an existing working preset on this Mac: {quoted}."
            ));
        } else {
            fix_hints.push(
                "Open Printer Settings and pick a saved macOS Print Preset for this printer queue."
                    .to_string(),
            );
            fix_hints.push(
                "If you haven't saved one yet, open any PDF in Preview -> File -> Print -> select this printer -> configure User Authentication & ID&Print -> Presets -> Save Current Settings as Preset."
                    .to_string(),
            );
        }

        return Ok(PresetAuthInspection {
            preset_name: Some(preset_name.to_string()),
            status: PresetAuthStatus::PresetNotFound,
            summary: format!(
                "macOS print preset '{preset_name}' was not found for printer queue '{}'.",
                printer.cups_queue
            ),
            fix_hints,
            has_user_auth: false,
            has_account_track: false,
            has_name_server_auth: false,
            output_method: None,
            has_private_user_name: false,
            has_user_key: false,
            detected_auth_keys: Vec::new(),
        });
    };

    let mut inspection = found.auth;
    if inspection.has_problem() && !ready_names.is_empty() {
        let quoted = ready_names
            .iter()
            .map(|n| format!("'{n}'"))
            .collect::<Vec<_>>()
            .join(", ");
        inspection.fix_hints.insert(
            0,
            format!("Working preset(s) already found on this Mac: {quoted}. Switch to one in Printer Settings."),
        );
    }
    Ok(inspection)
}

/// Runs fast local preflight diagnostics (preset authentication inspection + local CUPS queue health)
/// with zero network round-trips.
pub fn inspect_printer_preflight(
    runtime: &dyn PrintRuntime,
    printer: &PrinterConfig,
) -> Result<PrinterPreflightDiagnostics, PrintError> {
    let auth = inspect_printer_auth(runtime, printer)?;
    let cups_queue = runtime
        .query_cups_queue_state(&printer.cups_queue)
        .ok()
        .flatten();
    Ok(PrinterPreflightDiagnostics { auth, cups_queue })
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
