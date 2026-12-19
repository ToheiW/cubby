use std::collections::HashMap;

use chrono::{Datelike, Duration, Local, NaiveDate};
use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Matcher, Utf32Str};

use super::super::{format_iso_date, AssetKind, VaultError};
use super::{DEFAULT_COMMAND_PALETTE_LIMIT_PER_GROUP, MAX_COMMAND_PALETTE_LIMIT_PER_GROUP};

pub(super) struct SecondaryField<'a> {
    pub(super) text: &'a str,
    pub(super) hint: String,
    /// Lower priority wins when choosing which secondary hint to surface.
    pub(super) priority: u8,
}

pub(super) struct MatchEvaluation {
    pub(super) tier: u8,
    pub(super) title_score: u32,
    pub(super) secondary_score: u32,
    pub(super) title_match_indices: Vec<u32>,
    pub(super) match_hint: Option<String>,
}

pub(super) fn normalize_whitespace_lower(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn compare_due_dates(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(da), Some(db)) => da.cmp(db),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

pub(super) struct CompiledQuery {
    pub(super) trimmed: String,
    pub(super) normalized_lower: String,
    pub(super) atoms: Vec<Atom>,
}

impl CompiledQuery {
    pub(super) fn new(raw: &str) -> Self {
        let trimmed = raw.trim().to_string();
        let normalized_lower = normalize_whitespace_lower(&trimmed);
        let atoms = trimmed
            .split_whitespace()
            .map(|token| {
                Atom::new(
                    token,
                    CaseMatching::Ignore,
                    Normalization::Smart,
                    AtomKind::Fuzzy,
                    false,
                )
            })
            .collect();
        Self {
            trimmed,
            normalized_lower,
            atoms,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }
}

pub(super) fn evaluate_candidate(
    query: &CompiledQuery,
    primary_title: &str,
    secondary_fields: &[SecondaryField<'_>],
    matcher: &mut Matcher,
    utf32_buf: &mut Vec<char>,
    indices_scratch: &mut Vec<u32>,
) -> Option<MatchEvaluation> {
    if query.is_empty() {
        return None;
    }

    let mut title_match_indices: Vec<u32> = Vec::new();
    let mut title_score: u32 = 0;
    let mut secondary_score: u32 = 0;
    let mut title_matched_count: usize = 0;
    let mut best_hint: Option<(u8, u16, String)> = None;

    for atom in &query.atoms {
        indices_scratch.clear();
        let haystack = Utf32Str::new(primary_title, utf32_buf);
        if let Some(score) = atom.indices(haystack, matcher, indices_scratch) {
            title_matched_count += 1;
            title_score = title_score.saturating_add(u32::from(score));
            title_match_indices.extend(indices_scratch.iter().copied());
            continue;
        }

        // Token did not match primary_title: must match at least one secondary field (AND semantics).
        let mut token_best: Option<(u8, u16, &str)> = None;
        for field in secondary_fields {
            if field.text.trim().is_empty() {
                continue;
            }
            let field_haystack = Utf32Str::new(field.text, utf32_buf);
            if let Some(score) = atom.score(field_haystack, matcher) {
                let replace = match token_best {
                    None => true,
                    Some((best_prio, best_score, _)) => {
                        field.priority < best_prio
                            || (field.priority == best_prio && score > best_score)
                    }
                };
                if replace {
                    token_best = Some((field.priority, score, field.hint.as_str()));
                }
            }
        }

        let (prio, score, hint) = token_best?;
        secondary_score = secondary_score.saturating_add(u32::from(score));
        let replace_hint = match &best_hint {
            None => true,
            Some((cur_prio, cur_score, _)) => {
                prio < *cur_prio || (prio == *cur_prio && score > *cur_score)
            }
        };
        if replace_hint {
            best_hint = Some((prio, score, hint.to_string()));
        }
    }

    title_match_indices.sort_unstable();
    title_match_indices.dedup();

    let all_in_title = title_matched_count == query.atoms.len();
    let title_normalized = normalize_whitespace_lower(primary_title);
    let tier = if all_in_title {
        if title_normalized == query.normalized_lower {
            5
        } else if title_normalized.starts_with(&query.normalized_lower) {
            4
        } else if title_normalized.contains(&query.normalized_lower) {
            3
        } else {
            2
        }
    } else if title_matched_count > 0 {
        1
    } else {
        0
    };

    let match_hint = if all_in_title {
        None
    } else {
        best_hint.map(|(_, _, hint)| hint)
    };

    Some(MatchEvaluation {
        tier,
        title_score,
        secondary_score,
        title_match_indices,
        match_hint,
    })
}

pub(super) fn asset_kind_keyword(kind: AssetKind) -> (&'static str, &'static str) {
    match kind {
        AssetKind::Pdf => ("pdf", "Kind: PDF"),
        AssetKind::Office => ("office", "Kind: Office"),
        AssetKind::Image => ("image", "Kind: Image"),
        AssetKind::Audio => ("audio", "Kind: Audio"),
        AssetKind::Text => ("text note", "Kind: Text"),
        AssetKind::Other => ("other file", "Kind: File"),
    }
}

pub(super) fn resolve_theme_names(
    theme_ids: &[String],
    theme_map: &HashMap<String, String>,
) -> Vec<String> {
    theme_ids
        .iter()
        .filter_map(|id| theme_map.get(id).cloned())
        .collect()
}

pub(super) fn short_month_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

pub(super) fn full_month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

pub(super) fn format_week_range(monday: NaiveDate) -> String {
    let sunday = monday + Duration::days(6);
    if monday.year() == sunday.year() {
        format!(
            "{} {} – {} {}, {}",
            short_month_name(monday.month()),
            monday.day(),
            short_month_name(sunday.month()),
            sunday.day(),
            sunday.year()
        )
    } else {
        format!(
            "{} {}, {} – {} {}, {}",
            short_month_name(monday.month()),
            monday.day(),
            monday.year(),
            short_month_name(sunday.month()),
            sunday.day(),
            sunday.year()
        )
    }
}

pub(super) fn format_week_of_label(monday: NaiveDate) -> String {
    format!(
        "Week of {} {}, {}",
        short_month_name(monday.month()),
        monday.day(),
        monday.year()
    )
}

pub(super) fn build_week_date_aliases(monday: NaiveDate) -> String {
    let sunday = monday + Duration::days(6);
    let mut parts = vec![
        format_iso_date(monday),
        format!("{:04}-{:02}", monday.year(), monday.month()),
        format!("{} {}", full_month_name(monday.month()), monday.year()),
        format!("{} {}", short_month_name(monday.month()), monday.year()),
        format_week_range(monday),
    ];
    if sunday.month() != monday.month() || sunday.year() != monday.year() {
        parts.push(format!("{:04}-{:02}", sunday.year(), sunday.month()));
        parts.push(format!(
            "{} {}",
            full_month_name(sunday.month()),
            sunday.year()
        ));
        parts.push(format!(
            "{} {}",
            short_month_name(sunday.month()),
            sunday.year()
        ));
    }
    parts.join(" ")
}

pub(super) fn truncate_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = collapsed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub(super) fn resolve_today(override_today: Option<&str>) -> Result<NaiveDate, VaultError> {
    match override_today.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
            VaultError::Validation(format!(
                "Invalid today date '{raw}': expected YYYY-MM-DD."
            ))
        }),
        None => Ok(Local::now().date_naive()),
    }
}

pub(super) fn resolve_limit(raw: Option<u32>) -> Result<usize, VaultError> {
    match raw {
        None => Ok(DEFAULT_COMMAND_PALETTE_LIMIT_PER_GROUP as usize),
        Some(0) => Err(VaultError::Validation(format!(
            "limit_per_group must be between 1 and {MAX_COMMAND_PALETTE_LIMIT_PER_GROUP}."
        ))),
        Some(n) if n > MAX_COMMAND_PALETTE_LIMIT_PER_GROUP => Err(VaultError::Validation(format!(
            "limit_per_group must be between 1 and {MAX_COMMAND_PALETTE_LIMIT_PER_GROUP}, got {n}."
        ))),
        Some(n) => Ok(n as usize),
    }
}
