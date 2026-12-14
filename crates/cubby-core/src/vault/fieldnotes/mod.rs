//! FieldNotes domain operations: **Learning Domains**, **Report Sections**, **Observations**,
//! Coverage Radar, **Unsorted Notes** (with Quick Capture integration), **Monthly Reports**,
//! Quote reuse tracking, and **Collation Groups**.

mod domains;
mod observations;
mod reports;

pub(crate) use domains::seed_starter_report_sections_in_tx;
pub use domains::{
    CreateLearningDomainInput, CreateReportSectionInput, LearningDomain, ReportSection,
    UpdateLearningDomainInput, UpdateReportSectionInput, DEFAULT_LEARNING_DOMAIN_COLOR,
};
pub use observations::{
    ClassCoverageRadar, CoverageRadarWindow, CreateObservationInput, CreateUnsortedNoteInput,
    ListObservationsFilter, Observation, OpenClassCoverageRadar, OpenCoverageRadarInput,
    OpenStudentCoverageEntry, QuickCaptureAmbiguousItem, QuickCaptureAnalysis,
    QuickCaptureAnalyzeInput, QuickCaptureAutocompleteSuggestion,
    QuickCaptureDisambiguationOption, QuickCaptureInput, QuickCaptureOutcome,
    QuickCaptureUnknownDomainItem, QuickCaptureUnmatchedMentionItem, StudentCoverageEntry,
    StudentPeekDetail, StudentPeekInput, StudentPeekQuote, TriageObservationDraft, UnsortedNote,
    UnsortedNoteSource, UpdateObservationInput, UpdateUnsortedNoteInput,
};
pub use reports::{
    CollationGroup, CollationGroupType, CreateCollationGroupInput, CreateMonthlyReportInput,
    ListMonthlyReportsFilter, MonthlyReport, MonthlyReportStatus, UpdateCollationGroupInput,
    UpdateMonthlyReportInput,
};
