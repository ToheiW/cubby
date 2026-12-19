use std::fs;
use std::sync::Arc;

use tempfile::TempDir;

use super::*;
use crate::vault::trash::FakeTrashAdapter;
use crate::vault::{
    AssetFilterKind, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
    ImportFileAssetsInput, ListAssetsInput, NavSelection,
};

#[test]
fn creates_empty_group_inheriting_theme_and_tags_and_stays_alive() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("EmptyGroupVault")).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create theme");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: None,
            asset_ids: vec![],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string(), "  ".to_string()],
        })
        .expect("create empty group");

    assert_eq!(group.title, "Untitled Group");
    assert!(group.assets.is_empty());
    assert_eq!(group.theme_ids, vec![winter.id.clone()]);
    assert_eq!(group.tags.len(), 1);
    assert_eq!(group.tags[0].name, "Craft");
    assert!(!group.has_missing_files);
    assert_eq!(group.cover_asset, None);

    // Top-level counts include the empty group
    assert_eq!(vault.info().expect("info").asset_count, 1);
    assert_eq!(vault.list_themes().expect("themes")[0].asset_count, 1);
}

#[test]
fn groups_standalone_assets_atomically_unions_themes_and_tags_and_hides_members_from_top_level() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("GroupingVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");
    let art = vault
        .create_theme(CreateThemeInput {
            name: "Art".to_string(),
            icon: "palette".to_string(),
            color: "rose".to_string(),
        })
        .expect("create art");

    let src_pdf = dir.path().join("template.pdf");
    let src_png = dir.path().join("example.png");
    fs::write(&src_pdf, b"%PDF-1.4 template").expect("write pdf");
    fs::write(&src_png, b"fake-png").expect("write png");

    let pdf = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_pdf.to_string_lossy().into_owned()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string()],
            ..Default::default()
        })
        .expect("import pdf")
        .assets
        .remove(0);

    let png = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_png.to_string_lossy().into_owned()],
            theme_ids: vec![art.id.clone()],
            tag_names: vec!["Printable".to_string()],
            ..Default::default()
        })
        .expect("import png")
        .assets
        .remove(0);

    let standalone = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Snow Song".to_string(),
            notes_markdown: "Sing along".to_string(),
            theme_ids: Some(vec![winter.id.clone()]),
            tag_names: vec!["Songs".to_string()],
            lesson_id: None,
            group_id: None,
        })
        .expect("create standalone");

    let pdf_rel_before = pdf.relative_path.clone().expect("pdf rel path");
    let png_rel_before = png.relative_path.clone().expect("png rel path");

    // Before grouping: 3 top-level items (2 in Winter, 1 in Art)
    assert_eq!(vault.info().expect("info").asset_count, 3);

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![pdf.id.clone(), png.id.clone()],
            ..Default::default()
        })
        .expect("create group");

    assert_eq!(group.title, "Snowman Craft");
    assert_eq!(group.assets.len(), 2);
    assert_eq!(group.assets[0].id, pdf.id);
    assert_eq!(group.assets[1].id, png.id);
    assert_eq!(group.assets[0].group_id.as_deref(), Some(group.id.as_str()));
    assert_eq!(group.assets[1].group_id.as_deref(), Some(group.id.as_str()));

    // Group inherits union of member Themes & Tags
    assert_eq!(group.theme_ids, vec![winter.id.clone(), art.id.clone()]);
    let tag_names: Vec<&str> = group.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tag_names, vec!["Craft", "Printable"]);

    // Member-level Themes & Tags were cleared while grouped
    assert!(group.assets[0].theme_ids.is_empty());
    assert!(group.assets[0].tags.is_empty());
    assert!(group.assets[1].theme_ids.is_empty());
    assert!(group.assets[1].tags.is_empty());

    // Cover defaults to first visual member in order
    assert_eq!(
        group.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(pdf.id.as_str())
    );

    // On-disk paths unchanged (ADR-0003)
    assert_eq!(
        group.assets[0].relative_path.as_deref(),
        Some(pdf_rel_before.as_str())
    );
    assert_eq!(
        group.assets[1].relative_path.as_deref(),
        Some(png_rel_before.as_str())
    );
    assert!(vault_root.join(&pdf_rel_before).is_file());
    assert!(vault_root.join(&png_rel_before).is_file());

    // Members are hidden from top-level list_assets; library items has 1 standalone + 1 group
    let top_assets = vault
        .list_assets(ListAssetsInput::default())
        .expect("list assets");
    assert_eq!(top_assets.len(), 1);
    assert_eq!(top_assets[0].id, standalone.id);

    let library_items = vault
        .list_asset_library_items(ListAssetsInput::default())
        .expect("list library items");
    assert_eq!(library_items.len(), 2);

    // Top-level Vault & Theme counts reflect standalone Assets + Asset Groups cleanly
    assert_eq!(vault.info().expect("info").asset_count, 2);
    let themes = vault.list_themes().expect("themes");
    assert_eq!(themes[0].id, winter.id);
    assert_eq!(themes[0].asset_count, 2); // standalone + group
    assert_eq!(themes[1].id, art.id);
    assert_eq!(themes[1].asset_count, 1); // group

    // Exclusive membership: cannot group an Asset already in a group
    let dup_err = vault.create_asset_group(CreateAssetGroupInput {
        title: Some("Another Group".to_string()),
        asset_ids: vec![pdf.id.clone()],
        ..Default::default()
    });
    assert!(matches!(dup_err, Err(VaultError::Validation(_))));

    // Missing file detection on group
    fs::remove_file(vault_root.join(&pdf_rel_before)).expect("unlink pdf");
    let refreshed_group = vault.get_asset_group(&group.id).expect("refetch group");
    assert!(refreshed_group.has_missing_files);
}

