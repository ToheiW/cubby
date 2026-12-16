import Foundation

/// Pure-Swift alignment geometry, sharpness scoring, frontal pose validation, and
/// vector math mirroring `crates/cubby-core/src/face_matcher.rs` (`ADR-0019`).
public enum FaceGeometry {
    /// 2D point `[x, y]`.
    public struct Point2D: Sendable, Equatable {
        public let x: Float
        public let y: Float

        public init(x: Float, y: Float) {
            self.x = x
            self.y = y
        }
    }

    /// Row-major 2x3 affine transformation matrix `[[a, b, tx], [c, d, ty]]`.
    public struct Affine2x3: Sendable, Equatable {
        public let m00: Float
        public let m01: Float
        public let m02: Float
        public let m10: Float
        public let m11: Float
        public let m12: Float

        public init(
            m00: Float, m01: Float, m02: Float,
            m10: Float, m11: Float, m12: Float
        ) {
            self.m00 = m00
            self.m01 = m01
            self.m02 = m02
            self.m10 = m10
            self.m11 = m11
            self.m12 = m12
        }
    }

    /// Standard SFace / ArcFace 112x112 5-point alignment template:
    /// `[left_eye, right_eye, nose_tip, left_mouth, right_mouth]`.
    /// Matches `cubby_core::face_matcher::TEMPLATE` verbatim.
    public static let template: [Point2D] = [
        Point2D(x: 38.2946, y: 51.6963),
        Point2D(x: 73.5318, y: 51.5014),
        Point2D(x: 56.0252, y: 71.7366),
        Point2D(x: 41.5493, y: 92.3655),
        Point2D(x: 70.7299, y: 92.2041),
    ]

    /// Applies a 2x3 affine matrix to a 2D point.
    public static func applyAffine(_ m: Affine2x3, to p: Point2D) -> Point2D {
        Point2D(
            x: m.m00 * p.x + m.m01 * p.y + m.m02,
            y: m.m10 * p.x + m.m11 * p.y + m.m12
        )
    }

    /// Inverts a 2x3 affine matrix, returning `nil` if singular or non-finite.
    public static func invertAffine(_ m: Affine2x3) -> Affine2x3? {
        let a = Double(m.m00)
        let b = Double(m.m01)
        let tx = Double(m.m02)
        let c = Double(m.m10)
        let d = Double(m.m11)
        let ty = Double(m.m12)

        let det = a * d - b * c
        guard abs(det) >= 1e-12, det.isFinite else { return nil }
        let invDet = 1.0 / det
        let ia = d * invDet
        let ib = -b * invDet
        let ic = -c * invDet
        let id = a * invDet
        let itx = -(ia * tx + ib * ty)
        let ity = -(ic * tx + id * ty)

        return Affine2x3(
            m00: Float(ia), m01: Float(ib), m02: Float(itx),
            m10: Float(ic), m11: Float(id), m12: Float(ity)
        )
    }

    /// Estimates the optimal orientation-preserving 2D similarity transform (4 DOF,
    /// Umeyama closed form) mapping 5 source landmarks to 5 destination landmarks.
    public static func estimateSimilarityTransform(
        src: [Point2D],
        dst: [Point2D]
    ) -> Affine2x3? {
        guard src.count == 5, dst.count == 5 else { return nil }
        for i in 0..<5 {
            guard src[i].x.isFinite, src[i].y.isFinite,
                  dst[i].x.isFinite, dst[i].y.isFinite
            else { return nil }
        }

        var meanSX = 0.0
        var meanSY = 0.0
        var meanDX = 0.0
        var meanDY = 0.0
        for i in 0..<5 {
            meanSX += Double(src[i].x)
            meanSY += Double(src[i].y)
            meanDX += Double(dst[i].x)
            meanDY += Double(dst[i].y)
        }
        meanSX /= 5.0
        meanSY /= 5.0
        meanDX /= 5.0
        meanDY /= 5.0

        var varS = 0.0
        var numA = 0.0
        var numB = 0.0
        for i in 0..<5 {
            let sx = Double(src[i].x) - meanSX
            let sy = Double(src[i].y) - meanSY
            let dx = Double(dst[i].x) - meanDX
            let dy = Double(dst[i].y) - meanDY

            varS += sx * sx + sy * sy
            numA += sx * dx + sy * dy
            numB += sx * dy - sy * dx
        }

        guard varS >= 1e-12, varS.isFinite else { return nil }
        let a = numA / varS
        let b = numB / varS
        guard (a * a + b * b) >= 1e-12 else { return nil }

        let tx = meanDX - (a * meanSX - b * meanSY)
        let ty = meanDY - (b * meanSX + a * meanSY)

        return Affine2x3(
            m00: Float(a), m01: Float(-b), m02: Float(tx),
            m10: Float(b), m11: Float(a), m12: Float(ty)
        )
    }

