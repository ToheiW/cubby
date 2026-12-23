use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub const WEEKLY_PREP_GUIDE_FILENAME_PREFIX: &str = "Weekly Prep Guide";
pub const LESSON_PREP_GUIDE_FILENAME_PREFIX: &str = "Lesson Prep Guide";

fn sanitize_date_token(date_str: &str) -> String {
    let safe: String = date_str
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if safe.is_empty() {
        "Export".to_string()
    } else {
        safe
    }
}

pub fn weekly_prep_guide_filename(date_str: &str) -> String {
    format!(
        "{WEEKLY_PREP_GUIDE_FILENAME_PREFIX} ({}).pdf",
        sanitize_date_token(date_str)
    )
}

pub fn lesson_prep_guide_filename(date_str: &str) -> String {
    format!(
        "{LESSON_PREP_GUIDE_FILENAME_PREFIX} ({}).pdf",
        sanitize_date_token(date_str)
    )
}

/// Structured read-only document model for a **Timetable Week** Bundle PDF.
///
/// Intentionally excludes **Prep Steps**, **Already Made**, **Todos**, and **Lesson Reflections**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklyPrepGuideDoc {
    pub week_start_date: String,
    pub date_range_label: String,
    pub week_note_markdown: Option<String>,
    pub days: Vec<PrepGuideDay>,
    pub weekend_events: Vec<PrepGuideCalendarEvent>,
    pub unscheduled_items: Vec<PrepGuideScheduledItem>,
    pub prop_groups: Vec<PrepGuidePropGroup>,
    pub unscheduled_prop_groups: Vec<PrepGuidePropGroup>,
    pub lessons: Vec<PrepGuideLessonCard>,
    pub standalone_notes: Vec<PrepGuideStandaloneNote>,
}

