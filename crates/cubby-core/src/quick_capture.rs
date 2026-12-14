use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureStudent {
    pub id: String,
    pub short_name: String,
    pub full_name: String,
    pub aliases: Vec<String>,
    pub active: bool,
}

impl QuickCaptureStudent {
    pub fn readable_name(&self) -> &str {
        let short = self.short_name.trim();
        if !short.is_empty() {
            short
        } else {
            self.full_name.trim()
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum StudentMatchSource {
    ShortName,
    FullName,
    Alias,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MatchedStudentMention {
    pub raw_token: String,
    pub student_id: String,
    pub readable_name: String,
    pub matched_text: String,
    pub match_source: StudentMatchSource,
    pub is_prefix: bool,
    pub is_leading: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AmbiguousStudentCandidate {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AmbiguousMention {
    pub raw_token: String,
    pub query: String,
    pub candidates: Vec<AmbiguousStudentCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UnmatchedMention {
    pub raw_token: String,
    pub query: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureParseResult {
    pub raw_text: String,
    pub body: String,
    pub student_ids: Vec<String>,
    pub matched_mentions: Vec<MatchedStudentMention>,
    pub ambiguous_mentions: Vec<AmbiguousMention>,
    pub unmatched_mentions: Vec<UnmatchedMention>,
    pub domain_names: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum AutocompleteTriggerKind {
    Student,
    Domain,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteTrigger {
    pub kind: AutocompleteTriggerKind,
    pub query: String,
    pub trigger_start: usize,
    pub trigger_end: usize,
    pub is_quoted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AutocompleteInsertion {
    pub text: String,
    pub cursor_byte: usize,
}

#[derive(Debug, Clone)]
struct StudentVariant<'a> {
    student: &'a QuickCaptureStudent,
    text: &'a str,
    source: StudentMatchSource,
}

fn collect_active_variants(students: &[QuickCaptureStudent]) -> Vec<StudentVariant<'_>> {
    let mut variants = Vec::new();
    for student in students.iter().filter(|s| s.active) {
        let short = student.short_name.trim();
        if !short.is_empty() {
            variants.push(StudentVariant {
                student,
                text: short,
                source: StudentMatchSource::ShortName,
            });
        }
        let full = student.full_name.trim();
        if !full.is_empty() {
            variants.push(StudentVariant {
                student,
                text: full,
                source: StudentMatchSource::FullName,
            });
        }
        for alias in &student.aliases {
            let trimmed = alias.trim();
            if !trimmed.is_empty() {
                variants.push(StudentVariant {
                    student,
                    text: trimmed,
                    source: StudentMatchSource::Alias,
                });
            }
        }
    }
    variants
}

/// Checks if `haystack` starts with `needle` using Unicode case-insensitive char folding,
/// returning the exact byte length consumed in `haystack`.
fn starts_with_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let mut hay_chars = haystack.char_indices();
    let mut needle_lower = needle.chars().flat_map(|c| c.to_lowercase());
    let mut matched_end = 0;

    let mut current_hay_lower = None::<std::char::ToLowercase>;
    for n_ch in &mut needle_lower {
        let h_ch = loop {
            if let Some(ref mut iter) = current_hay_lower {
                if let Some(c) = iter.next() {
                    break c;
                }
            }
            let (idx, ch) = hay_chars.next()?;
            matched_end = idx + ch.len_utf8();
            current_hay_lower = Some(ch.to_lowercase());
        };
        if h_ch != n_ch {
            return None;
        }
    }

    // Ensure any remaining folded chars from the last consumed haystack char also match remaining needle
    if let Some(ref mut iter) = current_hay_lower {
        if iter.next().is_some() {
            return None;
        }
    }

    Some(matched_end)
}

fn is_cjk_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x11FF // Hangul Jamo
        | 0x3040..=0x309F // Hiragana
        | 0x30A0..=0x30FF // Katakana
        | 0x3130..=0x318F // Hangul Compatibility Jamo
        | 0x31F0..=0x31FF // Katakana Phonetic Extensions
        | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xAC00..=0xD7AF // Hangul Syllables
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF65..=0xFF9F // Halfwidth Katakana
        | 0x20000..=0x2EBEF // CJK Unified Ideographs Extensions B-F
        | 0x2F800..=0x2FA1F // CJK Compatibility Ideographs Supplement
        | 0x30000..=0x323AF // CJK Unified Ideographs Extensions G-H
    )
}

fn is_sigil_preceded_by_boundary(text: &str, sigil_byte: usize, sigil: char) -> bool {
    match text[..sigil_byte].chars().next_back() {
        None => true,
        Some('#') if sigil == '#' => false,
        Some(prev) => !prev.is_alphanumeric() && prev != '_' || is_cjk_char(prev),
    }
}

fn is_end_boundary(rest: &str, byte_len: usize) -> bool {
    match rest[byte_len..].chars().next() {
        None => true,
        Some(next) => {
            (!next.is_alphanumeric() && next != '_')
                || is_cjk_char(next)
                || rest[..byte_len].chars().next_back().is_some_and(is_cjk_char)
        }
    }
}

#[derive(Debug, Clone)]
enum MentionOutcome<'a> {
    Matched {
        student: &'a QuickCaptureStudent,
        matched_text: String,
        source: StudentMatchSource,
        is_prefix: bool,
    },
    Ambiguous {
        query: String,
        candidates: Vec<&'a QuickCaptureStudent>,
    },
    Unmatched {
        query: String,
    },
}

#[derive(Debug, Clone)]
struct ScannedMention<'a> {
    start: usize,
    end: usize,
    raw_token: String,
    outcome: MentionOutcome<'a>,
}

fn extract_unquoted_token(after_sigil: &str) -> usize {
    let mut end = 0;
    let mut chars = after_sigil.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch.is_alphanumeric() || ch == '_' {
            end = idx + ch.len_utf8();
        } else if matches!(ch, '-' | '\'' | '’') && end > 0 {
            if let Some(&(_, next_ch)) = chars.peek() {
                if next_ch.is_alphanumeric() {
                    end = idx + ch.len_utf8();
                    continue;
                }
            }
            break;
        } else {
            break;
        }
    }
    end
}

fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(|c| c.to_lowercase())
        .eq(b.chars().flat_map(|c| c.to_lowercase()))
}

fn find_closing_quote_on_line(after_open_quote: &str) -> Option<usize> {
    for (idx, ch) in after_open_quote.char_indices() {
        if ch == '"' {
            return Some(idx);
        }
        if ch == '\n' || ch == '\r' {
            return None;
        }
    }
    None
}

fn outcome_from_distinct_matches<'a>(
    matches: Vec<&StudentVariant<'a>>,
    query: &str,
    is_prefix: bool,
) -> Option<MentionOutcome<'a>> {
    let mut distinct: Vec<&StudentVariant<'a>> = Vec::new();
    for variant in matches {
        if !distinct
            .iter()
            .any(|existing| existing.student.id == variant.student.id)
        {
            distinct.push(variant);
        }
    }

