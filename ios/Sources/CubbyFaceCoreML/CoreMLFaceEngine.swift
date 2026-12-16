import Accelerate
import CoreML
import Dispatch
import Foundation
import os

/// Shared on-device CoreML face detection (`YuNet.mlpackage`) and 128-d embedding
/// (`SFace.mlpackage`) engine targeting both iOS 17+ and macOS 14+ (`ADR-0019`).
///
/// Actor-isolated on a dedicated `.userInitiated` `DispatchSerialQueue` executor so
/// CoreML compilation, `ImageIO` decoding, and Neural Engine inference run on
/// Performance cores without blocking `MainActor` or the Swift cooperative thread pool.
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

    // Reusable buffers to avoid multi-megabyte per-photo / per-face allocations.
    private var reusableYunetInput: MLMultiArray?
    private var reusableSfaceInputs: [MLMultiArray] = []
    private var yunetScaledRGBA: [UInt8] = []
    private var yunetPlaneR: [UInt8] = []
    private var yunetPlaneG: [UInt8] = []
    private var yunetPlaneB: [UInt8] = []
    private var yunetPlaneA: [UInt8] = []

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
        self.executorQueue = DispatchSerialQueue(label: "com.cubby.face-coreml", qos: .userInitiated)
        self.explicitModelsDirectory = modelsDirectory
        self.modelId = modelId
        self.scoreThreshold = scoreThreshold
        self.nmsThreshold = nmsThreshold
        self.maxDecodeDimension = maxDecodeDimension
    }

    /// Detects and embeds all faces in a **Classroom Photo**.
    public func detectAndEmbedPhoto(at imageURL: URL) throws -> FaceInferenceOutput {
        let decoded = try EXIFImageDecoder.decodeRGBA(at: imageURL, maxDimension: maxDecodeDimension)
        return try runPipeline(on: decoded)
    }

    /// Detects and embeds all faces in a pre-decoded **Classroom Photo** (used when
    /// overlapping `ImageIO` decoding of photo N+1 with CoreML inference on photo N).
    public func detectAndEmbedPhoto(prefetched: PrefetchedFaceImage) throws -> FaceInferenceOutput {
        try runPipeline(on: prefetched)
    }

    /// Detects and embeds candidate faces in a student enrolment portrait.
    public func detectAndEmbedEnrolment(at imageURL: URL) throws -> FaceInferenceOutput {
        let decoded = try EXIFImageDecoder.decodeRGBA(at: imageURL, maxDimension: maxDecodeDimension)
        return try runPipeline(on: decoded)
    }

    private struct PreparedFace {
        let faceBox: NormalizedFaceBox
        let pixelWidth: Float
        let pixelHeight: Float
        let score: Float
        let sharpness: Float
        let frontal: Bool
        let landmarks: [[Float]]
        let alignedRGB: [UInt8]
    }

    private func runPipeline(on decoded: PrefetchedFaceImage) throws -> FaceInferenceOutput {
        let (yunet, sface) = try loadModelsIfNeeded()

        let rawDetections = try detectFaces(in: decoded, yunet: yunet)
        guard !rawDetections.isEmpty else {
            return FaceInferenceOutput(
                modelId: modelId,
                imageWidth: UInt32(decoded.originalWidth),
                imageHeight: UInt32(decoded.originalHeight),
                faces: []
            )
        }

        var prepared: [PreparedFace] = []
        prepared.reserveCapacity(rawDetections.count)

        let scaleToOriginalX = Float(decoded.originalWidth) / Float(decoded.decodedWidth)
        let scaleToOriginalY = Float(decoded.originalHeight) / Float(decoded.decodedHeight)
        let invDecodedW = 1.0 / Double(decoded.decodedWidth)
        let invDecodedH = 1.0 / Double(decoded.decodedHeight)

        for det in rawDetections {
            let x1 = max(0.0, min(Double(det.x), Double(decoded.decodedWidth)))
            let y1 = max(0.0, min(Double(det.y), Double(decoded.decodedHeight)))
            let x2 = max(x1, min(Double(det.x + det.w), Double(decoded.decodedWidth)))
            let y2 = max(y1, min(Double(det.y + det.h), Double(decoded.decodedHeight)))
            let boxW = x2 - x1
            let boxH = y2 - y1
            guard boxW > 0.0, boxH > 0.0 else { continue }

            guard let affine = FaceGeometry.alignTransformToTemplate(landmarks: det.landmarks),
                  let alignedRGB = FaceGeometry.warpAffineRGBABilinear(
                      srcRGBA: decoded.rgbaBytes,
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

            prepared.append(
                PreparedFace(
                    faceBox: normBox,
                    pixelWidth: det.w * scaleToOriginalX,
                    pixelHeight: det.h * scaleToOriginalY,
                    score: det.score,
                    sharpness: sharpness,
                    frontal: frontal,
                    landmarks: normLandmarks,
                    alignedRGB: alignedRGB
                )
            )
        }

        guard !prepared.isEmpty else {
            return FaceInferenceOutput(
                modelId: modelId,
                imageWidth: UInt32(decoded.originalWidth),
                imageHeight: UInt32(decoded.originalHeight),
                faces: []
            )
        }

        let embeddings = try extractEmbeddingsBatch(
            alignedCrops: prepared.map(\.alignedRGB),
            sface: sface
        )

        var results: [DetectedFaceResult] = []
        results.reserveCapacity(prepared.count)
        for (face, embedding) in zip(prepared, embeddings) {
            results.append(
                DetectedFaceResult(
                    faceBox: face.faceBox,
                    pixelWidth: face.pixelWidth,
                    pixelHeight: face.pixelHeight,
                    score: face.score,
                    sharpness: face.sharpness,
                    frontal: face.frontal,
                    landmarks: face.landmarks,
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
        let baseDir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return baseDir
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

    private func obtainYunetInputArray(inputSize: Int) throws -> MLMultiArray {
        if let existing = reusableYunetInput {
            return existing
        }
        do {
            let array = try MLMultiArray(
                shape: [1, 3, NSNumber(value: inputSize), NSNumber(value: inputSize)],
                dataType: .float32
            )
            reusableYunetInput = array
            return array
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "Failed allocating YuNet input tensor: \(error.localizedDescription)"
            )
        }
    }

    private func detectFaces(in image: PrefetchedFaceImage, yunet: MLModel) throws -> [RawDetection] {
        let inputSize = FaceModelConstants.yunetInputSize
        let scale = min(
            Float(inputSize) / Float(image.decodedWidth),
            Float(inputSize) / Float(image.decodedHeight)
        )
        let scaledW = max(1, min(inputSize, Int((Float(image.decodedWidth) * scale).rounded())))
        let scaledH = max(1, min(inputSize, Int((Float(image.decodedHeight) * scale).rounded())))

        // Build [1, 3, 640, 640] BGR float32 [0, 255] letterboxed input (top-left anchored, zero-padded).
        let inputArray = try obtainYunetInputArray(inputSize: inputSize)

        let sC = inputArray.strides[1].intValue
        let sH = inputArray.strides[2].intValue
        let sW = inputArray.strides[3].intValue
        let totalCapacity = max(inputArray.strides[0].intValue, 3 * sC)
        let ptr = inputArray.dataPointer.bindMemory(to: Float.self, capacity: totalCapacity)

        // Zero letterbox padding (or entire tensor via fast memset when letterboxed).
        if scaledW < inputSize || scaledH < inputSize {
            if sW == 1 && sH == inputSize && sC == inputSize * inputSize {
                memset(ptr, 0, totalCapacity * MemoryLayout<Float>.stride)
            } else {
                for c in 0..<3 {
                    let cBase = c * sC
                    if scaledW < inputSize {
                        for y in 0..<scaledH {
                            let rowBase = cBase + y * sH
                            for x in scaledW..<inputSize {
                                ptr[rowBase + x * sW] = 0.0
                            }
                        }
                    }
                    if scaledH < inputSize {
                        for y in scaledH..<inputSize {
                            let rowBase = cBase + y * sH
                            for x in 0..<inputSize {
                                ptr[rowBase + x * sW] = 0.0
                            }
                        }
                    }
                }
            }
        }

        let srcW = image.decodedWidth
        let srcH = image.decodedHeight
        let scaledPixels = scaledW * scaledH
        if yunetScaledRGBA.count < scaledPixels * 4 {
            yunetScaledRGBA = [UInt8](repeating: 0, count: scaledPixels * 4)
        }

        // Hardware-vectorized resize via vImageScale_ARGB8888 (channel-order agnostic).
        image.rgbaBytes.withUnsafeBytes { srcRaw in
            yunetScaledRGBA.withUnsafeMutableBytes { dstRaw in
                guard let srcPtr = srcRaw.baseAddress, let dstPtr = dstRaw.baseAddress else { return }
                var srcBuf = vImage_Buffer(
                    data: UnsafeMutableRawPointer(mutating: srcPtr),
                    height: vImagePixelCount(srcH),
                    width: vImagePixelCount(srcW),
                    rowBytes: srcW * 4
                )
                var dstBuf = vImage_Buffer(
                    data: dstPtr,
                    height: vImagePixelCount(scaledH),
                    width: vImagePixelCount(scaledW),
                    rowBytes: scaledW * 4
                )
                vImageScale_ARGB8888(&srcBuf, &dstBuf, nil, vImage_Flags(kvImageNoFlags))
            }
        }

        // Deinterleave RGBA -> planar R, G, B, A and convert to float32 [B, G, R] via vImage.
        if sW == 1 {
            if yunetPlaneR.count < scaledPixels {
                yunetPlaneR = [UInt8](repeating: 0, count: scaledPixels)
                yunetPlaneG = [UInt8](repeating: 0, count: scaledPixels)
                yunetPlaneB = [UInt8](repeating: 0, count: scaledPixels)
                yunetPlaneA = [UInt8](repeating: 0, count: scaledPixels)
            }
            Self.convertScaledRGBAToPlanarBGRFloat(
                scaledRGBA: yunetScaledRGBA,
                planeR: &yunetPlaneR,
                planeG: &yunetPlaneG,
                planeB: &yunetPlaneB,
                planeA: &yunetPlaneA,
                scaledW: scaledW,
                scaledH: scaledH,
                dstArray: inputArray,
                sC: sC,
                sH: sH
            )
        } else {
            Self.copyScaledRGBAToStridedBGRFloat(
                scaledRGBA: yunetScaledRGBA,
                scaledW: scaledW,
                scaledH: scaledH,
                dstArray: inputArray,
                sC: sC,
                sH: sH,
                sW: sW
            )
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
            let bboxReader = StridedRowReader(bboxArr, expectedCols: 4)
            let kpsReader = StridedRowReader(kpsArr, expectedCols: 10)

            let cols = inputSize / stride
            let rows = inputSize / stride
            let fStride = Float(stride)

            for r in 0..<rows {
                let rowBase = r * cols
                for c in 0..<cols {
                    let idx = rowBase + c
                    let clsScore = min(max(cls[idx], 0.0), 1.0)
                    let objScore = min(max(obj[idx], 0.0), 1.0)
                    let score = sqrt(clsScore * objScore)
                    if score < scoreThreshold { continue }

                    let bx = bboxReader.value(row: idx, col: 0)
                    let by = bboxReader.value(row: idx, col: 1)
                    let bwRaw = bboxReader.value(row: idx, col: 2)
                    let bhRaw = bboxReader.value(row: idx, col: 3)

                    let cx = (Float(c) + bx) * fStride
                    let cy = (Float(r) + by) * fStride
                    let bw = exp(bwRaw) * fStride
                    let bh = exp(bhRaw) * fStride
                    guard bw.isFinite, bh.isFinite, bw > 1.0, bh > 1.0 else { continue }

                    let x1 = (cx - 0.5 * bw) * unscaleX
                    let y1 = (cy - 0.5 * bh) * unscaleY
                    let w = bw * unscaleX
                    let h = bh * unscaleY

                    var landmarks: [FaceGeometry.Point2D] = []
                    landmarks.reserveCapacity(5)
                    for k in 0..<5 {
                        let lx = (kpsReader.value(row: idx, col: 2 * k) + Float(c)) * fStride * unscaleX
                        let ly = (kpsReader.value(row: idx, col: 2 * k + 1) + Float(r)) * fStride * unscaleY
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

    private nonisolated static func convertScaledRGBAToPlanarBGRFloat(
        scaledRGBA: [UInt8],
        planeR: inout [UInt8],
        planeG: inout [UInt8],
        planeB: inout [UInt8],
        planeA: inout [UInt8],
        scaledW: Int,
        scaledH: Int,
        dstArray: MLMultiArray,
        sC: Int,
        sH: Int
    ) {
        let totalCapacity = max(dstArray.strides[0].intValue, 3 * sC)
        let ptr = dstArray.dataPointer.bindMemory(to: Float.self, capacity: totalCapacity)
        let floatRowBytes = sH * MemoryLayout<Float>.stride

        scaledRGBA.withUnsafeBytes { srcRaw in
            planeR.withUnsafeMutableBytes { rRaw in
                planeG.withUnsafeMutableBytes { gRaw in
                    planeB.withUnsafeMutableBytes { bRaw in
                        planeA.withUnsafeMutableBytes { aRaw in
                            guard let srcPtr = srcRaw.baseAddress,
                                  let rPtr = rRaw.baseAddress,
                                  let gPtr = gRaw.baseAddress,
                                  let bPtr = bRaw.baseAddress,
                                  let aPtr = aRaw.baseAddress
                            else { return }

                            var srcBuf = vImage_Buffer(
                                data: UnsafeMutableRawPointer(mutating: srcPtr),
                                height: vImagePixelCount(scaledH),
                                width: vImagePixelCount(scaledW),
                                rowBytes: scaledW * 4
                            )
                            var rBuf = vImage_Buffer(data: rPtr, height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: scaledW)
                            var gBuf = vImage_Buffer(data: gPtr, height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: scaledW)
                            var bBuf = vImage_Buffer(data: bPtr, height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: scaledW)
                            var aBuf = vImage_Buffer(data: aPtr, height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: scaledW)

                            vImageConvert_ARGB8888toPlanar8(&srcBuf, &rBuf, &gBuf, &bBuf, &aBuf, vImage_Flags(kvImageNoFlags))

                            // YuNet expects BGR channel order in [0, 255].
                            var dstB = vImage_Buffer(data: UnsafeMutableRawPointer(ptr), height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: floatRowBytes)
                            var dstG = vImage_Buffer(data: UnsafeMutableRawPointer(ptr.advanced(by: sC)), height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: floatRowBytes)
                            var dstR = vImage_Buffer(data: UnsafeMutableRawPointer(ptr.advanced(by: 2 * sC)), height: vImagePixelCount(scaledH), width: vImagePixelCount(scaledW), rowBytes: floatRowBytes)

                            vImageConvert_Planar8toPlanarF(&bBuf, &dstB, 255.0, 0.0, vImage_Flags(kvImageNoFlags))
                            vImageConvert_Planar8toPlanarF(&gBuf, &dstG, 255.0, 0.0, vImage_Flags(kvImageNoFlags))
                            vImageConvert_Planar8toPlanarF(&rBuf, &dstR, 255.0, 0.0, vImage_Flags(kvImageNoFlags))
                        }
                    }
                }
            }
        }
    }

    private nonisolated static func copyScaledRGBAToStridedBGRFloat(
        scaledRGBA: [UInt8],
        scaledW: Int,
        scaledH: Int,
        dstArray: MLMultiArray,
        sC: Int,
        sH: Int,
        sW: Int
    ) {
        let totalCapacity = max(dstArray.strides[0].intValue, 3 * sC)
        let ptr = dstArray.dataPointer.bindMemory(to: Float.self, capacity: totalCapacity)
        scaledRGBA.withUnsafeBufferPointer { srcBuf in
            guard let srcPtr = srcBuf.baseAddress else { return }
            for dy in 0..<scaledH {
                let rowOffset = dy * sH
                let srcRowBase = dy * scaledW * 4
                for dx in 0..<scaledW {
                    let sIdx = srcRowBase + dx * 4
                    let dstPos = rowOffset + dx * sW
                    ptr[dstPos] = Float(srcPtr[sIdx + 2])
                    ptr[sC + dstPos] = Float(srcPtr[sIdx + 1])
                    ptr[2 * sC + dstPos] = Float(srcPtr[sIdx])
                }
            }
        }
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

    // MARK: - SFace Embedding (Batched)

    private func obtainSfaceInputArrays(count: Int, side: Int) throws -> [MLMultiArray] {
        while reusableSfaceInputs.count < count {
            do {
                let array = try MLMultiArray(
                    shape: [1, 3, NSNumber(value: side), NSNumber(value: side)],
                    dataType: .float32
                )
                reusableSfaceInputs.append(array)
            } catch {
                throw FaceCoreMLError.inferenceFailed(
                    "Failed allocating SFace input tensor: \(error.localizedDescription)"
                )
            }
        }
        return Array(reusableSfaceInputs.prefix(count))
    }

    private func packAlignedFace(_ alignedRGB: [UInt8], into inputArray: MLMultiArray, side: Int) throws {
        let planeSize = side * side
        guard alignedRGB.count >= planeSize * 3 else {
            throw FaceCoreMLError.inferenceFailed("Aligned face RGB buffer has invalid length.")
        }

        let sC = inputArray.strides[1].intValue
        let sH = inputArray.strides[2].intValue
        let sW = inputArray.strides[3].intValue
        let ptr = inputArray.dataPointer.bindMemory(
            to: Float.self,
            capacity: max(inputArray.strides[0].intValue, 3 * sC)
        )
        // SFace expects RGB float32 [0, 255] (its first graph nodes apply (x - 127.5) / 128.0).
        alignedRGB.withUnsafeBufferPointer { srcBuf in
            guard let srcPtr = srcBuf.baseAddress else { return }
            let ptrG = ptr.advanced(by: sC)
            let ptrB = ptr.advanced(by: 2 * sC)
            if sW == 1 && sH == side {
                var srcIdx = 0
                for i in 0..<planeSize {
                    ptr[i] = Float(srcPtr[srcIdx])
                    ptrG[i] = Float(srcPtr[srcIdx + 1])
                    ptrB[i] = Float(srcPtr[srcIdx + 2])
                    srcIdx += 3
                }
            } else {
                var srcIdx = 0
                for y in 0..<side {
                    let yOff = y * sH
                    for x in 0..<side {
                        let dst = yOff + x * sW
                        ptr[dst] = Float(srcPtr[srcIdx])
                        ptrG[dst] = Float(srcPtr[srcIdx + 1])
                        ptrB[dst] = Float(srcPtr[srcIdx + 2])
                        srcIdx += 3
                    }
                }
            }
        }
    }

    private func decodeEmbedding(from outputProvider: MLFeatureProvider) throws -> [Float] {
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

    private func extractEmbeddingsBatch(alignedCrops: [[UInt8]], sface: MLModel) throws -> [[Float]] {
        guard !alignedCrops.isEmpty else { return [] }
        let side = FaceModelConstants.sfaceInputSize
        let inputArrays = try obtainSfaceInputArrays(count: alignedCrops.count, side: side)

        if alignedCrops.count == 1 {
            try packAlignedFace(alignedCrops[0], into: inputArrays[0], side: side)
            let outputProvider: MLFeatureProvider
            do {
                let inputProvider = try MLDictionaryFeatureProvider(dictionary: ["data": inputArrays[0]])
                outputProvider = try sface.prediction(from: inputProvider)
            } catch {
                throw FaceCoreMLError.inferenceFailed(
                    "SFace prediction failed: \(error.localizedDescription)"
                )
            }
            return [try decodeEmbedding(from: outputProvider)]
        }

        var providers: [MLFeatureProvider] = []
        providers.reserveCapacity(alignedCrops.count)
        for (crop, inputArray) in zip(alignedCrops, inputArrays) {
            try packAlignedFace(crop, into: inputArray, side: side)
            do {
                providers.append(try MLDictionaryFeatureProvider(dictionary: ["data": inputArray]))
            } catch {
                throw FaceCoreMLError.inferenceFailed(
                    "SFace batch provider setup failed: \(error.localizedDescription)"
                )
            }
        }

        let batchProvider = MLArrayBatchProvider(array: providers)
        let batchOutputs: MLBatchProvider
        do {
            batchOutputs = try sface.predictions(fromBatch: batchProvider)
        } catch {
            throw FaceCoreMLError.inferenceFailed(
                "SFace batch prediction failed: \(error.localizedDescription)"
            )
        }

        var embeddings: [[Float]] = []
        embeddings.reserveCapacity(alignedCrops.count)
        for idx in 0..<batchOutputs.count {
            embeddings.append(try decodeEmbedding(from: batchOutputs.features(at: idx)))
        }
        return embeddings
    }

    /// Lightweight strided row reader for 3-D CoreML output tensors `[1, N, C]` (such as YuNet
    /// `bbox_*` and `kps_*`) so we only read the ~5–50 cells that clear `scoreThreshold` instead
    /// of unpacking all ~117,600 floats on every photo.
    private struct StridedRowReader {
        let array: MLMultiArray
        let dataType: MLMultiArrayDataType
        let rowStride: Int
        let colStride: Int
        let fallbackToSubscript: Bool

        init(_ array: MLMultiArray, expectedCols: Int) {
            self.array = array
            self.dataType = array.dataType
            let shape = array.shape.map(\.intValue)
            let strides = array.strides.map(\.intValue)
            if shape.count == 3 && shape[0] == 1 && shape[2] == expectedCols && strides.count == 3 {
                self.rowStride = strides[1]
                self.colStride = strides[2]
                self.fallbackToSubscript = false
            } else if shape.count == 2 && shape[1] == expectedCols && strides.count == 2 {
                self.rowStride = strides[0]
                self.colStride = strides[1]
                self.fallbackToSubscript = false
            } else {
                self.rowStride = expectedCols
                self.colStride = 1
                self.fallbackToSubscript = true
            }
        }

        @inline(__always)
        func value(row: Int, col: Int) -> Float {
            if fallbackToSubscript {
                return array[row * rowStride + col].floatValue
            }
            let offset = row * rowStride + col * colStride
            switch dataType {
            case .float32:
                return array.dataPointer.assumingMemoryBound(to: Float.self)[offset]
            case .float16:
                return Float(array.dataPointer.assumingMemoryBound(to: Float16.self)[offset])
            case .double:
                return Float(array.dataPointer.assumingMemoryBound(to: Double.self)[offset])
            default:
                return array[row * rowStride + col].floatValue
            }
        }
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