    /// Estimates the 2D similarity transform mapping 5 detected landmarks into `template`.
    public static func alignTransformToTemplate(landmarks: [Point2D]) -> Affine2x3? {
        estimateSimilarityTransform(src: landmarks, dst: template)
    }

    /// Warps an interleaved 8-bit RGB image using a forward 2x3 affine transform into
    /// a `dstWidth x dstHeight` RGB buffer with bilinear interpolation (zero-padded out of bounds).
    /// Matches `cubby_core::face_matcher::warp_affine_rgb_bilinear` verbatim.
    public static func warpAffineRGBBilinear(
        srcRGB: [UInt8],
        srcWidth: Int,
        srcHeight: Int,
        affine: Affine2x3,
        dstWidth: Int = FaceModelConstants.sfaceInputSize,
        dstHeight: Int = FaceModelConstants.sfaceInputSize
    ) -> [UInt8]? {
        warpAffineInterleavedBilinear(
            srcBytes: srcRGB,
            srcChannels: 3,
            srcWidth: srcWidth,
            srcHeight: srcHeight,
            affine: affine,
            dstWidth: dstWidth,
            dstHeight: dstHeight
        )
    }

    /// Warps an interleaved 8-bit RGBA image using a forward 2x3 affine transform directly into
    /// a `dstWidth x dstHeight` RGB buffer with bilinear interpolation (zero-padded out of bounds),
    /// skipping any full-image RGBA→RGB copy.
    internal static func warpAffineRGBABilinear(
        srcRGBA: [UInt8],
        srcWidth: Int,
        srcHeight: Int,
        affine: Affine2x3,
        dstWidth: Int = FaceModelConstants.sfaceInputSize,
        dstHeight: Int = FaceModelConstants.sfaceInputSize
    ) -> [UInt8]? {
        warpAffineInterleavedBilinear(
            srcBytes: srcRGBA,
            srcChannels: 4,
            srcWidth: srcWidth,
            srcHeight: srcHeight,
            affine: affine,
            dstWidth: dstWidth,
            dstHeight: dstHeight
        )
    }