#[test]
fn updates_group_metadata_scopes_tags_and_retains_group_only_tags_during_orphan_pruning() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("GroupMetaVault");
    let (group_id, winter_id, craft_tag_id) = {
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create winter");

        let group = vault
            .create_asset_group(CreateAssetGroupInput::default())
            .expect("create empty group");

        // Blank title rejected
        assert!(matches!(
            vault.update_asset_group(UpdateAssetGroupInput {
                id: group.id.clone(),
                title: Some("   ".to_string()),
                notes_markdown: None,
            }),
            Err(VaultError::Validation(_))
        ));

        let updated = vault
            .update_asset_group(UpdateAssetGroupInput {
                id: group.id.clone(),
                title: Some("Snowman Craft".to_string()),
                notes_markdown: Some("Print on heavy cardstock.".to_string()),
            })
            .expect("update group");
        assert_eq!(updated.title, "Snowman Craft");
        assert_eq!(updated.notes_markdown, "Print on heavy cardstock.");

        let themed = vault
            .set_asset_group_themes(&group.id, &[winter.id.clone()])
            .expect("set group themes");
        assert_eq!(themed.theme_ids, vec![winter.id.clone()]);

        let tagged = vault
            .attach_tag_to_asset_group(&group.id, "Craft")
            .expect("attach tag to group");
        assert_eq!(tagged.tags.len(), 1);
        let craft_id = tagged.tags[0].id.clone();

        // Scoped asset tags include group-only tags in both All and Theme scopes
        let all_scoped = vault
            .list_scoped_asset_tags(NavSelection::All)
            .expect("all scoped");
        assert_eq!(all_scoped.len(), 1);
        assert_eq!(all_scoped[0].id, craft_id);

        let winter_scoped = vault
            .list_scoped_asset_tags(NavSelection::Theme {
                theme_id: winter.id.clone(),
            })
            .expect("winter scoped");
        assert_eq!(winter_scoped.len(), 1);
        assert_eq!(winter_scoped[0].id, craft_id);

        let unassigned_scoped = vault
            .list_scoped_asset_tags(NavSelection::Unassigned)
            .expect("unassigned scoped");
        assert!(unassigned_scoped.is_empty());

        // Orphan tag pruning must retain Craft while attached to the Asset Group
        let temp_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Temp".to_string(),
                notes_markdown: String::new(),
                theme_ids: None,
                tag_names: vec!["Craft".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create temp asset");
        vault.delete_asset(&temp_asset.id).expect("delete temp asset");
        assert_eq!(vault.list_tags().expect("tags after asset delete").len(), 1);

        (group.id, winter.id, craft_id)
    };

    // Reopen and verify persistence + detach prunes orphan tag
    let mut reopened = Vault::open(&vault_root).expect("reopen");
    let loaded = reopened.get_asset_group(&group_id).expect("get group");
    assert_eq!(loaded.title, "Snowman Craft");
    assert_eq!(loaded.notes_markdown, "Print on heavy cardstock.");
    assert_eq!(loaded.theme_ids, vec![winter_id]);
    assert_eq!(loaded.tags.len(), 1);

    let detached = reopened
        .detach_tag_from_asset_group(&group_id, &craft_tag_id)
        .expect("detach tag");
    assert!(detached.tags.is_empty());
    assert!(reopened.list_tags().expect("tags pruned").is_empty());
}

#[test]
fn reorders_group_members_and_persists_across_reopen() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("ReorderGroupVault");

    let (group_id, a1_id, a2_id, a3_id) = {
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let a1 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Step 1".to_string(),
                ..Default::default()
            })
            .expect("create a1");
        let a2 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Step 2".to_string(),
                ..Default::default()
            })
            .expect("create a2");
        let a3 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Step 3".to_string(),
                ..Default::default()
            })
            .expect("create a3");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Steps".to_string()),
                asset_ids: vec![a1.id.clone(), a2.id.clone(), a3.id.clone()],
                ..Default::default()
            })
            .expect("create group");

        assert!(matches!(
            vault.reorder_asset_group_members("nonexistent-group", &[a1.id.clone()]),
            Err(VaultError::NotFound(_))
        ));

        let reordered = vault
            .reorder_asset_group_members(
                &group.id,
                &[a3.id.clone(), a1.id.clone(), a2.id.clone()],
            )
            .expect("reorder members");
        let ids: Vec<&str> = reordered.assets.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec![a3.id.as_str(), a1.id.as_str(), a2.id.as_str()]);

        (group.id, a1.id, a2.id, a3.id)
    };

    let reopened = Vault::open(&vault_root).expect("reopen");
    let loaded = reopened.get_asset_group(&group_id).expect("get group");
    let ids: Vec<&str> = loaded.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec![a3_id.as_str(), a1_id.as_str(), a2_id.as_str()]);
}

#[test]
fn sets_clears_validates_and_falls_back_group_cover_asset() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("GroupCoverVault");
    let trash = Arc::new(FakeTrashAdapter::new());
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(trash);

    let src_pdf = dir.path().join("a.pdf");
    let src_png = dir.path().join("b.png");
    let src_other_png = dir.path().join("outside.png");
    fs::write(&src_pdf, b"%PDF-1.4 a").expect("write pdf");
    fs::write(&src_png, b"png-bytes").expect("write png");
    fs::write(&src_other_png, b"other-png").expect("write outside png");

    let pdf = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_pdf.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import pdf")
        .assets
        .remove(0);
    let png = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_png.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import png")
        .assets
        .remove(0);
    let outside = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_other_png.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import outside")
        .assets
        .remove(0);
    let text = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Instructions".to_string(),
            ..Default::default()
        })
        .expect("create text");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Craft".to_string()),
            asset_ids: vec![text.id.clone(), pdf.id.clone(), png.id.clone()],
            ..Default::default()
        })
        .expect("create group");

    // Auto-cover defaults to first visual member (pdf)
    assert_eq!(group.cover_asset_id, None);
    assert_eq!(
        group.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(pdf.id.as_str())
    );

    // Rejects non-member, non-visual, and missing visual members
    assert!(matches!(
        vault.set_asset_group_cover(&group.id, Some(&outside.id)),
        Err(VaultError::Validation(_))
    ));
    assert!(matches!(
        vault.set_asset_group_cover(&group.id, Some(&text.id)),
        Err(VaultError::Validation(_))
    ));

    // Explicit visual member (png) becomes cover
    let with_cover = vault
        .set_asset_group_cover(&group.id, Some(&png.id))
        .expect("set png cover");
    assert_eq!(with_cover.cover_asset_id.as_deref(), Some(png.id.as_str()));
    assert_eq!(
        with_cover.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(png.id.as_str())
    );

    // Clearing cover falls back to first visual member (pdf)
    let cleared = vault
        .set_asset_group_cover(&group.id, None)
        .expect("clear cover");
    assert_eq!(cleared.cover_asset_id, None);
    assert_eq!(
        cleared.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(pdf.id.as_str())
    );

    // Re-set png as cover, then delete png -> cover_asset_id clears & falls back to pdf
    vault
        .set_asset_group_cover(&group.id, Some(&png.id))
        .expect("re-set png cover");
    vault.delete_asset(&png.id).expect("delete png member");
    let after_delete = vault.get_asset_group(&group.id).expect("get group");
    assert_eq!(after_delete.cover_asset_id, None);
    assert_eq!(
        after_delete.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(pdf.id.as_str())
    );

    // Unlink pdf on disk -> missing visual member cannot be chosen as explicit cover
    fs::remove_file(vault_root.join(pdf.relative_path.as_deref().unwrap())).expect("unlink pdf");
    assert!(matches!(
        vault.set_asset_group_cover(&group.id, Some(&pdf.id)),
        Err(VaultError::Validation(_))
    ));
}

