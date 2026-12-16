import CoreML
import Dispatch
import Foundation
import os

/// Shared on-device CoreML face detection (`YuNet.mlpackage`) and 128-d embedding
/// (`SFace.mlpackage`) engine targeting both iOS 17+ and macOS 14+ (`ADR-0019`).
///
/// Actor-isolated on a dedicated `.utility` `DispatchSerialQueue` executor so
/// CoreML compilation, `ImageIO` decoding, and Neural Engine inference never
/// block `MainActor` or the Swift cooperative thread pool.
public actor CoreMLFaceEngine {
    private static let logger = Logger(subsystem: "com.cubby.lessonvault", category: "CubbyFaceCoreML")

    public nonisolated let modelId: String
    private let executorQueue: DispatchSerialQueue
    private let explicitModelsDirectory: URL?
    private let scoreThreshold: Float
    private let nmsThreshold: Float
    private let maxDecodeDimension: Int

    private var yunetModel: MLModel?
    private var sfaceModel: MLModel?

    public nonisolated var unownedExecutor: UnownedSerialExecutor {
        executorQueue.asUnownedSerialExecutor()
    }

    public init(
        modelsDirectory: URL? = nil,
        modelId: String = FaceModelConstants.modelId,
        scoreThreshold: Float = FaceModelConstants.defaultScoreThreshold,
        nmsThreshold: Float = FaceModelConstants.defaultNmsThreshold,
        maxDecodeDimension: Int = FaceModelConstants.maxDecodeDimension
    ) {
        self.executorQueue = DispatchSerialQueue(label: "com.cubby.face-coreml", qos: .utility)
        self.explicitModelsDirectory = modelsDirectory
        self.modelId = modelId
        self.scoreThreshold = scoreThreshold
        self.nmsThreshold = nmsThreshold
        self.maxDecodeDimension = maxDecodeDimension
    }

    /// Detects and embeds all faces in a **Classroom Photo**.
    public func detectAndEmbedPhoto(at imageURL: URL) throws -> FaceInferenceOutput {
        try runPipeline(at: imageURL)
    }

    /// Detects and embeds candidate faces in a student enrolment portrait.
    public func detectAndEmbedEnrolment(at imageURL: URL) throws -> FaceInferenceOutput {
        try runPipeline(at: imageURL)
    }

    private func runPipeline(at imageURL: URL) throws -> FaceInferenceOutput {
        let decoded = try EXIFImageDecoder.decode(at: imageURL, maxDimension: maxDecodeDimension)
        let (yunet, sface) = try loadModelsIfNeeded()

        let rawDetections = try detectFaces(in: decoded, yunet: yunet)
        var results: [DetectedFaceResult] = []
        results.reserveCapacity(rawDetections.count)

        let scaleToOriginalX = Float(decoded.originalWidth) / Float(decoded.decodedWidth)
        let scaleToOriginalY = Float(decoded.originalHeight) / Float(decoded.decodedHeight)
        let invDecodedW = 1.0 / Double(decoded.decodedWidth)
        let invDecodedH = 1.0 / Double(decoded.decodedHeight)

        for det in rawDetections {
            guard let affine = FaceGeometry.alignTransformToTemplate(landmarks: det.landmarks),
                  let alignedRGB = FaceGeometry.warpAffineRGBBilinear(
                      srcRGB: decoded.rgbBytes,
                      srcWidth: decoded.decodedWidth,
                      srcHeight: decoded.decodedHeight,
                      affine: affine,
                      dstWidth: FaceModelConstants.sfaceInputSize,
                      dstHeight: FaceModelConstants.sfaceInputSize
                  )
            else {
                continue
            }

            let sharpness = FaceGeometry.laplacianVarianceRGB(
                rgb: alignedRGB,
                width: FaceModelConstants.sfaceInputSize,
                height: FaceModelConstants.sfaceInputSize
            )
            let frontal = FaceGeometry.isFrontalPose(landmarks: det.landmarks)
            let embedding = try extractEmbedding(alignedRGB: alignedRGB, sface: sface)

            let x1 = max(0.0, min(Double(det.x), Double(decoded.decodedWidth)))
            let y1 = max(0.0, min(Double(det.y), Double(decoded.decodedHeight)))
            let x2 = max(x1, min(Double(det.x + det.w), Double(decoded.decodedWidth)))
            let y2 = max(y1, min(Double(det.y + det.h), Double(decoded.decodedHeight)))
            let boxW = x2 - x1
            let boxH = y2 - y1
            guard boxW > 0.0, boxH > 0.0 else { continue }

            let normBox = NormalizedFaceBox(
                x: min(max(x1 * invDecodedW, 0.0), 1.0),
                y: min(max(y1 * invDecodedH, 0.0), 1.0),
                w: min(max(boxW * invDecodedW, 1e-6), 1.0),
                h: min(max(boxH * invDecodedH, 1e-6), 1.0)
            )
            let normLandmarks: [[Float]] = det.landmarks.map { pt in
                [
                    min(max(pt.x / Float(decoded.decodedWidth), 0.0), 1.0),
                    min(max(pt.y / Float(decoded.decodedHeight), 0.0), 1.0),
                ]
            }

            results.append(
                DetectedFaceResult(
                    faceBox: normBox,
                    pixelWidth: det.w * scaleToOriginalX,
                    pixelHeight: det.h * scaleToOriginalY,
                    score: det.score,
                    sharpness: sharpness,
                    frontal: frontal,
                    landmarks: normLandmarks,
                    embedding: embedding
                )
            )
        }

        results.sort { a, b in
            if a.score != b.score { return a.score > b.score }
            if a.faceBox.x != b.faceBox.x { return a.faceBox.x < b.faceBox.x }
            return a.faceBox.y < b.faceBox.y
        }

        return FaceInferenceOutput(
            modelId: modelId,
            imageWidth: UInt32(decoded.originalWidth),
            imageHeight: UInt32(decoded.originalHeight),
            faces: results
        )
    }

    // MARK: - Model Loading

    private func loadModelsIfNeeded() throws -> (MLModel, MLModel) {
        if let yunetModel, let sfaceModel {
            return (yunetModel, sfaceModel)
        }

        let modelsDir = try resolveModelsDirectory()
        let yunet = try loadSingleModel(named: "YuNet", in: modelsDir)
        let sface = try loadSingleModel(named: "SFace", in: modelsDir)
        self.yunetModel = yunet
        self.sfaceModel = sface
        Self.logger.info("Loaded CoreML face models (modelId=\(self.modelId, privacy: .public))")
        return (yunet, sface)
    }

    private static func directoryHasModels(_ dir: URL, fm: FileManager) -> Bool {
        let hasYuNet = fm.fileExists(atPath: dir.appendingPathComponent("YuNet.mlmodelc").path)
            || fm.fileExists(atPath: dir.appendingPathComponent("YuNet.mlpackage").path)
        let hasSFace = fm.fileExists(atPath: dir.appendingPathComponent("SFace.mlmodelc").path)
            || fm.fileExists(atPath: dir.appendingPathComponent("SFace.mlpackage").path)
        return hasYuNet && hasSFace
    }

    internal static func resolveModelsDirectory(
        explicitModelsDirectory: URL?,
        mainBundle: Bundle = .main,
        moduleModelsDirectory: () -> URL? = { Bundle.module.url(forResource: "Models", withExtension: nil) }
    ) throws -> URL {
        let fm = FileManager.default
        if let explicitModelsDirectory, directoryHasModels(explicitModelsDirectory, fm: fm) {
            return explicitModelsDirectory
        }
        let mainCandidates = [
            mainBundle.url(forResource: "Models", withExtension: nil),
            mainBundle.resourceURL,
        ].compactMap { $0 }
        for dir in mainCandidates where directoryHasModels(dir, fm: fm) {
            return dir
        }
        if let bundled = moduleModelsDirectory(), directoryHasModels(bundled, fm: fm) {
            return bundled
        }
        throw FaceCoreMLError.modelNotFound(
            "Unable to locate bundled YuNet and SFace CoreML models."
        )
    }

    private func resolveModelsDirectory() throws -> URL {
        try Self.resolveModelsDirectory(explicitModelsDirectory: explicitModelsDirectory)
    }

    private func loadSingleModel(named baseName: String, in directory: URL) throws -> MLModel {
        let fm = FileManager.default
        let compiledURL = directory.appendingPathComponent("\(baseName).mlmodelc")
        let packageURL = directory.appendingPathComponent("\(baseName).mlpackage")

        let config = MLModelConfiguration()
        config.computeUnits = .all

        if fm.fileExists(atPath: compiledURL.path) {
            do {
                return try MLModel(contentsOf: compiledURL, configuration: config)
            } catch {
                throw FaceCoreMLError.modelLoadFailed(
                    "Failed loading compiled \(baseName).mlmodelc: \(error.localizedDescription)"
                )
            }
        }

        guard fm.fileExists(atPath: packageURL.path) else {
            throw FaceCoreMLError.modelNotFound("Missing \(baseName).mlpackage in \(directory.path)")
        }

        let cachedCompiledURL = compiledCacheURL(for: baseName)
        if fm.fileExists(atPath: cachedCompiledURL.path) {
            if let cached = try? MLModel(contentsOf: cachedCompiledURL, configuration: config) {
                return cached
            }
            try? fm.removeItem(at: cachedCompiledURL)
        }

        do {
            let tempCompiled = try MLModel.compileModel(at: packageURL)
            let cacheParent = cachedCompiledURL.deletingLastPathComponent()
            try? fm.createDirectory(at: cacheParent, withIntermediateDirectories: true)
            let stagingURL = cacheParent.appendingPathComponent(
                "\(baseName)-\(UUID().uuidString).mlmodelc",
                isDirectory: true
            )
            if (try? fm.copyItem(at: tempCompiled, to: stagingURL)) != nil {
                do {
                    try fm.moveItem(at: stagingURL, to: cachedCompiledURL)
                    try? fm.removeItem(at: tempCompiled)
                    return try MLModel(contentsOf: cachedCompiledURL, configuration: config)
                } catch {
                    try? fm.removeItem(at: stagingURL)
                    if let raced = try? MLModel(contentsOf: cachedCompiledURL, configuration: config) {
                        try? fm.removeItem(at: tempCompiled)
                        return raced
                    }
                }
            }
            return try MLModel(contentsOf: tempCompiled, configuration: config)
        } catch {
            throw FaceCoreMLError.modelLoadFailed(
                "Failed compiling/loading \(baseName).mlpackage: \(error.localizedDescription)"
            )
        }
    }

    private func compiledCacheURL(for baseName: String) -> URL {
        let safeModelId = modelId.replacingOccurrences(of: "/", with: "_")
        return FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-coreml-cache-\(safeModelId)", isDirectory: true)
            .appendingPathComponent("\(baseName).mlmodelc", isDirectory: true)
    }

    // MARK: - YuNet Detection

    private struct RawDetection {
        let x: Float
        let y: Float
        let w: Float
        let h: Float
        let score: Float
        let landmarks: [FaceGeometry.Point2D]
    }

    private func detectFaces(in image: DecodedFaceImage, yunet: MLModel) throws -> [RawDetection] {
        let inputSize = FaceModelConstants.yunetInputSize
        let scale = min(
            Float(inputSize) / Float(image.decodedWidth),
            Float(inputSize) / Float(image.decodedHeight)
        )
        let scaledW = max(1, min(inputSize, Int((Float(image.decodedWidth) * scale).rounded())))
        let scaledH = max(1, min(inputSize, Int((Float(image.decodedHeight) * scale).rounded())))

        // Build [1, 3, 640, 640] BGR float32 [0, 255] letterboxed input (top-left anchored, zero-padded).
        let inputArray: MLMultiArray
        do {
            inputArray = try MLMultiArray(
                shape: [1, 3, NSNumber(value: inputSize), NSNumber(value: inputSize)],
                dataType: .float32
            )
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "Failed allocating YuNet input tensor: \(error.localizedDescription)"
            )
        }

        let sC = inputArray.strides[1].intValue
        let sH = inputArray.strides[2].intValue
        let sW = inputArray.strides[3].intValue
        let ptr = inputArray.dataPointer.bindMemory(
            to: Float.self,
            capacity: max(inputArray.strides[0].intValue, 3 * sC)
        )
        for c in 0..<3 {
            let cBase = c * sC
            for y in 0..<inputSize {
                let rowBase = cBase + y * sH
                for x in 0..<inputSize {
                    ptr[rowBase + x * sW] = 0.0
                }
            }
        }

        let srcW = image.decodedWidth
        let srcH = image.decodedHeight
        let srcRGB = image.rgbBytes
        let invScaleX = Float(srcW) / Float(scaledW)
        let invScaleY = Float(srcH) / Float(scaledH)

        for dy in 0..<scaledH {
            let sy = min(max((Float(dy) + 0.5) * invScaleY - 0.5, 0.0), Float(srcH - 1))
            let y0 = Int(floor(sy))
            let y1 = min(y0 + 1, srcH - 1)
            let fy = sy - Float(y0)
            let rowOffset = dy * sH

            for dx in 0..<scaledW {
                let sx = min(max((Float(dx) + 0.5) * invScaleX - 0.5, 0.0), Float(srcW - 1))
                let x0 = Int(floor(sx))
                let x1 = min(x0 + 1, srcW - 1)
                let fx = sx - Float(x0)

                let w00 = (1.0 - fx) * (1.0 - fy)
                let w10 = fx * (1.0 - fy)
                let w01 = (1.0 - fx) * fy
                let w11 = fx * fy

                let i00 = (y0 * srcW + x0) * 3
                let i10 = (y0 * srcW + x1) * 3
                let i01 = (y1 * srcW + x0) * 3
                let i11 = (y1 * srcW + x1) * 3

                let r = w00 * Float(srcRGB[i00]) + w10 * Float(srcRGB[i10])
                    + w01 * Float(srcRGB[i01]) + w11 * Float(srcRGB[i11])
                let g = w00 * Float(srcRGB[i00 + 1]) + w10 * Float(srcRGB[i10 + 1])
                    + w01 * Float(srcRGB[i01 + 1]) + w11 * Float(srcRGB[i11 + 1])
                let b = w00 * Float(srcRGB[i00 + 2]) + w10 * Float(srcRGB[i10 + 2])
                    + w01 * Float(srcRGB[i01 + 2]) + w11 * Float(srcRGB[i11 + 2])

                let dstPos = rowOffset + dx * sW
                // YuNet expects BGR channel order in [0, 255].
                ptr[dstPos] = b
                ptr[sC + dstPos] = g
                ptr[2 * sC + dstPos] = r
            }
        }

        let outputProvider: MLFeatureProvider
        do {
            let inputProvider = try MLDictionaryFeatureProvider(dictionary: ["input": inputArray])
            outputProvider = try yunet.prediction(from: inputProvider)
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "YuNet prediction failed: \(error.localizedDescription)"
            )
        }

        var candidates: [RawDetection] = []
        let strides = [8, 16, 32]
        let unscaleX = Float(srcW) / Float(scaledW)
        let unscaleY = Float(srcH) / Float(scaledH)

        for stride in strides {
            guard let clsArr = outputProvider.featureValue(for: "cls_\(stride)")?.multiArrayValue,
                  let objArr = outputProvider.featureValue(for: "obj_\(stride)")?.multiArrayValue,
                  let bboxArr = outputProvider.featureValue(for: "bbox_\(stride)")?.multiArrayValue,
                  let kpsArr = outputProvider.featureValue(for: "kps_\(stride)")?.multiArrayValue
            else {
                throw FaceCoreMLError.inferenceFailed(
                    "YuNet output missing stride-\(stride) tensors."
                )
            }

            let cls = Self.readFloats(clsArr)
            let obj = Self.readFloats(objArr)
            let bbox = Self.readFloats(bboxArr)
            let kps = Self.readFloats(kpsArr)

            let cols = inputSize / stride
            let rows = inputSize / stride
            let fStride = Float(stride)

            for r in 0..<rows {
                for c in 0..<cols {
                    let idx = r * cols + c
                    let clsScore = min(max(cls[idx], 0.0), 1.0)
                    let objScore = min(max(obj[idx], 0.0), 1.0)
                    let score = sqrt(clsScore * objScore)
                    if score < scoreThreshold { continue }

                    let bBase = idx * 4
                    let cx = (Float(c) + bbox[bBase]) * fStride
                    let cy = (Float(r) + bbox[bBase + 1]) * fStride
                    let bw = exp(bbox[bBase + 2]) * fStride
                    let bh = exp(bbox[bBase + 3]) * fStride
                    guard bw.isFinite, bh.isFinite, bw > 1.0, bh > 1.0 else { continue }

                    let x1 = (cx - 0.5 * bw) * unscaleX
                    let y1 = (cy - 0.5 * bh) * unscaleY
                    let w = bw * unscaleX
                    let h = bh * unscaleY

                    let kBase = idx * 10
                    var landmarks: [FaceGeometry.Point2D] = []
                    landmarks.reserveCapacity(5)
                    for k in 0..<5 {
                        let lx = (kps[kBase + 2 * k] + Float(c)) * fStride * unscaleX
                        let ly = (kps[kBase + 2 * k + 1] + Float(r)) * fStride * unscaleY
                        landmarks.append(FaceGeometry.Point2D(x: lx, y: ly))
                    }

                    candidates.append(
                        RawDetection(x: x1, y: y1, w: w, h: h, score: score, landmarks: landmarks)
                    )
                }
            }
        }

        return applyNMS(candidates, threshold: nmsThreshold)
    }

    private func applyNMS(_ detections: [RawDetection], threshold: Float) -> [RawDetection] {
        guard !detections.isEmpty else { return [] }
        let sorted = detections.sorted { $0.score > $1.score }
        var kept: [RawDetection] = []
        kept.reserveCapacity(min(sorted.count, 32))

        for candidate in sorted {
            let candBox = NormalizedFaceBox(
                x: Double(candidate.x),
                y: Double(candidate.y),
                w: Double(candidate.w),
                h: Double(candidate.h)
            )
            let overlaps = kept.contains { existing in
                let existBox = NormalizedFaceBox(
                    x: Double(existing.x),
                    y: Double(existing.y),
                    w: Double(existing.w),
                    h: Double(existing.h)
                )
                return FaceGeometry.bboxIoU(candBox, existBox) > Double(threshold)
            }
            if !overlaps {
                kept.append(candidate)
            }
        }
        return kept
    }

    // MARK: - SFace Embedding

    private func extractEmbedding(alignedRGB: [UInt8], sface: MLModel) throws -> [Float] {
        let side = FaceModelConstants.sfaceInputSize
        let planeSize = side * side
        guard alignedRGB.count >= planeSize * 3 else {
            throw FaceCoreMLError.inferenceFailed("Aligned face RGB buffer has invalid length.")
        }

        let inputArray: MLMultiArray
        do {
            inputArray = try MLMultiArray(
                shape: [1, 3, NSNumber(value: side), NSNumber(value: side)],
                dataType: .float32
            )
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "Failed allocating SFace input tensor: \(error.localizedDescription)"
            )
        }

        let sC = inputArray.strides[1].intValue
        let sH = inputArray.strides[2].intValue
        let sW = inputArray.strides[3].intValue
        let ptr = inputArray.dataPointer.bindMemory(
            to: Float.self,
            capacity: max(inputArray.strides[0].intValue, 3 * sC)
        )
        // SFace expects RGB float32 [0, 255] (its first graph nodes apply (x - 127.5) / 128.0).
        for y in 0..<side {
            let yOff = y * sH
            let srcRow = y * side
            for x in 0..<side {
                let dst = yOff + x * sW
                let src = (srcRow + x) * 3
                ptr[dst] = Float(alignedRGB[src])
                ptr[sC + dst] = Float(alignedRGB[src + 1])
                ptr[2 * sC + dst] = Float(alignedRGB[src + 2])
            }
        }

        let outputProvider: MLFeatureProvider
        do {
            let inputProvider = try MLDictionaryFeatureProvider(dictionary: ["data": inputArray])
            outputProvider = try sface.prediction(from: inputProvider)
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "SFace prediction failed: \(error.localizedDescription)"
            )
        }

        guard let embArray = outputProvider.featureValue(for: "embedding")?.multiArrayValue
            ?? outputProvider.featureValue(for: "fc1")?.multiArrayValue
        else {
            throw FaceCoreMLError.inferenceFailed("SFace output missing 'embedding' tensor.")
        }

        let raw = Self.readFloats(embArray)
        guard raw.count == FaceModelConstants.embeddingDim,
              let normalized = FaceGeometry.l2Normalize(raw)
        else {
            throw FaceCoreMLError.inferenceFailed(
                "SFace produced invalid embedding (count=\(raw.count))."
            )
        }
        return normalized
    }

    /// Unpacks an `MLMultiArray` into a contiguous row-major `[Float]` buffer while respecting
    /// `array.strides` (CoreML IOSurface-backed outputs such as YuNet `kps_*` pad inner dimensions
    /// to 64-byte alignment, e.g. `shape=[1, N, 10]` with `strides=[N*16, 16, 1]`).
    internal static func readFloats(_ array: MLMultiArray) -> [Float] {
        let count = array.count
        guard count > 0 else { return [] }

        let shape = array.shape.map(\.intValue)
        let strides = array.strides.map(\.intValue)
        guard shape.count == strides.count, !shape.isEmpty else {
            return (0..<count).map { array[$0].floatValue }
        }

        // Fast path when memory is tightly packed in row-major order.
        var isContiguous = true
        var expectedStride = 1
        for d in stride(from: shape.count - 1, through: 0, by: -1) {
            if shape[d] > 1 && strides[d] != expectedStride {
                isContiguous = false
                break
            }
            expectedStride *= shape[d]
        }

        var out = [Float](repeating: 0.0, count: count)
        if isContiguous {
            switch array.dataType {
            case .float32:
                let ptr = array.dataPointer.bindMemory(to: Float.self, capacity: count)
                for i in 0..<count { out[i] = ptr[i] }
            case .float16:
                let ptr = array.dataPointer.bindMemory(to: Float16.self, capacity: count)
                for i in 0..<count { out[i] = Float(ptr[i]) }
            case .double:
                let ptr = array.dataPointer.bindMemory(to: Double.self, capacity: count)
                for i in 0..<count { out[i] = Float(ptr[i]) }
            default:
                for i in 0..<count { out[i] = array[i].floatValue }
            }
            return out
        }

        // Stride-aware N-D unpacking for padded buffers.
        let rank = shape.count
        let innerLen = shape[rank - 1]
        let innerStride = strides[rank - 1]
        let outerCount = count / innerLen
        var maxOffset = 0
        for d in 0..<rank {
            maxOffset += max(shape[d] - 1, 0) * strides[d]
        }
        let bufferCapacity = maxOffset + 1

        var coords = [Int](repeating: 0, count: max(rank - 1, 0))
        func unpack(_ readElement: (Int) -> Float) {
            for outer in 0..<outerCount {
                var baseOffset = 0
                for d in 0..<coords.count {
                    baseOffset += coords[d] * strides[d]
                }
                let outBase = outer * innerLen
                for i in 0..<innerLen {
                    out[outBase + i] = readElement(baseOffset + i * innerStride)
                }
                for d in stride(from: coords.count - 1, through: 0, by: -1) {
                    coords[d] += 1
                    if coords[d] < shape[d] {
                        break
                    }
                    coords[d] = 0
                }
            }
        }

        switch array.dataType {
        case .float32:
            let ptr = array.dataPointer.bindMemory(to: Float.self, capacity: bufferCapacity)
            unpack { ptr[$0] }
        case .float16:
            let ptr = array.dataPointer.bindMemory(to: Float16.self, capacity: bufferCapacity)
            unpack { Float(ptr[$0]) }
        case .double:
            let ptr = array.dataPointer.bindMemory(to: Double.self, capacity: bufferCapacity)
            unpack { Float(ptr[$0]) }
        default:
            for i in 0..<count { out[i] = array[i].floatValue }
        }
        return out
    }
}
