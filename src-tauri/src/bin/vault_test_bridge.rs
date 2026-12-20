use std::fs::{self, File};
use std::io::{self, BufRead, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Duration;
use lesson_vault_lib::face_inference::{
    EnrolmentInferenceResult, FaceInferenceError, FakeFaceInferencePort, InferredFace,
    PhotoInferenceResult, UnreadableImageCode, COREML_FACE_MODEL_ID,
};
use lesson_vault_lib::session::{VaultReply, VaultRequest, VaultSession};
use lesson_vault_lib::sync_server::discovery::NoopDiscoveryAdapter;
use lesson_vault_lib::sync_server::network::DetectedHosts;
use lesson_vault_lib::sync_server::SyncServerManager;
use lesson_vault_lib::tauri_cmd::{
    get_local_sync_status_for_session, list_paired_devices_for_session,
    regenerate_sync_pairing_code_for_session, resolve_face_enrolment_preview_for_session,
    revoke_paired_device_for_session, set_local_sync_enabled_for_session, sync_server_for_reply,
};
use lesson_vault_lib::vault::config::VaultConfigStore;
use lesson_vault_lib::vault::trash::{FakeTrashAdapter, TrashAdapter};
use lesson_vault_lib::vault::{
    CreateLessonInput, LocalSyncStatus, PairedDeviceInfo, QrPairingPayload, Vault,
    VAULT_DB_FILENAME,
};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeRequest {
    id: u64,
    #[serde(flatten)]
    body: BridgeRequestBody,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "camelCase")]