    private static func warpAffineInterleavedBilinear(
        srcBytes: [UInt8],
        srcChannels: Int,
        srcWidth: Int,
        srcHeight: Int,
        affine: Affine2x3,
        dstWidth: Int,
        dstHeight: Int
    ) -> [UInt8]? {
        guard srcWidth > 0, srcHeight > 0, dstWidth > 0, dstHeight > 0,
              srcBytes.count >= srcWidth * srcHeight * srcChannels,
              let inv = invertAffine(affine)
        else { return nil }

        var out = [UInt8](repeating: 0, count: dstWidth * dstHeight * 3)
        let maxSX = Float(srcWidth - 1)
        let maxSY = Float(srcHeight - 1)
        let m00 = inv.m00
        let m01 = inv.m01
        let m02 = inv.m02
        let m10 = inv.m10
        let m11 = inv.m11
        let m12 = inv.m12
        let srcRowStride = srcWidth * srcChannels

        srcBytes.withUnsafeBufferPointer { srcBuf in
            out.withUnsafeMutableBufferPointer { dstBuf in
                guard let srcPtr = srcBuf.baseAddress, let dstPtr = dstBuf.baseAddress else { return }
                for dy in 0..<dstHeight {
                    let fdy = Float(dy)
                    var sx = m01 * fdy + m02
                    var sy = m11 * fdy + m12
                    var dstIdx = dy * dstWidth * 3

                    for _ in 0..<dstWidth {
                        if sx >= 0.0 && sy >= 0.0 && sx <= maxSX && sy <= maxSY {
                            let x0 = Int(sx)
                            let y0 = Int(sy)
                            let x1 = x0 + 1 < srcWidth ? x0 + 1 : srcWidth - 1
                            let y1 = y0 + 1 < srcHeight ? y0 + 1 : srcHeight - 1
                            let fx = sx - Float(x0)
                            let fy = sy - Float(y0)
                            let oneMinusFx = 1.0 - fx
                            let oneMinusFy = 1.0 - fy

                            let w00 = oneMinusFx * oneMinusFy
                            let w10 = fx * oneMinusFy
                            let w01 = oneMinusFx * fy
                            let w11 = fx * fy

                            let row0 = y0 * srcRowStride
                            let row1 = y1 * srcRowStride
                            let i00 = row0 + x0 * srcChannels
                            let i10 = row0 + x1 * srcChannels
                            let i01 = row1 + x0 * srcChannels
                            let i11 = row1 + x1 * srcChannels

                            let r = w00 * Float(srcPtr[i00])
                                + w10 * Float(srcPtr[i10])
                                + w01 * Float(srcPtr[i01])
                                + w11 * Float(srcPtr[i11])
                            let g = w00 * Float(srcPtr[i00 + 1])
                                + w10 * Float(srcPtr[i10 + 1])
                                + w01 * Float(srcPtr[i01 + 1])
                                + w11 * Float(srcPtr[i11 + 1])
                            let b = w00 * Float(srcPtr[i00 + 2])
                                + w10 * Float(srcPtr[i10 + 2])
                                + w01 * Float(srcPtr[i01 + 2])
                                + w11 * Float(srcPtr[i11 + 2])

                            dstPtr[dstIdx] = UInt8(min(max(r.rounded(), 0.0), 255.0))
                            dstPtr[dstIdx + 1] = UInt8(min(max(g.rounded(), 0.0), 255.0))
                            dstPtr[dstIdx + 2] = UInt8(min(max(b.rounded(), 0.0), 255.0))
                        }
                        sx += m00
                        sy += m10
                        dstIdx += 3
                    }
                }
            }
        }
        return out
    }

    /// Checks whether 5 facial landmarks `[left_eye, right_eye, nose, left_mouth, right_mouth]`
    /// represent a roughly frontal face. Mirrors `cubby_core::face_matcher::is_frontal_pose`.
    public static func isFrontalPose(landmarks: [Point2D]) -> Bool {
        guard landmarks.count == 5 else { return false }
        for p in landmarks {
            guard p.x.isFinite, p.y.isFinite else { return false }
        }

        let leftEye = landmarks[0]
        let rightEye = landmarks[1]
        let nose = landmarks[2]
        let leftMouth = landmarks[3]
        let rightMouth = landmarks[4]

        let dx = rightEye.x - leftEye.x
        let dy = rightEye.y - leftEye.y
        let eyeDist = hypot(dx, dy)
        guard eyeDist >= 1e-3, dx > 0.0 else { return false }

        // Roll check: eye line within ±25 degrees of horizontal.
        let rollDeg = abs(atan2(dy, dx) * (180.0 / Float.pi))
        guard rollDeg <= 25.0 else { return false }

        let ux = dx / eyeDist
        let uy = dy / eyeDist
        let vx = -uy
        let vy = ux

        // Yaw check: nose projection along eye axis within [0.25, 0.75] of eye span.
        let noseAlongEyes = ((nose.x - leftEye.x) * ux + (nose.y - leftEye.y) * uy) / eyeDist
        guard noseAlongEyes >= 0.25 && noseAlongEyes <= 0.75 else { return false }

        // Pitch check: vertical eye -> nose -> mouth ordering.
        let eyeMidX = 0.5 * (leftEye.x + rightEye.x)
        let eyeMidY = 0.5 * (leftEye.y + rightEye.y)
        let mouthMidX = 0.5 * (leftMouth.x + rightMouth.x)
        let mouthMidY = 0.5 * (leftMouth.y + rightMouth.y)

        let noseBelowEyes = ((nose.x - eyeMidX) * vx + (nose.y - eyeMidY) * vy) / eyeDist
        let mouthBelowNose = ((mouthMidX - nose.x) * vx + (mouthMidY - nose.y) * vy) / eyeDist

        return (0.15...1.20).contains(noseBelowEyes) && (0.15...1.20).contains(mouthBelowNose)
    }

