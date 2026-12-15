//! Face inference port (`ADR-0019`): abstracts on-device CoreML face detection
//! and embedding extraction behind a thin synchronous Rust trait so `cubby-core`
//! tests run with [`FakeFaceInferencePort`] while macOS desktop invokes the
//! bundled persistent [`StdioFaceInferenceWorker`] (`cubby-face-worker`) sharing
//! the exact same `CubbyFaceCoreML` Swift engine as iPhone.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::face_matcher::{
    l2_normalize, EnrolmentFaceCandidate, Landmarks5, EMBEDDING_DIM,
};
use crate::vault::{DetectedFaceObservation, NormalizedFaceBox};

/// Versioned model identifier for Cubby's bundled CoreML YuNet + SFace FP16 models.
///
/// Stored in `FaceCache` so any future model upgrade automatically triggers a
/// clean local cache rebuild without touching `vault.db`.
pub const COREML_FACE_MODEL_ID: &str = "yunet2023mar-sface2021dec-coreml-v1";

/// Environment variable overriding the `cubby-face-worker` executable path.
pub const FACE_WORKER_BIN_ENV: &str = "CUBBY_FACE_WORKER_BIN";

/// Environment variable overriding the directory containing `YuNet.mlpackage`
/// and `SFace.mlpackage` passed to `cubby-face-worker`.
pub const FACE_MODELS_DIR_ENV: &str = "CUBBY_FACE_MODELS_DIR";

/// Structured classification for unreadable or unsupported image files so a
/// resumable analysis job can mark `cached_photo_state = 'unreadable'` without
/// stalling the cursor.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum UnreadableImageCode {
    FileNotFound,
    UnsupportedFormat,
    CorruptImage,
    EmptyImage,
    DecodeFailed,
}

impl UnreadableImageCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::FileNotFound => "file_not_found",
            Self::UnsupportedFormat => "unsupported_format",
            Self::CorruptImage => "corrupt_image",
            Self::EmptyImage => "empty_image",
            Self::DecodeFailed => "decode_failed",
        }
    }
}

/// Errors produced by a [`FaceInferencePort`] implementation.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum FaceInferenceError {
    #[error("Unreadable image ({code:?}): {message}")]
    UnreadableImage {
        code: UnreadableImageCode,
        message: String,
    },

    #[error("Face inference worker unavailable: {0}")]
    WorkerUnavailable(String),

    #[error("Face inference protocol error: {0}")]
    Protocol(String),

    #[error("Face inference I/O error: {0}")]
    Io(String),
}

impl FaceInferenceError {
    pub fn unreadable_reason(&self) -> Option<String> {
        match self {
            Self::UnreadableImage { code, message } => {
                Some(format!("{}: {}", code.as_str(), message.trim()))
            }
            _ => None,
        }
    }
}

/// Single face detected and embedded by local CoreML inference.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InferredFace {
    /// Normalized `[0, 1]` bounding box in EXIF-oriented image coordinates.
    pub face_box: NormalizedFaceBox,
    /// Detected face bounding box width in oriented image pixels.
    pub pixel_width: f32,
    /// Detected face bounding box height in oriented image pixels.
    pub pixel_height: f32,
    /// Detector confidence score in `[0, 1]`.
    pub score: f32,
    /// Laplacian-variance focus sharpness computed on the aligned 112x112 crop.
    pub sharpness: f32,
    /// Frontal-pose check evaluated on the 5 facial landmarks.
    pub frontal: bool,
    /// Normalized `[0, 1]` 5-point landmarks:
    /// `[left_eye, right_eye, nose_tip, left_mouth, right_mouth]`.
    pub landmarks: Landmarks5,
    /// 128-d L2-normalized SFace embedding.
    pub embedding: Vec<f32>,
}

impl InferredFace {
    /// Converts into the `FaceCache` observation input used by `record_photo_analysis`.
    pub fn to_detected_face_observation(&self) -> DetectedFaceObservation {
        DetectedFaceObservation {
            face_box: self.face_box,
            pixel_width: self.pixel_width,
            score: self.score,
            sharpness: self.sharpness,
            frontal: self.frontal,
            embedding: self.embedding.clone(),
        }
    }

