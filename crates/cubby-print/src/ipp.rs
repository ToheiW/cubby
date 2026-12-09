use crate::error::PrintError;
use crate::runtime::PrintRuntime;
use crate::types::{
    InputTrayStatus, MarkerSupplyStatus, PrinterConfig, PrinterState, PrinterStatus,
};
use std::collections::HashMap;
use std::time::Duration;

/// Default short timeout for live IPP preflight requests so off-network checks fail fast.
pub const DEFAULT_IPP_TIMEOUT: Duration = Duration::from_secs(3);

/// Attributes requested in IPP `Get-Printer-Attributes`.
pub const REQUESTED_IPP_ATTRIBUTES: &[&str] = &[
    "printer-state",
    "printer-state-reasons",
    "printer-alert-description",
    "printer-is-accepting-jobs",
    "queued-job-count",
    "printer-input-tray",
    "marker-names",
    "marker-types",
    "marker-colors",
    "marker-levels",
    "marker-low-levels",
    "marker-high-levels",
];

// IPP tags
const TAG_OPERATION_ATTRIBUTES: u8 = 0x01;
const TAG_END_OF_ATTRIBUTES: u8 = 0x03;
const TAG_INTEGER: u8 = 0x21;
const TAG_BOOLEAN: u8 = 0x22;
const TAG_ENUM: u8 = 0x23;
const TAG_OCTET_STRING: u8 = 0x30;
const TAG_TEXT_WITH_LANGUAGE: u8 = 0x35;
const TAG_NAME_WITH_LANGUAGE: u8 = 0x36;
const TAG_TEXT_WITHOUT_LANGUAGE: u8 = 0x41;
const TAG_NAME_WITHOUT_LANGUAGE: u8 = 0x42;
const TAG_KEYWORD: u8 = 0x44;
const TAG_URI: u8 = 0x45;
const TAG_CHARSET: u8 = 0x47;
const TAG_NATURAL_LANGUAGE: u8 = 0x48;

const OP_GET_PRINTER_ATTRIBUTES: u16 = 0x000B;

/// Encodes a binary IPP 2.0 `Get-Printer-Attributes` request payload.
pub fn encode_get_printer_attributes(printer_uri: &str, request_id: i32) -> Vec<u8> {
    let ipp_printer_uri = normalize_ipp_printer_uri(printer_uri);
    let mut buf = Vec::with_capacity(512);

    // IPP version 2.0
    buf.extend_from_slice(&[0x02, 0x00]);
    // Operation: Get-Printer-Attributes (0x000B)
    buf.extend_from_slice(&OP_GET_PRINTER_ATTRIBUTES.to_be_bytes());
    // Request ID
    buf.extend_from_slice(&request_id.to_be_bytes());

    // Operation attributes group
    buf.push(TAG_OPERATION_ATTRIBUTES);
    write_attr(&mut buf, TAG_CHARSET, "attributes-charset", b"utf-8");
    write_attr(
        &mut buf,
        TAG_NATURAL_LANGUAGE,
        "attributes-natural-language",
        b"en",
    );
    write_attr(
        &mut buf,
        TAG_URI,
        "printer-uri",
        ipp_printer_uri.as_bytes(),
    );

    for (idx, attr) in REQUESTED_IPP_ATTRIBUTES.iter().enumerate() {
        let name = if idx == 0 {
            "requested-attributes"
        } else {
            ""
        };
        write_attr(&mut buf, TAG_KEYWORD, name, attr.as_bytes());
    }

    // End of attributes
    buf.push(TAG_END_OF_ATTRIBUTES);
    buf
}

fn write_attr(buf: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    buf.push(tag);
    buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
    buf.extend_from_slice(name.as_bytes());
    buf.extend_from_slice(&(value.len() as u16).to_be_bytes());
    buf.extend_from_slice(value);
}

/// Converts an `http://host:631/ipp` URI into `ipp://host/ipp` for the IPP `printer-uri` attribute.
fn normalize_ipp_printer_uri(uri: &str) -> String {
    if let Some(rest) = uri.strip_prefix("http://") {
        format!("ipp://{rest}")
    } else if let Some(rest) = uri.strip_prefix("https://") {
        format!("ipps://{rest}")
    } else {
        uri.to_string()
    }
}