#[test]
fn removes_members_copying_group_themes_and_tags_clearing_cover_and_keeping_empty_group_alive() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("RemoveMemberVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Snow Day".to_string(),
            theme_ids: vec![winter.id.clone()],
        })
        .expect("create lesson");

    let src_pdf = dir.path().join("hat.pdf");
    let src_png = dir.path().join("scarf.png");
    fs::write(&src_pdf, b"%PDF-1.4 hat").expect("write pdf");
    fs::write(&src_png, b"png scarf").expect("write png");

    let pdf = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_pdf.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import pdf")
        .assets
        .remove(0);
    let png = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_png.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import png")
        .assets
        .remove(0);

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![pdf.id.clone(), png.id.clone()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string(), "Printable".to_string()],
        })
        .expect("create group");
    vault
        .update_asset_group(UpdateAssetGroupInput {
            id: group.id.clone(),
            title: None,
            notes_markdown: Some("Cut along dotted lines.".to_string()),
        })
        .expect("update notes");
    vault
        .set_asset_group_cover(&group.id, Some(&png.id))
        .expect("set png cover");

    // Link group to lesson directly in SQLite (Ticket 05 adds link_asset_group_to_lesson)
    vault
        .conn
        .execute(
            "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
             VALUES (?1, ?2, 0, '2026-12-01T00:00:00Z')",
            params![lesson.summary.id, group.id],
        )
        .expect("link group to lesson");

    // Removing png (explicit cover) releases it to standalone with group's Themes & Tags,
    // keeps file on disk, clears cover_asset_id so cover falls back to pdf, and keeps 1-member group alive.
    let after_first_remove = vault
        .remove_asset_from_group(&group.id, &png.id)
        .expect("remove png");
    assert_eq!(after_first_remove.assets.len(), 1);
    assert_eq!(after_first_remove.assets[0].id, pdf.id);
    assert_eq!(after_first_remove.cover_asset_id, None);
    assert_eq!(
        after_first_remove.cover_asset.as_ref().map(|a| a.id.as_str()),
        Some(pdf.id.as_str())
    );

    let released_png = vault.get_asset(&png.id).expect("get released png");
    assert_eq!(released_png.group_id, None);
    assert_eq!(released_png.theme_ids, vec![winter.id.clone()]);
    let released_tags: Vec<&str> = released_png.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(released_tags, vec!["Craft", "Printable"]);
    assert!(vault_root
        .join(released_png.relative_path.as_deref().unwrap())
        .is_file());

    // Removing an asset not in this group fails with Validation
    assert!(matches!(
        vault.remove_asset_from_group(&group.id, &png.id),
        Err(VaultError::Validation(_))
    ));

    // Removing the last member (pdf) keeps the 0-member group alive with title, notes, Themes, Tags & Lesson link
    let after_second_remove = vault
        .remove_asset_from_group(&group.id, &pdf.id)
        .expect("remove pdf");
    assert!(after_second_remove.assets.is_empty());
    assert_eq!(after_second_remove.title, "Snowman Craft");
    assert_eq!(after_second_remove.notes_markdown, "Cut along dotted lines.");
    assert_eq!(after_second_remove.theme_ids, vec![winter.id.clone()]);
    assert_eq!(after_second_remove.tags.len(), 2);
    assert_eq!(after_second_remove.lesson_ids, vec![lesson.summary.id]);
    assert_eq!(after_second_remove.cover_asset, None);
}

#[test]
fn ungroups_group_releasing_members_with_themes_tags_and_converting_lesson_links_idempotently() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("UngroupVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");

    let lesson_a = vault
        .create_lesson(CreateLessonInput {
            title: "Lesson A".to_string(),
            theme_ids: vec![winter.id.clone()],
        })
        .expect("create lesson a");
    let lesson_b = vault
        .create_lesson(CreateLessonInput {
            title: "Lesson B".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson b");

    let src_a = dir.path().join("part1.pdf");
    let src_b = dir.path().join("part2.png");
    fs::write(&src_a, b"%PDF-1.4 part1").expect("write a");
    fs::write(&src_b, b"png part2").expect("write b");

    let a1 = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_a.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import a1")
        .assets
        .remove(0);
    let a2 = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_b.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import a2")
        .assets
        .remove(0);
    let a3 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Craft Notes".to_string(),
            ..Default::default()
        })
        .expect("create a3");

    // Pre-link a2 individually to lesson_b so we verify idempotent conversion (no duplicate)
    vault
        .link_assets_to_lesson(&lesson_b.summary.id, &[a2.id.clone()])
        .expect("prelink a2 to lesson b");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![a1.id.clone(), a2.id.clone(), a3.id.clone()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string()],
        })
        .expect("create group");

    // Reorder members to [a3, a1, a2] so we verify converted lesson_assets preserve group member order
    vault
        .reorder_asset_group_members(&group.id, &[a3.id.clone(), a1.id.clone(), a2.id.clone()])
        .expect("reorder");

    // Link group to both lesson_a and lesson_b
    vault
        .conn
        .execute(
            "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
             VALUES (?1, ?2, 0, '2026-12-01T00:00:00Z')",
            params![lesson_a.summary.id, group.id],
        )
        .expect("link group to lesson_a");
    vault
        .conn
        .execute(
            "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
             VALUES (?1, ?2, 0, '2026-12-01T00:00:00Z')",
            params![lesson_b.summary.id, group.id],
        )
        .expect("link group to lesson_b");

    vault.ungroup_asset_group(&group.id).expect("ungroup");

    // Group no longer exists
    assert!(matches!(
        vault.get_asset_group(&group.id),
        Err(VaultError::NotFound(_))
    ));

    // All 3 members are standalone with group's Themes & Tags and files untouched on disk
    for id in [&a1.id, &a2.id, &a3.id] {
        let asset = vault.get_asset(id).expect("get released member");
        assert_eq!(asset.group_id, None);
        assert_eq!(asset.theme_ids, vec![winter.id.clone()]);
        assert_eq!(asset.tags.len(), 1);
        assert_eq!(asset.tags[0].name, "Craft");
        if let Some(rel) = asset.relative_path.as_deref() {
            assert!(vault_root.join(rel).is_file());
        }
    }

    // Lesson A receives [a3, a1, a2] in member order
    let detail_a = vault.get_lesson(&lesson_a.summary.id).expect("get lesson a");
    let ids_a: Vec<&str> = detail_a.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids_a, vec![a3.id.as_str(), a1.id.as_str(), a2.id.as_str()]);

    // Lesson B keeps pre-existing a2 and appends a3, a1 with no duplicate a2
    let detail_b = vault.get_lesson(&lesson_b.summary.id).expect("get lesson b");
    let ids_b: Vec<&str> = detail_b.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids_b, vec![a2.id.as_str(), a3.id.as_str(), a1.id.as_str()]);
}