    /// Converts into the enrolment quality-gate candidate used by `face_matcher`.
    pub fn to_enrolment_candidate(&self) -> EnrolmentFaceCandidate {
        EnrolmentFaceCandidate {
            face_box: self.face_box.to_face_box(),
            pixel_width: self.pixel_width,
            pixel_height: self.pixel_height,
            score: self.score,
            sharpness: self.sharpness,
            frontal: self.frontal,
        }
    }
}

/// Result of running face detection + embedding on a **Classroom Photo**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoInferenceResult {
    pub model_id: String,
    pub image_width: u32,
    pub image_height: u32,
    pub faces: Vec<InferredFace>,
}

/// Result of running face detection + embedding on an enrolment portrait.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct EnrolmentInferenceResult {
    pub model_id: String,
    pub image_width: u32,
    pub image_height: u32,
    pub faces: Vec<InferredFace>,
}

/// Abstraction over on-device CoreML face detection & embedding inference.
pub trait FaceInferencePort: Send + Sync {
    /// Returns the versioned model identifier active in the inference engine.
    fn model_id(&self) -> Result<String, FaceInferenceError>;

    /// Detects and embeds all faces in a **Classroom Photo**.
    fn detect_and_embed_photo(
        &self,
        image_path: &Path,
    ) -> Result<PhotoInferenceResult, FaceInferenceError>;

    /// Detects and embeds candidate faces in a student enrolment portrait.
    fn detect_and_embed_enrolment(
        &self,
        image_path: &Path,
    ) -> Result<EnrolmentInferenceResult, FaceInferenceError>;
}

/// Call kind recorded by [`FakeFaceInferencePort`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedInferenceCall {
    ModelId,
    Photo(PathBuf),
    Enrolment(PathBuf),
}

#[derive(Default)]
struct FakeFaceInferenceState {
    photo_results: HashMap<PathBuf, Result<PhotoInferenceResult, FaceInferenceError>>,
    enrolment_results: HashMap<PathBuf, Result<EnrolmentInferenceResult, FaceInferenceError>>,
    calls: Vec<RecordedInferenceCall>,
}

/// Deterministic in-memory [`FaceInferencePort`] for pure-Rust `cargo test` suites.
pub struct FakeFaceInferencePort {
    model_id: String,
    state: Mutex<FakeFaceInferenceState>,
}

impl FakeFaceInferencePort {
    pub fn new() -> Self {
        Self::with_model_id(COREML_FACE_MODEL_ID)
    }

    pub fn with_model_id(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            state: Mutex::new(FakeFaceInferenceState::default()),
        }
    }

    pub fn set_photo_result(
        &self,
        path: impl Into<PathBuf>,
        result: Result<PhotoInferenceResult, FaceInferenceError>,
    ) {
        let mut guard = self.state.lock().expect("fake inference lock");
        guard.photo_results.insert(path.into(), result);
    }

    pub fn set_enrolment_result(
        &self,
        path: impl Into<PathBuf>,
        result: Result<EnrolmentInferenceResult, FaceInferenceError>,
    ) {
        let mut guard = self.state.lock().expect("fake inference lock");
        guard.enrolment_results.insert(path.into(), result);
    }

    pub fn recorded_calls(&self) -> Vec<RecordedInferenceCall> {
        let guard = self.state.lock().expect("fake inference lock");
        guard.calls.clone()
    }
}

impl Default for FakeFaceInferencePort {
    fn default() -> Self {
        Self::new()
    }
}

impl FaceInferencePort for FakeFaceInferencePort {
    fn model_id(&self) -> Result<String, FaceInferenceError> {
        let mut guard = self.state.lock().expect("fake inference lock");
        guard.calls.push(RecordedInferenceCall::ModelId);
        Ok(self.model_id.clone())
    }

    fn detect_and_embed_photo(
        &self,
        image_path: &Path,
    ) -> Result<PhotoInferenceResult, FaceInferenceError> {
        let mut guard = self.state.lock().expect("fake inference lock");
        guard
            .calls
            .push(RecordedInferenceCall::Photo(image_path.to_path_buf()));
        if let Some(res) = guard.photo_results.get(image_path) {
            return res.clone();
        }
        Ok(PhotoInferenceResult {
            model_id: self.model_id.clone(),
            image_width: 0,
            image_height: 0,
            faces: Vec::new(),
        })
    }