    match distinct.len() {
        0 => None,
        1 => {
            let winner = distinct[0];
            Some(MentionOutcome::Matched {
                student: winner.student,
                matched_text: winner.text.to_string(),
                source: winner.source,
                is_prefix,
            })
        }
        _ => Some(MentionOutcome::Ambiguous {
            query: query.to_string(),
            candidates: distinct.into_iter().map(|v| v.student).collect(),
        }),
    }
}

fn resolve_query_against_variants<'a>(
    query: &str,
    variants: &[StudentVariant<'a>],
) -> MentionOutcome<'a> {
    let exact: Vec<&StudentVariant<'a>> = variants
        .iter()
        .filter(|v| eq_ignore_case(query, v.text))
        .collect();
    if let Some(outcome) = outcome_from_distinct_matches(exact, query, false) {
        return outcome;
    }

    let prefixes: Vec<&StudentVariant<'a>> = variants
        .iter()
        .filter(|v| starts_with_ignore_case(v.text, query).is_some())
        .collect();
    if let Some(outcome) = outcome_from_distinct_matches(prefixes, query, true) {
        return outcome;
    }

    MentionOutcome::Unmatched {
        query: query.to_string(),
    }
}

fn match_mention_at<'a>(
    after_at: &str,
    variants: &[StudentVariant<'a>],
) -> Option<(usize, MentionOutcome<'a>)> {
    if let Some(after_quote) = after_at.strip_prefix('"') {
        if let Some(close_idx) = find_closing_quote_on_line(after_quote) {
            let inner = after_quote[..close_idx].trim();
            let consumed = 1 + close_idx + 1;
            if inner.is_empty() {
                return Some((consumed, MentionOutcome::Unmatched { query: String::new() }));
            }
            return Some((consumed, resolve_query_against_variants(inner, variants)));
        }
    }

    let mut best_len = 0usize;
    let mut best_matches: Vec<&StudentVariant<'a>> = Vec::new();

    for variant in variants {
        if let Some(len) = starts_with_ignore_case(after_at, variant.text) {
            if is_end_boundary(after_at, len) {
                if len > best_len {
                    best_len = len;
                    best_matches.clear();
                    best_matches.push(variant);
                } else if len == best_len {
                    best_matches.push(variant);
                }
            }
        }
    }

    if best_len > 0 {
        let query = &after_at[..best_len];
        if let Some(outcome) = outcome_from_distinct_matches(best_matches, query, false) {
            return Some((best_len, outcome));
        }
    }

    let token_len = extract_unquoted_token(after_at);
    if token_len == 0 {
        return None;
    }
    let query = &after_at[..token_len];
    let prefixes: Vec<&StudentVariant<'a>> = variants
        .iter()
        .filter(|v| starts_with_ignore_case(v.text, query).is_some())
        .collect();
    let outcome = outcome_from_distinct_matches(prefixes, query, true).unwrap_or_else(|| {
        MentionOutcome::Unmatched {
            query: query.to_string(),
        }
    });
    Some((token_len, outcome))
}

fn is_possessive_suffix(after_mention: &str) -> bool {
    let mut chars = after_mention.chars();
    let Some(quote) = chars.next() else {
        return false;
    };
    if quote != '\'' && quote != '’' {
        return false;
    }
    matches!(chars.next(), Some('s' | 'S'))
        && !chars.next().is_some_and(|c| c.is_alphanumeric())
}

#[derive(Debug, Clone)]
struct ScannedDomain {
    start: usize,
    end: usize,
    name: String,
}

fn match_domain_at(after_hash: &str) -> Option<(usize, String)> {
    if let Some(after_quote) = after_hash.strip_prefix('"') {
        if let Some(close_idx) = find_closing_quote_on_line(after_quote) {
            let inner = after_quote[..close_idx].trim();
            if inner.is_empty() {
                return None;
            }
            return Some((1 + close_idx + 1, inner.to_string()));
        }
        return None;
    }

    let token_len = extract_unquoted_token(after_hash);
    if token_len == 0 {
        return None;
    }
    let token = &after_hash[..token_len];
    if !token.chars().any(char::is_alphabetic) {
        return None;
    }
    Some((token_len, token.to_string()))
}

fn slice_without_domains(raw_text: &str, start: usize, end: usize, domains: &[ScannedDomain]) -> String {
    let mut out = String::new();
    let mut cursor = start;
    for domain in domains {
        if domain.end <= start {
            continue;
        }
        if domain.start >= end {
            break;
        }
        if domain.start > cursor {
            out.push_str(&raw_text[cursor..domain.start]);
        }
        cursor = domain.end.min(end);
    }
    if cursor < end {
        out.push_str(&raw_text[cursor..end]);
    }
    out
}

fn is_only_whitespace_and_domains(
    raw_text: &str,
    start: usize,
    end: usize,
    domains: &[ScannedDomain],
) -> bool {
    slice_without_domains(raw_text, start, end, domains)
        .trim()
        .is_empty()
}

fn is_leading_connector_gap(
    raw_text: &str,
    start: usize,
    end: usize,
    domains: &[ScannedDomain],
) -> bool {
    let stripped = slice_without_domains(raw_text, start, end, domains);
    let trimmed = stripped.trim();
    trimmed.is_empty()
        || trimmed == ","
        || trimmed == "&"
        || trimmed
            .strip_prefix(',')
            .is_some_and(|rest| rest.trim() == "&")
}