#[test]
fn deletes_asset_group_in_keep_mode_and_trash_all_mode_with_orphan_tag_pruning() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("DeleteGroupVault");
    let trash = Arc::new(FakeTrashAdapter::new());
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(Arc::clone(&trash) as Arc<dyn crate::vault::trash::TrashAdapter>);

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Winter Craft".to_string(),
            theme_ids: vec![winter.id.clone()],
        })
        .expect("create lesson");

    // Mode 1: delete_assets = false (Ungroup & keep files)
    let src_keep = dir.path().join("keep.pdf");
    fs::write(&src_keep, b"%PDF-1.4 keep").expect("write keep pdf");
    let keep_asset = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_keep.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import keep")
        .assets
        .remove(0);
    let keep_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Keep Me".to_string()),
            asset_ids: vec![keep_asset.id.clone()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["KeepTag".to_string()],
        })
        .expect("create keep group");

    vault
        .delete_asset_group(&keep_group.id, false)
        .expect("delete group keep files");
    assert!(matches!(
        vault.get_asset_group(&keep_group.id),
        Err(VaultError::NotFound(_))
    ));
    let released = vault.get_asset(&keep_asset.id).expect("keep asset remains");
    assert_eq!(released.group_id, None);
    assert_eq!(released.theme_ids, vec![winter.id.clone()]);
    assert!(trash.trashed_paths().is_empty());
    assert!(vault_root
        .join(released.relative_path.as_deref().unwrap())
        .is_file());

    // Mode 2: delete_assets = true (Delete group & all N Assets)
    let src_1 = dir.path().join("trash1.pdf");
    let src_2 = dir.path().join("trash2.png");
    fs::write(&src_1, b"%PDF-1.4 trash1").expect("write trash1");
    fs::write(&src_2, b"png trash2").expect("write trash2");

    let m1 = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_1.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import m1")
        .assets
        .remove(0);
    let m2 = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![src_2.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import m2")
        .assets
        .remove(0);
    let m3 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Text Member".to_string(),
            ..Default::default()
        })
        .expect("create m3");

    let m1_disk = fs::canonicalize(vault_root.join(m1.relative_path.as_deref().unwrap()))
        .expect("canonical m1");
    let m2_disk = fs::canonicalize(vault_root.join(m2.relative_path.as_deref().unwrap()))
        .expect("canonical m2");
    assert!(m1_disk.is_file());
    assert!(m2_disk.is_file());

    let trash_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Trash Me".to_string()),
            asset_ids: vec![m1.id.clone(), m2.id.clone(), m3.id.clone()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["GroupOnlyTag".to_string()],
        })
        .expect("create trash group");

    vault
        .conn
        .execute(
            "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
             VALUES (?1, ?2, 0, '2026-12-01T00:00:00Z')",
            params![lesson.summary.id, trash_group.id],
        )
        .expect("link trash group to lesson");

    vault
        .delete_asset_group(&trash_group.id, true)
        .expect("delete group and all assets");

    assert!(matches!(
        vault.get_asset_group(&trash_group.id),
        Err(VaultError::NotFound(_))
    ));
    assert!(matches!(vault.get_asset(&m1.id), Err(VaultError::NotFound(_))));
    assert!(matches!(vault.get_asset(&m2.id), Err(VaultError::NotFound(_))));
    assert!(matches!(vault.get_asset(&m3.id), Err(VaultError::NotFound(_))));

    // Both member files were sent to TrashAdapter in a single batch and removed from disk
    let trashed = trash.trashed_paths();
    assert_eq!(trashed.len(), 2);
    assert!(trashed.contains(&m1_disk));
    assert!(trashed.contains(&m2_disk));
    assert_eq!(trash.trashed_batches().len(), 1);
    assert!(!m1_disk.exists());
    assert!(!m2_disk.exists());

    // GroupOnlyTag was pruned; KeepTag remains
    let remaining_tags: Vec<String> = vault
        .list_tags()
        .expect("list tags")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(remaining_tags, vec!["KeepTag".to_string()]);
}

#[test]
fn kind_filter_groups_shows_only_groups_while_specific_kinds_include_matching_groups() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("KindFilterVault")).expect("create vault");

    let pdf_a_path = dir.path().join("standalone.pdf");
    let pdf_b_path = dir.path().join("snowman_body.pdf");
    let png_a_path = dir.path().join("standalone.png");
    let png_b_path = dir.path().join("snowman_photo.png");
    fs::write(&pdf_a_path, b"%PDF-1.4 a").expect("write pdf a");
    fs::write(&pdf_b_path, b"%PDF-1.4 b").expect("write pdf b");
    fs::write(&png_a_path, b"fake-png-a").expect("write png a");
    fs::write(&png_b_path, b"fake-png-b").expect("write png b");

    let standalone_pdf = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![pdf_a_path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import standalone pdf")
        .assets
        .remove(0);

    let standalone_png = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![png_a_path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import standalone png")
        .assets
        .remove(0);

    let standalone_text = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Circle Song".to_string(),
            notes_markdown: "Clap along".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create standalone text");

    let group_pdf_member = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![pdf_b_path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import group pdf")
        .assets
        .remove(0);

    let group_png_member = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![png_b_path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import group png")
        .assets
        .remove(0);

    let craft_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![group_pdf_member.id.clone(), group_png_member.id.clone()],
            ..Default::default()
        })
        .expect("create craft group");

    let text_member = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Lyric Sheet".to_string(),
            notes_markdown: "Verse 1".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create text member");

    let text_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Song Pack".to_string()),
            asset_ids: vec![text_member.id.clone()],
            ..Default::default()
        })
        .expect("create text group");

    let empty_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Empty Pack".to_string()),
            ..Default::default()
        })
        .expect("create empty group");

    // Filter: Groups -> only the 3 Asset Groups (no standalone Assets)
    let groups_only = vault
        .list_asset_library_items(ListAssetsInput {
            kind: Some(AssetFilterKind::Group),
            ..Default::default()
        })
        .expect("list groups only");
    assert_eq!(groups_only.len(), 3);
    let group_ids: Vec<&str> = groups_only
        .iter()
        .filter_map(|item| match item {
            AssetLibraryItem::Group { group } => Some(group.id.as_str()),
            AssetLibraryItem::Asset { .. } => None,
        })
        .collect();
    assert_eq!(group_ids.len(), 3);
    assert!(group_ids.contains(&craft_group.id.as_str()));
    assert!(group_ids.contains(&text_group.id.as_str()));
    assert!(group_ids.contains(&empty_group.id.as_str()));

    // Filter: PDF -> standalone PDF + craft_group (which contains a PDF member)
    let pdf_items = vault
        .list_asset_library_items(ListAssetsInput {
            kind: Some(AssetFilterKind::Pdf),
            ..Default::default()
        })
        .expect("list pdf items");
    assert_eq!(pdf_items.len(), 2);
    assert!(pdf_items.iter().any(|item| matches!(item, AssetLibraryItem::Asset { asset } if asset.id == standalone_pdf.id)));
    assert!(pdf_items.iter().any(|item| matches!(item, AssetLibraryItem::Group { group } if group.id == craft_group.id)));

    // Filter: Image -> standalone PNG + craft_group (which contains an Image member)
    let image_items = vault
        .list_asset_library_items(ListAssetsInput {
            kind: Some(AssetFilterKind::Image),
            ..Default::default()
        })
        .expect("list image items");
    assert_eq!(image_items.len(), 2);
    assert!(image_items.iter().any(|item| matches!(item, AssetLibraryItem::Asset { asset } if asset.id == standalone_png.id)));
    assert!(image_items.iter().any(|item| matches!(item, AssetLibraryItem::Group { group } if group.id == craft_group.id)));

    // Filter: Text -> standalone text + text_group
    let text_items = vault
        .list_asset_library_items(ListAssetsInput {
            kind: Some(AssetFilterKind::Text),
            ..Default::default()
        })
        .expect("list text items");
    assert_eq!(text_items.len(), 2);
    assert!(text_items.iter().any(|item| matches!(item, AssetLibraryItem::Asset { asset } if asset.id == standalone_text.id)));
    assert!(text_items.iter().any(|item| matches!(item, AssetLibraryItem::Group { group } if group.id == text_group.id)));
}

