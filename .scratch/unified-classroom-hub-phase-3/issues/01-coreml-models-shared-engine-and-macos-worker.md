# 01: CoreML Model Conversion, Shared CubbyFaceCoreML Engine & macOS Worker

**What to build:** Convert OpenCV Zoo YuNet and SFace weights once into offline-bundled FP16 CoreML packages (`YuNet.mlpackage` + `SFace.mlpackage`), build the shared Apple-platforms Swift `CubbyFaceCoreML` module executing identical EXIF-normalized decoding, detection, 5-point alignment, Laplacian sharpness scoring, and 128-d embeddings on both macOS and iPhone, and wire a bundled persistent macOS stdio worker (`cubby-face-worker`) behind `cubby-core`'s Rust `FaceInferencePort` trait per `ADR-0019`.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] **Reproducible CoreML conversion & cosine parity verification:** Provide a checked-in conversion script converting OpenCV Zoo `face_detection_yunet_2023mar.onnx` and `face_recognition_sface_2021dec.onnx` to FP16 CoreML packages (`YuNet.mlpackage`, `SFace.mlpackage`) targeting Apple Neural Engine (`MLComputeUnits.all`), verifying ≥ 0.999 cosine similarity parity against ONNX FP32 reference embeddings, and assigning a versioned `model_id` constant for `FaceCache` invalidation.
- [x] **Offline bundling without Share Extension bloat:** Bundle the compiled/packaged CoreML models inside both the macOS desktop app bundle and the iOS main app bundle so face inference runs 100% offline with zero runtime downloads, while ensuring `CubbyShareExtension` never links or bundles CoreML or model weights.
- [x] **Shared `CubbyFaceCoreML` Swift module (iOS + macOS):** Implement EXIF-orientation-aware image decoding (HEIC, JPEG, PNG, WebP) with safe memory-bounded downscale caps for high-resolution iPhone photos, YuNet CoreML face detection (normalized boxes, scores, 5 landmarks, frontal-pose check), 5-point similarity-transform alignment matching Phase 1's pure-Rust `TEMPLATE`, Laplacian-variance sharpness scoring (`MIN_REF_SHARPNESS = 40.0`), SFace L2-normalized 128-d embeddings, and structured unreadable-image error classification.
- [x] **Persistent macOS stdio helper (`cubby-face-worker`) & Rust `FaceInferencePort`:** Build a lightweight macOS executable target sharing `CubbyFaceCoreML` that reads newline-delimited JSON requests over stdio (`detect_and_embed_photo`, `detect_and_embed_enrolment`, `model_id`) and wire it behind `cubby-core`'s Rust `FaceInferencePort` trait (alongside a deterministic `FakeFaceInferencePort` for pure-Rust tests) so Cargo builds require zero Swift runtime linker flags and HEIC decode memory stays isolated from the Tauri desktop host.
- [x] **Verification:** Real CoreML Swift Testing (`@Test`) tests run on macOS via `scripts/verify-ios.sh` exercising bundled `YuNet.mlpackage` + `SFace.mlpackage` on real fixture faces (including EXIF-rotated portraits, blurry/undersized reject fixtures, corrupt/unreadable inputs, and same-person > different-person cosine separation), and `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test` passes for the `FaceInferencePort` trait and worker protocol tests.

## Comments

- Merged to `feat/unified-classroom-hub-phase-3` in `d4fa241` and hardened by post-review fixes in `d87b1c0`.