/// Structured read-only document model for an ad-hoc **Lesson** Bundle PDF.
///
/// Intentionally excludes **Prep Steps**, **Already Made**, **Todos**, and **Lesson Reflections**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonPrepGuideDoc {
    pub date_str: String,
    pub subtitle: Option<String>,
    pub prop_groups: Vec<PrepGuidePropGroup>,
    pub lessons: Vec<PrepGuideLessonCard>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideDay {
    pub label: String,
    pub day_off_reason: Option<String>,
    pub calendar_events: Vec<PrepGuideCalendarEvent>,
    pub slots: Vec<PrepGuideSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideCalendarEvent {
    pub title: String,
    pub time_label: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideSlot {
    pub time_label: String,
    pub label: String,
    pub no_plan_needed: bool,
    pub note: Option<String>,
    pub items: Vec<PrepGuideScheduledItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideScheduledItem {
    pub title: String,
    pub kind_label: String,
    pub archive_path: Option<String>,
    pub is_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuidePropGroup {
    pub lesson_title: String,
    pub props: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideLessonCard {
    pub title: String,
    pub index_label: Option<String>,
    pub themes: Vec<String>,
    pub tags: Vec<String>,
    pub aims_markdown: String,
    pub props: Vec<String>,
    pub asset_notes: Vec<PrepGuideAssetNote>,
    pub group_notes: Vec<PrepGuideAssetGroupNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideAssetNote {
    pub title: String,
    pub filename: Option<String>,
    pub notes_markdown: String,
    pub is_missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideAssetGroupNote {
    pub title: String,
    pub notes_markdown: String,
    pub members: Vec<PrepGuideAssetNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepGuideStandaloneNote {
    pub scope_label: String,
    pub title: String,
    pub is_group: bool,
    pub notes_markdown: String,
    pub members: Vec<PrepGuideAssetNote>,
}

/// Reusable A4 portrait print CSS for Cubby printable prep guides.
pub const A4_PRINT_CSS: &str = r#"
@page {
  size: A4 portrait;
  margin: 14mm 14mm 16mm 14mm;
  @bottom-left {
    content: var(--doc-footer-left, "");
    font-family: "SF Pro Text", "SF Pro Display", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif;
    font-size: 7.5pt;
    color: #64748b;
  }
  @bottom-right {
    content: "Page " counter(page) " of " counter(pages);
    font-family: "SF Pro Text", "SF Pro Display", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif;
    font-size: 7.5pt;
    color: #64748b;
  }
}

* {
  box-sizing: border-box;
}

html, body {
  margin: 0;
  padding: 0;
  background: #ffffff;
  color: #0f172a;
  font-family: "SF Pro Text", "SF Pro Display", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif;
  font-size: 9.5pt;
  line-height: 1.45;
  -webkit-print-color-adjust: exact;
  print-color-adjust: exact;
}

h1, h2, h3, h4, .section-heading, .day-heading {
  break-after: avoid;
  page-break-after: avoid;
}

.doc-header {
  border-bottom: 1.5pt solid #0f172a;
  padding-bottom: 8pt;
  margin-bottom: 12pt;
}

.doc-eyebrow {
  font-size: 7.5pt;
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: #475569;
  margin: 0 0 2pt 0;
}

.doc-title {
  font-family: "SF Pro Display", "PingFang SC", "SF Pro Text", -apple-system, BlinkMacSystemFont, sans-serif;
  font-size: 18pt;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: #0f172a;
  margin: 0;
}

.doc-subtitle {
  font-size: 9.5pt;
  color: #475569;
  margin: 3pt 0 0 0;
}

.section-heading {
  font-family: "SF Pro Display", "PingFang SC", "SF Pro Text", -apple-system, BlinkMacSystemFont, sans-serif;
  font-size: 12.5pt;
  font-weight: 700;
  color: #0f172a;
  border-bottom: 0.75pt solid #cbd5e1;
  padding-bottom: 3pt;
  margin: 14pt 0 8pt 0;
}

.section-heading:first-child {
  margin-top: 0;
}

.subsection-heading {
  font-size: 9.5pt;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: #334155;
  margin: 10pt 0 5pt 0;
  break-after: avoid;
  page-break-after: avoid;
}

.page-break {
  break-before: page;
  page-break-before: always;
}

.week-note {
  background: #f8fafc;
  border: 0.75pt solid #e2e8f0;
  border-left: 2.5pt solid #475569;
  border-radius: 3pt;
  padding: 6pt 9pt;
  margin: 0 0 10pt 0;
  break-inside: avoid;
  page-break-inside: avoid;
}

.week-note-label {
  font-size: 7.5pt;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: #475569;
  margin-bottom: 2pt;
}

.day-block {
  margin-bottom: 9pt;
}

.day-heading {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  background: #f1f5f9;
  border: 0.75pt solid #cbd5e1;
  border-bottom: none;
  padding: 3.5pt 7pt;
  font-size: 9.5pt;
  font-weight: 700;
  color: #0f172a;
}

.day-off-banner {
  border: 0.75pt solid #cbd5e1;
  background: #f8fafc;
  padding: 5pt 8pt;
  font-size: 9pt;
  color: #475569;
  font-style: italic;
}

.calendar-events-bar {
  border: 0.75pt solid #cbd5e1;
  background: #f8fafc;
  padding: 3.5pt 7pt;
  font-size: 8.2pt;
  color: #334155;
}

.calendar-event-item {
  display: inline-block;
  margin-right: 8pt;
}

.calendar-event-time {
  color: #64748b;
  font-variant-numeric: tabular-nums;
}

.schedule-table {
  width: 100%;
  border-collapse: collapse;
  border: 0.75pt solid #cbd5e1;
  font-size: 8.7pt;
}

.schedule-table th {
  text-align: left;
  font-size: 7.5pt;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: #475569;
  background: #f8fafc;
  border-bottom: 0.75pt solid #cbd5e1;
  padding: 3pt 6pt;
}

.schedule-table td {
  vertical-align: top;
  padding: 3.5pt 6pt;
  border-top: 0.5pt solid #e2e8f0;
}

.schedule-table tr {
  break-inside: avoid;
  page-break-inside: avoid;
}

.col-time {
  width: 18%;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  color: #334155;
}

.col-slot {
  width: 24%;
  font-weight: 600;
  color: #0f172a;
}

.col-plan {
  width: 58%;
}

.slot-note {
  margin-top: 2pt;
  font-size: 8.2pt;
  color: #475569;
}

.scheduled-item {
  margin: 1pt 0;
}

.scheduled-item-title {
  font-weight: 600;
  color: #0f172a;
}

.archive-path {
  font-family: ui-monospace, "SF Mono", Menlo, monospace;
  font-size: 7.4pt;
  color: #64748b;
  margin-left: 4pt;
  word-break: break-all;
}

.muted {
  color: #64748b;
  font-style: italic;
}

.badge {
  display: inline-block;
  font-size: 7pt;
  font-weight: 600;
  padding: 0.5pt 4.5pt;
  border-radius: 999pt;
  border: 0.5pt solid #cbd5e1;
  background: #f8fafc;
  color: #334155;
  vertical-align: middle;
  margin-right: 3pt;
}

.badge-theme {
  background: #f1f5f9;
  border-color: #94a3b8;
  color: #0f172a;
}

.badge-tag {
  background: #ffffff;
  border-color: #cbd5e1;
  color: #475569;
}

.badge-kind {
  font-size: 6.7pt;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.badge-missing {
  background: #fef2f2;
  border-color: #fca5a5;
  color: #991b1b;
  margin-left: 3pt;
}

.badge-day-off {
  background: #e2e8f0;
  border-color: #94a3b8;
  color: #1e293b;
}

.unscheduled-list {
  margin: 4pt 0 0 0;
  padding-left: 14pt;
  font-size: 8.8pt;
}

.unscheduled-list li {
  margin-bottom: 2.5pt;
}

.prop-group {
  border: 0.75pt solid #e2e8f0;
  border-radius: 3pt;
  padding: 6pt 9pt;
  margin-bottom: 7pt;
  break-inside: avoid;
  page-break-inside: avoid;
}

.prop-group-title {
  font-size: 9.5pt;
  font-weight: 700;
  color: #0f172a;
  margin: 0 0 4pt 0;
}

.prop-list {
  list-style: none;
  margin: 0;
  padding: 0;
}

.prop-list li {
  display: flex;
  align-items: flex-start;
  gap: 5pt;
  padding: 1.5pt 0;
  font-size: 9pt;
}

.prop-checkbox {
  font-size: 10pt;
  line-height: 1.2;
  color: #0f172a;
  flex: 0 0 auto;
}

.lesson-card {
  border: 0.75pt solid #cbd5e1;
  border-radius: 4pt;
  padding: 9pt 11pt;
  margin-bottom: 10pt;
  break-inside: avoid;
  page-break-inside: avoid;
}

.lesson-card-header {
  border-bottom: 0.5pt solid #e2e8f0;
  padding-bottom: 5pt;
  margin-bottom: 6pt;
}

.lesson-card-title {
  font-family: "SF Pro Display", "PingFang SC", "SF Pro Text", -apple-system, BlinkMacSystemFont, sans-serif;
  font-size: 12pt;
  font-weight: 700;
  color: #0f172a;
  margin: 0 0 3pt 0;
}

.lesson-index {
  color: #64748b;
  font-variant-numeric: tabular-nums;
  margin-right: 4pt;
}

.pill-row {
  margin-top: 2pt;
}

.card-subblock {
  margin-top: 7pt;
}

.card-subblock-label {
  font-size: 7.5pt;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: #475569;
  margin-bottom: 2.5pt;
}

.asset-note, .group-note, .standalone-note {
  background: #f8fafc;
  border: 0.5pt solid #e2e8f0;
  border-radius: 3pt;
  padding: 5pt 8pt;
  margin-top: 5pt;
  break-inside: avoid;
  page-break-inside: avoid;
}

.asset-note-title, .group-note-title {
  font-size: 9pt;
  font-weight: 700;
  color: #0f172a;
  margin: 0 0 2pt 0;
}

.markdown-body p {
  margin: 0 0 4pt 0;
}

.markdown-body p:last-child {
  margin-bottom: 0;
}

.markdown-body h1, .markdown-body h2, .markdown-body h3, .markdown-body h4 {
  font-size: 9.5pt;
  font-weight: 700;
  margin: 6pt 0 2pt 0;
  color: #0f172a;
}

.markdown-body ul, .markdown-body ol {
  margin: 2pt 0 4pt 0;
  padding-left: 16pt;
}

.markdown-body li {
  margin-bottom: 1.5pt;
}

.markdown-body blockquote {
  margin: 4pt 0;
  padding: 2pt 8pt;
  border-left: 2pt solid #cbd5e1;
  color: #475569;
}

.markdown-body code {
  font-family: ui-monospace, "SF Mono", Menlo, monospace;
  font-size: 8.2pt;
  background: #f1f5f9;
  padding: 0.5pt 3pt;
  border-radius: 2pt;
}

.markdown-body pre {
  background: #f1f5f9;
  border: 0.5pt solid #e2e8f0;
  border-radius: 3pt;
  padding: 5pt 7pt;
  overflow-x: hidden;
  white-space: pre-wrap;
  word-break: break-word;
  margin: 4pt 0;
}

.markdown-body pre code {
  background: transparent;
  padding: 0;
}

.markdown-body hr {
  border: none;
  border-top: 0.5pt solid #cbd5e1;
  margin: 6pt 0;
}

.markdown-body table {
  width: 100%;
  border-collapse: collapse;
  margin: 4pt 0;
  font-size: 8.5pt;
}

.markdown-body th, .markdown-body td {
  border: 0.5pt solid #cbd5e1;
  padding: 2.5pt 5pt;
  text-align: left;
}

.markdown-body th {
  background: #f1f5f9;
  font-weight: 600;
}

.task-checkbox {
  font-size: 9.5pt;
  margin-right: 3pt;
}

.doc-footer-meta {
  display: none;
}
"#;

/// Escapes HTML special characters for safe inclusion in element bodies and attribute values.
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_css_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '<' => out.push_str("\\3c "),
            '>' => out.push_str("\\3e "),
            '\n' | '\r' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

fn is_safe_link_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

fn heading_tag(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "h1",
        HeadingLevel::H2 => "h2",
        HeadingLevel::H3 => "h3",
        HeadingLevel::H4 => "h4",
        HeadingLevel::H5 => "h5",
        HeadingLevel::H6 => "h6",
    }
}

/// Renders Markdown into safe, escaped HTML using `pulldown-cmark`.
///
/// Raw HTML / inline HTML events are always escaped as text so hostile tags
/// (e.g. `<script>`, `<iframe>`) can never pass through unescaped.
pub fn render_markdown_to_safe_html(markdown: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TABLES);

    let parser = Parser::new_ext(markdown, options);
    let mut out = String::with_capacity(markdown.len().saturating_mul(2));
    let mut open_links: Vec<bool> = Vec::new();
    let mut in_table_head = false;

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    out.push('<');
                    out.push_str(heading_tag(level));
                    out.push('>');
                }
                Tag::BlockQuote(_) => out.push_str("<blockquote>"),
                Tag::CodeBlock(_) => out.push_str("<pre><code>"),
                Tag::List(Some(start)) => {
                    if start == 1 {
                        out.push_str("<ol>");
                    } else {
                        out.push_str(&format!("<ol start=\"{start}\">"));
                    }
                }
                Tag::List(None) => out.push_str("<ul>"),
                Tag::Item => out.push_str("<li>"),
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strong => out.push_str("<strong>"),
                Tag::Strikethrough => out.push_str("<del>"),
                Tag::Link { dest_url, .. } => {
                    if is_safe_link_url(&dest_url) {
                        out.push_str(&format!("<a href=\"{}\">", escape_html(&dest_url)));
                        open_links.push(true);
                    } else {
                        open_links.push(false);
                    }
                }
                Tag::Image { .. } => {
                    // Omit external/embedded image tags in printable prep guides; keep alt text.
                    out.push_str("<span class=\"muted\">[Image: ");
                }
                Tag::Table(_) => out.push_str("<table>"),
                Tag::TableHead => {
                    in_table_head = true;
                    out.push_str("<thead><tr>");
                }
                Tag::TableRow => out.push_str("<tr>"),
                Tag::TableCell => {
                    if in_table_head {
                        out.push_str("<th>");
                    } else {
                        out.push_str("<td>");
                    }
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Paragraph => out.push_str("</p>"),
                TagEnd::Heading(level) => {
                    out.push_str("</");
                    out.push_str(heading_tag(level));
                    out.push('>');
                }
                TagEnd::BlockQuote(_) => out.push_str("</blockquote>"),
                TagEnd::CodeBlock => out.push_str("</code></pre>"),
                TagEnd::List(is_ordered) => {
                    out.push_str(if is_ordered { "</ol>" } else { "</ul>" });
                }
                TagEnd::Item => out.push_str("</li>"),
                TagEnd::Emphasis => out.push_str("</em>"),
                TagEnd::Strong => out.push_str("</strong>"),
                TagEnd::Strikethrough => out.push_str("</del>"),
                TagEnd::Link => {
                    if open_links.pop().unwrap_or(false) {
                        out.push_str("</a>");
                    }
                }
                TagEnd::Image => out.push_str("]</span>"),
                TagEnd::Table => out.push_str("</table>"),
                TagEnd::TableHead => {
                    in_table_head = false;
                    out.push_str("</tr></thead>");
                }
                TagEnd::TableRow => out.push_str("</tr>"),
                TagEnd::TableCell => {
                    if in_table_head {
                        out.push_str("</th>");
                    } else {
                        out.push_str("</td>");
                    }
                }
                _ => {}
            },
            Event::Text(text) => out.push_str(&escape_html(&text)),
            Event::Code(code) => {
                out.push_str("<code>");
                out.push_str(&escape_html(&code));
                out.push_str("</code>");
            }
            Event::Html(raw) | Event::InlineHtml(raw) => {
                out.push_str(&escape_html(&raw));
            }
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>"),
            Event::Rule => out.push_str("<hr>"),
            Event::TaskListMarker(checked) => {
                let symbol = if checked { "☑" } else { "☐" };
                out.push_str(&format!(
                    "<span class=\"task-checkbox\" aria-hidden=\"true\">{symbol}</span>"
                ));
            }
            _ => {}
        }
    }

    out
}

/// Wraps rendered body HTML inside a complete A4 portrait HTML5 document with Cubby's print CSS.
pub fn wrap_a4_document_html(title: &str, footer_left: &str, body_html: &str) -> String {
    let escaped_title = escape_html(title);
    let escaped_footer = escape_css_string(footer_left);
    let escaped_footer_attr = escape_html(footer_left);
    format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
  <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline';\">\n\
  <title>{escaped_title}</title>\n\
  <style>\n\
    :root {{ --doc-footer-left: \"{escaped_footer}\"; }}\n\
    {A4_PRINT_CSS}\n\
  </style>\n\
</head>\n\
<body>\n\
  <div class=\"doc-footer-meta\" data-footer-left=\"{escaped_footer_attr}\"></div>\n\
  {body_html}\n\
</body>\n\
</html>\n"
    )
}

fn render_calendar_events_bar(events: &[PrepGuideCalendarEvent], label: &str) -> String {
    if events.is_empty() {
        return String::new();
    }
    let mut out = String::from("<div class=\"calendar-events-bar\"><strong>");
    out.push_str(&escape_html(label));
    out.push_str(":</strong> ");
    for ev in events {
        out.push_str("<span class=\"calendar-event-item\">");
        if let Some(ref time) = ev.time_label {
            if !time.trim().is_empty() {
                out.push_str("<span class=\"calendar-event-time\">");
                out.push_str(&escape_html(time));
                out.push_str("</span> ");
            }
        }
        out.push_str(&escape_html(&ev.title));
        if let Some(ref loc) = ev.location {
            if !loc.trim().is_empty() {
                out.push_str(" <span class=\"muted\">(");
                out.push_str(&escape_html(loc));
                out.push_str(")</span>");
            }
        }
        out.push_str("</span>");
    }
    out.push_str("</div>\n");
    out
}

fn render_scheduled_item(item: &PrepGuideScheduledItem) -> String {
    let mut out = String::from("<div class=\"scheduled-item\">");
    out.push_str("<span class=\"badge badge-kind\">");
    out.push_str(&escape_html(&item.kind_label));
    out.push_str("</span>");
    out.push_str("<span class=\"scheduled-item-title\">");
    out.push_str(&escape_html(&item.title));
    out.push_str("</span>");
    if item.is_missing {
        out.push_str("<span class=\"badge badge-missing\">Missing file</span>");
    } else if let Some(ref path) = item.archive_path {
        if !path.trim().is_empty() {
            out.push_str("<span class=\"archive-path\">");
            out.push_str(&escape_html(path));
            out.push_str("</span>");
        }
    }
    out.push_str("</div>");
    out
}

fn has_non_empty_props(groups: &[PrepGuidePropGroup]) -> bool {
    groups.iter().any(|g| !g.props.is_empty())
}

fn render_prop_groups(groups: &[PrepGuidePropGroup]) -> String {
    let mut out = String::new();
    for group in groups {
        if group.props.is_empty() {
            continue;
        }
        out.push_str("<div class=\"prop-group\">");
        out.push_str("<div class=\"prop-group-title\">");
        out.push_str(&escape_html(&group.lesson_title));
        out.push_str("</div><ul class=\"prop-list\">");
        for prop in &group.props {
            out.push_str("<li><span class=\"prop-checkbox\" aria-hidden=\"true\">☐</span><span>");
            out.push_str(&escape_html(prop));
            out.push_str("</span></li>");
        }
        out.push_str("</ul></div>\n");
    }
    out
}

fn render_asset_note(note: &PrepGuideAssetNote) -> String {
    let mut out = String::from("<div class=\"asset-note\">");
    out.push_str("<div class=\"asset-note-title\">");
    out.push_str(&escape_html(&note.title));
    if let Some(ref filename) = note.filename {
        if !filename.trim().is_empty() && filename != &note.title {
            out.push_str(" <span class=\"muted\">(");
            out.push_str(&escape_html(filename));
            out.push_str(")</span>");
        }
    }
    if note.is_missing {
        out.push_str("<span class=\"badge badge-missing\">Missing file</span>");
    }
    out.push_str("</div>");
    if !note.notes_markdown.trim().is_empty() {
        out.push_str("<div class=\"markdown-body\">");
        out.push_str(&render_markdown_to_safe_html(&note.notes_markdown));
        out.push_str("</div>");
    }
    out.push_str("</div>\n");
    out
}

fn render_lesson_card(card: &PrepGuideLessonCard) -> String {
    let mut out = String::from("<article class=\"lesson-card\">");
    out.push_str("<div class=\"lesson-card-header\">");
    out.push_str("<h3 class=\"lesson-card-title\">");
    if let Some(ref idx) = card.index_label {
        if !idx.trim().is_empty() {
            out.push_str("<span class=\"lesson-index\">");
            out.push_str(&escape_html(idx));
            out.push_str(".</span>");
        }
    }
    out.push_str(&escape_html(&card.title));
    out.push_str("</h3>");

    if !card.themes.is_empty() || !card.tags.is_empty() {
        out.push_str("<div class=\"pill-row\">");
        for theme in &card.themes {
            out.push_str("<span class=\"badge badge-theme\">");
            out.push_str(&escape_html(theme));
            out.push_str("</span>");
        }
        for tag in &card.tags {
            out.push_str("<span class=\"badge badge-tag\">");
            out.push_str(&escape_html(tag));
            out.push_str("</span>");
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");

    out.push_str("<div class=\"card-subblock\">");
    out.push_str("<div class=\"card-subblock-label\">Learning Aims &amp; Notes</div>");
    if card.aims_markdown.trim().is_empty() {
        out.push_str("<p class=\"muted\">(No notes)</p>");
    } else {
        out.push_str("<div class=\"markdown-body\">");
        out.push_str(&render_markdown_to_safe_html(&card.aims_markdown));
        out.push_str("</div>");
    }
    out.push_str("</div>");

    if !card.props.is_empty() {
        out.push_str("<div class=\"card-subblock\">");
        out.push_str("<div class=\"card-subblock-label\">Physical Props</div>");
        out.push_str("<ul class=\"prop-list\">");
        for prop in &card.props {
            out.push_str("<li><span class=\"prop-checkbox\" aria-hidden=\"true\">☐</span><span>");
            out.push_str(&escape_html(prop));
            out.push_str("</span></li>");
        }
        out.push_str("</ul></div>");
    }

    if !card.asset_notes.is_empty() || !card.group_notes.is_empty() {
        out.push_str("<div class=\"card-subblock\">");
        out.push_str("<div class=\"card-subblock-label\">Assets &amp; Activity Notes</div>");
        for asset in &card.asset_notes {
            out.push_str(&render_asset_note(asset));
        }
        for group in &card.group_notes {
            out.push_str("<div class=\"group-note\">");
            out.push_str("<div class=\"group-note-title\">Asset Group: ");
            out.push_str(&escape_html(&group.title));
            out.push_str("</div>");
            if !group.notes_markdown.trim().is_empty() {
                out.push_str("<div class=\"markdown-body\">");
                out.push_str(&render_markdown_to_safe_html(&group.notes_markdown));
                out.push_str("</div>");
            }
            for member in &group.members {
                out.push_str(&render_asset_note(member));
            }
            out.push_str("</div>\n");
        }
        out.push_str("</div>");
    }

    out.push_str("</article>\n");
    out
}

/// Builds the complete A4 portrait HTML document for a **Timetable Week** Bundle PDF.
pub fn render_weekly_prep_guide_html(doc: &WeeklyPrepGuideDoc) -> String {
    let mut body = String::new();

    // 1. Weekly Timetable Overview (compact vertical flow, no forced page breaks between days)
    body.push_str("<section class=\"weekly-overview\">");
    body.push_str("<header class=\"doc-header\">");
    body.push_str("<div class=\"doc-eyebrow\">Cubby Weekly Prep Guide</div>");
    body.push_str("<h1 class=\"doc-title\">");
    body.push_str(&escape_html(&doc.date_range_label));
    body.push_str("</h1>");
    body.push_str("<p class=\"doc-subtitle\">Week of ");
    body.push_str(&escape_html(&doc.week_start_date));
    body.push_str("</p></header>\n");

    if let Some(ref week_note) = doc.week_note_markdown {
        if !week_note.trim().is_empty() {
            body.push_str("<div class=\"week-note\">");
            body.push_str("<div class=\"week-note-label\">Week Note</div>");
            body.push_str("<div class=\"markdown-body\">");
            body.push_str(&render_markdown_to_safe_html(week_note));
            body.push_str("</div></div>\n");
        }
    }

    body.push_str("<h2 class=\"section-heading\">Weekly Timetable Overview</h2>\n");
    for day in &doc.days {
        body.push_str("<div class=\"day-block\">");
        body.push_str("<div class=\"day-heading\"><span>");
        body.push_str(&escape_html(&day.label));
        body.push_str("</span>");
        if day.day_off_reason.is_some() {
            body.push_str("<span class=\"badge badge-day-off\">Day Off</span>");
        }
        body.push_str("</div>\n");

        body.push_str(&render_calendar_events_bar(
            &day.calendar_events,
            "Calendar Events",
        ));

        if let Some(ref reason) = day.day_off_reason {
            body.push_str("<div class=\"day-off-banner\">");
            if reason.trim().is_empty() {
                body.push_str("No classes scheduled (Day Off)");
            } else {
                body.push_str("Day Off — ");
                body.push_str(&escape_html(reason));
            }
            body.push_str("</div>");
        } else if day.slots.is_empty() {
            body.push_str("<div class=\"day-off-banner\">No active slots scheduled.</div>");
        } else {
            body.push_str(
                "<table class=\"schedule-table\"><thead><tr>\
                 <th class=\"col-time\">Time</th>\
                 <th class=\"col-slot\">Slot</th>\
                 <th class=\"col-plan\">Plan &amp; Files</th>\
                 </tr></thead><tbody>",
            );
            for slot in &day.slots {
                body.push_str("<tr><td class=\"col-time\">");
                body.push_str(&escape_html(&slot.time_label));
                body.push_str("</td><td class=\"col-slot\">");
                body.push_str(&escape_html(&slot.label));
                body.push_str("</td><td class=\"col-plan\">");
                if slot.no_plan_needed {
                    body.push_str("<div class=\"muted\">(No plan needed)</div>");
                }
                for item in &slot.items {
                    body.push_str(&render_scheduled_item(item));
                }
                if !slot.no_plan_needed && slot.items.is_empty() && slot.note.is_none() {
                    body.push_str("<span class=\"muted\">—</span>");
                }
                if let Some(ref note) = slot.note {
                    if !note.trim().is_empty() {
                        body.push_str("<div class=\"slot-note markdown-body\">");
                        body.push_str(&render_markdown_to_safe_html(note));
                        body.push_str("</div>");
                    }
                }
                body.push_str("</td></tr>");
            }
            body.push_str("</tbody></table>");
        }
        body.push_str("</div>\n");
    }

    if !doc.weekend_events.is_empty() {
        body.push_str("<h3 class=\"subsection-heading\">Weekend Calendar Events</h3>");
        body.push_str(&render_calendar_events_bar(&doc.weekend_events, "Weekend"));
    }

    if !doc.unscheduled_items.is_empty() {
        body.push_str("<h3 class=\"subsection-heading\">Unscheduled Tray</h3>");
        body.push_str("<ul class=\"unscheduled-list\">");
        for item in &doc.unscheduled_items {
            body.push_str("<li>");
            body.push_str(&render_scheduled_item(item));
            body.push_str("</li>");
        }
        body.push_str("</ul>\n");
    }
    body.push_str("</section>\n");

    // 2. Prop Checklist (fresh page; omitted if no Props exist across included Lessons)
    let has_props =
        has_non_empty_props(&doc.prop_groups) || has_non_empty_props(&doc.unscheduled_prop_groups);
    if has_props {
        body.push_str("<section class=\"prop-checklist page-break\">");
        body.push_str("<h2 class=\"section-heading\">Prop Checklist</h2>\n");
        body.push_str(&render_prop_groups(&doc.prop_groups));
        if has_non_empty_props(&doc.unscheduled_prop_groups) {
            body.push_str("<h3 class=\"subsection-heading\">Unscheduled</h3>\n");
            body.push_str(&render_prop_groups(&doc.unscheduled_prop_groups));
        }
        body.push_str("</section>\n");
    }

    // 3. Lesson & Asset Reference Sheets (starts on a fresh page; omitted when empty)
    if !doc.lessons.is_empty() || !doc.standalone_notes.is_empty() {
        body.push_str("<section class=\"reference-sheets page-break\">");
        body.push_str("<h2 class=\"section-heading\">Lesson &amp; Asset Reference Sheets</h2>\n");
        for card in &doc.lessons {
            body.push_str(&render_lesson_card(card));
        }
        if !doc.standalone_notes.is_empty() {
            body.push_str(
                "<h3 class=\"subsection-heading\">Standalone Timetable &amp; Tray Notes</h3>\n",
            );
            for note in &doc.standalone_notes {
                body.push_str("<div class=\"standalone-note\">");
                body.push_str("<div class=\"asset-note-title\">");
                body.push_str("<span class=\"badge badge-kind\">");
                body.push_str(&escape_html(&note.scope_label));
                body.push_str("</span>");
                if note.is_group {
                    body.push_str("Asset Group: ");
                }
                body.push_str(&escape_html(&note.title));
                body.push_str("</div>");
                if !note.notes_markdown.trim().is_empty() {
                    body.push_str("<div class=\"markdown-body\">");
                    body.push_str(&render_markdown_to_safe_html(&note.notes_markdown));
                    body.push_str("</div>");
                }
                for member in &note.members {
                    body.push_str(&render_asset_note(member));
                }
                body.push_str("</div>\n");
            }
        }
        body.push_str("</section>\n");
    }

    let title = format!("Weekly Prep Guide ({})", doc.week_start_date);
    let footer_left = format!("Weekly Prep Guide — {}", doc.date_range_label);
    wrap_a4_document_html(&title, &footer_left, &body)
}

/// Builds the complete A4 portrait HTML document for an ad-hoc **Lesson** Bundle PDF.
pub fn render_lesson_prep_guide_html(doc: &LessonPrepGuideDoc) -> String {
    let mut body = String::new();

    body.push_str("<header class=\"doc-header\">");
    body.push_str("<div class=\"doc-eyebrow\">Cubby Lesson Prep Guide</div>");
    body.push_str("<h1 class=\"doc-title\">Lesson Prep Guide (");
    body.push_str(&escape_html(&doc.date_str));
    body.push_str(")</h1>");
    if let Some(ref subtitle) = doc.subtitle {
        if !subtitle.trim().is_empty() {
            body.push_str("<p class=\"doc-subtitle\">");
            body.push_str(&escape_html(subtitle));
            body.push_str("</p>");
        }
    }
    body.push_str("</header>\n");

    let has_props = has_non_empty_props(&doc.prop_groups);
    if has_props {
        body.push_str("<section class=\"prop-checklist\">");
        body.push_str("<h2 class=\"section-heading\">Prop Checklist</h2>\n");
        body.push_str(&render_prop_groups(&doc.prop_groups));
        body.push_str("</section>\n");
    }

    let ref_class = if has_props {
        "reference-sheets page-break"
    } else {
        "reference-sheets"
    };
    body.push_str(&format!("<section class=\"{ref_class}\">"));
    body.push_str("<h2 class=\"section-heading\">Lesson &amp; Asset Reference Sheets</h2>\n");
    for card in &doc.lessons {
        body.push_str(&render_lesson_card(card));
    }
    body.push_str("</section>\n");

    let title = format!("Lesson Prep Guide ({})", doc.date_str);
    let footer_left = format!("Lesson Prep Guide ({})", doc.date_str);
    wrap_a4_document_html(&title, &footer_left, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::bundle::pdf_renderer::{BundlePdfRenderer, StubBundlePdfRenderer};

    #[test]
    fn escapes_hostile_markdown_and_preserves_cjk() {
        let md = "# 春天 Spring & <script>alert(\"x\")</script>\n\n\
                  **Bold** and *italic* with `<iframe src='x'>`\n\n\
                  - [x] Ready 准备好\n\
                  - [ ] Pending 待办\n\n\
                  <script>evil()</script>\n";
        let html = render_markdown_to_safe_html(md);

        assert!(!html.contains("<script>"));
        assert!(!html.contains("<iframe"));
        assert!(html.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;"));
        assert!(html.contains("&lt;iframe src=&#x27;x&#x27;&gt;"));
        assert!(html.contains("春天 Spring &amp;"));
        assert!(html.contains("准备好"));
        assert!(html.contains("待办"));
        assert!(html.contains("<strong>Bold</strong>"));
        assert!(html.contains("<em>italic</em>"));
        assert!(html.contains("☑"));
        assert!(html.contains("☐"));
    }

    #[test]
    fn weekly_guide_omits_prop_checklist_when_empty_and_keeps_overview_continuous() {
        let doc = WeeklyPrepGuideDoc {
            week_start_date: "2026-04-06".to_string(),
            date_range_label: "Apr 6 – Apr 10, 2026".to_string(),
            week_note_markdown: Some("Bring outdoor **hats** & sunscreen".to_string()),
            days: vec![
                PrepGuideDay {
                    label: "Monday, Apr 6".to_string(),
                    day_off_reason: None,
                    calendar_events: vec![PrepGuideCalendarEvent {
                        title: "Fire Drill".to_string(),
                        time_label: Some("10:00".to_string()),
                        location: Some("Courtyard".to_string()),
                    }],
                    slots: vec![PrepGuideSlot {
                        time_label: "09:00–09:45".to_string(),
                        label: "Circle Time".to_string(),
                        no_plan_needed: false,
                        note: Some("Start with welcome song".to_string()),
                        items: vec![
                            PrepGuideScheduledItem {
                                title: "Colors Flashcards".to_string(),
                                kind_label: "Asset".to_string(),
                                archive_path: Some("01_Colors/flashcards.pdf".to_string()),
                                is_missing: false,
                            },
                            PrepGuideScheduledItem {
                                title: "Broken Audio".to_string(),
                                kind_label: "Asset".to_string(),
                                archive_path: None,
                                is_missing: true,
                            },
                        ],
                    }],
                },
                PrepGuideDay {
                    label: "Tuesday, Apr 7".to_string(),
                    day_off_reason: Some("Staff Training".to_string()),
                    calendar_events: vec![],
                    slots: vec![],
                },
            ],
            weekend_events: vec![PrepGuideCalendarEvent {
                title: "Family Open House".to_string(),
                time_label: Some("09:30".to_string()),
                location: None,
            }],
            unscheduled_items: vec![PrepGuideScheduledItem {
                title: "Backup Craft".to_string(),
                kind_label: "Lesson".to_string(),
                archive_path: Some("02_Backup_Craft/".to_string()),
                is_missing: false,
            }],
            prop_groups: vec![],
            unscheduled_prop_groups: vec![],
            lessons: vec![PrepGuideLessonCard {
                title: "Colors 颜色".to_string(),
                index_label: Some("01".to_string()),
                themes: vec!["Spring".to_string()],
                tags: vec!["Indoor".to_string()],
                aims_markdown: "Practice <script>x</script> color words.".to_string(),
                props: vec![],
                asset_notes: vec![],
                group_notes: vec![],
            }],
            standalone_notes: vec![],
        };

        let html = render_weekly_prep_guide_html(&doc);
        assert!(html.contains("@page"));
        assert!(html.contains("size: A4 portrait"));
        assert!(html.contains("PingFang SC"));
        assert!(html.contains("Weekly Timetable Overview"));
        assert!(html.contains("Fire Drill"));
        assert!(html.contains("Staff Training"));
        assert!(html.contains("Family Open House"));
        assert!(html.contains("Unscheduled Tray"));
        assert!(html.contains("01_Colors/flashcards.pdf"));
        assert!(html.contains("Missing file"));
        assert!(!html.contains("class=\"prop-checklist"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("Colors 颜色"));
        // No page break between Monday and Tuesday
        let monday_idx = html.find("Monday, Apr 6").unwrap();
        let tuesday_idx = html.find("Tuesday, Apr 7").unwrap();
        assert!(!html[monday_idx..tuesday_idx].contains("page-break"));
    }

    #[test]
    fn weekly_guide_includes_prop_checklist_on_fresh_page_when_present() {
        let doc = WeeklyPrepGuideDoc {
            week_start_date: "2026-04-06".to_string(),
            date_range_label: "Apr 6 – Apr 10, 2026".to_string(),
            week_note_markdown: None,
            days: vec![],
            weekend_events: vec![],
            unscheduled_items: vec![],
            prop_groups: vec![PrepGuidePropGroup {
                lesson_title: "Colors".to_string(),
                props: vec!["Scarf".to_string()],
            }],
            unscheduled_prop_groups: vec![PrepGuidePropGroup {
                lesson_title: "Backup Craft".to_string(),
                props: vec!["Glue sticks".to_string()],
            }],
            lessons: vec![],
            standalone_notes: vec![],
        };

        let html = render_weekly_prep_guide_html(&doc);
        assert!(html.contains("<section class=\"prop-checklist page-break\">"));
        assert!(html.contains("☐"));
        assert!(html.contains("Scarf"));
        assert!(html.contains("Unscheduled"));
        assert!(html.contains("Glue sticks"));
        assert!(!html.contains("class=\"reference-sheets"));
        assert!(html.contains("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline';\">"));
    }

    #[test]
    fn escape_css_string_prevents_style_tag_breakout() {
        let html = wrap_a4_document_html("Title", "</style><script>alert(1)</script>", "<p>ok</p>");
        assert!(!html.contains("</style><script>"));
        assert!(html.contains("\\3c /style\\3e \\3c script\\3e "));
    }

    #[test]
    fn lesson_guide_has_no_timetable_overview_and_breaks_only_when_props_exist() {
        let without_props = LessonPrepGuideDoc {
            date_str: "2026-04-06".to_string(),
            subtitle: Some("1 Lesson".to_string()),
            prop_groups: vec![],
            lessons: vec![PrepGuideLessonCard {
                title: "Shapes".to_string(),
                index_label: Some("01".to_string()),
                themes: vec![],
                tags: vec![],
                aims_markdown: "Circle and square.".to_string(),
                props: vec![],
                asset_notes: vec![],
                group_notes: vec![],
            }],
        };
        let html_no_props = render_lesson_prep_guide_html(&without_props);
        assert!(!html_no_props.contains("Weekly Timetable Overview"));
        assert!(!html_no_props.contains("prop-checklist"));
        assert!(html_no_props.contains("<section class=\"reference-sheets\">"));

        let with_props = LessonPrepGuideDoc {
            prop_groups: vec![PrepGuidePropGroup {
                lesson_title: "Shapes".to_string(),
                props: vec!["Wooden blocks".to_string()],
            }],
            ..without_props
        };
        let html_with_props = render_lesson_prep_guide_html(&with_props);
        assert!(html_with_props.contains("<section class=\"prop-checklist\">"));
        assert!(html_with_props.contains("<section class=\"reference-sheets page-break\">"));
    }

    #[test]
    fn stub_pdf_renderer_returns_valid_pdf_magic_and_embeds_html() {
        let renderer = StubBundlePdfRenderer;
        let sample_html = "<!doctype html><html><body>春天 Test</body></html>";
        let bytes = renderer.render_html_to_a4_pdf(sample_html).unwrap();

        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains(sample_html));
    }
}
