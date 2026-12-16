import Foundation

/// Canonical constants shared across macOS (`cubby-face-worker`) and iPhone (`CubbyAppCore`)
/// for Cubby's on-device CoreML face detection & embedding pipeline (`ADR-0019`).
public enum FaceModelConstants {
    /// Versioned model identifier stored in device-local `FaceCache`.
    public static let modelId = "yunet2023mar-sface2021dec-coreml-v2"

    /// Fixed square input side length expected by bundled `YuNet.mlpackage`.
    public static let yunetInputSize = 640

    /// Fixed aligned square face crop side length expected by bundled `SFace.mlpackage`.
    public static let sfaceInputSize = 112

    /// Embedding vector dimensionality produced by SFace.
    public static let embeddingDim = 128

    /// Default YuNet face detection score threshold.
    public static let defaultScoreThreshold: Float = 0.60

    /// Default YuNet IoU Non-Maximum Suppression threshold.
    public static let defaultNmsThreshold: Float = 0.30

    /// Maximum decoded long edge (pixels) to bound memory on 48 MP iPhone captures.
    public static let maxDecodeDimension = 2048

    /// Enrolment reference quality gate thresholds mirroring `cubby-core::face_matcher`.
    public static let minRefWidth: Float = 80.0
    public static let minRefScore: Float = 0.80
    public static let minRefSharpness: Float = 40.0
}

/// Structured unreadable-image classification matching Rust `UnreadableImageCode`.
public enum FaceCoreMLUnreadableCode: String, Codable, Sendable, Equatable {
    case fileNotFound = "file_not_found"
    case unsupportedFormat = "unsupported_format"
    case corruptImage = "corrupt_image"
    case emptyImage = "empty_image"
    case decodeFailed = "decode_failed"
}

/// Errors thrown by `CubbyFaceCoreML`.
public enum FaceCoreMLError: Error, LocalizedError, Sendable, Equatable {
    case unreadableImage(code: FaceCoreMLUnreadableCode, message: String)
    case modelNotFound(String)
    case modelLoadFailed(String)
    case inferenceFailed(String)

    public var errorDescription: String? {
        switch self {
        case .unreadableImage(let code, let message):
            return "Unreadable image (\(code.rawValue)): \(message)"
        case .modelNotFound(let message):
            return "CoreML model not found: \(message)"
        case .modelLoadFailed(let message):
            return "Failed to load CoreML model: \(message)"
        case .inferenceFailed(let message):
            return "CoreML face inference failed: \(message)"
        }
    }
}

/// Normalized `[0, 1]` axis-aligned bounding box in EXIF-oriented image space.
public struct NormalizedFaceBox: Codable, Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let w: Double
    public let h: Double

    public init(x: Double, y: Double, w: Double, h: Double) {
        self.x = x
        self.y = y
        self.w = w
        self.h = h
    }
}

/// Single face detected, aligned, quality-scored, and embedded by `CoreMLFaceEngine`.
///
/// JSON field names match Rust `cubby_core::face_inference::InferredFace` verbatim.
public struct DetectedFaceResult: Codable, Sendable, Equatable {
    public let faceBox: NormalizedFaceBox
    public let pixelWidth: Float
    public let pixelHeight: Float
    public let score: Float
    public let sharpness: Float
    public let frontal: Bool
    /// Normalized `[0, 1]` 5-point landmarks:
    /// `[left_eye, right_eye, nose_tip, left_mouth, right_mouth]`.
    public let landmarks: [[Float]]
    /// 128-d L2-normalized SFace embedding vector.
    public let embedding: [Float]

    public init(
        faceBox: NormalizedFaceBox,
        pixelWidth: Float,
        pixelHeight: Float,
        score: Float,
        sharpness: Float,
        frontal: Bool,
        landmarks: [[Float]],
        embedding: [Float]
    ) {
        self.faceBox = faceBox
        self.pixelWidth = pixelWidth
        self.pixelHeight = pixelHeight
        self.score = score
        self.sharpness = sharpness
        self.frontal = frontal
        self.landmarks = landmarks
        self.embedding = embedding
    }
}

/// Inference output for a single photo or enrolment portrait.
///
/// JSON field names match Rust `PhotoInferenceResult` / `EnrolmentInferenceResult` verbatim.
public struct FaceInferenceOutput: Codable, Sendable, Equatable {
    public let modelId: String
    public let imageWidth: UInt32
    public let imageHeight: UInt32
    public let faces: [DetectedFaceResult]

    public init(
        modelId: String,
        imageWidth: UInt32,
        imageHeight: UInt32,
        faces: [DetectedFaceResult]
    ) {
        self.modelId = modelId
        self.imageWidth = imageWidth
        self.imageHeight = imageHeight
        self.faces = faces
    }
}