enum BridgeRequestBody {
    Vault(VaultRequest),
    Sync(SyncBridgeCommand),
    Harness(HarnessCommand),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum SyncBridgeCommand {
    GetLocalSyncStatus,
    SetLocalSyncEnabled {
        enabled: bool,
    },
    RegenerateSyncPairingCode {
        #[serde(default)]
        preferred_host: Option<String>,
    },
    ListPairedDevices,
    RevokePairedDevice {
        device_id: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum SyncBridgeReply {
    GetLocalSyncStatus { data: LocalSyncStatus },
    SetLocalSyncEnabled { data: LocalSyncStatus },
    RegenerateSyncPairingCode { data: QrPairingPayload },
    ListPairedDevices { data: Vec<PairedDeviceInfo> },
    RevokePairedDevice { data: bool },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum HarnessCommand {
    #[serde(rename_all = "camelCase")]
    ResetSession {
        #[serde(default)]
        export_date: Option<String>,
    },
    TrashedPaths,
    TrashedBatches,
    #[serde(rename_all = "camelCase")]
    CreateSparseFile {
        path: String,
        #[serde(default)]
        size_bytes: u64,
        #[serde(default)]
        content: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    UnlinkVaultFile {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    SetLastVaultPath {
        path: String,
    },
    #[serde(rename_all = "camelCase")]
    WriteCorruptVault {
        path: String,
        #[serde(default)]
        mode: CorruptVaultMode,
    },
    #[serde(rename_all = "camelCase")]
    SetSyncHostsOverride {
        primary_host: String,
        #[serde(default)]
        fallback_hosts: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    PairTestDevice {
        device_id: String,
        device_name: String,
        #[serde(default)]
        mark_synced: bool,
    },
    #[serde(rename_all = "camelCase")]
    ApplyExternalVaultWrite {
        lesson_title: String,
    },
    #[serde(rename_all = "camelCase")]
    SetFakeEnrolmentFaces {
        source_path: String,
        #[serde(default)]
        image_width: u32,
        #[serde(default)]
        image_height: u32,
        faces: Vec<InferredFace>,
    },
    #[serde(rename_all = "camelCase")]
    SetFakePhotoFaces {
        photo_id: String,
        #[serde(default)]
        image_width: u32,
        #[serde(default)]
        image_height: u32,
        faces: Vec<InferredFace>,
    },
    #[serde(rename_all = "camelCase")]
    SetFakePhotoUnreadable {
        photo_id: String,
        code: UnreadableImageCode,
        message: String,
    },
    #[serde(rename_all = "camelCase")]
    RevokeStudentFaceConsentExternally {
        student_id: String,
    },
    #[serde(rename_all = "camelCase")]
    GetFaceEnrolmentPreviewDataUrl {
        reference_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetLegacyHomeOverride {
        #[serde(default)]
        home_dir: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum CorruptVaultMode {
    #[default]
    CorruptDb,
    MissingDb,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionPaths {
    root_dir: String,
    config_dir: String,
    vaults_dir: String,
    fixtures_dir: String,
    exports_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SparseFileInfo {
    path: String,
    size_bytes: u64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum HarnessReply {
    ResetSession { data: SessionPaths },
    TrashedPaths { data: Vec<String> },
    TrashedBatches { data: Vec<Vec<String>> },
    CreateSparseFile { data: SparseFileInfo },
    UnlinkVaultFile { data: () },
    SetLastVaultPath { data: String },
    WriteCorruptVault { data: String },
    SetSyncHostsOverride { data: () },
    PairTestDevice { data: PairedDeviceInfo },
    ApplyExternalVaultWrite { data: ExternalWriteInfo },
    SetFakeEnrolmentFaces { data: () },
    SetFakePhotoFaces { data: () },
    SetFakePhotoUnreadable { data: () },
    RevokeStudentFaceConsentExternally { data: () },
    GetFaceEnrolmentPreviewDataUrl { data: Option<String> },
    SetLegacyHomeOverride { data: () },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExternalWriteInfo {
    lesson_id: String,
    data_version_before: Option<i64>,
    data_version_after: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BridgeResponse {
    id: u64,
    #[serde(flatten)]
    result: BridgeResult,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum BridgeResult {
    Ok { data: BridgeReplyData },
    Error { error: String },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum BridgeReplyData {
    Vault(VaultReply),
    Sync(SyncBridgeReply),
    Harness(HarnessReply),
}

struct BridgeState {
    _temp_dir: TempDir,
    root_dir: PathBuf,
    config_dir: PathBuf,
    vaults_dir: PathBuf,
    fixtures_dir: PathBuf,
    exports_dir: PathBuf,
    trash: Arc<FakeTrashAdapter>,
    face_inference: Arc<FakeFaceInferencePort>,
    session: VaultSession,
    sync_server: SyncServerManager,
}

impl BridgeState {
    fn new(export_date: Option<String>) -> Result<Self, String> {
        let temp_dir = TempDir::new().map_err(|e| format!("Failed to create TempDir: {e}"))?;
        let root_dir = fs::canonicalize(temp_dir.path())
            .map_err(|e| format!("Failed to canonicalize TempDir: {e}"))?;

        let config_dir = root_dir.join("config");
        let vaults_dir = root_dir.join("vaults");
        let fixtures_dir = root_dir.join("fixtures");
        let exports_dir = root_dir.join("exports");

        for dir in [&config_dir, &vaults_dir, &fixtures_dir, &exports_dir] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create session dir {}: {e}", dir.display()))?;
        }

        let trash = Arc::new(FakeTrashAdapter::new());
        let face_inference = Arc::new(FakeFaceInferencePort::new());
        let session = VaultSession::new(
            config_dir.clone(),
            exports_dir.clone(),
            Arc::clone(&trash) as Arc<dyn TrashAdapter>,
        )
        .with_face_inference(Arc::clone(&face_inference) as Arc<dyn lesson_vault_lib::face_inference::FaceInferencePort>)
        .with_export_date_override(export_date);
        let sync_server = SyncServerManager::with_options(
            config_dir.clone(),
            Arc::clone(&trash) as Arc<dyn TrashAdapter>,
            Arc::new(NoopDiscoveryAdapter),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            Duration::seconds(300),
        )
        .with_face_cache_path(session.face_cache_path().to_path_buf());

        Ok(Self {
            _temp_dir: temp_dir,
            root_dir,
            config_dir,
            vaults_dir,
            fixtures_dir,
            exports_dir,
            trash,
            face_inference,
            session,
            sync_server,
        })
    }

    fn paths(&self) -> SessionPaths {
        SessionPaths {
            root_dir: path_to_string(&self.root_dir),
            config_dir: path_to_string(&self.config_dir),
            vaults_dir: path_to_string(&self.vaults_dir),
            fixtures_dir: path_to_string(&self.fixtures_dir),
            exports_dir: path_to_string(&self.exports_dir),
        }
    }

    fn create_sparse_file(
        &self,
        path: &str,
        size_bytes: u64,
        content: Option<&str>,
    ) -> Result<SparseFileInfo, String> {
        let target = resolve_under(&self.fixtures_dir, path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent dir {}: {e}", parent.display()))?;
        }

        let mut file = File::create(&target)
            .map_err(|e| format!("Failed to create file {}: {e}", target.display()))?;

        if let Some(text) = content {
            file.write_all(text.as_bytes())
                .map_err(|e| format!("Failed to write content to {}: {e}", target.display()))?;
            if size_bytes > text.len() as u64 {
                file.set_len(size_bytes)
                    .map_err(|e| format!("Failed to set_len on {}: {e}", target.display()))?;
            }
        } else {
            file.set_len(size_bytes)
                .map_err(|e| format!("Failed to set_len on {}: {e}", target.display()))?;
        }

        let actual_len = file
            .metadata()
            .map_err(|e| format!("Failed to stat {}: {e}", target.display()))?
            .len();
        drop(file);

        let canonical = fs::canonicalize(&target)
            .map_err(|e| format!("Failed to canonicalize {}: {e}", target.display()))?;

        Ok(SparseFileInfo {
            path: path_to_string(&canonical),
            size_bytes: actual_len,
        })
    }

    fn unlink_vault_file(&self, path: &str) -> Result<(), String> {
        let target = PathBuf::from(path);
        let canonical = fs::canonicalize(&target)
            .map_err(|e| format!("Failed to locate file to unlink ({path}): {e}"))?;

        if !canonical.starts_with(&self.root_dir) {
            return Err(format!(
                "Refusing to unlink path outside test session TempDir: {}",
                canonical.display()
            ));
        }

        fs::remove_file(&canonical)
            .map_err(|e| format!("Failed to unlink {}: {e}", canonical.display()))
    }

    fn set_last_vault_path(&self, path: &str) -> Result<String, String> {
        let raw_target = resolve_under(&self.vaults_dir, path);
        let target = if raw_target.exists() {
            fs::canonicalize(&raw_target).unwrap_or(raw_target)
        } else {
            raw_target
        };

        VaultConfigStore::new(self.config_dir.clone())
            .save_last_vault_path(&target)
            .map_err(|e| e.to_string())?;

        Ok(path_to_string(&target))
    }

    fn write_corrupt_vault(&self, path: &str, mode: CorruptVaultMode) -> Result<String, String> {
        let target = resolve_under(&self.vaults_dir, path);
        fs::create_dir_all(&target)
            .map_err(|e| format!("Failed to create corrupt vault dir {}: {e}", target.display()))?;

        let db_path = target.join(VAULT_DB_FILENAME);
        match mode {
            CorruptVaultMode::CorruptDb => {
                fs::write(&db_path, b"not a valid sqlite database")
                    .map_err(|e| format!("Failed to write corrupt vault.db: {e}"))?;
            }
            CorruptVaultMode::MissingDb => {
                if db_path.exists() {
                    fs::remove_file(&db_path)
                        .map_err(|e| format!("Failed to remove existing vault.db: {e}"))?;
                }
            }
        }

        let canonical = fs::canonicalize(&target)
            .map_err(|e| format!("Failed to canonicalize {}: {e}", target.display()))?;
        Ok(path_to_string(&canonical))
    }

    fn trashed_paths(&self) -> Vec<String> {
        self.trash
            .trashed_paths()
            .into_iter()
            .map(|p| path_to_string(&p))
            .collect()
    }

    fn trashed_batches(&self) -> Vec<Vec<String>> {
        self.trash
            .trashed_batches()
            .into_iter()
            .map(|batch| batch.into_iter().map(|p| path_to_string(&p)).collect())
            .collect()
    }
}

fn resolve_under(base: &Path, raw: &str) -> PathBuf {
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base.join(candidate)
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn extract_id_hint(line: &str) -> u64 {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|v| v.get("id").and_then(|id| id.as_u64()))
        .unwrap_or(0)
}

fn handle_line(state: &mut BridgeState, line: &str) -> BridgeResponse {
    let req: BridgeRequest = match serde_json::from_str(line) {
        Ok(req) => req,
        Err(err) => {
            return BridgeResponse {
                id: extract_id_hint(line),
                result: BridgeResult::Error {
                    error: format!("Invalid bridge request: {err}"),
                },
            };
        }
    };

    let id = req.id;
    let result = match req.body {
        BridgeRequestBody::Vault(vault_req) => match state.session.execute(vault_req) {
            Ok(reply) => {
                sync_server_for_reply(&state.sync_server, &reply);
                BridgeResult::Ok {
                    data: BridgeReplyData::Vault(reply),
                }
            }
            Err(err) => BridgeResult::Error {
                error: err.to_string(),
            },
        },
        BridgeRequestBody::Sync(cmd) => match execute_sync(state, cmd) {
            Ok(reply) => BridgeResult::Ok {
                data: BridgeReplyData::Sync(reply),
            },
            Err(error) => BridgeResult::Error { error },
        },
        BridgeRequestBody::Harness(cmd) => match execute_harness(state, cmd) {
            Ok(reply) => BridgeResult::Ok {
                data: BridgeReplyData::Harness(reply),
            },
            Err(error) => BridgeResult::Error { error },
        },
    };

    BridgeResponse { id, result }
}

fn execute_sync(state: &BridgeState, cmd: SyncBridgeCommand) -> Result<SyncBridgeReply, String> {
    match cmd {
        SyncBridgeCommand::GetLocalSyncStatus => Ok(SyncBridgeReply::GetLocalSyncStatus {
            data: get_local_sync_status_for_session(&state.session, &state.sync_server)?,
        }),
        SyncBridgeCommand::SetLocalSyncEnabled { enabled } => {
            Ok(SyncBridgeReply::SetLocalSyncEnabled {
                data: set_local_sync_enabled_for_session(
                    &state.session,
                    &state.sync_server,
                    enabled,
                )?,
            })
        }
        SyncBridgeCommand::RegenerateSyncPairingCode { preferred_host } => {
            Ok(SyncBridgeReply::RegenerateSyncPairingCode {
                data: regenerate_sync_pairing_code_for_session(
                    &state.sync_server,
                    preferred_host.as_deref(),
                )?,
            })
        }
        SyncBridgeCommand::ListPairedDevices => Ok(SyncBridgeReply::ListPairedDevices {
            data: list_paired_devices_for_session(&state.session, &state.sync_server)?,
        }),
        SyncBridgeCommand::RevokePairedDevice { device_id } => {
            Ok(SyncBridgeReply::RevokePairedDevice {
                data: revoke_paired_device_for_session(
                    &state.session,
                    &state.sync_server,
                    &device_id,
                )?,
            })
        }
    }
}

fn execute_harness(state: &mut BridgeState, cmd: HarnessCommand) -> Result<HarnessReply, String> {
    match cmd {
        HarnessCommand::ResetSession { export_date } => {
            *state = BridgeState::new(export_date)?;
            Ok(HarnessReply::ResetSession {
                data: state.paths(),
            })
        }
        HarnessCommand::TrashedPaths => Ok(HarnessReply::TrashedPaths {
            data: state.trashed_paths(),
        }),
        HarnessCommand::TrashedBatches => Ok(HarnessReply::TrashedBatches {
            data: state.trashed_batches(),
        }),
        HarnessCommand::CreateSparseFile {
            path,
            size_bytes,
            content,
        } => {
            let info = state.create_sparse_file(&path, size_bytes, content.as_deref())?;
            Ok(HarnessReply::CreateSparseFile { data: info })
        }
        HarnessCommand::UnlinkVaultFile { path } => {
            state.unlink_vault_file(&path)?;
            Ok(HarnessReply::UnlinkVaultFile { data: () })
        }
        HarnessCommand::SetLastVaultPath { path } => {
            let saved = state.set_last_vault_path(&path)?;
            Ok(HarnessReply::SetLastVaultPath { data: saved })
        }
        HarnessCommand::WriteCorruptVault { path, mode } => {
            let created = state.write_corrupt_vault(&path, mode)?;
            Ok(HarnessReply::WriteCorruptVault { data: created })
        }
        HarnessCommand::SetSyncHostsOverride {
            primary_host,
            fallback_hosts,
        } => {
            state.sync_server.set_hosts_override(Some(DetectedHosts {
                primary_host,
                fallback_hosts,
            }));
            Ok(HarnessReply::SetSyncHostsOverride { data: () })
        }
        HarnessCommand::PairTestDevice {
            device_id,
            device_name,
            mark_synced,
        } => {
            let root = state
                .session
                .active_vault_root()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No active Vault is currently open".to_string())?;
            let info = state.sync_server.pair_device_for_test(
                &root,
                &device_id,
                &device_name,
                mark_synced,
            )?;
            Ok(HarnessReply::PairTestDevice { data: info })
        }
        HarnessCommand::ApplyExternalVaultWrite { lesson_title } => {
            let root = state
                .session
                .active_vault_root()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No active Vault is currently open".to_string())?;
            let data_version_before = state.session.data_version().map_err(|e| e.to_string())?;
            let mut external =
                Vault::open(&root).map_err(|e| format!("Failed to open external Vault: {e}"))?;
            let created = external
                .create_lesson(CreateLessonInput {
                    title: lesson_title,
                    theme_ids: Vec::new(),
                })
                .map_err(|e| format!("Failed to create external lesson: {e}"))?;
            let data_version_after = state.session.data_version().map_err(|e| e.to_string())?;
            Ok(HarnessReply::ApplyExternalVaultWrite {
                data: ExternalWriteInfo {
                    lesson_id: created.summary.id,
                    data_version_before,
                    data_version_after,
                },
            })
        }
        HarnessCommand::SetFakeEnrolmentFaces {
            source_path,
            image_width,
            image_height,
            faces,
        } => {
            let p = PathBuf::from(&source_path);
            let canonical = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            let result = Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: if image_width == 0 { 800 } else { image_width },
                image_height: if image_height == 0 { 800 } else { image_height },
                faces,
            });
            state.face_inference.set_enrolment_result(p, result.clone());
            state.face_inference.set_enrolment_result(canonical, result);
            Ok(HarnessReply::SetFakeEnrolmentFaces { data: () })
        }
        HarnessCommand::SetFakePhotoFaces {
            photo_id,
            image_width,
            image_height,
            faces,
        } => {
            let photo_path = state
                .session
                .resolve_classroom_photo_path(&photo_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Classroom photo file not found for id '{photo_id}'"))?;
            state.face_inference.set_photo_result(
                photo_path,
                Ok(PhotoInferenceResult {
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    image_width: if image_width == 0 { 1000 } else { image_width },
                    image_height: if image_height == 0 { 800 } else { image_height },
                    faces,
                }),
            );
            Ok(HarnessReply::SetFakePhotoFaces { data: () })
        }
        HarnessCommand::SetFakePhotoUnreadable {
            photo_id,
            code,
            message,
        } => {
            let photo_path = state
                .session
                .resolve_classroom_photo_path(&photo_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Classroom photo file not found for id '{photo_id}'"))?;
            state.face_inference.set_photo_result(
                photo_path,
                Err(FaceInferenceError::UnreadableImage { code, message }),
            );
            Ok(HarnessReply::SetFakePhotoUnreadable { data: () })
        }
        HarnessCommand::RevokeStudentFaceConsentExternally { student_id } => {
            let root = state
                .session
                .active_vault_root()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "No active Vault is currently open".to_string())?;
            let mut external =
                Vault::open(&root).map_err(|e| format!("Failed to open external Vault: {e}"))?;
            external
                .set_student_face_consent(&student_id, false)
                .map_err(|e| format!("Failed to revoke student consent externally: {e}"))?;
            Ok(HarnessReply::RevokeStudentFaceConsentExternally { data: () })
        }
        HarnessCommand::GetFaceEnrolmentPreviewDataUrl { reference_id } => {
            let data = resolve_face_enrolment_preview_for_session(&state.session, &reference_id)?;
            Ok(HarnessReply::GetFaceEnrolmentPreviewDataUrl { data })
        }
        HarnessCommand::SetLegacyHomeOverride { home_dir } => {
            state
                .session
                .set_legacy_home_override(home_dir.map(PathBuf::from));
            Ok(HarnessReply::SetLegacyHomeOverride { data: () })
        }
    }
}

fn run_bridge<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut state = BridgeState::new(None).map_err(io::Error::other)?;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line)?;
        if bytes_read == 0 {
            break;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = handle_line(&mut state, trimmed);
        serde_json::to_writer(&mut writer, &response).map_err(io::Error::other)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }

    Ok(())
}

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(err) = run_bridge(stdin.lock(), stdout.lock()) {
        eprintln!("vault_test_bridge fatal I/O error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;

    use serde_json::{json, Value};

    use super::{handle_line, run_bridge, BridgeState};

    fn send_lines(requests: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for req in requests {
            input.push_str(&serde_json::to_string(req).expect("serialize request"));
            input.push('\n');
        }

        let mut output = Vec::new();
        run_bridge(Cursor::new(input.as_bytes()), &mut output).expect("run_bridge");
        let text = String::from_utf8(output).expect("utf8 stdout");
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
            .collect()
    }

    fn call_json(state: &mut BridgeState, req: Value) -> Value {
        let line = serde_json::to_string(&req).expect("serialize");
        let resp = handle_line(state, &line);
        serde_json::to_value(resp).expect("serialize response")
    }

    #[test]
    fn dispatches_vault_requests_and_correlates_ids_over_ndjson() {
        let responses = send_lines(&[
            json!({
                "id": 10,
                "kind": "harness",
                "payload": { "op": "resetSession", "exportDate": "2026-11-30" }
            }),
            json!({
                "id": 11,
                "kind": "vault",
                "payload": { "channel": "session", "payload": { "op": "startup" } }
            }),
            json!({
                "id": 12,
                "kind": "vault",
                "payload": { "channel": "query", "payload": { "op": "getVaultSnapshot" } }
            }),
        ]);

        assert_eq!(responses.len(), 3);
        assert_eq!(responses[0]["id"], 10);
        assert_eq!(responses[0]["status"], "ok");
        assert_eq!(responses[0]["data"]["op"], "resetSession");

        let root_dir = responses[0]["data"]["data"]["rootDir"]
            .as_str()
            .expect("rootDir string");
        assert!(!root_dir.is_empty());

        // Startup with fresh session -> none
        assert_eq!(responses[1]["id"], 11);
        assert_eq!(responses[1]["status"], "ok");
        assert_eq!(responses[1]["data"]["channel"], "session");
        assert_eq!(responses[1]["data"]["payload"]["op"], "startup");
        assert_eq!(responses[1]["data"]["payload"]["data"]["status"], "none");

        // Query without active Vault -> correlated error response
        assert_eq!(responses[2]["id"], 12);
        assert_eq!(responses[2]["status"], "error");
        assert!(responses[2]["error"]
            .as_str()
            .expect("error string")
            .contains("No active Vault"));
    }

    #[test]
    fn supports_sparse_files_corrupt_vault_and_tempdir_cleanup() {
        let responses = send_lines(&[
            json!({
                "id": 1,
                "kind": "harness",
                "payload": { "op": "resetSession", "exportDate": "2026-11-30" }
            }),
            json!({
                "id": 2,
                "kind": "harness",
                "payload": {
                    "op": "createSparseFile",
                    "path": "huge.zip",
                    "sizeBytes": 10_485_760
                }
            }),
            json!({
                "id": 3,
                "kind": "harness",
                "payload": {
                    "op": "writeCorruptVault",
                    "path": "BadVault",
                    "mode": "corruptDb"
                }
            }),
            json!({
                "id": 4,
                "kind": "harness",
                "payload": {
                    "op": "setLastVaultPath",
                    "path": "BadVault"
                }
            }),
            json!({
                "id": 5,
                "kind": "vault",
                "payload": { "channel": "session", "payload": { "op": "startup" } }
            }),
            json!({
                "id": 6,
                "kind": "harness",
                "payload": { "op": "trashedPaths" }
            }),
        ]);

        assert_eq!(responses[1]["status"], "ok");
        assert_eq!(responses[1]["data"]["data"]["sizeBytes"], 10_485_760);

        let corrupt_path = responses[2]["data"]["data"].as_str().unwrap();
        let saved_path = responses[3]["data"]["data"].as_str().unwrap();
        assert_eq!(saved_path, corrupt_path);

        assert_eq!(responses[4]["status"], "ok");
        assert_eq!(responses[4]["data"]["payload"]["data"]["status"], "error");
        assert_eq!(responses[4]["data"]["payload"]["data"]["path"], corrupt_path);

        assert_eq!(responses[5]["status"], "ok");
        assert_eq!(responses[5]["data"]["data"], json!([]));

        // After bridge drops at EOF, the temporary directory is cleaned up.
        assert!(!fs::exists(corrupt_path).unwrap_or(false));
    }

    #[test]
    fn enforces_tempdir_boundary_on_unlink_and_tracks_real_trash_and_missing_files() {
        let mut state = BridgeState::new(Some("2026-11-30".to_string())).expect("state");
        let vaults_dir = state.paths().vaults_dir;
        let vault_path = Path::new(&vaults_dir)
            .join("MainVault")
            .to_string_lossy()
            .into_owned();

        let created = call_json(
            &mut state,
            json!({
                "id": 1,
                "kind": "vault",
                "payload": { "channel": "session", "payload": { "op": "createVault", "path": vault_path } }
            }),
        );
        assert_eq!(created["status"], "ok");
        let canonical_vault = created["data"]["payload"]["data"]["path"]
            .as_str()
            .unwrap()
            .to_string();

        let sparse = call_json(
            &mut state,
            json!({
                "id": 2,
                "kind": "harness",
                "payload": { "op": "createSparseFile", "path": "cards.pdf", "sizeBytes": 4096 }
            }),
        );
        let src_path = sparse["data"]["data"]["path"].as_str().unwrap().to_string();

        let imported = call_json(
            &mut state,
            json!({
                "id": 3,
                "kind": "vault",
                "payload": {
                    "channel": "mutate",
                    "payload": {
                        "op": "importFileAssets",
                        "input": { "sourcePaths": [src_path], "moveOriginals": true }
                    }
                }
            }),
        );
        assert_eq!(imported["status"], "ok");
        let asset_rel = imported["data"]["payload"]["data"]["assets"][0]["relativePath"]
            .as_str()
            .unwrap()
            .to_string();

        // FakeTrashAdapter recorded the canonical moved original path
        let trashed = call_json(
            &mut state,
            json!({ "id": 4, "kind": "harness", "payload": { "op": "trashedPaths" } }),
        );
        assert_eq!(trashed["data"]["data"], json!([src_path]));

        // Unlinking the Vault copy marks asset isMissing = true
        let vault_file = Path::new(&canonical_vault)
            .join(&asset_rel)
            .to_string_lossy()
            .into_owned();
        let unlinked = call_json(
            &mut state,
            json!({ "id": 5, "kind": "harness", "payload": { "op": "unlinkVaultFile", "path": vault_file } }),
        );
        assert_eq!(unlinked["status"], "ok");

        let listed = call_json(
            &mut state,
            json!({
                "id": 6,
                "kind": "vault",
                "payload": { "channel": "query", "payload": { "op": "getVaultSnapshot" } }
            }),
        );
        assert_eq!(
            listed["data"]["payload"]["data"]["assets"][0]["isMissing"],
            true
        );

        // Unlinking a path outside TempDir is refused
        let outside = tempfile::NamedTempFile::new().expect("outside temp file");
        let refused = call_json(
            &mut state,
            json!({
                "id": 7,
                "kind": "harness",
                "payload": { "op": "unlinkVaultFile", "path": outside.path().to_string_lossy() }
            }),
        );
        assert_eq!(refused["status"], "error");
        assert!(outside.path().exists());
    }

    #[test]
    fn returns_correlated_error_on_malformed_request_without_crashing() {
        let input = "not-json\n{\"id\":42,\"kind\":\"harness\",\"payload\":{\"op\":\"unknownOp\"}}\n{\"id\":43,\"kind\":\"harness\",\"payload\":{\"op\":\"trashedPaths\"}}\n";
        let mut output = Vec::new();
        run_bridge(Cursor::new(input.as_bytes()), &mut output).expect("bridge stays alive");
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["id"], 0);
        assert_eq!(lines[0]["status"], "error");

        assert_eq!(lines[1]["id"], 42);
        assert_eq!(lines[1]["status"], "error");

        assert_eq!(lines[2]["id"], 43);
        assert_eq!(lines[2]["status"], "ok");
    }
}
