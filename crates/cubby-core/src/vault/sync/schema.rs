//! Static metadata for all 54 synced domain tables in `vault.db`:
//! primary key columns (canonical alphabetical order), all columns, Markdown note columns,
//! and foreign-key parent relationships for orphan guards and topological batch ordering.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FkOnDelete {
    Cascade,
    SetNull,
}

#[derive(Debug, Clone, Copy)]
pub struct FkSpec {
    pub column: &'static str,
    pub parent_table: &'static str,
    pub parent_pk_column: &'static str,
    pub on_delete: FkOnDelete,
}

#[derive(Debug, Clone, Copy)]
pub struct TableSchema {
    pub name: &'static str,
    /// Primary key columns in canonical alphabetical order (matching SQLite `json_object` in triggers).
    pub pk_columns: &'static [&'static str],
    pub columns: &'static [&'static str],
    /// Markdown note columns eligible for conflict-preserving merge on concurrent edits.
    pub note_columns: &'static [&'static str],
    pub foreign_keys: &'static [FkSpec],
}

pub const TABLE_SCHEMAS: &[TableSchema] = &[
    TableSchema {
        name: "themes",
        pk_columns: &["id"],
        columns: &["id", "name", "icon", "color", "sort_order", "created_at", "updated_at"],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "tags",
        pk_columns: &["id"],
        columns: &["id", "name", "created_at"],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "print_profiles",
        pk_columns: &["id"],
        columns: &[
            "id",
            "name",
            "paper_size",
            "paper_source",
            "copies",
            "color_mode",
            "duplex_mode",
            "scaling_mode",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "asset_groups",
        pk_columns: &["id"],
        columns: &["id", "title", "notes_markdown", "cover_asset_id", "created_at", "updated_at"],
        note_columns: &["notes_markdown"],
        foreign_keys: &[FkSpec {
            column: "cover_asset_id",
            parent_table: "assets",
            parent_pk_column: "id",
            on_delete: FkOnDelete::SetNull,
        }],
    },
    TableSchema {
        name: "lessons",
        pk_columns: &["id"],
        columns: &["id", "title", "aims_markdown", "cover_asset_id", "created_at", "updated_at"],
        note_columns: &["aims_markdown"],
        foreign_keys: &[FkSpec {
            column: "cover_asset_id",
            parent_table: "assets",
            parent_pk_column: "id",
            on_delete: FkOnDelete::SetNull,
        }],
    },
    TableSchema {
        name: "assets",
        pk_columns: &["id"],
        columns: &[
            "id",
            "title",
            "notes_markdown",
            "filename",
            "relative_path",
            "mime_type",
            "kind",
            "size_bytes",
            "created_at",
            "updated_at",
            "group_id",
            "group_sort_order",
            "print_profile_id",
            "print_overrides_json",
            "prep_steps_json",
            "prep_no_prep_needed",
            "already_made",
            "content_sha256",
        ],
        note_columns: &["notes_markdown"],
        foreign_keys: &[
            FkSpec {
                column: "group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::SetNull,
            },
            FkSpec {
                column: "print_profile_id",
                parent_table: "print_profiles",
                parent_pk_column: "id",
                on_delete: FkOnDelete::SetNull,
            },
        ],
    },
    TableSchema {
        name: "props",
        pk_columns: &["id"],
        columns: &["id", "lesson_id", "label", "sort_order", "created_at"],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "lesson_id",
            parent_table: "lessons",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "lesson_themes",
        pk_columns: &["lesson_id", "theme_id"],
        columns: &["lesson_id", "theme_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "theme_id",
                parent_table: "themes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "lesson_tags",
        pk_columns: &["lesson_id", "tag_id"],
        columns: &["lesson_id", "tag_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "tag_id",
                parent_table: "tags",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "lesson_assets",
        pk_columns: &["asset_id", "lesson_id"],
        columns: &["lesson_id", "asset_id", "sort_order", "created_at"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "asset_themes",
        pk_columns: &["asset_id", "theme_id"],
        columns: &["asset_id", "theme_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "theme_id",
                parent_table: "themes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "asset_tags",
        pk_columns: &["asset_id", "tag_id"],
        columns: &["asset_id", "tag_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "tag_id",
                parent_table: "tags",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "asset_group_themes",
        pk_columns: &["group_id", "theme_id"],
        columns: &["group_id", "theme_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "theme_id",
                parent_table: "themes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "asset_group_tags",
        pk_columns: &["group_id", "tag_id"],
        columns: &["group_id", "tag_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "tag_id",
                parent_table: "tags",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "lesson_asset_groups",
        pk_columns: &["group_id", "lesson_id"],
        columns: &["lesson_id", "group_id", "sort_order", "created_at"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "schedule_template_config",
        pk_columns: &["id"],
        columns: &["id", "active_weekdays", "updated_at"],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "schedule_template_rows",
        pk_columns: &["id"],
        columns: &[
            "id",
            "start_time",
            "end_time",
            "default_label",
            "sort_order",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "schedule_template_slots",
        pk_columns: &["template_row_id", "weekday"],
        columns: &["template_row_id", "weekday", "label_override", "no_plan_needed"],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "template_row_id",
            parent_table: "schedule_template_rows",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "timetable_weeks",
        pk_columns: &["week_start_date"],
        columns: &["week_start_date", "note", "template_fingerprint", "created_at", "updated_at"],
        note_columns: &["note"],
        foreign_keys: &[],
    },
    TableSchema {
        name: "timetable_week_days",
        pk_columns: &["week_start_date", "weekday"],
        columns: &["week_start_date", "weekday", "is_extra_day", "is_day_off", "day_off_reason"],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "week_start_date",
            parent_table: "timetable_weeks",
            parent_pk_column: "week_start_date",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "timetable_week_rows",
        pk_columns: &["id"],
        columns: &[
            "id",
            "week_start_date",
            "source_template_row_id",
            "start_time",
            "end_time",
            "default_label",
            "sort_order",
            "is_hidden",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "week_start_date",
            parent_table: "timetable_weeks",
            parent_pk_column: "week_start_date",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "timetable_week_slots",
        pk_columns: &["week_row_id", "weekday"],
        columns: &[
            "week_row_id",
            "weekday",
            "base_label",
            "label_override",
            "time_override",
            "base_no_plan_needed",
            "no_plan_needed_override",
            "freeform_note",
        ],
        note_columns: &["freeform_note"],
        foreign_keys: &[FkSpec {
            column: "week_row_id",
            parent_table: "timetable_week_rows",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "timetable_slot_items",
        pk_columns: &["id"],
        columns: &[
            "id",
            "week_start_date",
            "week_row_id",
            "weekday",
            "item_kind",
            "lesson_id",
            "asset_id",
            "asset_group_id",
            "sort_order",
            "created_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "week_start_date",
                parent_table: "timetable_weeks",
                parent_pk_column: "week_start_date",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "week_row_id",
                parent_table: "timetable_week_rows",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "timetable_unscheduled_items",
        pk_columns: &["id"],
        columns: &[
            "id",
            "week_start_date",
            "item_kind",
            "lesson_id",
            "asset_id",
            "asset_group_id",
            "sort_order",
            "created_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "week_start_date",
                parent_table: "timetable_weeks",
                parent_pk_column: "week_start_date",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_group_id",
                parent_table: "asset_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "timetable_week_asset_prep",
        pk_columns: &["asset_id", "week_start_date"],
        columns: &[
            "week_start_date",
            "asset_id",
            "completed_steps_json",
            "extra_steps_json",
            "removed_steps_json",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "week_start_date",
                parent_table: "timetable_weeks",
                parent_pk_column: "week_start_date",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "asset_id",
                parent_table: "assets",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "calendar_events",
        pk_columns: &["id"],
        columns: &[
            "id",
            "title",
            "start_date",
            "end_date",
            "start_time",
            "end_time",
            "color",
            "notes",
            "created_at",
            "updated_at",
        ],
        note_columns: &["notes"],
        foreign_keys: &[],
    },
    TableSchema {
        name: "calendar_todos",
        pk_columns: &["id"],
        columns: &[
            "id",
            "title",
            "notes",
            "due_date",
            "event_id",
            "completed_at",
            "sort_order",
            "created_at",
            "updated_at",
        ],
        note_columns: &["notes"],
        foreign_keys: &[FkSpec {
            column: "event_id",
            parent_table: "calendar_events",
            parent_pk_column: "id",
            on_delete: FkOnDelete::SetNull,
        }],
    },
    // Classroom Hub (migration 0010)
    TableSchema {
        name: "classes",
        pk_columns: &["id"],
        columns: &[
            "id",
            "name",
            "academic_year",
            "coverage_radar_target",
            "archived",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "students",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "full_name",
            "short_name",
            "aliases_json",
            "pronouns",
            "avatar_color",
            "avatar_relative_path",
            "avatar_sha256",
            "active",
            "face_consent",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "class_id",
            parent_table: "classes",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "semesters",
        pk_columns: &["id"],
        columns: &[
            "id",
            "name",
            "start_date",
            "end_date",
            "archived",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "learning_domains",
        pk_columns: &["id"],
        columns: &["id", "name", "color_token", "include_in_planning", "created_at"],
        note_columns: &[],
        foreign_keys: &[],
    },
    TableSchema {
        name: "class_report_sections",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "name",
            "sort_order",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "class_id",
            parent_table: "classes",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "report_section_domains",
        pk_columns: &["domain_id", "section_id"],
        columns: &["section_id", "domain_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "section_id",
                parent_table: "class_report_sections",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "domain_id",
                parent_table: "learning_domains",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "observations",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "raw_text",
            "is_quote",
            "is_milestone",
            "starred",
            "context_text",
            "observed_at",
            "created_at",
            "updated_at",
        ],
        note_columns: &["raw_text"],
        foreign_keys: &[FkSpec {
            column: "class_id",
            parent_table: "classes",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "observation_students",
        pk_columns: &["observation_id", "student_id"],
        columns: &["observation_id", "student_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "observation_id",
                parent_table: "observations",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "observation_domains",
        pk_columns: &["domain_id", "observation_id"],
        columns: &["observation_id", "domain_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "observation_id",
                parent_table: "observations",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "domain_id",
                parent_table: "learning_domains",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "unsorted_notes",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "raw_text",
            "source",
            "captured_at",
            "created_at",
            "updated_at",
        ],
        note_columns: &["raw_text"],
        foreign_keys: &[FkSpec {
            column: "class_id",
            parent_table: "classes",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "monthly_reports",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "student_id",
            "period_start",
            "period_end",
            "period_label",
            "status",
            "draft_text",
            "teacher_edited",
            "created_at",
            "updated_at",
        ],
        note_columns: &["draft_text"],
        foreign_keys: &[
            FkSpec {
                column: "class_id",
                parent_table: "classes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "report_observations",
        pk_columns: &["observation_id", "report_id"],
        columns: &["report_id", "observation_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "report_id",
                parent_table: "monthly_reports",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "observation_id",
                parent_table: "observations",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "collation_groups",
        pk_columns: &["id"],
        columns: &[
            "id",
            "monthly_report_id",
            "student_id",
            "group_type",
            "summary_text",
            "teacher_edited",
            "created_at",
            "updated_at",
        ],
        note_columns: &["summary_text"],
        foreign_keys: &[
            FkSpec {
                column: "monthly_report_id",
                parent_table: "monthly_reports",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "collation_group_observations",
        pk_columns: &["group_id", "observation_id"],
        columns: &["group_id", "observation_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "group_id",
                parent_table: "collation_groups",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "observation_id",
                parent_table: "observations",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "collation_observation_overrides",
        pk_columns: &["monthly_report_id", "observation_id"],
        columns: &["monthly_report_id", "observation_id"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "monthly_report_id",
                parent_table: "monthly_reports",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "observation_id",
                parent_table: "observations",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "photo_activities",
        pk_columns: &["id"],
        columns: &[
            "id",
            "class_id",
            "semester_id",
            "name",
            "description",
            "cover_relative_path",
            "cover_sha256",
            "activity_date",
            "category",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "class_id",
                parent_table: "classes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "semester_id",
                parent_table: "semesters",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "activity_rosters",
        pk_columns: &["activity_id", "student_id"],
        columns: &["activity_id", "student_id", "photo_count"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "activity_id",
                parent_table: "photo_activities",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "classroom_photos",
        pk_columns: &["id"],
        columns: &[
            "id",
            "activity_id",
            "relative_path",
            "content_sha256",
            "size_bytes",
            "original_filename",
            "captured_at",
            "file_pruned",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "activity_id",
            parent_table: "photo_activities",
            parent_pk_column: "id",
            on_delete: FkOnDelete::SetNull,
        }],
    },
    TableSchema {
        name: "photo_tags",
        pk_columns: &["photo_id", "student_id"],
        columns: &[
            "photo_id",
            "student_id",
            "source",
            "face_box_x",
            "face_box_y",
            "face_box_w",
            "face_box_h",
            "created_at",
            "updated_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "photo_id",
                parent_table: "classroom_photos",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "face_references",
        pk_columns: &["id"],
        columns: &[
            "id",
            "student_id",
            "photo_id",
            "enrolment_relative_path",
            "enrolment_sha256",
            "enrolment_size_bytes",
            "box_x",
            "box_y",
            "box_w",
            "box_h",
            "added_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "photo_id",
                parent_table: "classroom_photos",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "face_rejections",
        pk_columns: &["id"],
        columns: &[
            "id",
            "photo_id",
            "student_id",
            "box_x",
            "box_y",
            "box_w",
            "box_h",
            "created_at",
        ],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "photo_id",
                parent_table: "classroom_photos",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "face_dismissals",
        pk_columns: &["id"],
        columns: &[
            "id",
            "photo_id",
            "box_x",
            "box_y",
            "box_w",
            "box_h",
            "created_at",
        ],
        note_columns: &[],
        foreign_keys: &[FkSpec {
            column: "photo_id",
            parent_table: "classroom_photos",
            parent_pk_column: "id",
            on_delete: FkOnDelete::Cascade,
        }],
    },
    TableSchema {
        name: "photo_report_selections",
        pk_columns: &["photo_id", "student_id"],
        columns: &["student_id", "photo_id", "created_at"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "photo_id",
                parent_table: "classroom_photos",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "photo_report_done",
        pk_columns: &["semester_id", "student_id"],
        columns: &["student_id", "semester_id", "signed_off_at"],
        note_columns: &[],
        foreign_keys: &[
            FkSpec {
                column: "student_id",
                parent_table: "students",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "semester_id",
                parent_table: "semesters",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "photo_report_notices",
        pk_columns: &["id"],
        columns: &["id", "message", "created_at"],
        note_columns: &[],
        foreign_keys: &[],
    },
    // Lesson Reflections & Class Pulse (migration 0012)
    TableSchema {
        name: "lesson_reflections",
        pk_columns: &["id"],
        columns: &[
            "id",
            "lesson_id",
            "class_id",
            "taught_on",
            "signals_json",
            "notes",
            "created_at",
            "updated_at",
        ],
        note_columns: &["notes"],
        foreign_keys: &[
            FkSpec {
                column: "lesson_id",
                parent_table: "lessons",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "class_id",
                parent_table: "classes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
        ],
    },
    TableSchema {
        name: "class_pulses",
        pk_columns: &["class_id"],
        columns: &[
            "class_id",
            "current_theme_id",
            "theme_focus_note",
            "body_markdown",
            "teacher_edited",
            "last_refreshed_at",
            "created_at",
            "updated_at",
        ],
        note_columns: &["body_markdown"],
        foreign_keys: &[
            FkSpec {
                column: "class_id",
                parent_table: "classes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::Cascade,
            },
            FkSpec {
                column: "current_theme_id",
                parent_table: "themes",
                parent_pk_column: "id",
                on_delete: FkOnDelete::SetNull,
            },
        ],
    },
];

pub fn table_schema(name: &str) -> Option<&'static TableSchema> {
    TABLE_SCHEMAS.iter().find(|schema| schema.name == name)
}

pub fn table_topo_rank(name: &str) -> usize {
    TABLE_SCHEMAS
        .iter()
        .position(|schema| schema.name == name)
        .unwrap_or(usize::MAX)
}

/// Builds a canonical `pk_json` string (alphabetical keys, compact JSON) matching SQLite's
/// `json_object(...)` emitted by migration 9 triggers.
pub fn build_canonical_pk_json(schema: &TableSchema, row: &Map<String, Value>) -> Option<String> {
    let mut pk_map = BTreeMap::new();
    for &col in schema.pk_columns {
        let val = row.get(col)?;
        pk_map.insert(col, val.clone());
    }
    serde_json::to_string(&pk_map).ok()
}

pub fn build_single_pk_json(pk_col: &str, value: Value) -> String {
    let mut pk_map = BTreeMap::new();
    pk_map.insert(pk_col, value);
    serde_json::to_string(&pk_map).expect("serialize pk_json")
}