    /// Computes focus sharpness as the variance of the 4-neighbor discrete Laplacian
    /// over an 8-bit grayscale buffer. Mirrors `cubby_core::face_matcher::laplacian_variance`.
    public static func laplacianVariance(luma: [UInt8], width: Int, height: Int) -> Float {
        guard width >= 3, height >= 3, luma.count >= width * height else { return 0.0 }
        let count = Double((width - 2) * (height - 2))
        var sum: Int64 = 0
        var sumSq: Int64 = 0

        luma.withUnsafeBufferPointer { buf in
            guard let ptr = buf.baseAddress else { return }
            for y in 1..<(height - 1) {
                let row = y * width
                let up = row - width
                let down = row + width
                for x in 1..<(width - 1) {
                    let center = Int64(ptr[row + x])
                    let lap = Int64(ptr[row + x - 1])
                        + Int64(ptr[row + x + 1])
                        + Int64(ptr[up + x])
                        + Int64(ptr[down + x])
                        - 4 * center
                    sum += lap
                    sumSq += lap * lap
                }
            }
        }

        let mean = Double(sum) / count
        let variance = max(Double(sumSq) / count - mean * mean, 0.0)
        return Float(variance)
    }

    /// Computes focus sharpness on an interleaved 8-bit RGB image using BT.601 luma.
    /// Mirrors `cubby_core::face_matcher::laplacian_variance_rgb`.
    public static func laplacianVarianceRGB(rgb: [UInt8], width: Int, height: Int) -> Float {
        let pixelCount = width * height
        guard width >= 3, height >= 3, rgb.count >= pixelCount * 3 else { return 0.0 }
        var luma = [UInt8](repeating: 0, count: pixelCount)
        rgb.withUnsafeBufferPointer { srcBuf in
            luma.withUnsafeMutableBufferPointer { dstBuf in
                guard let srcPtr = srcBuf.baseAddress, let dstPtr = dstBuf.baseAddress else { return }
                var base = 0
                for i in 0..<pixelCount {
                    let y = 0.299 * Float(srcPtr[base])
                        + 0.587 * Float(srcPtr[base + 1])
                        + 0.114 * Float(srcPtr[base + 2])
                    dstPtr[i] = UInt8(min(max(y.rounded(), 0.0), 255.0))
                    base += 3
                }
            }
        }
        return laplacianVariance(luma: luma, width: width, height: height)
    }

    /// L2-normalizes a float vector into a unit vector, returning `nil` for empty,
    /// non-finite, or zero-norm inputs.
    public static func l2Normalize(_ vector: [Float]) -> [Float]? {
        guard !vector.isEmpty else { return nil }
        var sumSq = 0.0
        for x in vector {
            guard x.isFinite else { return nil }
            let dx = Double(x)
            sumSq += dx * dx
        }
        let norm = sqrt(sumSq)
        guard norm > 0.0, norm.isFinite else { return nil }
        return vector.map { Float(Double($0) / norm) }
    }

    /// Cosine similarity in `[-1.0, 1.0]` between two equal-length vectors.
    public static func cosineSimilarity(_ a: [Float], _ b: [Float]) -> Float {
        guard !a.isEmpty, a.count == b.count else { return 0.0 }
        var dot = 0.0
        var normA = 0.0
        var normB = 0.0
        for i in 0..<a.count {
            guard a[i].isFinite, b[i].isFinite else { return 0.0 }
            let xa = Double(a[i])
            let xb = Double(b[i])
            dot += xa * xb
            normA += xa * xa
            normB += xb * xb
        }
        let denom = sqrt(normA * normB)
        guard denom > 0.0, denom.isFinite else { return 0.0 }
        return Float(min(max(dot / denom, -1.0), 1.0))
    }

    /// Axis-aligned bounding box IoU in `[0, 1]`.
    public static func bboxIoU(_ a: NormalizedFaceBox, _ b: NormalizedFaceBox) -> Double {
        guard a.w > 0, a.h > 0, b.w > 0, b.h > 0 else { return 0.0 }
        let ax2 = a.x + a.w
        let ay2 = a.y + a.h
        let bx2 = b.x + b.w
        let by2 = b.y + b.h

        let interW = max(min(ax2, bx2) - max(a.x, b.x), 0.0)
        let interH = max(min(ay2, by2) - max(a.y, b.y), 0.0)
        let interArea = interW * interH
        if interArea <= 0.0 { return 0.0 }

        let unionArea = a.w * a.h + b.w * b.h - interArea
        if unionArea <= 0.0 { return 0.0 }
        return min(max(interArea / unionArea, 0.0), 1.0)
    }
}
