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
    ClassCoverageRadar, CreateObservationInput, CreateUnsortedNoteInput, ListObservationsFilter,
    Observation, QuickCaptureInput, QuickCaptureOutcome, StudentCoverageEntry,
    TriageObservationDraft, UnsortedNote, UnsortedNoteSource, UpdateObservationInput,
    UpdateUnsortedNoteInput,
};
pub use reports::{
    CollationGroup, CollationGroupType, CreateCollationGroupInput, CreateMonthlyReportInput,
    ListMonthlyReportsFilter, MonthlyReport, MonthlyReportStatus, UpdateCollationGroupInput,
    UpdateMonthlyReportInput,
};