#[derive(Debug, Clone)]
enum IppValue {
    Integer(i32),
    Boolean(bool),
    Enum(i32),
    Text(String),
    OctetString(Vec<u8>),
}

/// Decoded raw IPP attributes returned by `Get-Printer-Attributes`.
#[derive(Debug, Clone)]
pub struct DecodedIppAttributes {
    pub status_code: u16,
    pub state: PrinterState,
    pub state_reasons: Vec<String>,
    pub alert_descriptions: Vec<String>,
    pub accepting_jobs: bool,
    pub queued_job_count: u32,
    pub input_trays: Vec<InputTrayStatus>,
    pub markers: Vec<MarkerSupplyStatus>,
}

/// Decodes a binary IPP `Get-Printer-Attributes` response.
pub fn decode_get_printer_attributes(bytes: &[u8]) -> Result<DecodedIppAttributes, PrintError> {
    if bytes.len() < 8 {
        return Err(PrintError::Ipp(format!(
            "IPP response too short ({} bytes)",
            bytes.len()
        )));
    }

    let status_code = u16::from_be_bytes([bytes[2], bytes[3]]);
    let mut pos = 8usize;
    let mut attrs: HashMap<String, Vec<IppValue>> = HashMap::new();
    let mut current_attr_name: Option<String> = None;

    while pos < bytes.len() {
        let tag = bytes[pos];
        pos += 1;

        if tag == TAG_END_OF_ATTRIBUTES {
            break;
        }

        // Delimiter tags (0x00..=0x0F) start a new attribute group.
        if tag <= 0x0F {
            current_attr_name = None;
            continue;
        }

        if pos + 2 > bytes.len() {
            return Err(PrintError::Ipp("truncated attribute name length".to_string()));
        }
        let name_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        pos += 2;

        if pos + name_len > bytes.len() {
            return Err(PrintError::Ipp("truncated attribute name".to_string()));
        }
        let name = if name_len > 0 {
            let s = String::from_utf8_lossy(&bytes[pos..pos + name_len]).into_owned();
            current_attr_name = Some(s.clone());
            s
        } else {
            current_attr_name.clone().unwrap_or_default()
        };
        pos += name_len;

        if pos + 2 > bytes.len() {
            return Err(PrintError::Ipp(
                "truncated attribute value length".to_string(),
            ));
        }
        let val_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        pos += 2;

        if pos + val_len > bytes.len() {
            return Err(PrintError::Ipp("truncated attribute value".to_string()));
        }
        let val_bytes = &bytes[pos..pos + val_len];
        pos += val_len;

        if name.is_empty() {
            continue;
        }

        let parsed = match tag {
            TAG_INTEGER if val_bytes.len() == 4 => Some(IppValue::Integer(i32::from_be_bytes([
                val_bytes[0],
                val_bytes[1],
                val_bytes[2],
                val_bytes[3],
            ]))),
            TAG_BOOLEAN if !val_bytes.is_empty() => Some(IppValue::Boolean(val_bytes[0] != 0)),
            TAG_ENUM if val_bytes.len() == 4 => Some(IppValue::Enum(i32::from_be_bytes([
                val_bytes[0],
                val_bytes[1],
                val_bytes[2],
                val_bytes[3],
            ]))),
            TAG_OCTET_STRING => Some(IppValue::OctetString(val_bytes.to_vec())),
            TAG_TEXT_WITH_LANGUAGE | TAG_NAME_WITH_LANGUAGE => {
                parse_string_with_language(val_bytes).map(IppValue::Text)
            }
            TAG_TEXT_WITHOUT_LANGUAGE
            | TAG_NAME_WITHOUT_LANGUAGE
            | TAG_KEYWORD
            | TAG_URI
            | TAG_CHARSET
            | TAG_NATURAL_LANGUAGE
            | 0x46
            | 0x49 => Some(IppValue::Text(
                String::from_utf8_lossy(val_bytes).into_owned(),
            )),
            _ => None,
        };

        if let Some(val) = parsed {
            attrs.entry(name).or_default().push(val);
        }
    }

    let state = match first_enum_or_int(&attrs, "printer-state") {
        Some(3) => PrinterState::Idle,
        Some(4) => PrinterState::Processing,
        Some(5) => PrinterState::Stopped,
        _ => PrinterState::Unknown,
    };

    let accepting_jobs = first_bool(&attrs, "printer-is-accepting-jobs").unwrap_or(true);
    let queued_job_count = first_enum_or_int(&attrs, "queued-job-count")
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);

    let state_reasons = all_strings(&attrs, "printer-state-reasons");
    let alert_descriptions = all_strings(&attrs, "printer-alert-description");

    let input_trays = attrs
        .get("printer-input-tray")
        .map(|vals| {
            vals.iter()
                .filter_map(|v| match v {
                    IppValue::OctetString(b) => {
                        Some(parse_input_tray(&String::from_utf8_lossy(b)))
                    }
                    IppValue::Text(s) => Some(parse_input_tray(s)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let markers = build_markers(&attrs);

    Ok(DecodedIppAttributes {
        status_code,
        state,
        state_reasons,
        alert_descriptions,
        accepting_jobs,
        queued_job_count,
        input_trays,
        markers,
    })
}

fn parse_string_with_language(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 4 {
        return None;
    }
    let lang_len = u16::from_be_bytes([bytes[0], bytes[1]]) as usize;
    let text_len_offset = 2 + lang_len;
    if text_len_offset + 2 > bytes.len() {
        return None;
    }
    let text_len = u16::from_be_bytes([bytes[text_len_offset], bytes[text_len_offset + 1]]) as usize;
    let text_start = text_len_offset + 2;
    if text_start + text_len > bytes.len() {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes[text_start..text_start + text_len]).into_owned())
}

fn first_enum_or_int(attrs: &HashMap<String, Vec<IppValue>>, key: &str) -> Option<i32> {
    attrs.get(key)?.iter().find_map(|v| match v {
        IppValue::Enum(n) | IppValue::Integer(n) => Some(*n),
        _ => None,
    })
}

fn first_bool(attrs: &HashMap<String, Vec<IppValue>>, key: &str) -> Option<bool> {
    attrs.get(key)?.iter().find_map(|v| match v {
        IppValue::Boolean(b) => Some(*b),
        _ => None,
    })
}

fn all_strings(attrs: &HashMap<String, Vec<IppValue>>, key: &str) -> Vec<String> {
    attrs
        .get(key)
        .map(|vals| {
            vals.iter()
                .filter_map(|v| match v {
                    IppValue::Text(s) => Some(s.clone()),
                    IppValue::OctetString(b) => Some(String::from_utf8_lossy(b).into_owned()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn all_ints(attrs: &HashMap<String, Vec<IppValue>>, key: &str) -> Vec<i32> {
    attrs
        .get(key)
        .map(|vals| {
            vals.iter()
                .filter_map(|v| match v {
                    IppValue::Integer(n) | IppValue::Enum(n) => Some(*n),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_input_tray(raw: &str) -> InputTrayStatus {
    let mut name = String::new();
    let mut level = None;
    let mut max_capacity = None;
    let mut status = None;

    for part in raw.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "name" => name = val.to_string(),
            "level" => level = val.parse().ok(),
            "maxcapacity" => max_capacity = val.parse().ok(),
            "status" => status = val.parse().ok(),
            _ => {}
        }
    }

    if name.is_empty() {
        name = "Unknown Tray".to_string();
    }

    InputTrayStatus {
        name,
        level,
        max_capacity,
        status,
    }
}

fn build_markers(attrs: &HashMap<String, Vec<IppValue>>) -> Vec<MarkerSupplyStatus> {
    let names = all_strings(attrs, "marker-names");
    let types = all_strings(attrs, "marker-types");
    let colors = all_strings(attrs, "marker-colors");
    let levels = all_ints(attrs, "marker-levels");
    let low_levels = all_ints(attrs, "marker-low-levels");
    let high_levels = all_ints(attrs, "marker-high-levels");

    names
        .into_iter()
        .enumerate()
        .map(|(idx, name)| MarkerSupplyStatus {
            name,
            marker_type: types.get(idx).cloned(),
            color: colors.get(idx).cloned(),
            level: levels.get(idx).copied(),
            low_level: low_levels.get(idx).copied(),
            high_level: high_levels.get(idx).copied(),
        })
        .collect()
}

/// Queries live IPP telemetry for `printer` via `PrintRuntime` and classifies blocking errors vs warnings.
///
/// Transport or timeout errors are returned as an `Ok(PrinterStatus)` with `reachable = false`
/// and a blocking preflight error so UI and batch preflight callers can display clear status.
pub fn query_printer_status(
    runtime: &dyn PrintRuntime,
    printer: &PrinterConfig,
    timeout: Duration,
) -> Result<PrinterStatus, PrintError> {
    let Some(ipp_uri) = printer.ipp_uri.as_deref() else {
        return Err(PrintError::InvalidConfig(format!(
            "printer '{}' does not have an IPP URI configured",
            printer.name
        )));
    };

    let req = encode_get_printer_attributes(ipp_uri, 1);
    let response_bytes = match runtime.send_ipp_request(ipp_uri, &req, timeout) {
        Ok(bytes) => bytes,
        Err(err) => {
            return Ok(PrinterStatus {
                printer_name: printer.name.clone(),
                ipp_uri: Some(ipp_uri.to_string()),
                reachable: false,
                state: PrinterState::Unknown,
                state_reasons: Vec::new(),
                alert_descriptions: Vec::new(),
                accepting_jobs: false,
                queued_job_count: 0,
                input_trays: Vec::new(),
                markers: Vec::new(),
                blocking_errors: vec![format!("Printer unreachable: {err}")],
                warnings: Vec::new(),
            });
        }
    };

    let decoded = decode_get_printer_attributes(&response_bytes)?;
    Ok(classify_printer_status(
        &printer.name,
        Some(ipp_uri.to_string()),
        decoded,
    ))
}

/// Converts decoded IPP attributes into a classified [`PrinterStatus`].
pub fn classify_printer_status(
    printer_name: &str,
    ipp_uri: Option<String>,
    decoded: DecodedIppAttributes,
) -> PrinterStatus {
    let mut blocking_errors = Vec::new();
    let mut warnings = Vec::new();

    if decoded.status_code >= 0x0400 {
        blocking_errors.push(format!(
            "IPP server returned error status 0x{:04X}",
            decoded.status_code
        ));
    }

    if decoded.state == PrinterState::Stopped {
        blocking_errors.push("Printer is stopped".to_string());
    }

    if !decoded.accepting_jobs {
        blocking_errors.push("Printer is not accepting jobs".to_string());
    }

    // Collect non-benign human-readable alert descriptions as non-blocking warnings.
    for alert in &decoded.alert_descriptions {
        let trimmed = alert.trim();
        if trimmed.is_empty() || is_benign_alert(trimmed) {
            continue;
        }
        if !warnings.iter().any(|w| w == trimmed) {
            warnings.push(trimmed.to_string());
        }
    }

    // If state-reasons report warnings/errors not already captured by alert descriptions, include them.
    if warnings.is_empty() {
        for reason in &decoded.state_reasons {
            let trimmed = reason.trim();
            if trimmed.is_empty()
                || trimmed == "none"
                || trimmed == "other-report"
                || trimmed.ends_with("-report")
            {
                continue;
            }
            if !warnings.iter().any(|w| w == trimmed) {
                warnings.push(trimmed.to_string());
            }
        }
    }

    PrinterStatus {
        printer_name: printer_name.to_string(),
        ipp_uri,
        reachable: true,
        state: decoded.state,
        state_reasons: decoded.state_reasons,
        alert_descriptions: decoded.alert_descriptions,
        accepting_jobs: decoded.accepting_jobs,
        queued_job_count: decoded.queued_job_count,
        input_trays: decoded.input_trays,
        markers: decoded.markers,
        blocking_errors,
        warnings,
    }
}

fn is_benign_alert(alert: &str) -> bool {
    matches!(
        alert.to_ascii_lowercase().as_str(),
        "sleep" | "power saver" | "ready" | "none" | "warming up"
    )
}