fn starts_with_and_conjunction(s: &str) -> bool {
    if s.len() < 3 || !s.is_char_boundary(3) || !s[..3].eq_ignore_ascii_case("and") {
        return false;
    }
    match s[3..].chars().next() {
        None => true,
        Some(next) => !next.is_alphanumeric() && next != '_',
    }
}

fn is_leading_trailing_punctuation(ch: char) -> bool {
    matches!(ch, ':' | '-' | '—' | ',')
}

fn compute_leading_prefix(
    raw_text: &str,
    mentions: &[ScannedMention<'_>],
    domains: &[ScannedDomain],
) -> (usize, usize) {
    let Some(first) = mentions.first() else {
        return (0, 0);
    };
    if !is_only_whitespace_and_domains(raw_text, 0, first.start, domains)
        || !matches!(first.outcome, MentionOutcome::Matched { .. })
        || is_possessive_suffix(&raw_text[first.end..])
    {
        return (0, 0);
    }

    let mut leading_count = 1usize;
    for i in 1..mentions.len() {
        let prev = &mentions[i - 1];
        let curr = &mentions[i];
        if is_leading_connector_gap(raw_text, prev.end, curr.start, domains)
            && matches!(curr.outcome, MentionOutcome::Matched { .. })
            && !is_possessive_suffix(&raw_text[curr.end..])
        {
            leading_count = i + 1;
        } else {
            break;
        }
    }

    let last = &mentions[leading_count - 1];
    let after_last = slice_without_domains(raw_text, last.end, raw_text.len(), domains);
    let after_trimmed = after_last.trim_start();
    if after_trimmed.starts_with('&')
        || after_trimmed
            .strip_prefix(',')
            .is_some_and(|rest| rest.trim_start().starts_with('&'))
        || starts_with_and_conjunction(after_trimmed)
    {
        return (0, 0);
    }

    let mut cursor = advance_past_ws_and_domains(raw_text, last.end, domains);
    if let Some(ch) = raw_text[cursor..].chars().next() {
        if is_leading_trailing_punctuation(ch) {
            cursor += ch.len_utf8();
            cursor = advance_past_ws_and_domains(raw_text, cursor, domains);
        }
    }

    (leading_count, cursor)
}

fn advance_past_ws_and_domains(raw_text: &str, mut cursor: usize, domains: &[ScannedDomain]) -> usize {
    loop {
        let ws = raw_text[cursor..].len() - raw_text[cursor..].trim_start().len();
        cursor += ws;
        if let Some(domain) = domains.iter().find(|d| d.start == cursor) {
            cursor = domain.end;
        } else {
            return cursor;
        }
    }
}

fn normalize_prose_whitespace(input: &str) -> String {
    let mut lines: Vec<String> = input
        .split('\n')
        .map(|line| {
            let mut normalized = String::with_capacity(line.len());
            let mut prev_space = true;
            for ch in line.chars() {
                if ch == '\r' {
                    continue;
                }
                if ch.is_whitespace() {
                    if !prev_space {
                        normalized.push(' ');
                        prev_space = true;
                    }
                } else {
                    normalized.push(ch);
                    prev_space = false;
                }
            }
            if normalized.ends_with(' ') {
                normalized.pop();
            }
            normalized
        })
        .collect();

    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    lines.join("\n")
}

fn push_unique_ignore_case(vec: &mut Vec<String>, value: &str) {
    if !vec.iter().any(|existing| eq_ignore_case(existing, value)) {
        vec.push(value.to_string());
    }
}

fn push_unique(vec: &mut Vec<String>, id: &str) {
    if !vec.iter().any(|existing| existing == id) {
        vec.push(id.to_string());
    }
}

fn is_closing_sentence_punctuation(ch: char) -> bool {
    matches!(ch, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '。' | '，' | '！' | '？')
}

#[derive(Copy, Clone)]
enum TokenRef {
    Mention(usize),
    Domain(usize),
}

fn scan_mentions_and_domains<'a>(
    raw_text: &str,
    variants: &[StudentVariant<'a>],
) -> (Vec<ScannedMention<'a>>, Vec<ScannedDomain>) {
    let mut mentions = Vec::new();
    let mut domains = Vec::new();
    let mut idx = 0;

    while idx < raw_text.len() {
        let ch = raw_text[idx..].chars().next().expect("valid char");
        if ch == '@' && is_sigil_preceded_by_boundary(raw_text, idx, '@') {
            if let Some((consumed, outcome)) = match_mention_at(&raw_text[idx + 1..], variants) {
                let end = idx + 1 + consumed;
                mentions.push(ScannedMention {
                    start: idx,
                    end,
                    raw_token: raw_text[idx..end].to_string(),
                    outcome,
                });
                idx = end;
                continue;
            }
        } else if ch == '#' && is_sigil_preceded_by_boundary(raw_text, idx, '#') {
            if let Some((consumed, name)) = match_domain_at(&raw_text[idx + 1..]) {
                let end = idx + 1 + consumed;
                domains.push(ScannedDomain {
                    start: idx,
                    end,
                    name,
                });
                idx = end;
                continue;
            }
        }
        idx += ch.len_utf8();
    }

    (mentions, domains)
}

fn populate_mention_diagnostics(
    mentions: &[ScannedMention<'_>],
    leading_count: usize,
    result: &mut QuickCaptureParseResult,
) {
    for (i, mention) in mentions.iter().enumerate() {
        let is_leading = i < leading_count;
        match &mention.outcome {
            MentionOutcome::Matched {
                student,
                matched_text,
                source,
                is_prefix,
            } => {
                push_unique(&mut result.student_ids, &student.id);
                result.matched_mentions.push(MatchedStudentMention {
                    raw_token: mention.raw_token.clone(),
                    student_id: student.id.clone(),
                    readable_name: student.readable_name().to_string(),
                    matched_text: matched_text.clone(),
                    match_source: *source,
                    is_prefix: *is_prefix,
                    is_leading,
                });
            }
            MentionOutcome::Ambiguous { query, candidates } => {
                if !result
                    .ambiguous_mentions
                    .iter()
                    .any(|existing| eq_ignore_case(&existing.query, query))
                {
                    result.ambiguous_mentions.push(AmbiguousMention {
                        raw_token: mention.raw_token.clone(),
                        query: query.clone(),
                        candidates: candidates
                            .iter()
                            .map(|c| AmbiguousStudentCandidate {
                                student_id: c.id.clone(),
                                short_name: c.short_name.clone(),
                                full_name: c.full_name.clone(),
                            })
                            .collect(),
                    });
                }
            }
            MentionOutcome::Unmatched { query } => {
                if !result
                    .unmatched_mentions
                    .iter()
                    .any(|existing| eq_ignore_case(&existing.query, query))
                {
                    result.unmatched_mentions.push(UnmatchedMention {
                        raw_token: mention.raw_token.clone(),
                        query: query.clone(),
                    });
                }
            }
        }
    }
}

fn reconstruct_prose_body(
    raw_text: &str,
    mentions: &[ScannedMention<'_>],
    domains: &[ScannedDomain],
    leading_count: usize,
    body_start: usize,
) -> String {
    let mut ordered_tokens: Vec<(usize, TokenRef)> = Vec::with_capacity(mentions.len() + domains.len());
    for (i, m) in mentions.iter().enumerate() {
        ordered_tokens.push((m.start, TokenRef::Mention(i)));
    }
    for (i, d) in domains.iter().enumerate() {
        ordered_tokens.push((d.start, TokenRef::Domain(i)));
    }
    ordered_tokens.sort_by_key(|(start, _)| *start);

    let mut body = String::new();
    let mut cursor = body_start;
    for (_, token_ref) in ordered_tokens {
        match token_ref {
            TokenRef::Mention(i) => {
                let mention = &mentions[i];
                if i < leading_count || mention.start < cursor {
                    continue;
                }
                if let MentionOutcome::Matched { student, .. } = &mention.outcome {
                    body.push_str(&raw_text[cursor..mention.start]);
                    body.push_str(student.readable_name());
                    cursor = mention.end;
                }
            }
            TokenRef::Domain(i) => {
                let domain = &domains[i];
                if domain.start < cursor {
                    continue;
                }
                body.push_str(&raw_text[cursor..domain.start]);
                if raw_text[domain.end..]
                    .chars()
                    .next()
                    .is_some_and(is_closing_sentence_punctuation)
                {
                    while body.ends_with([' ', '\t']) {
                        body.pop();
                    }
                }
                cursor = domain.end;
            }
        }
    }
    if cursor < raw_text.len() {
        body.push_str(&raw_text[cursor..]);
    }

    normalize_prose_whitespace(&body)
}

/// Parses a quick-capture classroom note into student attributions, domain names,
/// ambiguity/unmatched diagnostics, and clean natural prose without touching any database.
pub fn parse_quick_capture(
    raw_text: &str,
    students: &[QuickCaptureStudent],
) -> QuickCaptureParseResult {
    let variants = collect_active_variants(students);
    let (mentions, domains) = scan_mentions_and_domains(raw_text, &variants);
    let (leading_count, body_start) = compute_leading_prefix(raw_text, &mentions, &domains);

    let mut result = QuickCaptureParseResult {
        raw_text: raw_text.to_string(),
        ..Default::default()
    };

    for domain in &domains {
        push_unique_ignore_case(&mut result.domain_names, &domain.name);
    }

    populate_mention_diagnostics(&mentions, leading_count, &mut result);
    result.body = reconstruct_prose_body(raw_text, &mentions, &domains, leading_count, body_start);
    result
}

pub fn detect_autocomplete_trigger(
    text: &str,
    cursor_byte: usize,
) -> Option<AutocompleteTrigger> {
    let mut cursor = cursor_byte.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }

    let line_start = text[..cursor]
        .rfind(['\n', '\r'])
        .map(|pos| pos + 1)
        .unwrap_or(0);

    let mut active: Option<(AutocompleteTriggerKind, usize, usize, bool)> = None;
    let mut iter = text[line_start..cursor].char_indices().peekable();

    while let Some((rel_idx, ch)) = iter.next() {
        let abs_idx = line_start + rel_idx;
        if let Some((_, _, _, is_quoted)) = active {
            if is_quoted {
                if ch == '"' {
                    active = None;
                }
                continue;
            } else if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '\'' | '’') {
                continue;
            } else {
                active = None;
            }
        }

        let kind = match ch {
            '@' => Some(AutocompleteTriggerKind::Student),
            '#' => Some(AutocompleteTriggerKind::Domain),
            _ => None,
        };
        if let Some(kind) = kind {
            if is_sigil_preceded_by_boundary(text, abs_idx, ch) {
                let next_is_quote = iter.peek().is_some_and(|&(_, next_ch)| next_ch == '"');
                if next_is_quote {
                    iter.next();
                    active = Some((kind, abs_idx, abs_idx + 2, true));
                } else {
                    active = Some((kind, abs_idx, abs_idx + 1, false));
                }
            }
        }
    }

    active.map(|(kind, trigger_start, query_start, is_quoted)| AutocompleteTrigger {
        kind,
        query: text[query_start..cursor].to_string(),
        trigger_start,
        trigger_end: cursor,
        is_quoted,
    })
}

pub fn format_autocomplete_token(kind: AutocompleteTriggerKind, label: &str) -> String {
    let sigil = match kind {
        AutocompleteTriggerKind::Student => '@',
        AutocompleteTriggerKind::Domain => '#',
    };
    let trimmed = label.trim();
    let needs_quotes = trimmed.is_empty()
        || extract_unquoted_token(trimmed) != trimmed.len()
        || (kind == AutocompleteTriggerKind::Domain && !trimmed.chars().any(char::is_alphabetic));
    if needs_quotes {
        let sanitized = trimmed.replace('"', "");
        format!("{sigil}\"{sanitized}\"")
    } else {
        format!("{sigil}{trimmed}")
    }
}

pub fn apply_autocomplete_completion(
    text: &str,
    trigger: &AutocompleteTrigger,
    completion_value: &str,
) -> AutocompleteInsertion {
    let token = format_autocomplete_token(trigger.kind, completion_value);

    let mut start = trigger.trigger_start.min(text.len());
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = trigger.trigger_end.min(text.len()).max(start);
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    if trigger.is_quoted && text[end..].starts_with('"') {
        end += 1;
    }

    let before = &text[..start];
    let after = &text[end..];

    let (separator, cursor_advance_past_existing_space) = if after.is_empty() {
        (" ", 0)
    } else if after.starts_with(' ') || after.starts_with('\t') {
        ("", 1)
    } else if after
        .chars()
        .next()
        .is_some_and(|c| c == '\n' || c == '\r' || is_closing_sentence_punctuation(c))
    {
        ("", 0)
    } else {
        (" ", 0)
    };

    let mut out = String::with_capacity(before.len() + token.len() + separator.len() + after.len());
    out.push_str(before);
    out.push_str(&token);
    out.push_str(separator);
    out.push_str(after);

    let cursor_byte = before.len() + token.len() + separator.len() + cursor_advance_past_existing_space;
    AutocompleteInsertion {
        text: out,
        cursor_byte,
    }
}

/// Converts a JS/DOM UTF-16 code-unit offset into a valid UTF-8 byte offset in `text`.
pub fn utf16_offset_to_utf8_byte(text: &str, utf16_offset: u32) -> usize {
    let mut remaining = utf16_offset as usize;
    for (byte_idx, ch) in text.char_indices() {
        if remaining == 0 {
            return byte_idx;
        }
        let units = ch.len_utf16();
        if remaining < units {
            return byte_idx;
        }
        remaining -= units;
    }
    text.len()
}

/// Converts a UTF-8 byte offset in `text` into a JS/DOM UTF-16 code-unit offset.
pub fn utf8_byte_to_utf16_offset(text: &str, utf8_byte: usize) -> u32 {
    let mut clamped = utf8_byte.min(text.len());
    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
    text[..clamped].encode_utf16().count() as u32
}

/// Replaces every scanned `@mention` matching `raw_token` with `replacement` using the
/// exact Phase 1 scanner spans (never corrupting longer mentions or emails).
pub fn replace_mention_token(
    raw_text: &str,
    students: &[QuickCaptureStudent],
    raw_token: &str,
    replacement: &str,
) -> String {
    let variants = collect_active_variants(students);
    let (mentions, _) = scan_mentions_and_domains(raw_text, &variants);
    let mut out = String::with_capacity(raw_text.len() + replacement.len());
    let mut cursor = 0usize;
    for mention in mentions {
        if mention.raw_token == raw_token {
            out.push_str(&raw_text[cursor..mention.start]);
            out.push_str(replacement);
            cursor = mention.end;
        }
    }
    out.push_str(&raw_text[cursor..]);
    out
}

/// Dismisses every scanned `#domain` matching `domain_name` (case-insensitive) into plain text
/// without its `#` sigil or quotes, preserving the word in the observation prose.
pub fn dismiss_domain_token_as_plain_text(
    raw_text: &str,
    students: &[QuickCaptureStudent],
    domain_name: &str,
) -> String {
    let variants = collect_active_variants(students);
    let (_, domains) = scan_mentions_and_domains(raw_text, &variants);
    let mut out = String::with_capacity(raw_text.len());
    let mut cursor = 0usize;
    for domain in domains {
        if eq_ignore_case(&domain.name, domain_name) {
            out.push_str(&raw_text[cursor..domain.start]);
            out.push_str(&domain.name);
            cursor = domain.end;
        }
    }
    out.push_str(&raw_text[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn student(id: &str, short_name: &str, full_name: &str, aliases: &[&str]) -> QuickCaptureStudent {
        QuickCaptureStudent {
            id: id.to_string(),
            short_name: short_name.to_string(),
            full_name: full_name.to_string(),
            aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
            active: true,
        }
    }

    #[test]
    fn resolves_single_leading_mention_and_preserves_raw_text() {
        let roster = vec![student("s1", "Mia", "Mia Wong", &[])];
        let parsed = parse_quick_capture("@Mia: counted to twenty independently", &roster);

        assert_eq!(parsed.raw_text, "@Mia: counted to twenty independently");
        assert_eq!(parsed.body, "counted to twenty independently");
        assert_eq!(parsed.student_ids, vec!["s1"]);
        assert_eq!(parsed.matched_mentions.len(), 1);
        assert_eq!(parsed.matched_mentions[0].readable_name, "Mia");
        assert!(parsed.matched_mentions[0].is_leading);
        assert!(parsed.ambiguous_mentions.is_empty());
        assert!(parsed.unmatched_mentions.is_empty());
        assert!(parsed.domain_names.is_empty());
    }

    #[test]
    fn resolves_case_insensitive_unicode_cjk_aliases_and_ignores_inactive_students() {
        let mut archived = student("s_old", "Mia", "Mia Old", &[]);
        archived.active = false;
        let roster = vec![
            archived,
            student("s_mia", "Mia", "Mia Wong", &["小美", "Mimi"]),
            student("s_jose", "José", "José García", &["Pepe"]),
            student("s_xiaoming", "小明", "张小明", &[]),
        ];

        // Case-insensitive short_name + ignores archived Mia
        let r1 = parse_quick_capture("@mIa: built a block bridge", &roster);
        assert_eq!(r1.student_ids, vec!["s_mia"]);
        assert_eq!(r1.body, "built a block bridge");
        assert_eq!(r1.matched_mentions[0].match_source, StudentMatchSource::ShortName);

        // Unicode case-insensitive match + alias
        let r2 = parse_quick_capture("@JOSÉ: helped @pepe", &roster);
        assert_eq!(r2.student_ids, vec!["s_jose"]);
        assert_eq!(r2.body, "helped José");
        assert_eq!(r2.matched_mentions.len(), 2);
        assert_eq!(r2.matched_mentions[1].match_source, StudentMatchSource::Alias);

        // CJK alias inline + CJK full_name
        let r3 = parse_quick_capture("@张小明: shared origami with @小美", &roster);
        assert_eq!(r3.student_ids, vec!["s_xiaoming", "s_mia"]);
        assert_eq!(r3.matched_mentions[0].match_source, StudentMatchSource::FullName);
        assert_eq!(r3.matched_mentions[1].match_source, StudentMatchSource::Alias);
        assert_eq!(r3.body, "shared origami with Mia");
    }

    #[test]
    fn resolves_longest_match_unquoted_and_quoted_multiword_mentions() {
        let roster = vec![
            student("s_leo", "Leo", "Leo Smith", &[]),
            student("s_leo_chen", "Leo C.", "Leo Chen", &["Little Leo"]),
            student("s_mary", "Mary Jane", "Mary Jane Parker", &[]),
        ];

        // Unquoted multi-word full_name wins over shorter "Leo"
        let r1 = parse_quick_capture("@Leo Chen painted a dragon", &roster);
        assert_eq!(r1.student_ids, vec!["s_leo_chen"]);
        assert_eq!(r1.body, "painted a dragon");
        assert_eq!(r1.matched_mentions[0].match_source, StudentMatchSource::FullName);

        // Punctuated short_name ("Leo C.") wins over "Leo"
        let r2 = parse_quick_capture("Asked @Leo C. to share with @Mary Jane.", &roster);
        assert_eq!(r2.student_ids, vec!["s_leo_chen", "s_mary"]);
        assert_eq!(r2.body, "Asked Leo C. to share with Mary Jane.");

        // Quoted multi-word mention inline and leading
        let r3 = parse_quick_capture("@\"Leo Chen\": helped @\"Little Leo\"? No, helped @\"Mary Jane Parker\"", &roster);
        assert_eq!(r3.student_ids, vec!["s_leo_chen", "s_mary"]);
        assert_eq!(r3.body, "helped Leo C.? No, helped Mary Jane");
    }

    #[test]
    fn resolves_unambiguous_prefixes_reports_ambiguous_candidates_and_surfaces_unmatched() {
        let mut inactive_mia = student("s_inactive", "Mia2", "Mia Inactive", &[]);
        inactive_mia.active = false;
        let roster = vec![
            inactive_mia,
            student("s_mia", "Mia", "Mia Wong", &["Mimi"]),
            student("s_leo_c", "Leo C.", "Leo Chen", &[]),
            student("s_leo_m", "Leo M.", "Leo Martinez", &[]),
            student("s_max", "Max", "Max Kim", &["MX"]),
        ];

        // Unambiguous prefix @Mi -> Mia (and inactive Mia2 does not cause ambiguity)
        let r1 = parse_quick_capture("Asked @Mi to hand out brushes", &roster);
        assert_eq!(r1.student_ids, vec!["s_mia"]);
        assert_eq!(r1.body, "Asked Mia to hand out brushes");
        assert!(r1.matched_mentions[0].is_prefix);
        assert!(r1.ambiguous_mentions.is_empty());

        // Ambiguous prefix @Leo -> reports both Leo C. and Leo M.
        let r2 = parse_quick_capture("@Leo shared trains with @Max", &roster);
        assert_eq!(r2.student_ids, vec!["s_max"]);
        assert_eq!(r2.ambiguous_mentions.len(), 1);
        assert_eq!(r2.ambiguous_mentions[0].raw_token, "@Leo");
        assert_eq!(r2.ambiguous_mentions[0].query, "Leo");
        let candidate_ids: Vec<&str> = r2.ambiguous_mentions[0]
            .candidates
            .iter()
            .map(|c| c.student_id.as_str())
            .collect();
        assert_eq!(candidate_ids, vec!["s_leo_c", "s_leo_m"]);
        // Ambiguous mention stays intact in body so nothing is silently lost
        assert_eq!(r2.body, "@Leo shared trains with Max");

        // Unmatched @Unknown and email address ignored
        let r3 = parse_quick_capture("Email parent@example.com about @Unknown and @Unknown", &roster);
        assert!(r3.student_ids.is_empty());
        assert!(r3.ambiguous_mentions.is_empty());
        assert_eq!(r3.unmatched_mentions.len(), 1);
        assert_eq!(r3.unmatched_mentions[0].raw_token, "@Unknown");
        assert_eq!(r3.unmatched_mentions[0].query, "Unknown");
        assert_eq!(r3.body, "Email parent@example.com about @Unknown and @Unknown");
    }

    #[test]
    fn strips_leading_mentions_with_connectors_and_punctuation_and_replaces_inline_mentions() {
        let roster = vec![
            student("s_mia", "Mia", "Mia Wong", &[]),
            student("s_leo", "Leo C.", "Leo Chen", &[]),
            student("s_max", "Max", "Max Kim", &[]),
        ];

        let r1 = parse_quick_capture("@Mia, @Leo C.: shared trains with @Max", &roster);
        assert_eq!(r1.student_ids, vec!["s_mia", "s_leo", "s_max"]);
        assert_eq!(r1.body, "shared trains with Max");
        assert!(r1.matched_mentions[0].is_leading);
        assert!(r1.matched_mentions[1].is_leading);
        assert!(!r1.matched_mentions[2].is_leading);

        let r2 = parse_quick_capture("@Mia & @Max - built a ramp", &roster);
        assert_eq!(r2.student_ids, vec!["s_mia", "s_max"]);
        assert_eq!(r2.body, "built a ramp");

        let r3 = parse_quick_capture("@Mia — cried at drop-off", &roster);
        assert_eq!(r3.body, "cried at drop-off");

        let r4 = parse_quick_capture("@Mia, asked for help", &roster);
        assert_eq!(r4.body, "asked for help");

        let r5 = parse_quick_capture("@Mia @Max played blocks", &roster);
        assert_eq!(r5.student_ids, vec!["s_mia", "s_max"]);
        assert_eq!(r5.body, "played blocks");

        // Possessive 's at start must not strip the subject
        let r6 = parse_quick_capture("@Mia's drawing had lots of detail", &roster);
        assert_eq!(r6.student_ids, vec!["s_mia"]);
        assert_eq!(r6.body, "Mia's drawing had lots of detail");
        assert!(!r6.matched_mentions[0].is_leading);

        // Duplicate student mention deduplication
        let r7 = parse_quick_capture("@Mia: helped @Mia and @Max", &roster);
        assert_eq!(r7.student_ids, vec!["s_mia", "s_max"]);
        assert_eq!(r7.matched_mentions.len(), 3);
        assert_eq!(r7.body, "helped Mia and Max");

        // Leading mention followed by '& @Unknown' keeps readable conjunction
        let r8 = parse_quick_capture("@Mia & @Unknown shared", &roster);
        assert_eq!(r8.student_ids, vec!["s_mia"]);
        assert_eq!(r8.body, "Mia & @Unknown shared");

        // Bare mention only -> empty prose
        let r9 = parse_quick_capture("  @Mia  ", &roster);
        assert_eq!(r9.student_ids, vec!["s_mia"]);
        assert_eq!(r9.body, "");
    }

    #[test]
    fn extracts_quoted_unquoted_and_cjk_domains_deduplicates_and_normalizes_prose_whitespace() {
        let roster = vec![
            student("s_mia", "Mia", "Mia Wong", &[]),
            student("s_leo", "Leo", "Leo Chen", &[]),
        ];

        // Leading, middle, and trailing domains (quoted, hyphenated, CJK, case-insensitive dedup)
        let r1 = parse_quick_capture(
            "#Self-Help @Mia: zipped coat #\"Fine Motor\" then helped @Leo #self-help #精细动作.",
            &roster,
        );
        assert_eq!(r1.student_ids, vec!["s_mia", "s_leo"]);
        assert_eq!(r1.domain_names, vec!["Self-Help", "Fine Motor", "精细动作"]);
        assert_eq!(r1.body, "zipped coat then helped Leo.");

        // Numeric #2 (e.g. Table #2) is preserved as prose, not stripped as a domain
        let r2 = parse_quick_capture("@Mia counted blocks at Table #2 #Numeracy", &roster);
        assert_eq!(r2.domain_names, vec!["Numeracy"]);
        assert_eq!(r2.body, "counted blocks at Table #2");

        // Multi-line note normalization preserves line breaks while cleaning spaces
        let r3 = parse_quick_capture(
            "@Mia:   built a bridge #Motor\n  and tested cars   #Inquiry  ",
            &roster,
        );
        assert_eq!(r3.domain_names, vec!["Motor", "Inquiry"]);
        assert_eq!(r3.body, "built a bridge\nand tested cars");

        // Mention + domain only -> empty body
        let r4 = parse_quick_capture("@Mia #Social", &roster);
        assert_eq!(r4.student_ids, vec!["s_mia"]);
        assert_eq!(r4.domain_names, vec!["Social"]);
        assert_eq!(r4.body, "");

        // Quoted mention containing '#' does not leak a domain tag, and vice versa
        let roster_with_hash = vec![student("s_hash", "Leo #1", "Leo #1", &[])];
        let r5 = parse_quick_capture("@\"Leo #1\" worked on #\"Art @ Home\"", &roster_with_hash);
        assert_eq!(r5.student_ids, vec!["s_hash"]);
        assert_eq!(r5.domain_names, vec!["Art @ Home"]);
        assert_eq!(r5.body, "worked on");
    }

    #[test]
    fn detects_autocomplete_triggers_and_inserts_quoted_or_unquoted_completions() {
        // Basic @query and #query detection
        let t1 = detect_autocomplete_trigger("@Mi", 3).expect("student trigger");
        assert_eq!(
            t1,
            AutocompleteTrigger {
                kind: AutocompleteTriggerKind::Student,
                query: "Mi".to_string(),
                trigger_start: 0,
                trigger_end: 3,
                is_quoted: false,
            }
        );

        let t2 = detect_autocomplete_trigger("Built ramp #Self-H", 18).expect("domain trigger");
        assert_eq!(
            t2,
            AutocompleteTrigger {
                kind: AutocompleteTriggerKind::Domain,
                query: "Self-H".to_string(),
                trigger_start: 11,
                trigger_end: 18,
                is_quoted: false,
            }
        );

        // Quoted trigger with spaces inside query
        let t3 = detect_autocomplete_trigger("Helped @\"Leo Ch", 15).expect("quoted trigger");
        assert_eq!(
            t3,
            AutocompleteTrigger {
                kind: AutocompleteTriggerKind::Student,
                query: "Leo Ch".to_string(),
                trigger_start: 7,
                trigger_end: 15,
                is_quoted: true,
            }
        );

        // Closed quote, whitespace after mention, and email do not trigger
        assert_eq!(detect_autocomplete_trigger("Helped @\"Leo Chen\"", 18), None);
        assert_eq!(detect_autocomplete_trigger("@Mia ", 5), None);
        assert_eq!(detect_autocomplete_trigger("email parent@ex", 15), None);

        // CJK UTF-8 trigger
        let cjk = "今天 @小";
        let t4 = detect_autocomplete_trigger(cjk, cjk.len()).expect("cjk trigger");
        assert_eq!(t4.query, "小");
        assert_eq!(t4.trigger_start, 7);
        assert_eq!(t4.trigger_end, cjk.len());

        // Formatting tokens quotes multi-word names when needed
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Student, "Mia"),
            "@Mia"
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Student, "Leo Chen"),
            "@\"Leo Chen\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Domain, "Self-Help"),
            "#Self-Help"
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Domain, "Fine Motor"),
            "#\"Fine Motor\""
        );

        // Applying completion at end adds trailing space and advances cursor
        let ins1 = apply_autocomplete_completion("Helped @\"Leo Ch", &t3, "Leo Chen");
        assert_eq!(ins1.text, "Helped @\"Leo Chen\" ");
        assert_eq!(ins1.cursor_byte, ins1.text.len());

        // Applying completion before existing space does not duplicate space
        let mid = "Helped @Mi with blocks";
        let t_mid = detect_autocomplete_trigger(mid, 10).expect("mid trigger");
        let ins2 = apply_autocomplete_completion(mid, &t_mid, "Mia");
        assert_eq!(ins2.text, "Helped @Mia with blocks");
        assert_eq!(ins2.cursor_byte, 12);

        // Applying completion for domain quotes multi-word domain
        let dom_input = "Counted to 10 #Fin";
        let t_dom = detect_autocomplete_trigger(dom_input, dom_input.len()).expect("domain");
        let ins3 = apply_autocomplete_completion(dom_input, &t_dom, "Fine Motor");
        assert_eq!(ins3.text, "Counted to 10 #\"Fine Motor\" ");
        assert_eq!(ins3.cursor_byte, ins3.text.len());

        // Applying completion before punctuation does not insert extra space
        let punct = "Helped @Mi, and smiled";
        let t_punct = detect_autocomplete_trigger(punct, 10).expect("punct trigger");
        let ins4 = apply_autocomplete_completion(punct, &t_punct, "Mia");
        assert_eq!(ins4.text, "Helped @Mia, and smiled");
        assert_eq!(ins4.cursor_byte, 11);

        // Cursor inside existing closing quote consumes duplicate closing quote
        let inside_quotes = "@\"Leo C\"";
        let t_inside = detect_autocomplete_trigger(inside_quotes, 7).expect("inside quotes");
        let ins5 = apply_autocomplete_completion(inside_quotes, &t_inside, "Leo Chen");
        assert_eq!(ins5.text, "@\"Leo Chen\" ");

        // Empty query trigger right after '@'
        let bare = "@";
        let t_bare = detect_autocomplete_trigger(bare, 1).expect("bare @");
        assert_eq!(t_bare.query, "");
        assert_eq!(detect_autocomplete_trigger(bare, 0), None);
    }

    #[test]
    fn cjk_mentions_and_autocomplete_work_without_spaces() {
        let roster = vec![
            student("s-xm", "小明", "小明", &[]),
            student("s-xme", "小美", "小美", &[]),
            student("s-mia", "Mia", "Mia Wong", &[]),
        ];

        // Leading CJK mention followed immediately by CJK prose
        let r1 = parse_quick_capture("@小明今天自己穿鞋", &roster);
        assert_eq!(r1.student_ids, vec!["s-xm"]);
        assert_eq!(r1.body, "今天自己穿鞋");

        // Inline CJK mention preceded and followed by CJK text
        let r2 = parse_quick_capture("帮@小美折纸", &roster);
        assert_eq!(r2.student_ids, vec!["s-xme"]);
        assert_eq!(r2.body, "帮小美折纸");

        // Inline Latin mention surrounded by CJK text
        let r3 = parse_quick_capture("今天@Mia画画", &roster);
        assert_eq!(r3.student_ids, vec!["s-mia"]);
        assert_eq!(r3.body, "今天Mia画画");

        // Autocomplete trigger immediately after CJK character without space
        let input = "今天@小";
        let trig = detect_autocomplete_trigger(input, input.len()).expect("cjk autocomplete trigger");
        assert_eq!(trig.kind, AutocompleteTriggerKind::Student);
        assert_eq!(trig.query, "小");

        // Email address must still NOT trigger @mention
        let email = parse_quick_capture("Email parent@example.com about @Mia", &roster);
        assert_eq!(email.student_ids, vec!["s-mia"]);
        assert!(email.unmatched_mentions.is_empty());
    }

    #[test]
    fn leading_and_conjunction_and_oxford_ampersand_prose_handling() {
        let roster = vec![
            student("s-andy", "Andy", "Andy Kim", &[]),
            student("s-leo", "Leo", "Leo Chen", &[]),
            student("s-mia", "Mia", "Mia Wong", &[]),
            student("s-max", "Max", "Max Lee", &[]),
        ];

        // Leading "@Andy and @Leo shared trains" stays natural prose
        let r1 = parse_quick_capture("@Andy and @Leo shared trains", &roster);
        assert_eq!(r1.student_ids, vec!["s-andy", "s-leo"]);
        assert_eq!(r1.body, "Andy and Leo shared trains");

        // Leading "@Andy and his friend..." stays natural prose
        let r2 = parse_quick_capture("@Andy and his friend built a tower", &roster);
        assert_eq!(r2.student_ids, vec!["s-andy"]);
        assert_eq!(r2.body, "Andy and his friend built a tower");

        // Oxford comma + ampersand header strips cleanly
        let r3 = parse_quick_capture("@Mia, @Leo, & @Max: shared blocks", &roster);
        assert_eq!(r3.student_ids, vec!["s-mia", "s-leo", "s-max"]);
        assert_eq!(r3.body, "shared blocks");

        // Explicit header delimiter before "and" still strips header
        let r4 = parse_quick_capture("@Andy: and then he smiled", &roster);
        assert_eq!(r4.student_ids, vec!["s-andy"]);
        assert_eq!(r4.body, "and then he smiled");
    }

    #[test]
    fn autocomplete_quotes_parser_breaking_tokens_and_edge_cases() {
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Domain, "Social/Emotional"),
            "#\"Social/Emotional\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Domain, "2026"),
            "#\"2026\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Domain, "A+B"),
            "#\"A+B\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Student, "Dr.Kim"),
            "@\"Dr.Kim\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Student, "-Leading"),
            "@\"-Leading\""
        );
        assert_eq!(
            format_autocomplete_token(AutocompleteTriggerKind::Student, "A--B"),
            "@\"A--B\""
        );

        // Interior apostrophe prefix match & markdown ##Heading exclusion
        let roster = vec![student("s-oc", "O'Connor", "O'Connor", &[])];
        let r_apostrophe = parse_quick_capture("@O'Con painted a tree", &roster);
        assert_eq!(r_apostrophe.student_ids, vec!["s-oc"]);
        assert!(r_apostrophe.unmatched_mentions.is_empty());

        let r_heading = parse_quick_capture("##Heading\n@O'Connor shared #Literacy", &roster);
        assert_eq!(r_heading.domain_names, vec!["Literacy"]);
        assert!(r_heading.body.contains("##Heading"));
    }

    #[test]
    fn converts_utf16_and_utf8_offsets_and_replaces_scanned_tokens_safely() {
        let text = "今天 @小明 🌟 #\"Fine Art\"";
        // "今天 " is 3 UTF-16 units (7 UTF-8 bytes), "@小明" is 3 UTF-16 units (7 UTF-8 bytes)
        let byte_pos = utf16_offset_to_utf8_byte(text, 6);
        assert_eq!(&text[..byte_pos], "今天 @小明");
        assert_eq!(utf8_byte_to_utf16_offset(text, byte_pos), 6);

        let roster = vec![
            student("s1", "Leo C.", "Leo Chen", &[]),
            student("s2", "Leo M.", "Leo Martinez", &[]),
        ];
        let raw = "@Leo helped @Leo M. with #Drama and #\"Fine Art\"";
        let resolved = replace_mention_token(raw, &roster, "@Leo", "@\"Leo C.\"");
        assert_eq!(
            resolved,
            "@\"Leo C.\" helped @Leo M. with #Drama and #\"Fine Art\""
        );
        let dismissed_mention = replace_mention_token(raw, &roster, "@Leo", "Leo");
        assert_eq!(
            dismissed_mention,
            "Leo helped @Leo M. with #Drama and #\"Fine Art\""
        );
        let dismissed_domain = dismiss_domain_token_as_plain_text(raw, &roster, "fine art");
        assert_eq!(
            dismissed_domain,
            "@Leo helped @Leo M. with #Drama and Fine Art"
        );
    }
}