    fn detect_and_embed_enrolment(
        &self,
        image_path: &Path,
    ) -> Result<EnrolmentInferenceResult, FaceInferenceError> {
        let mut guard = self.state.lock().expect("fake inference lock");
        guard
            .calls
            .push(RecordedInferenceCall::Enrolment(image_path.to_path_buf()));
        if let Some(res) = guard.enrolment_results.get(image_path) {
            return res.clone();
        }
        Ok(EnrolmentInferenceResult {
            model_id: self.model_id.clone(),
            image_width: 0,
            image_height: 0,
            faces: Vec::new(),
        })
    }
}

/// NDJSON request envelope sent over stdin to `cubby-face-worker`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum WorkerRequestPayload {
    ModelId,
    DetectAndEmbedPhoto { path: String },
    DetectAndEmbedEnrolment { path: String },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct WorkerRequestEnvelope {
    id: u64,
    #[serde(flatten)]
    payload: WorkerRequestPayload,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkerModelIdResult {
    model_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
struct WorkerErrorPayload {
    kind: String,
    #[serde(default)]
    code: Option<UnreadableImageCode>,
    message: String,
}

#[derive(Debug, Clone, Deserialize)]
struct WorkerResponseEnvelope {
    id: u64,
    ok: bool,
    #[serde(default)]
    result: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<WorkerErrorPayload>,
}

struct RunningWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl RunningWorker {
    fn shutdown(mut self) {
        let req = WorkerRequestEnvelope {
            id: 0,
            payload: WorkerRequestPayload::Shutdown,
        };
        if let Ok(line) = serde_json::to_string(&req) {
            let _ = writeln!(self.stdin, "{line}");
            let _ = self.stdin.flush();
        }
        drop(self.stdin);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct WorkerProcessState {
    next_id: u64,
    running: Option<RunningWorker>,
}

/// Persistent macOS stdio client for `cubby-face-worker` (`ADR-0019`).
///
/// Spawns the bundled Swift CoreML helper lazily on first inference call,
/// reuses it across requests so CoreML models load only once, and automatically
/// restarts once if the worker exits unexpectedly.
pub struct StdioFaceInferenceWorker {
    binary_path: PathBuf,
    models_dir: Option<PathBuf>,
    state: Mutex<WorkerProcessState>,
}

impl StdioFaceInferenceWorker {
    pub fn new(binary_path: impl Into<PathBuf>, models_dir: Option<PathBuf>) -> Self {
        Self {
            binary_path: binary_path.into(),
            models_dir,
            state: Mutex::new(WorkerProcessState {
                next_id: 1,
                running: None,
            }),
        }
    }

    /// Resolves `cubby-face-worker` from `CUBBY_FACE_WORKER_BIN`, sibling of
    /// `current_exe()` (e.g. `Cubby.app/Contents/MacOS/cubby-face-worker`), or
    /// local SwiftPM build outputs.
    pub fn discover() -> Result<Self, FaceInferenceError> {
        let binary = resolve_face_worker_binary()?;
        let models_dir = resolve_face_models_dir(&binary);
        Ok(Self::new(binary, models_dir))
    }

    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }

    pub fn models_dir(&self) -> Option<&Path> {
        self.models_dir.as_deref()
    }

    fn spawn_worker(&self) -> Result<RunningWorker, FaceInferenceError> {
        if !self.binary_path.is_file() {
            return Err(FaceInferenceError::WorkerUnavailable(format!(
                "cubby-face-worker binary not found at '{}'.",
                self.binary_path.display()
            )));
        }

        let mut cmd = Command::new(&self.binary_path);
        if let Some(ref dir) = self.models_dir {
            cmd.arg("--models-dir").arg(dir);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());

        let mut child = cmd.spawn().map_err(|err| {
            FaceInferenceError::WorkerUnavailable(format!(
                "Failed to spawn cubby-face-worker at '{}': {err}",
                self.binary_path.display()
            ))
        })?;

        let stdin = child.stdin.take().ok_or_else(|| {
            FaceInferenceError::WorkerUnavailable(
                "cubby-face-worker did not expose stdin pipe.".to_string(),
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            FaceInferenceError::WorkerUnavailable(
                "cubby-face-worker did not expose stdout pipe.".to_string(),
            )
        })?;

        Ok(RunningWorker {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    fn send_request(
        &self,
        payload: WorkerRequestPayload,
    ) -> Result<serde_json::Value, FaceInferenceError> {
        let mut guard = self.state.lock().map_err(|_| {
            FaceInferenceError::WorkerUnavailable("Face worker state lock poisoned.".to_string())
        })?;

        for attempt in 0..2 {
            if guard.running.is_none() {
                guard.running = Some(self.spawn_worker()?);
            }

            let req_id = guard.next_id;
            guard.next_id = guard.next_id.wrapping_add(1).max(1);

            let envelope = WorkerRequestEnvelope {
                id: req_id,
                payload: payload.clone(),
            };
            let serialized = serde_json::to_string(&envelope).map_err(|err| {
                FaceInferenceError::Protocol(format!("Failed to serialize worker request: {err}"))
            })?;

            let call_result = {
                let worker = guard.running.as_mut().expect("worker just spawned");
                let write_res = writeln!(worker.stdin, "{serialized}")
                    .and_then(|()| worker.stdin.flush());
                match write_res {
                    Err(err) => Err(WorkerExchangeError::Transport(format!(
                        "Failed writing request to cubby-face-worker: {err}"
                    ))),
                    Ok(()) => {
                        let mut line = String::new();
                        match worker.stdout.read_line(&mut line) {
                            Err(err) => Err(WorkerExchangeError::Transport(format!(
                                "Failed reading response from cubby-face-worker: {err}"
                            ))),
                            Ok(0) => Err(WorkerExchangeError::Transport(
                                "cubby-face-worker exited unexpectedly (EOF on stdout).".to_string(),
                            )),
                            Ok(_) => parse_worker_response(req_id, &line),
                        }
                    }
                }
            };

            match call_result {
                Ok(val) => return Ok(val),
                Err(WorkerExchangeError::Transport(msg)) => {
                    if let Some(dead) = guard.running.take() {
                        dead.shutdown();
                    }
                    if attempt == 0 {
                        continue;
                    }
                    return Err(FaceInferenceError::WorkerUnavailable(msg));
                }
                Err(WorkerExchangeError::Application(err)) => return Err(err),
            }
        }

        Err(FaceInferenceError::WorkerUnavailable(
            "cubby-face-worker failed after restart attempt.".to_string(),
        ))
    }
}

impl Drop for StdioFaceInferenceWorker {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            if let Some(worker) = guard.running.take() {
                worker.shutdown();
            }
        }
    }
}

enum WorkerExchangeError {
    Transport(String),
    Application(FaceInferenceError),
}

fn parse_worker_response(
    expected_id: u64,
    line: &str,
) -> Result<serde_json::Value, WorkerExchangeError> {
    let trimmed = line.trim();
    let response: WorkerResponseEnvelope = serde_json::from_str(trimmed).map_err(|err| {
        WorkerExchangeError::Application(FaceInferenceError::Protocol(format!(
            "Malformed JSON from cubby-face-worker: {err}"
        )))
    })?;

    if response.id != expected_id {
        return Err(WorkerExchangeError::Application(
            FaceInferenceError::Protocol(format!(
                "Worker response id mismatch: expected {expected_id}, got {}.",
                response.id
            )),
        ));
    }

    if response.ok {
        return response.result.ok_or_else(|| {
            WorkerExchangeError::Application(FaceInferenceError::Protocol(
                "Worker ok response missing 'result' payload.".to_string(),
            ))
        });
    }

    let err_payload = response.error.ok_or_else(|| {
        WorkerExchangeError::Application(FaceInferenceError::Protocol(
            "Worker error response missing 'error' payload.".to_string(),
        ))
    })?;

    let app_err = match err_payload.kind.as_str() {
        "unreadable_image" => FaceInferenceError::UnreadableImage {
            code: err_payload.code.unwrap_or(UnreadableImageCode::DecodeFailed),
            message: err_payload.message,
        },
        "worker_unavailable" => FaceInferenceError::WorkerUnavailable(err_payload.message),
        "io_error" => FaceInferenceError::Io(err_payload.message),
        _ => FaceInferenceError::Protocol(err_payload.message),
    };
    Err(WorkerExchangeError::Application(app_err))
}

fn validate_inferred_faces(faces: &[InferredFace]) -> Result<(), FaceInferenceError> {
    for face in faces {
        face.face_box.validate().map_err(|err| {
            FaceInferenceError::Protocol(format!("Invalid face box from worker: {err}"))
        })?;
        if face.embedding.len() != EMBEDDING_DIM {
            return Err(FaceInferenceError::Protocol(format!(
                "Worker returned {}-d embedding, expected {EMBEDDING_DIM}-d.",
                face.embedding.len()
            )));
        }
        if l2_normalize(&face.embedding).is_none() {
            return Err(FaceInferenceError::Protocol(
                "Worker returned non-finite or zero-norm face embedding.".to_string(),
            ));
        }
        if !face.score.is_finite()
            || !face.sharpness.is_finite()
            || !face.pixel_width.is_finite()
            || !face.pixel_height.is_finite()
        {
            return Err(FaceInferenceError::Protocol(
                "Worker returned non-finite face metrics.".to_string(),
            ));
        }
    }
    Ok(())
}

impl FaceInferencePort for StdioFaceInferenceWorker {
    fn model_id(&self) -> Result<String, FaceInferenceError> {
        let value = self.send_request(WorkerRequestPayload::ModelId)?;
        let parsed: WorkerModelIdResult = serde_json::from_value(value).map_err(|err| {
            FaceInferenceError::Protocol(format!("Invalid model_id payload from worker: {err}"))
        })?;
        let trimmed = parsed.model_id.trim();
        if trimmed.is_empty() {
            return Err(FaceInferenceError::Protocol(
                "Worker returned empty model_id.".to_string(),
            ));
        }
        Ok(trimmed.to_string())
    }

    fn detect_and_embed_photo(
        &self,
        image_path: &Path,
    ) -> Result<PhotoInferenceResult, FaceInferenceError> {
        let value = self.send_request(WorkerRequestPayload::DetectAndEmbedPhoto {
            path: image_path.to_string_lossy().into_owned(),
        })?;
        let parsed: PhotoInferenceResult = serde_json::from_value(value).map_err(|err| {
            FaceInferenceError::Protocol(format!(
                "Invalid detect_and_embed_photo payload from worker: {err}"
            ))
        })?;
        validate_inferred_faces(&parsed.faces)?;
        Ok(parsed)
    }

    fn detect_and_embed_enrolment(
        &self,
        image_path: &Path,
    ) -> Result<EnrolmentInferenceResult, FaceInferenceError> {
        let value = self.send_request(WorkerRequestPayload::DetectAndEmbedEnrolment {
            path: image_path.to_string_lossy().into_owned(),
        })?;
        let parsed: EnrolmentInferenceResult = serde_json::from_value(value).map_err(|err| {
            FaceInferenceError::Protocol(format!(
                "Invalid detect_and_embed_enrolment payload from worker: {err}"
            ))
        })?;
        validate_inferred_faces(&parsed.faces)?;
        Ok(parsed)
    }
}

/// Locates the `cubby-face-worker` executable in order of precedence:
/// 1. `CUBBY_FACE_WORKER_BIN` environment variable
/// 2. Sibling of the running binary (`Cubby.app/Contents/MacOS/cubby-face-worker`)
/// 3. Local SwiftPM build directories during desktop development
pub fn resolve_face_worker_binary() -> Result<PathBuf, FaceInferenceError> {
    if let Ok(raw) = std::env::var(FACE_WORKER_BIN_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let candidate = PathBuf::from(trimmed);
            if candidate.is_file() {
                return Ok(candidate);
            }
            return Err(FaceInferenceError::WorkerUnavailable(format!(
                "{FACE_WORKER_BIN_ENV} points to missing binary '{}'.",
                candidate.display()
            )));
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("cubby-face-worker"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("ios/.build/release/cubby-face-worker"));
        candidates.push(cwd.join("ios/.build/debug/cubby-face-worker"));
        candidates.push(cwd.join("../ios/.build/release/cubby-face-worker"));
        candidates.push(cwd.join("../ios/.build/debug/cubby-face-worker"));
    }

    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }

    Err(FaceInferenceError::WorkerUnavailable(format!(
        "Could not locate cubby-face-worker binary. Set {FACE_WORKER_BIN_ENV} or bundle it beside the host executable."
    )))
}

/// Locates the bundled CoreML models directory (`YuNet.mlpackage` + `SFace.mlpackage`),
/// if available via `CUBBY_FACE_MODELS_DIR`, `Cubby.app/Contents/Resources/Models`,
/// or the source tree.
pub fn resolve_face_models_dir(worker_binary: &Path) -> Option<PathBuf> {
    if let Ok(raw) = std::env::var(FACE_MODELS_DIR_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.is_dir() {
                return Some(path);
            }
        }
    }

    // Inside a macOS .app bundle: Contents/MacOS/cubby-face-worker -> Contents/Resources/Models
    if let Some(macos_dir) = worker_binary.parent() {
        if let Some(contents_dir) = macos_dir.parent() {
            let bundle_models = contents_dir.join("Resources/Models");
            if bundle_models.is_dir() {
                return Some(bundle_models);
            }
            let bundle_resources = contents_dir.join("Resources");
            if bundle_resources.join("YuNet.mlpackage").exists() {
                return Some(bundle_resources);
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for rel in [
            "ios/Sources/CubbyFaceCoreML/Resources/Models",
            "../ios/Sources/CubbyFaceCoreML/Resources/Models",
        ] {
            let path = cwd.join(rel);
            if path.is_dir() {
                return Some(path);
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face_matcher::{enrolment_gate_failure, EnrolmentRejectionReason};
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    fn unit_embedding(dominant_index: usize) -> Vec<f32> {
        let mut v = vec![0.0_f32; EMBEDDING_DIM];
        v[dominant_index % EMBEDDING_DIM] = 1.0;
        v
    }

    fn sample_face(score: f32, pixel_width: f32, sharpness: f32, frontal: bool) -> InferredFace {
        InferredFace {
            face_box: NormalizedFaceBox::new(0.2, 0.2, 0.3, 0.4),
            pixel_width,
            pixel_height: pixel_width * 1.2,
            score,
            sharpness,
            frontal,
            landmarks: [
                [0.3, 0.32],
                [0.42, 0.32],
                [0.36, 0.42],
                [0.31, 0.50],
                [0.41, 0.50],
            ],
            embedding: unit_embedding(3),
        }
    }

    #[test]
    fn fake_port_returns_deterministic_results_and_records_calls() {
        let port = FakeFaceInferencePort::new();
        assert_eq!(port.model_id().expect("model_id"), COREML_FACE_MODEL_ID);

        let photo_path = PathBuf::from("/tmp/classroom_photo_1.jpg");
        let enrol_path = PathBuf::from("/tmp/enrol_portrait.heic");
        let corrupt_path = PathBuf::from("/tmp/corrupt.jpg");

        let face = sample_face(0.95, 140.0, 92.5, true);
        port.set_photo_result(
            &photo_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 1200,
                image_height: 900,
                faces: vec![face.clone()],
            }),
        );
        port.set_enrolment_result(
            &enrol_path,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 800,
                faces: vec![face.clone()],
            }),
        );
        port.set_photo_result(
            &corrupt_path,
            Err(FaceInferenceError::UnreadableImage {
                code: UnreadableImageCode::CorruptImage,
                message: "truncated JPEG header".to_string(),
            }),
        );

        let photo_res = port
            .detect_and_embed_photo(&photo_path)
            .expect("photo inference");
        assert_eq!(photo_res.faces.len(), 1);
        let obs = photo_res.faces[0].to_detected_face_observation();
        assert_eq!(obs.face_box, face.face_box);
        assert_eq!(obs.embedding.len(), EMBEDDING_DIM);

        let enrol_res = port
            .detect_and_embed_enrolment(&enrol_path)
            .expect("enrolment inference");
        assert_eq!(
            enrolment_gate_failure(&enrol_res.faces[0].to_enrolment_candidate()),
            None
        );

        let blurry = sample_face(0.95, 140.0, 12.0, true);
        assert_eq!(
            enrolment_gate_failure(&blurry.to_enrolment_candidate()),
            Some(EnrolmentRejectionReason::TooBlurry)
        );

        let err = port
            .detect_and_embed_photo(&corrupt_path)
            .expect_err("corrupt image should fail");
        assert_eq!(
            err.unreadable_reason().as_deref(),
            Some("corrupt_image: truncated JPEG header")
        );

        assert_eq!(
            port.recorded_calls(),
            vec![
                RecordedInferenceCall::ModelId,
                RecordedInferenceCall::Photo(photo_path),
                RecordedInferenceCall::Enrolment(enrol_path),
                RecordedInferenceCall::Photo(corrupt_path),
            ]
        );
    }

    #[cfg(unix)]
    fn write_executable_script(dir: &TempDir, name: &str, body: &str) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, body).expect("write script");
        let mut perms = fs::metadata(&path).expect("metadata").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).expect("chmod");
        path
    }

    #[cfg(unix)]
    #[test]
    fn stdio_worker_reuses_persistent_process_and_parses_all_methods() {
        let dir = TempDir::new().expect("temp dir");
        let spawn_log = dir.path().join("spawns.log");
        let script = format!(
            r#"#!/usr/bin/env python3
import json, sys

with open({spawn_log:?}, "a") as f:
    f.write("spawn\n")

emb = [0.0] * 128
emb[0] = 1.0

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    req = json.loads(raw)
    rid = req["id"]
    method = req["method"]
    if method == "shutdown":
        break
    elif method == "model_id":
        resp = {{"id": rid, "ok": True, "result": {{"modelId": "{model_id}"}}}}
    elif method in ("detect_and_embed_photo", "detect_and_embed_enrolment"):
        p = req["path"]
        if "corrupt" in p:
            resp = {{
                "id": rid,
                "ok": False,
                "error": {{"kind": "unreadable_image", "code": "corrupt_image", "message": "bad bytes"}},
            }}
        else:
            resp = {{
                "id": rid,
                "ok": True,
                "result": {{
                    "modelId": "{model_id}",
                    "imageWidth": 1000,
                    "imageHeight": 800,
                    "faces": [{{
                        "faceBox": {{"x": 0.1, "y": 0.2, "w": 0.25, "h": 0.3}},
                        "pixelWidth": 250.0,
                        "pixelHeight": 240.0,
                        "score": 0.94,
                        "sharpness": 88.0,
                        "frontal": True,
                        "landmarks": [[0.18, 0.28], [0.28, 0.28], [0.23, 0.36], [0.19, 0.43], [0.27, 0.43]],
                        "embedding": emb,
                    }}],
                }},
            }}
    else:
        resp = {{"id": rid, "ok": False, "error": {{"kind": "invalid_request", "message": "unknown"}}}}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
            spawn_log = spawn_log.to_string_lossy(),
            model_id = COREML_FACE_MODEL_ID
        );

        let worker_bin = write_executable_script(&dir, "mock-face-worker", &script);
        let worker = StdioFaceInferenceWorker::new(&worker_bin, None);

        assert_eq!(worker.model_id().expect("model_id"), COREML_FACE_MODEL_ID);
        let photo = worker
            .detect_and_embed_photo(Path::new("/tmp/good.jpg"))
            .expect("photo");
        assert_eq!(photo.image_width, 1000);
        assert_eq!(photo.faces.len(), 1);
        assert_eq!(photo.faces[0].embedding.len(), EMBEDDING_DIM);

        let enrol = worker
            .detect_and_embed_enrolment(Path::new("/tmp/portrait.heic"))
            .expect("enrolment");
        assert_eq!(enrol.faces.len(), 1);

        let err = worker
            .detect_and_embed_photo(Path::new("/tmp/corrupt.jpg"))
            .expect_err("corrupt should return structured error");
        assert!(matches!(
            err,
            FaceInferenceError::UnreadableImage {
                code: UnreadableImageCode::CorruptImage,
                ..
            }
        ));

        // All 4 requests must have reused a single persistent child process.
        let spawns = fs::read_to_string(&spawn_log).expect("read spawn log");
        assert_eq!(spawns.lines().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn stdio_worker_respawns_once_after_unexpected_crash() {
        let dir = TempDir::new().expect("temp dir");
        let counter_file = dir.path().join("count.txt");
        let script = format!(
            r#"#!/usr/bin/env python3
import json, os, sys

cf = {counter_file:?}
count = int(open(cf).read().strip()) if os.path.exists(cf) else 0
count += 1
open(cf, "w").write(str(count))

for raw in sys.stdin:
    req = json.loads(raw)
    if req["method"] == "shutdown":
        break
    if count == 1:
        sys.exit(1)
    resp = {{"id": req["id"], "ok": True, "result": {{"modelId": "{model_id}"}}}}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
            counter_file = counter_file.to_string_lossy(),
            model_id = COREML_FACE_MODEL_ID
        );

        let worker_bin = write_executable_script(&dir, "flaky-worker", &script);
        let worker = StdioFaceInferenceWorker::new(&worker_bin, None);

        // First spawn crashes on first request; client transparently respawns and succeeds.
        assert_eq!(worker.model_id().expect("respawned model_id"), COREML_FACE_MODEL_ID);
        assert_eq!(fs::read_to_string(&counter_file).unwrap().trim(), "2");
    }

    #[cfg(unix)]
    #[test]
    fn stdio_worker_rejects_invalid_embedding_dimension() {
        let dir = TempDir::new().expect("temp dir");
        let script = format!(
            r#"#!/usr/bin/env python3
import json, sys
for raw in sys.stdin:
    req = json.loads(raw)
    if req["method"] == "shutdown":
        break
    resp = {{
        "id": req["id"],
        "ok": True,
        "result": {{
            "modelId": "{model_id}",
            "imageWidth": 100,
            "imageHeight": 100,
            "faces": [{{
                "faceBox": {{"x": 0.1, "y": 0.1, "w": 0.2, "h": 0.2}},
                "pixelWidth": 20.0,
                "pixelHeight": 20.0,
                "score": 0.9,
                "sharpness": 50.0,
                "frontal": True,
                "landmarks": [[0.15, 0.15], [0.25, 0.15], [0.20, 0.20], [0.16, 0.25], [0.24, 0.25]],
                "embedding": [1.0, 0.0, 0.0],
            }}],
        }},
    }}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
            model_id = COREML_FACE_MODEL_ID
        );

        let worker_bin = write_executable_script(&dir, "bad-dim-worker", &script);
        let worker = StdioFaceInferenceWorker::new(&worker_bin, None);
        let err = worker
            .detect_and_embed_photo(Path::new("/tmp/a.jpg"))
            .expect_err("wrong embedding dim must be rejected");
        assert!(matches!(err, FaceInferenceError::Protocol(_)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn real_swift_cubby_face_worker_roundtrip_when_configured() {
        let Ok(worker_bin) = std::env::var(FACE_WORKER_BIN_ENV) else {
            return;
        };
        let worker_path = PathBuf::from(worker_bin.trim());
        assert!(
            worker_path.is_file(),
            "{FACE_WORKER_BIN_ENV} must point to an executable binary"
        );

        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("repo root");
        let models_dir = repo_root.join("ios/Sources/CubbyFaceCoreML/Resources/Models");
        let fixtures_dir = repo_root.join("ios/Tests/CubbyFaceCoreMLTests/Fixtures");

        let worker = StdioFaceInferenceWorker::new(&worker_path, Some(models_dir));
        assert_eq!(worker.model_id().expect("model_id"), COREML_FACE_MODEL_ID);

        let a1 = worker
            .detect_and_embed_photo(&fixtures_dir.join("person_a_1.jpg"))
            .expect("person_a_1");
        let a2 = worker
            .detect_and_embed_enrolment(&fixtures_dir.join("person_a_2.jpg"))
            .expect("person_a_2");
        let b1 = worker
            .detect_and_embed_photo(&fixtures_dir.join("person_b_1.jpg"))
            .expect("person_b_1");

        assert_eq!(a1.faces.len(), 1);
        assert_eq!(a2.faces.len(), 1);
        assert_eq!(b1.faces.len(), 1);

        let same = crate::face_matcher::cosine_similarity(
            &a1.faces[0].embedding,
            &a2.faces[0].embedding,
        );
        let diff = crate::face_matcher::cosine_similarity(
            &a1.faces[0].embedding,
            &b1.faces[0].embedding,
        );
        assert!(
            same > diff + 0.25,
            "expected same-person ({same}) > diff-person ({diff}) + 0.25"
        );

        let err = worker
            .detect_and_embed_photo(&fixtures_dir.join("missing_file.jpg"))
            .expect_err("missing file must return structured unreadable error");
        assert!(matches!(
            err,
            FaceInferenceError::UnreadableImage {
                code: UnreadableImageCode::FileNotFound,
                ..
            }
        ));
    }
}