#[test]
fn search_matches_group_fields_and_member_fields_with_match_hints() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("SearchHintVault")).expect("create vault");

    let hat_path = dir.path().join("hat.pdf");
    fs::write(&hat_path, b"%PDF-1.4 hat").expect("write hat pdf");

    let hat_asset = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![hat_path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import hat")
        .assets
        .remove(0);

    vault
        .update_asset(crate::vault::UpdateAssetInput {
            id: hat_asset.id.clone(),
            title: Some("Topper Cutout".to_string()),
            notes_markdown: Some("Print on black cardstock".to_string()),
        })
        .expect("update hat");

    let scarf_asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Scarf Instructions".to_string(),
            notes_markdown: "Cut red felt strips".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create scarf");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![hat_asset.id.clone(), scarf_asset.id.clone()],
            tag_names: vec!["WinterArt".to_string()],
            ..Default::default()
        })
        .expect("create group");

    vault
        .update_asset_group(UpdateAssetGroupInput {
            id: group.id.clone(),
            title: None,
            notes_markdown: Some("Prepare glue sticks ahead of time".to_string()),
        })
        .expect("update group notes");

    // 1. Group title match -> no search_match_hint
    let by_title = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("snowman".to_string()),
            ..Default::default()
        })
        .expect("search title");
    assert_eq!(by_title.len(), 1);
    assert_eq!(by_title[0].search_match_hint, None);

    // 2. Group notes match -> no search_match_hint
    let by_notes = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("glue sticks".to_string()),
            ..Default::default()
        })
        .expect("search notes");
    assert_eq!(by_notes.len(), 1);
    assert_eq!(by_notes[0].search_match_hint, None);

    // 3. Group tag match -> no search_match_hint
    let by_tag = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("winterart".to_string()),
            ..Default::default()
        })
        .expect("search tag");
    assert_eq!(by_tag.len(), 1);
    assert_eq!(by_tag[0].search_match_hint, None);

    // 4. Member filename match -> search_match_hint is filename ("hat.pdf")
    let by_member_filename = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("hat.pdf".to_string()),
            ..Default::default()
        })
        .expect("search member filename");
    assert_eq!(by_member_filename.len(), 1);
    assert_eq!(
        by_member_filename[0].search_match_hint.as_deref(),
        Some("hat.pdf")
    );

    // 5. Member title match -> search_match_hint is member title
    let by_member_title = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("Topper".to_string()),
            ..Default::default()
        })
        .expect("search member title");
    assert_eq!(by_member_title.len(), 1);
    assert_eq!(
        by_member_title[0].search_match_hint.as_deref(),
        Some("Topper Cutout")
    );

    // 6. Member notes match -> search_match_hint is member title
    let by_member_notes = vault
        .list_asset_groups(ListAssetsInput {
            search_query: Some("red felt".to_string()),
            ..Default::default()
        })
        .expect("search member notes");
    assert_eq!(by_member_notes.len(), 1);
    assert_eq!(
        by_member_notes[0].search_match_hint.as_deref(),
        Some("Scarf Instructions")
    );
}

