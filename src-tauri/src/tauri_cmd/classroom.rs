use tauri::{AppHandle, Manager};

use crate::session::VaultSession;

pub fn resolve_student_avatar_path_for_session(
    session: &VaultSession,
    student_id: &str,
) -> Result<Option<String>, String> {
    session
        .resolve_student_avatar_path(student_id)
        .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

pub fn resolve_classroom_avatar_path_for_session(
    session: &VaultSession,
    relative_path: &str,
) -> Result<Option<String>, String> {
    session
        .resolve_classroom_avatar_path(relative_path)
        .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

pub fn resolve_classroom_photo_path_for_session(
    session: &VaultSession,
    photo_id: &str,
) -> Result<Option<String>, String> {
    session
        .resolve_classroom_photo_path(photo_id)
        .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

pub fn resolve_photo_activity_cover_path_for_session(
    session: &VaultSession,
    activity_id: &str,
) -> Result<Option<String>, String> {
    session
        .resolve_photo_activity_cover_path(activity_id)
        .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

pub fn resolve_classroom_photo_media_path_for_session(
    session: &VaultSession,
    relative_path: &str,
) -> Result<Option<String>, String> {
    session
        .resolve_classroom_photo_media_path(relative_path)
        .map(|opt| opt.map(|p| p.to_string_lossy().into_owned()))
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn get_student_avatar_path(
    app: AppHandle,
    student_id: String,
) -> Result<Option<String>, String> {
    let app_for_task = app.clone();
    super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_student_avatar_path_for_session(&session, &student_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_classroom_avatar_path(
    app: AppHandle,
    relative_path: String,
) -> Result<Option<String>, String> {
    let app_for_task = app.clone();
    super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_classroom_avatar_path_for_session(&session, &relative_path)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_classroom_photo_path(
    app: AppHandle,
    photo_id: String,
) -> Result<Option<String>, String> {
    let app_for_task = app.clone();
    super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_classroom_photo_path_for_session(&session, &photo_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_photo_activity_cover_path(
    app: AppHandle,
    activity_id: String,
) -> Result<Option<String>, String> {
    let app_for_task = app.clone();
    super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_photo_activity_cover_path_for_session(&session, &activity_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_classroom_photo_media_path(
    app: AppHandle,
    relative_path: String,
) -> Result<Option<String>, String> {
    let app_for_task = app.clone();
    super::run_vault_blocking(move || {
        let session = app_for_task.state::<VaultSession>();
        resolve_classroom_photo_media_path_for_session(&session, &relative_path)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::session::{
        VaultMutation, VaultMutationReply, VaultReply, VaultRequest, VaultSessionCmd,
        VaultSessionReply,
    };
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{CreateClassInput, CreateStudentInput};

    #[test]
    fn avatar_path_resolvers_serve_avatars_only_and_reject_enrolments_or_traversal() {
        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let vault_path = dir.path().join("AvatarVault");
        let vault_root = match session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault")
        {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data.path,
            other => panic!("unexpected: {other:?}"),
        };

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let student = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateStudent {
                input: CreateStudentInput {
                    class_id: class.id,
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    ..Default::default()
                },
            }))
            .expect("create student")
        {
            VaultReply::Mutate(VaultMutationReply::CreateStudent { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        assert_eq!(
            resolve_student_avatar_path_for_session(&session, &student.id).expect("none yet"),
            None
        );

        let src_avatar = dir.path().join("maya.png");
        fs::write(&src_avatar, b"\x89PNG\r\n\x1a\navatar").expect("write png");

        let updated = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetStudentAvatarFromFile {
                    student_id: student.id.clone(),
                    source_path: src_avatar.to_string_lossy().into_owned(),
                },
            ))
            .expect("upload avatar")
        {
            VaultReply::Mutate(VaultMutationReply::SetStudentAvatarFromFile { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let resolved = resolve_student_avatar_path_for_session(&session, &student.id)
            .expect("resolve uploaded avatar")
            .expect("some avatar path");
        assert!(Path::new(&resolved).is_file());

        let rel = updated.avatar_relative_path.as_deref().expect("rel");
        let resolved_by_rel = resolve_classroom_avatar_path_for_session(&session, rel)
            .expect("resolve by rel")
            .expect("some path");
        assert_eq!(resolved, resolved_by_rel);

        // Enrolments, photos, and traversal must all be rejected
        let enrol_dir = Path::new(&vault_root)
            .join("classroom_photos")
            .join("enrolments")
            .join("fr-1");
        fs::create_dir_all(&enrol_dir).expect("mkdir enrolments");
        fs::write(enrol_dir.join("face.jpg"), b"biometric").expect("write face");

        assert!(resolve_classroom_avatar_path_for_session(
            &session,
            "classroom_photos/enrolments/fr-1/face.jpg"
        )
        .is_err());
        assert!(resolve_classroom_avatar_path_for_session(
            &session,
            "classroom_photos/avatars/../enrolments/fr-1/face.jpg"
        )
        .is_err());
        assert!(resolve_classroom_avatar_path_for_session(
            &session,
            "classroom_photos/photos/ph-1/pic.jpg"
        )
        .is_err());
    }

    #[test]
    fn photo_and_cover_path_resolvers_enforce_vault_subspaces_and_block_enrolments() {
        use crate::vault::{CreatePhotoActivityInput, CreateSemesterInput};

        let dir = TempDir::new().expect("temp dir");
        let session = VaultSession::new(
            dir.path().join("config"),
            dir.path().join("exports"),
            Arc::new(FakeTrashAdapter::new()),
        );
        let vault_path = dir.path().join("PhotoMediaVault");
        let vault_root = match session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault")
        {
            VaultReply::Session(VaultSessionReply::CreateVault { data }) => data.path,
            other => panic!("unexpected: {other:?}"),
        };

        let class = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateClass {
                input: CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                },
            }))
            .expect("class")
        {
            VaultReply::Mutate(VaultMutationReply::CreateClass { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let sem = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreateSemester {
                input: CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    ..Default::default()
                },
            }))
            .expect("sem")
        {
            VaultReply::Mutate(VaultMutationReply::CreateSemester { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let act = match session
            .execute(VaultRequest::Mutate(VaultMutation::CreatePhotoActivity {
                input: CreatePhotoActivityInput {
                    class_id: class.id,
                    semester_id: sem.id,
                    name: "Art Studio".to_string(),
                    activity_date: "2026-10-12".to_string(),
                    ..Default::default()
                },
            }))
            .expect("act")
        {
            VaultReply::Mutate(VaultMutationReply::CreatePhotoActivity { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let src_photo = dir.path().join("painting.jpg");
        fs::write(&src_photo, b"jpg-bytes").expect("write jpg");
        let imported = match session
            .execute(VaultRequest::Mutate(VaultMutation::ImportClassroomPhotos {
                source_paths: vec![src_photo.to_string_lossy().into_owned()],
                activity_id: Some(act.id.clone()),
            }))
            .expect("import")
        {
            VaultReply::Mutate(VaultMutationReply::ImportClassroomPhotos { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };
        let photo = &imported.imported[0];

        let covered = match session
            .execute(VaultRequest::Mutate(
                VaultMutation::SetPhotoActivityCoverFromPhoto {
                    activity_id: act.id.clone(),
                    photo_id: photo.id.clone(),
                },
            ))
            .expect("set cover")
        {
            VaultReply::Mutate(VaultMutationReply::SetPhotoActivityCoverFromPhoto { data }) => data,
            other => panic!("unexpected: {other:?}"),
        };

        let resolved_photo = resolve_classroom_photo_path_for_session(&session, &photo.id)
            .expect("resolve photo")
            .expect("some photo");
        assert!(Path::new(&resolved_photo).is_file());
        assert_eq!(
            resolve_classroom_photo_media_path_for_session(&session, &photo.relative_path)
                .expect("resolve photo media"),
            Some(resolved_photo)
        );

        let resolved_cover = resolve_photo_activity_cover_path_for_session(&session, &act.id)
            .expect("resolve cover")
            .expect("some cover");
        assert!(Path::new(&resolved_cover).is_file());
        assert_eq!(
            resolve_classroom_photo_media_path_for_session(
                &session,
                covered.cover_relative_path.as_deref().unwrap()
            )
            .expect("resolve cover media"),
            Some(resolved_cover)
        );

        // Enrolments and traversal must be rejected
        let enrol_dir = Path::new(&vault_root).join("classroom_photos/enrolments/fr-99");
        fs::create_dir_all(&enrol_dir).expect("mkdir enrol");
        fs::write(enrol_dir.join("face.jpg"), b"biometric").expect("write face");
        assert!(resolve_classroom_photo_media_path_for_session(
            &session,
            "classroom_photos/enrolments/fr-99/face.jpg"
        )
        .is_err());
        assert!(resolve_classroom_photo_media_path_for_session(
            &session,
            "classroom_photos/photos/../enrolments/fr-99/face.jpg"
        )
        .is_err());
    }
}
