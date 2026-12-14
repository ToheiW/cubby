import CubbyFaceCoreML
import Foundation
import os

/// Persistent macOS stdio worker (`cubby-face-worker`) sharing `CubbyFaceCoreML` with iPhone
/// (`ADR-0019`). Reads newline-delimited JSON requests from stdin and writes one JSON response
/// line per request to stdout.
@main
struct CubbyFaceWorkerMain {
    private static let logger = Logger(subsystem: "com.cubby.lessonvault", category: "CubbyFaceWorker")

    private struct WorkerRequest: Decodable {
        let id: UInt64
        let method: String
        let path: String?
    }

    private struct ModelIdPayload: Encodable {
        let modelId: String
    }

    private struct WorkerErrorPayload: Encodable {
        let kind: String
        let code: String?
        let message: String
    }

    private struct SuccessResponse<T: Encodable>: Encodable {
        let id: UInt64
        let ok: Bool = true
        let result: T
    }

    private struct ErrorResponse: Encodable {
        let id: UInt64
        let ok: Bool = false
        let error: WorkerErrorPayload
    }

    static func main() async {
        let modelsDir = parseModelsDir(arguments: CommandLine.arguments)
        let engine = CoreMLFaceEngine(modelsDirectory: modelsDir)
        let decoder = JSONDecoder()
        let encoder = JSONEncoder()
        let stdout = FileHandle.standardOutput

        while let rawLine = readLine(strippingNewline: true) {
            let trimmed = rawLine.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty { continue }

            guard let lineData = trimmed.data(using: .utf8) else { continue }
            let request: WorkerRequest
            do {
                request = try decoder.decode(WorkerRequest.self, from: lineData)
            } catch {
                writeJSONLine(
                    ErrorResponse(
                        id: 0,
                        error: WorkerErrorPayload(
                            kind: "invalid_request",
                            code: nil,
                            message: "Malformed JSON request: \(error.localizedDescription)"
                        )
                    ),
                    encoder: encoder,
                    to: stdout
                )
                continue
            }

            if request.method == "shutdown" {
                logger.debug("Received shutdown command; exiting cleanly.")
                break
            }

            switch request.method {
            case "model_id":
                writeJSONLine(
                    SuccessResponse(id: request.id, result: ModelIdPayload(modelId: engine.modelId)),
                    encoder: encoder,
                    to: stdout
                )

            case "detect_and_embed_photo":
                guard let path = request.path, !path.isEmpty else {
                    writeJSONLine(
                        ErrorResponse(
                            id: request.id,
                            error: WorkerErrorPayload(
                                kind: "invalid_request",
                                code: nil,
                                message: "Missing 'path' for detect_and_embed_photo."
                            )
                        ),
                        encoder: encoder,
                        to: stdout
                    )
                    continue
                }
                await handleInference(
                    id: request.id,
                    path: path,
                    isEnrolment: false,
                    engine: engine,
                    encoder: encoder,
                    stdout: stdout
                )

            case "detect_and_embed_enrolment":
                guard let path = request.path, !path.isEmpty else {
                    writeJSONLine(
                        ErrorResponse(
                            id: request.id,
                            error: WorkerErrorPayload(
                                kind: "invalid_request",
                                code: nil,
                                message: "Missing 'path' for detect_and_embed_enrolment."
                            )
                        ),
                        encoder: encoder,
                        to: stdout
                    )
                    continue
                }
                await handleInference(
                    id: request.id,
                    path: path,
                    isEnrolment: true,
                    engine: engine,
                    encoder: encoder,
                    stdout: stdout
                )

            default:
                writeJSONLine(
                    ErrorResponse(
                        id: request.id,
                        error: WorkerErrorPayload(
                            kind: "invalid_request",
                            code: nil,
                            message: "Unknown method '\(request.method)'."
                        )
                    ),
                    encoder: encoder,
                    to: stdout
                )
            }
        }
    }

    private static func handleInference(
        id: UInt64,
        path: String,
        isEnrolment: Bool,
        engine: CoreMLFaceEngine,
        encoder: JSONEncoder,
        stdout: FileHandle
    ) async {
        let url = URL(fileURLWithPath: path)
        do {
            let output = isEnrolment
                ? try await engine.detectAndEmbedEnrolment(at: url)
                : try await engine.detectAndEmbedPhoto(at: url)
            writeJSONLine(SuccessResponse(id: id, result: output), encoder: encoder, to: stdout)
        } catch let faceError as FaceCoreMLError {
            let payload: WorkerErrorPayload
            switch faceError {
            case .unreadableImage(let code, let message):
                payload = WorkerErrorPayload(
                    kind: "unreadable_image",
                    code: code.rawValue,
                    message: message
                )
            case .modelNotFound(let message), .modelLoadFailed(let message):
                payload = WorkerErrorPayload(
                    kind: "worker_unavailable",
                    code: nil,
                    message: message
                )
            case .inferenceFailed(let message):
                payload = WorkerErrorPayload(
                    kind: "inference_error",
                    code: nil,
                    message: message
                )
            }
            writeJSONLine(ErrorResponse(id: id, error: payload), encoder: encoder, to: stdout)
        } catch {
            writeJSONLine(
                ErrorResponse(
                    id: id,
                    error: WorkerErrorPayload(
                        kind: "inference_error",
                        code: nil,
                        message: error.localizedDescription
                    )
                ),
                encoder: encoder,
                to: stdout
            )
        }
    }

    private static func parseModelsDir(arguments: [String]) -> URL? {
        var idx = 1
        while idx < arguments.count {
            if arguments[idx] == "--models-dir", idx + 1 < arguments.count {
                return URL(fileURLWithPath: arguments[idx + 1], isDirectory: true)
            }
            if arguments[idx].hasPrefix("--models-dir=") {
                let value = String(arguments[idx].dropFirst("--models-dir=".count))
                if !value.isEmpty {
                    return URL(fileURLWithPath: value, isDirectory: true)
                }
            }
            idx += 1
        }
        return nil
    }

    private static func writeJSONLine<T: Encodable>(
        _ value: T,
        encoder: JSONEncoder,
        to handle: FileHandle
    ) {
        guard var data = try? encoder.encode(value) else { return }
        data.append(0x0A)
        try? handle.write(contentsOf: data)
    }
}