#[test]
fn scoped_tags_and_multi_tag_and_matching_and_unused_filter_cover_groups_and_members() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("ScopedTagUnusedVault")).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");
    let spring = vault
        .create_theme(CreateThemeInput {
            name: "Spring".to_string(),
            icon: "flower".to_string(),
            color: "emerald".to_string(),
        })
        .expect("create spring");

    // Standalone asset in Winter with #Craft + #Preschool
    let standalone_both = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Snowflake Poem".to_string(),
            notes_markdown: String::new(),
            theme_ids: Some(vec![winter.id.clone()]),
            tag_names: vec!["Craft".to_string(), "Preschool".to_string()],
            lesson_id: None,
            group_id: None,
        })
        .expect("create standalone_both");

    // Asset Group in Winter with #Craft + #Preschool + #GroupOnly
    let group_both = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            theme_ids: vec![winter.id.clone()],
            tag_names: vec![
                "Craft".to_string(),
                "Preschool".to_string(),
                "GroupOnly".to_string(),
            ],
            ..Default::default()
        })
        .expect("create group_both");

    // Asset Group in Winter with only #Craft
    let group_one_tag = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Mitten Craft".to_string()),
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string()],
            ..Default::default()
        })
        .expect("create group_one_tag");

    // Asset Group in Spring with #SpringTag
    let _spring_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Flower Pack".to_string()),
            theme_ids: vec![spring.id.clone()],
            tag_names: vec!["SpringTag".to_string()],
            ..Default::default()
        })
        .expect("create spring group");

    // Scoped tags in Winter include both standalone and group tags, excluding SpringTag
    let winter_tags = vault
        .list_scoped_asset_tags(NavSelection::Theme {
            theme_id: winter.id.clone(),
        })
        .expect("winter scoped tags");
    let winter_tag_names: Vec<&str> = winter_tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(winter_tag_names, vec!["Craft", "GroupOnly", "Preschool"]);

    let craft_id = winter_tags.iter().find(|t| t.name == "Craft").unwrap().id.clone();
    let preschool_id = winter_tags
        .iter()
        .find(|t| t.name == "Preschool")
        .unwrap()
        .id
        .clone();

    // AND matching across #Craft + #Preschool in Winter -> standalone_both + group_both (NOT group_one_tag)
    let and_items = vault
        .list_asset_library_items(ListAssetsInput {
            filter: NavSelection::Theme {
                theme_id: winter.id.clone(),
            },
            tag_ids: vec![craft_id, preschool_id],
            ..Default::default()
        })
        .expect("and tag filter");
    assert_eq!(and_items.len(), 2);
    assert!(and_items.iter().any(|item| matches!(item, AssetLibraryItem::Asset { asset } if asset.id == standalone_both.id)));
    assert!(and_items.iter().any(|item| matches!(item, AssetLibraryItem::Group { group } if group.id == group_both.id)));

    // Unused filter:
    // 1) Link group_both directly to a Lesson via lesson_asset_groups -> excluded from unused
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Winter Lesson".to_string(),
            theme_ids: vec![winter.id.clone()],
        })
        .expect("create lesson");
    vault
        .conn()
        .execute(
            "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
             VALUES (?1, ?2, 0, '2026-01-01T00:00:00Z')",
            params![lesson.summary.id, group_both.id],
        )
        .expect("link group to lesson");

    // 2) Create a member linked to a Lesson via lesson_assets, then group it -> group excluded from unused
    let linked_member = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Linked Member".to_string(),
            notes_markdown: String::new(),
            theme_ids: Some(vec![winter.id.clone()]),
            tag_names: vec![],
            lesson_id: Some(lesson.summary.id.clone()),
            group_id: None,
        })
        .expect("create linked member");
    let group_with_linked_member = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Group With Linked Member".to_string()),
            asset_ids: vec![linked_member.id.clone()],
            ..Default::default()
        })
        .expect("create group with linked member");

    let unused_groups = vault
        .list_asset_groups(ListAssetsInput {
            filter: NavSelection::Theme {
                theme_id: winter.id.clone(),
            },
            unused_only: true,
            ..Default::default()
        })
        .expect("unused winter groups");
    let unused_ids: Vec<&str> = unused_groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(unused_ids, vec![group_one_tag.id.as_str()]);
    assert!(!unused_ids.contains(&group_both.id.as_str()));
    assert!(!unused_ids.contains(&group_with_linked_member.id.as_str()));
}

#[test]
fn bulk_update_asset_metadata_applies_atomically_to_mixed_assets_and_asset_groups() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("MixedBulkMetaVault")).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");
    let art = vault
        .create_theme(CreateThemeInput {
            name: "Art".to_string(),
            icon: "palette".to_string(),
            color: "rose".to_string(),
        })
        .expect("create art");

    let standalone = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Snow Song".to_string(),
            notes_markdown: String::new(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create standalone");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            ..Default::default()
        })
        .expect("create group");

    // 1. Mixed selection: standalone Asset + Asset Group in a single atomic call
    let updated_assets = vault
        .bulk_update_asset_metadata(crate::vault::BulkUpdateAssetMetadataInput {
            asset_ids: vec![standalone.id.clone()],
            asset_group_ids: vec![group.id.clone()],
            tag_names: vec!["Holiday".to_string(), "holiday".to_string()],
            theme_ids: vec![winter.id.clone()],
        })
        .expect("mixed bulk metadata");

    assert_eq!(updated_assets.len(), 1);
    assert_eq!(updated_assets[0].theme_ids, vec![winter.id.clone()]);
    assert_eq!(updated_assets[0].tags.len(), 1);
    assert_eq!(updated_assets[0].tags[0].name, "Holiday");

    let refreshed_group = vault.get_asset_group(&group.id).expect("refetch group");
    assert_eq!(refreshed_group.theme_ids, vec![winter.id.clone()]);
    assert_eq!(refreshed_group.tags.len(), 1);
    assert_eq!(refreshed_group.tags[0].name, "Holiday");

    // 2. Groups-only selection (empty asset_ids)
    let updated_empty_assets = vault
        .bulk_update_asset_metadata(crate::vault::BulkUpdateAssetMetadataInput {
            asset_ids: vec![],
            asset_group_ids: vec![group.id.clone()],
            tag_names: vec!["Craft".to_string()],
            theme_ids: vec![art.id.clone()],
        })
        .expect("groups-only bulk metadata");
    assert!(updated_empty_assets.is_empty());

    let refreshed_group2 = vault.get_asset_group(&group.id).expect("refetch group 2");
    assert_eq!(
        refreshed_group2.theme_ids,
        vec![winter.id.clone(), art.id.clone()]
    );
    let group_tag_names: Vec<&str> = refreshed_group2.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(group_tag_names, vec!["Craft", "Holiday"]);

    // 3. Atomic rollback when an asset_group_id does not exist: neither standalone nor group nor tags change
    let err = vault.bulk_update_asset_metadata(crate::vault::BulkUpdateAssetMetadataInput {
        asset_ids: vec![standalone.id.clone()],
        asset_group_ids: vec![group.id.clone(), "nonexistent-group".to_string()],
        tag_names: vec!["ShouldRollback".to_string()],
        theme_ids: vec![art.id.clone()],
    });
    assert!(matches!(err, Err(VaultError::NotFound(_))));

    let standalone_after = vault.get_asset(&standalone.id).expect("get standalone");
    assert_eq!(standalone_after.theme_ids, vec![winter.id.clone()]);
    assert!(standalone_after
        .tags
        .iter()
        .all(|t| t.name != "ShouldRollback"));
    assert!(vault
        .list_tags()
        .expect("list tags")
        .iter()
        .all(|t| t.name != "ShouldRollback"));
}

