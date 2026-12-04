use serde::Deserialize;
use serde_json::{json, Value};

use crate::vault::{format_iso_date, normalize_week_start_date, weekday_name, TimetableItemKind};

pub fn weekday_display_name(weekday: u8) -> &'static str {
    weekday_name(weekday)
}

/// Accepts either an ISO weekday integer (`1` = Monday .. `7` = Sunday)
/// or a case-insensitive full/abbreviated day name (`monday`/`mon` .. `sunday`/`sun`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekdayInput(pub u8);

impl WeekdayInput {
    pub fn parse_value(value: &Value) -> Result<u8, String> {
        if let Some(num) = value.as_u64() {
            return match num {
                1..=7 => Ok(num as u8),
                _ => Err(format!(
                    "Invalid weekday '{num}'. Expected an ISO integer 1–7 (Monday–Sunday) or day name (monday/mon..sunday/sun)."
                )),
            };
        }

        if let Some(raw) = value.as_str() {
            return parse_weekday_str(raw);
        }

        Err(format!(
            "Invalid weekday '{value}'. Expected an ISO integer 1–7 (Monday–Sunday) or day name (monday/mon..sunday/sun)."
        ))
    }
}

pub fn parse_weekday_str(raw: &str) -> Result<u8, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "mon" | "monday" => Ok(1),
        "2" | "tue" | "tues" | "tuesday" => Ok(2),
        "3" | "wed" | "wednesday" => Ok(3),
        "4" | "thu" | "thur" | "thurs" | "thursday" => Ok(4),
        "5" | "fri" | "friday" => Ok(5),
        "6" | "sat" | "saturday" => Ok(6),
        "7" | "sun" | "sunday" => Ok(7),
        other => Err(format!(
            "Invalid weekday '{other}'. Expected an ISO integer 1–7 (Monday–Sunday) or day name (monday/mon..sunday/sun)."
        )),
    }
}

impl<'de> Deserialize<'de> for WeekdayInput {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        WeekdayInput::parse_value(&value)
            .map(WeekdayInput)
            .map_err(serde::de::Error::custom)
    }
}

pub fn weekday_json_schema(description: &str) -> Value {
    json!({
        "description": description,
        "oneOf": [
            {
                "type": "integer",
                "minimum": 1,
                "maximum": 7
            },
            {
                "type": "string",
                "enum": [
                    "monday", "mon",
                    "tuesday", "tue",
                    "wednesday", "wed",
                    "thursday", "thu",
                    "friday", "fri",
                    "saturday", "sat",
                    "sunday", "sun"
                ]
            }
        ]
    })
}

pub fn parse_item_kind(raw: &str) -> Result<TimetableItemKind, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lesson" => Ok(TimetableItemKind::Lesson),
        "asset" => Ok(TimetableItemKind::Asset),
        "asset_group" | "assetgroup" => Ok(TimetableItemKind::AssetGroup),
        other => Err(format!(
            "Invalid item_kind '{other}'. Expected one of: lesson, asset, asset_group."
        )),
    }
}

pub fn parse_required_week_date(raw: &str, field_name: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "{field_name} is required and must use YYYY-MM-DD format."
        ));
    }
    let monday = normalize_week_start_date(trimmed)
        .map_err(|err| format!("Invalid {field_name}: {err}"))?;
    Ok(format_iso_date(monday))
}

pub fn parse_optional_week_date(
    raw: Option<&str>,
    field_name: &str,
) -> Result<Option<String>, String> {
    match raw {
        None => Ok(None),
        Some(value) => parse_required_week_date(value, field_name).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_iso_integers_and_case_insensitive_weekday_names() {
        assert_eq!(WeekdayInput::parse_value(&json!(1)), Ok(1));
        assert_eq!(WeekdayInput::parse_value(&json!(7)), Ok(7));
        assert_eq!(WeekdayInput::parse_value(&json!("Monday")), Ok(1));
        assert_eq!(WeekdayInput::parse_value(&json!("MON")), Ok(1));
        assert_eq!(WeekdayInput::parse_value(&json!("tue")), Ok(2));
        assert_eq!(WeekdayInput::parse_value(&json!("Wednesday")), Ok(3));
        assert_eq!(WeekdayInput::parse_value(&json!("thu")), Ok(4));
        assert_eq!(WeekdayInput::parse_value(&json!("Friday")), Ok(5));
        assert_eq!(WeekdayInput::parse_value(&json!("SAT")), Ok(6));
        assert_eq!(WeekdayInput::parse_value(&json!("sunday")), Ok(7));

        assert!(WeekdayInput::parse_value(&json!(0)).is_err());
        assert!(WeekdayInput::parse_value(&json!(8)).is_err());
        assert!(WeekdayInput::parse_value(&json!("funday")).is_err());
        assert!(WeekdayInput::parse_value(&json!(true)).is_err());
    }

    #[test]
    fn normalizes_week_dates_to_monday_and_rejects_invalid_or_blank_dates() {
        assert_eq!(
            parse_required_week_date("2026-03-11", "week_date"),
            Ok("2026-03-09".to_string())
        );
        assert_eq!(
            parse_optional_week_date(None, "week_date"),
            Ok(None)
        );
        assert!(parse_optional_week_date(Some("   "), "week_date").is_err());
        assert!(parse_required_week_date("2026/03/11", "week_date").is_err());
    }
}
