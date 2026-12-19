import Foundation

/// Sanitizer that converts standard MCP JSON Schema objects into the strict subset accepted by the
/// Gemini `functionDeclarations.parameters` API (stripping `additionalProperties`, `$schema`,
/// `minItems`, etc. while preserving every property key inside `"properties"`).
public nonisolated enum GeminiSchemaSanitizer: Sendable {
    public static func sanitizeSchemaJSONString(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8),
            let parsed = try? JSONSerialization.jsonObject(with: data),
            let object = parsed as? [String: Any]
        else {
            return nil
        }
        return sanitizeSchemaObject(object)
    }

    public static func sanitizeSchemaToJSONString(_ raw: String) -> String {
        guard let sanitized = sanitizeSchemaJSONString(raw),
            let data = try? JSONSerialization.data(withJSONObject: sanitized, options: [.sortedKeys])
        else {
            return #"{"type":"object"}"#
        }
        return String(decoding: data, as: UTF8.self)
    }

    private static func sanitizeSchemaObject(_ schema: [String: Any]) -> [String: Any] {
        var result: [String: Any] = [:]

        if let typeString = schema["type"] as? String {
            result["type"] = typeString.lowercased()
        } else if let typeArray = schema["type"] as? [String] {
            let nonNullTypes = typeArray.filter { $0.lowercased() != "null" }
            if let primary = nonNullTypes.first {
                result["type"] = primary.lowercased()
            }
            if typeArray.contains(where: { $0.lowercased() == "null" }) {
                result["nullable"] = true
            }
        }

        if let description = schema["description"] as? String, !description.isEmpty {
            result["description"] = description
        }

        if let nullable = schema["nullable"] as? Bool, nullable {
            result["nullable"] = true
        }

        if let enumValues = schema["enum"] as? [Any], !enumValues.isEmpty {
            let stringValues = enumValues.compactMap { value -> String? in
                if let str = value as? String { return str }
                return nil
            }
            if !stringValues.isEmpty {
                result["enum"] = stringValues
                if result["type"] == nil {
                    result["type"] = "string"
                }
            }
        }

        if let properties = schema["properties"] as? [String: Any], !properties.isEmpty {
            var sanitizedProps: [String: Any] = [:]
            for (propName, propValue) in properties {
                if let propSchema = propValue as? [String: Any] {
                    sanitizedProps[propName] = sanitizeSchemaObject(propSchema)
                }
            }
            if !sanitizedProps.isEmpty {
                result["properties"] = sanitizedProps
                if result["type"] == nil {
                    result["type"] = "object"
                }
            }
        }

        if let required = schema["required"] as? [String], !required.isEmpty {
            if let props = result["properties"] as? [String: Any] {
                let validRequired = required.filter { props[$0] != nil }
                if !validRequired.isEmpty {
                    result["required"] = validRequired
                }
            } else {
                result["required"] = required
            }
        }

        if let items = schema["items"] as? [String: Any] {
            result["items"] = sanitizeSchemaObject(items)
            if result["type"] == nil {
                result["type"] = "array"
            }
        }

        if result["type"] == nil {
            result["type"] = "object"
        }

        return result
    }
}