#[test]
fn add_assets_to_group_appends_members_clears_member_metadata_and_preserves_lesson_links() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("AddToGroupVault")).expect("create vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");
    let art = vault
        .create_theme(CreateThemeInput {
            name: "Art".to_string(),
            icon: "palette".to_string(),
            color: "rose".to_string(),
        })
        .expect("create art");

    let first = vault
        .create_text_asset(CreateTextAssetInput {
            title: "First Step".to_string(),
            notes_markdown: String::new(),
            theme_ids: Some(vec![winter.id.clone()]),
            tag_names: vec!["Craft".to_string()],
            lesson_id: None,
            group_id: None,
        })
        .expect("first");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![first.id.clone()],
            ..Default::default()
        })
        .expect("create group");

    let older_lesson = vault
        .create_lesson(crate::vault::CreateLessonInput {
            title: "Older Lesson".to_string(),
            theme_ids: vec![winter.id.clone()],
        })
        .expect("create lesson");

    let second = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Second Step".to_string(),
            notes_markdown: String::new(),
            theme_ids: Some(vec![art.id.clone()]),
            tag_names: vec!["OrphanOnlyTag".to_string()],
            lesson_id: Some(older_lesson.summary.id.clone()),
            group_id: None,
        })
        .expect("second");

    let third = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Third Step".to_string(),
            notes_markdown: String::new(),
            theme_ids: Some(vec![art.id.clone()]),
            tag_names: vec!["Craft".to_string()],
            lesson_id: None,
            group_id: None,
        })
        .expect("third");

    let updated = vault
        .add_assets_to_group(&group.id, &[second.id.clone(), third.id.clone()])
        .expect("add assets to group");

    let member_ids: Vec<&str> = updated.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(
        member_ids,
        vec![first.id.as_str(), second.id.as_str(), third.id.as_str()]
    );

    assert!(updated.assets[1].theme_ids.is_empty());
    assert!(updated.assets[1].tags.is_empty());
    assert!(updated.assets[2].theme_ids.is_empty());
    assert!(updated.assets[2].tags.is_empty());

    assert_eq!(updated.theme_ids, vec![winter.id.clone()]);
    let all_tag_names: Vec<String> = vault
        .list_tags()
        .expect("list tags")
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(all_tag_names, vec!["Craft".to_string()]);

    assert!(vault.list_assets(ListAssetsInput::default()).expect("list").is_empty());

    let lesson_detail = vault
        .get_lesson(&older_lesson.summary.id)
        .expect("get older lesson");
    let lesson_asset_ids: Vec<&str> = lesson_detail
        .assets
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(lesson_asset_ids, vec![second.id.as_str()]);
}

#[test]
fn add_assets_to_group_enforces_exclusive_membership_atomically() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("ExclusiveVault")).expect("create vault");

    let a1 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "A1".to_string(),
            ..Default::default()
        })
        .expect("a1");
    let a2 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "A2".to_string(),
            ..Default::default()
        })
        .expect("a2");

    let group_a = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Group A".to_string()),
            asset_ids: vec![a1.id.clone()],
            ..Default::default()
        })
        .expect("group A");
    let group_b = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Group B".to_string()),
            asset_ids: vec![],
            ..Default::default()
        })
        .expect("group B");

    let err = vault
        .add_assets_to_group(&group_b.id, &[a2.id.clone(), a1.id.clone()])
        .expect_err("must reject already grouped asset");
    assert!(matches!(err, VaultError::Validation(_)));

    assert_eq!(vault.get_asset(&a2.id).expect("a2").group_id, None);
    assert!(vault.get_asset_group(&group_b.id).expect("group B").assets.is_empty());
    assert_eq!(
        vault.get_asset(&a1.id).expect("a1").group_id.as_deref(),
        Some(group_a.id.as_str())
    );

    assert!(matches!(
        vault.add_assets_to_group("missing-group", &[a2.id.clone()]),
        Err(VaultError::NotFound(_))
    ));
    assert!(matches!(
        vault.add_assets_to_group(&group_b.id, &["missing-asset".to_string()]),
        Err(VaultError::NotFound(_))
    ));
}

#[test]
fn imports_files_into_asset_group_in_copy_and_move_modes_at_asset_scoped_paths() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("GroupImportVault");
    let source_dir = dir.path().join("Desktop");
    fs::create_dir_all(&source_dir).expect("source dir");

    let copy_pdf = source_dir.join("hat.pdf");
    let move_png = source_dir.join("snowman.png");
    fs::write(&copy_pdf, b"%PDF-1.4 hat").expect("write hat");
    fs::write(&move_png, b"fake-png-snowman").expect("write snowman");

    let fake_trash = Arc::new(FakeTrashAdapter::new());
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(fake_trash.clone());

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create winter");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string()],
        })
        .expect("create group");

    let copy_res = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![copy_pdf.to_string_lossy().into_owned()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["IgnoredMemberTag".to_string()],
            lesson_id: None,
            group_id: Some(group.id.clone()),
            move_originals: false,
        })
        .expect("copy import into group");

    assert_eq!(copy_res.assets.len(), 1);
    assert_eq!(copy_res.trashed_original_count, 0);
    assert_eq!(copy_res.verified_original_paths.len(), 1);
    assert!(copy_pdf.exists(), "copy mode leaves original untouched");
    assert!(fake_trash.trashed_paths().is_empty());

    let hat = &copy_res.assets[0];
    assert_eq!(hat.group_id.as_deref(), Some(group.id.as_str()));
    assert_eq!(
        hat.relative_path.as_deref(),
        Some(format!("assets/{}/hat.pdf", hat.id).as_str())
    );
    assert!(vault.root().join(hat.relative_path.as_deref().unwrap()).is_file());
    assert!(hat.theme_ids.is_empty());
    assert!(hat.tags.is_empty());

    let move_res = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![move_png.to_string_lossy().into_owned()],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: Some(group.id.clone()),
            move_originals: true,
        })
        .expect("move import into group");

    assert_eq!(move_res.assets.len(), 1);
    assert_eq!(move_res.trashed_original_count, 1);
    assert!(move_res.verified_original_paths.is_empty());
    assert!(!move_png.exists(), "move mode trashes external original");
    assert_eq!(fake_trash.trashed_paths().len(), 1);

    let snowman = &move_res.assets[0];
    assert_eq!(snowman.group_id.as_deref(), Some(group.id.as_str()));
    assert_eq!(
        snowman.relative_path.as_deref(),
        Some(format!("assets/{}/snowman.png", snowman.id).as_str())
    );

    let reloaded = vault.get_asset_group(&group.id).expect("get group");
    let member_ids: Vec<&str> = reloaded.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(member_ids, vec![hat.id.as_str(), snowman.id.as_str()]);
    assert!(vault.list_assets(ListAssetsInput::default()).expect("list").is_empty());

    let bad_err = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![copy_pdf.to_string_lossy().into_owned()],
            group_id: Some("missing-group".to_string()),
            ..Default::default()
        })
        .expect_err("missing group must fail");
    assert!(matches!(bad_err, VaultError::NotFound(_)));
}

#[test]
fn creates_text_asset_directly_inside_asset_group() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("GroupTextVault")).expect("create vault");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Craft Instructions".to_string()),
            ..Default::default()
        })
        .expect("create group");

    let note = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Prep Checklist".to_string(),
            notes_markdown: "Cut blue cardstock ahead of time.".to_string(),
            theme_ids: None,
            tag_names: vec!["ShouldNotAttachToMember".to_string()],
            lesson_id: None,
            group_id: Some(group.id.clone()),
        })
        .expect("create text asset in group");

    assert_eq!(note.group_id.as_deref(), Some(group.id.as_str()));
    assert!(note.theme_ids.is_empty());
    assert!(note.tags.is_empty());
    assert!(vault.list_assets(ListAssetsInput::default()).expect("list").is_empty());

    let reloaded = vault.get_asset_group(&group.id).expect("get group");
    assert_eq!(reloaded.assets.len(), 1);
    assert_eq!(reloaded.assets[0].id, note.id);

    let err = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Orphan".to_string(),
            group_id: Some("missing-group".to_string()),
            ..Default::default()
        })
        .expect_err("missing group");
    assert!(matches!(err, VaultError::NotFound(_)));
}

