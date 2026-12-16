@testable import CubbyFaceCoreML
import CoreML
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

struct CubbyFaceCoreMLTests {
    private static let sharedEngine = CoreMLFaceEngine()

    private static func fixtureURL(_ filename: String) throws -> URL {
        let base = try #require(
            Bundle.module.url(forResource: "Fixtures", withExtension: nil),
            "Fixtures bundle directory must exist"
        )
        let fileURL = base.appendingPathComponent(filename)
        try #require(
            FileManager.default.fileExists(atPath: fileURL.path),
            "Missing fixture \(filename)"
        )
        return fileURL
    }

    @Test func detectsFrontalFaceProducesUnitEmbeddingAndSeparatesIdentities() async throws {
        let engine = Self.sharedEngine
        #expect(engine.modelId == FaceModelConstants.modelId)

        let a1URL = try Self.fixtureURL("person_a_1.jpg")
        let a2URL = try Self.fixtureURL("person_a_2.jpg")
        let b1URL = try Self.fixtureURL("person_b_1.jpg")

        let a1 = try await engine.detectAndEmbedPhoto(at: a1URL)
        let a2 = try await engine.detectAndEmbedPhoto(at: a2URL)
        let b1 = try await engine.detectAndEmbedPhoto(at: b1URL)

        let faceA1 = try #require(a1.faces.first, "Expected face in person_a_1.jpg")
        let faceA2 = try #require(a2.faces.first, "Expected face in person_a_2.jpg")
        let faceB1 = try #require(b1.faces.first, "Expected face in person_b_1.jpg")

        // Deterministic repeatability on identical input.
        let a1Repeat = try await engine.detectAndEmbedPhoto(at: a1URL)
        let faceA1Repeat = try #require(a1Repeat.faces.first)
        #expect(FaceGeometry.cosineSimilarity(faceA1.embedding, faceA1Repeat.embedding) > 0.9999)
        #expect(FaceGeometry.bboxIoU(faceA1.faceBox, faceA1Repeat.faceBox) > 0.999)

        // All embeddings must be 128-d L2-normalized unit vectors with strong frontal detection.
        for face in [faceA1, faceA2, faceB1] {
            #expect(face.embedding.count == FaceModelConstants.embeddingDim)
            let norm = sqrt(face.embedding.reduce(0.0) { $0 + Double($1) * Double($1) })
            #expect(abs(norm - 1.0) < 1e-4)
            #expect(face.score >= FaceModelConstants.minRefScore)
            #expect(face.frontal)
            #expect(face.landmarks.count == 5)
            #expect(face.faceBox.x >= 0.0 && face.faceBox.x <= 1.0)
            #expect(face.faceBox.y >= 0.0 && face.faceBox.y <= 1.0)
            #expect(face.faceBox.w > 0.0 && face.faceBox.w <= 1.0)
            #expect(face.faceBox.h > 0.0 && face.faceBox.h <= 1.0)
            #expect(face.pixelWidth >= FaceModelConstants.minRefWidth)
            #expect(face.sharpness >= FaceModelConstants.minRefSharpness)
        }

        // Same-person cosine similarity must significantly exceed different-person similarity.
        let samePerson = FaceGeometry.cosineSimilarity(faceA1.embedding, faceA2.embedding)
        let diffPerson1 = FaceGeometry.cosineSimilarity(faceA1.embedding, faceB1.embedding)
        let diffPerson2 = FaceGeometry.cosineSimilarity(faceA2.embedding, faceB1.embedding)

        #expect(samePerson > 0.35)
        #expect(samePerson > diffPerson1 + 0.25)
        #expect(samePerson > diffPerson2 + 0.25)
    }

    @Test func exifRotatedPortraitMatchesUprightBoxAndEmbedding() async throws {
        let engine = Self.sharedEngine
        let upright = try await engine.detectAndEmbedEnrolment(at: Self.fixtureURL("person_a_1.jpg"))
        let rotated = try await engine.detectAndEmbedEnrolment(at: Self.fixtureURL("person_a_1_exif_rot90.jpg"))

        #expect(upright.imageWidth == rotated.imageWidth)
        #expect(upright.imageHeight == rotated.imageHeight)

        let fUpright = try #require(upright.faces.first)
        let fRotated = try #require(rotated.faces.first)

        #expect(fRotated.frontal)
        #expect(FaceGeometry.bboxIoU(fUpright.faceBox, fRotated.faceBox) > 0.90)
        #expect(FaceGeometry.cosineSimilarity(fUpright.embedding, fRotated.embedding) > 0.98)
    }

    @Test func detectsMultipleFacesInGroupPhoto() async throws {
        let engine = Self.sharedEngine
        let group = try await engine.detectAndEmbedPhoto(at: Self.fixtureURL("group_two_faces.jpg"))
        #expect(group.faces.count == 2)

        let a1 = try #require((try await engine.detectAndEmbedPhoto(at: Self.fixtureURL("person_a_1.jpg"))).faces.first)
        let b1 = try #require((try await engine.detectAndEmbedPhoto(at: Self.fixtureURL("person_b_1.jpg"))).faces.first)

        let maxSimToA = group.faces.map { FaceGeometry.cosineSimilarity($0.embedding, a1.embedding) }.max() ?? -1
        let maxSimToB = group.faces.map { FaceGeometry.cosineSimilarity($0.embedding, b1.embedding) }.max() ?? -1
        #expect(maxSimToA > 0.90)
        #expect(maxSimToB > 0.90)
    }

    @Test func blurryAndUndersizedFixturesFailEnrolmentQualityGates() async throws {
        let engine = Self.sharedEngine

        let blurry = try await engine.detectAndEmbedEnrolment(at: Self.fixtureURL("person_a_1_blurry.jpg"))
        let blurryFace = try #require(blurry.faces.first, "Blurry face should still be detected so sharpness gate can explain why it failed")
        #expect(blurryFace.sharpness < FaceModelConstants.minRefSharpness)

        let small = try await engine.detectAndEmbedEnrolment(at: Self.fixtureURL("person_a_1_small.jpg"))
        let smallFace = try #require(small.faces.first, "Undersized face should still be detected so width gate can explain why it failed")
        #expect(smallFace.pixelWidth < FaceModelConstants.minRefWidth)
    }

    @Test func structuredUnreadableErrorsForMissingEmptyCorruptAndUnsupportedFiles() async throws {
        let engine = Self.sharedEngine
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-face-unreadable-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        // 1. Missing file
        let missingURL = tempDir.appendingPathComponent("does-not-exist.jpg")
        await #expect {
            _ = try await engine.detectAndEmbedPhoto(at: missingURL)
        } throws: { error in
            guard case FaceCoreMLError.unreadableImage(let code, _) = error else { return false }
            return code == .fileNotFound
        }

        // 2. Empty file
        let emptyURL = tempDir.appendingPathComponent("empty.jpg")
        try Data().write(to: emptyURL)
        await #expect {
            _ = try await engine.detectAndEmbedPhoto(at: emptyURL)
        } throws: { error in
            guard case FaceCoreMLError.unreadableImage(let code, _) = error else { return false }
            return code == .emptyImage
        }

        // 3. Corrupt JPEG bytes
        let corruptURL = tempDir.appendingPathComponent("corrupt.jpg")
        try Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xDE, 0xAD, 0xBE, 0xEF]).write(to: corruptURL)
        await #expect {
            _ = try await engine.detectAndEmbedPhoto(at: corruptURL)
        } throws: { error in
            guard case FaceCoreMLError.unreadableImage(let code, _) = error else { return false }
            return code == .corruptImage || code == .decodeFailed
        }

        // 4. Non-image text bytes
        let textURL = tempDir.appendingPathComponent("not-an-image.txt")
        try Data("hello classroom".utf8).write(to: textURL)
        await #expect {
            _ = try await engine.detectAndEmbedPhoto(at: textURL)
        } throws: { error in
            guard case FaceCoreMLError.unreadableImage(let code, _) = error else { return false }
            return code == .corruptImage || code == .unsupportedFormat
        }
    }

    @Test func alignmentTransformMatchesTemplateExactly() throws {
        // Construct landmarks scaled 2x and shifted by (30, 40) from FaceGeometry.template.
        let src = FaceGeometry.template.map { pt in
            FaceGeometry.Point2D(x: pt.x * 2.0 + 30.0, y: pt.y * 2.0 + 40.0)
        }
        let affine = try #require(FaceGeometry.alignTransformToTemplate(landmarks: src))
        for (s, expected) in zip(src, FaceGeometry.template) {
            let mapped = FaceGeometry.applyAffine(affine, to: s)
            #expect(abs(mapped.x - expected.x) < 1e-3)
            #expect(abs(mapped.y - expected.y) < 1e-3)
        }
    }

    @Test func decodesPNGWebPAndOptionalHEICAndPreservesOriginalPixelDimensionsUnderDownscaleCap() async throws {
        let jpegURL = try Self.fixtureURL("person_a_1.jpg")
        let webpURL = try Self.fixtureURL("person_a_1.webp")
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-face-formats-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        let src = try #require(CGImageSourceCreateWithURL(jpegURL as CFURL, nil))
        let cgImg = try #require(CGImageSourceCreateImageAtIndex(src, 0, nil))

        let pngURL = tempDir.appendingPathComponent("portrait.png")
        let pngDest = try #require(CGImageDestinationCreateWithURL(pngURL as CFURL, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(pngDest, cgImg, nil)
        #expect(CGImageDestinationFinalize(pngDest))

        let engine = Self.sharedEngine
        let jpegRes = try await engine.detectAndEmbedPhoto(at: jpegURL)
        let pngRes = try await engine.detectAndEmbedPhoto(at: pngURL)
        let webpRes = try await engine.detectAndEmbedPhoto(at: webpURL)

        let fJpeg = try #require(jpegRes.faces.first)
        let fPng = try #require(pngRes.faces.first)
        let fWebp = try #require(webpRes.faces.first)

        #expect(FaceGeometry.cosineSimilarity(fJpeg.embedding, fPng.embedding) > 0.999)
        #expect(FaceGeometry.cosineSimilarity(fJpeg.embedding, fWebp.embedding) > 0.90)

        // When hardware HEIC encoding is permitted (outside restricted CI sandboxes), verify HEIC too.
        let heicURL = tempDir.appendingPathComponent("portrait.heic")
        if let heicDest = CGImageDestinationCreateWithURL(heicURL as CFURL, UTType.heic.identifier as CFString, 1, nil) {
            CGImageDestinationAddImage(heicDest, cgImg, nil)
            if CGImageDestinationFinalize(heicDest) {
                let heicRes = try await engine.detectAndEmbedPhoto(at: heicURL)
                let fHeic = try #require(heicRes.faces.first)
                #expect(FaceGeometry.cosineSimilarity(fJpeg.embedding, fHeic.embedding) > 0.90)
            }
        }

        // Downscale cap must keep decoded memory bounded while preserving original dimensions & pixelWidth.
        let cappedEngine = CoreMLFaceEngine(maxDecodeDimension: 320)
        let cappedRes = try await cappedEngine.detectAndEmbedPhoto(at: jpegURL)
        #expect(cappedRes.imageWidth == jpegRes.imageWidth)
        #expect(cappedRes.imageHeight == jpegRes.imageHeight)
        let fCapped = try #require(cappedRes.faces.first)
        #expect(abs(fCapped.pixelWidth - fJpeg.pixelWidth) < 12.0)
        #expect(FaceGeometry.cosineSimilarity(fJpeg.embedding, fCapped.embedding) > 0.90)
    }

    @Test func resolveModelsDirectoryUsesExplicitDirectoryWithoutTouchingModuleBundle() throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-explicit-models-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }

        try FileManager.default.createDirectory(
            at: tempDir.appendingPathComponent("YuNet.mlpackage", isDirectory: true),
            withIntermediateDirectories: true
        )
        try FileManager.default.createDirectory(
            at: tempDir.appendingPathComponent("SFace.mlpackage", isDirectory: true),
            withIntermediateDirectories: true
        )

        var evaluatedModuleBundle = false
        let resolved = try CoreMLFaceEngine.resolveModelsDirectory(
            explicitModelsDirectory: tempDir,
            moduleModelsDirectory: {
                evaluatedModuleBundle = true
                return nil
            }
        )
        #expect(resolved == tempDir)
        #expect(!evaluatedModuleBundle, "Bundle.module must never be evaluated when explicitModelsDirectory already contains models")
    }

    @Test func readFloatsUnpacksPaddedStrideMultiArraysWithoutCorruptingKeypoints() throws {
        // Mirrors CoreML's real IOSurface-backed layout for YuNet `kps_32`:
        // shape = [1, 400, 10], strides = [6400, 16, 1] (6 padding elements per row).
        let rows = 400
        let cols = 10
        let rowStride = 16
        let totalBacking = rows * rowStride

        var f32Backing = [Float](repeating: -999.0, count: totalBacking)
        var expected = [Float](repeating: 0.0, count: rows * cols)
        for r in 0..<rows {
            for c in 0..<cols {
                let value = Float(r * 100 + c) * 0.125
                f32Backing[r * rowStride + c] = value
                expected[r * cols + c] = value
            }
        }

        let f32Unpacked: [Float] = try f32Backing.withUnsafeMutableBytes { rawBuf in
            let base = try #require(rawBuf.baseAddress)
            let array = try MLMultiArray(
                dataPointer: base,
                shape: [1, NSNumber(value: rows), NSNumber(value: cols)],
                dataType: .float32,
                strides: [NSNumber(value: totalBacking), NSNumber(value: rowStride), 1]
            )
            return CoreMLFaceEngine.readFloats(array)
        }
        #expect(f32Unpacked == expected)

        var f16Backing = [Float16](repeating: Float16(-999.0), count: totalBacking)
        var expectedF16 = [Float](repeating: 0.0, count: rows * cols)
        for r in 0..<rows {
            for c in 0..<cols {
                let value = Float16(Float(r % 32) + Float(c) * 0.25)
                f16Backing[r * rowStride + c] = value
                expectedF16[r * cols + c] = Float(value)
            }
        }

        let f16Unpacked: [Float] = try f16Backing.withUnsafeMutableBytes { rawBuf in
            let base = try #require(rawBuf.baseAddress)
            let array = try MLMultiArray(
                dataPointer: base,
                shape: [1, NSNumber(value: rows), NSNumber(value: cols)],
                dataType: .float16,
                strides: [NSNumber(value: totalBacking), NSNumber(value: rowStride), 1]
            )
            return CoreMLFaceEngine.readFloats(array)
        }
        #expect(f16Unpacked == expectedF16)
    }
}