#[test]
fn group_lesson_usage_includes_lessons_individually_linking_member_assets_and_ungroup_only_promotes_direct_links()
{
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("MemberLessonUsageVault")).expect("vault");

    let older_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Older Lesson".to_string(),
            theme_ids: vec![],
        })
        .expect("create older lesson");
    let direct_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Direct Lesson".to_string(),
            theme_ids: vec![],
        })
        .expect("create direct lesson");

    let a1 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Member One".to_string(),
            ..Default::default()
        })
        .expect("create a1");
    let a2 = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Member Two".to_string(),
            ..Default::default()
        })
        .expect("create a2");

    // Link a1 individually to older_lesson BEFORE grouping
    vault
        .link_assets_to_lesson(&older_lesson.summary.id, &[a1.id.clone()])
        .expect("link a1 to older lesson");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Craft Pack".to_string()),
            asset_ids: vec![a1.id.clone(), a2.id.clone()],
            ..Default::default()
        })
        .expect("create group");

    // Group's lesson_ids and list_asset_group_lessons must include older_lesson
    assert_eq!(group.lesson_ids, vec![older_lesson.summary.id.clone()]);
    let used_lessons = vault
        .list_asset_group_lessons(&group.id)
        .expect("list group lessons");
    assert_eq!(used_lessons.len(), 1);
    assert_eq!(used_lessons[0].id, older_lesson.summary.id);

    // Unused filter must exclude the group because a member is linked to older_lesson
    let unused_groups = vault
        .list_asset_groups(ListAssetsInput {
            unused_only: true,
            ..Default::default()
        })
        .expect("list unused groups");
    assert!(unused_groups.is_empty());

    // Also link the group directly to direct_lesson -> distinct union of both Lessons
    vault
        .link_asset_groups_to_lesson(&direct_lesson.summary.id, &[group.id.clone()])
        .expect("link group directly");
    let refreshed = vault.get_asset_group(&group.id).expect("refetch group");
    assert_eq!(refreshed.lesson_ids.len(), 2);
    assert!(refreshed.lesson_ids.contains(&older_lesson.summary.id));
    assert!(refreshed.lesson_ids.contains(&direct_lesson.summary.id));

    let all_used = vault
        .list_asset_group_lessons(&group.id)
        .expect("list all group lessons");
    let all_used_ids: Vec<&str> = all_used.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(all_used_ids.len(), 2);
    assert!(all_used_ids.contains(&older_lesson.summary.id.as_str()));
    assert!(all_used_ids.contains(&direct_lesson.summary.id.as_str()));

    // Ungrouping promotes both members into direct_lesson, but older_lesson keeps only a1
    vault.ungroup_asset_group(&group.id).expect("ungroup");
    let direct_after = vault
        .get_lesson(&direct_lesson.summary.id)
        .expect("get direct after");
    let direct_asset_ids: Vec<&str> =
        direct_after.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(direct_asset_ids, vec![a1.id.as_str(), a2.id.as_str()]);

    let older_after = vault
        .get_lesson(&older_lesson.summary.id)
        .expect("get older after");
    let older_asset_ids: Vec<&str> =
        older_after.assets.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(older_asset_ids, vec![a1.id.as_str()]);
}

#[test]
fn rejects_member_level_theme_and_tag_mutations_on_grouped_assets() {
    let dir = TempDir::new().expect("temp dir");
    let mut vault = Vault::create(&dir.path().join("GroupedMemberGuardVault")).expect("vault");

    let winter = vault
        .create_theme(CreateThemeInput {
            name: "Winter".to_string(),
            icon: "snowflake".to_string(),
            color: "sky".to_string(),
        })
        .expect("create theme");

    let standalone = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Standalone".to_string(),
            ..Default::default()
        })
        .expect("standalone");
    let member_a = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Member A".to_string(),
            ..Default::default()
        })
        .expect("member a");
    let member_b = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Member B".to_string(),
            ..Default::default()
        })
        .expect("member b");

    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Craft Pack".to_string()),
            asset_ids: vec![member_a.id.clone(), member_b.id.clone()],
            theme_ids: vec![winter.id.clone()],
            tag_names: vec!["Craft".to_string()],
        })
        .expect("create group");
    let craft_tag_id = group.tags[0].id.clone();

    // 1. set_asset_themes rejects grouped member
    assert!(matches!(
        vault.set_asset_themes(&member_a.id, &[winter.id.clone()]),
        Err(VaultError::Validation(_))
    ));
    assert!(vault.get_asset(&member_a.id).expect("member a").theme_ids.is_empty());

    // 2. attach_tag_to_asset rejects grouped member
    assert!(matches!(
        vault.attach_tag_to_asset(&member_a.id, "NewTag"),
        Err(VaultError::Validation(_))
    ));
    assert!(vault.get_asset(&member_a.id).expect("member a").tags.is_empty());
    assert_eq!(vault.list_tags().expect("tags").len(), 1);

    // 3. detach_tag_from_asset rejects grouped member
    assert!(matches!(
        vault.detach_tag_from_asset(&member_a.id, &craft_tag_id),
        Err(VaultError::Validation(_))
    ));
    assert_eq!(
        vault.get_asset_group(&group.id).expect("group").tags.len(),
        1
    );

    // 4. bulk_update_asset_metadata rejects when any asset_id is grouped, atomically leaving standalone untouched
    assert!(matches!(
        vault.bulk_update_asset_metadata(crate::vault::BulkUpdateAssetMetadataInput {
            asset_ids: vec![standalone.id.clone(), member_a.id.clone()],
            asset_group_ids: vec![],
            tag_names: vec!["BulkTag".to_string()],
            theme_ids: vec![winter.id.clone()],
        }),
        Err(VaultError::Validation(_))
    ));
    let standalone_after = vault.get_asset(&standalone.id).expect("standalone after");
    assert!(standalone_after.theme_ids.is_empty());
    assert!(standalone_after.tags.is_empty());
    let member_after = vault.get_asset(&member_a.id).expect("member after");
    assert!(member_after.theme_ids.is_empty());
    assert!(member_after.tags.is_empty());
    assert_eq!(vault.list_tags().expect("tags after bulk").len(), 1);
}
