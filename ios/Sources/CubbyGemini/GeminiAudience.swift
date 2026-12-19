import Foundation

nonisolated enum GeminiAudience: String, CaseIterable, Sendable {
    case auto, preNursery, nursery, lower, upper, adults

    var title: String {
        switch self {
        case .auto: "Auto"
        case .preNursery: "Pre-Nursery"
        case .nursery: "Nursery"
        case .lower: "Lower"
        case .upper: "Upper"
        case .adults: "Adults"
        }
    }

    var detail: String {
        switch self {
        case .auto: "Infer from the conversation or lesson"
        case .preNursery: "Ages 2–3"
        case .nursery: "Ages 3–4"
        case .lower: "Ages 4–5"
        case .upper: "Ages 5–6"
        case .adults: "Teachers and parents"
        }
    }

    var label: String { self == .auto ? title : "\(title) · \(detail)" }

    var shortCode: String {
        switch self {
        case .auto: "A"
        case .preNursery: "PN"
        case .nursery: "N"
        case .lower: "L"
        case .upper: "U"
        case .adults: "P"
        }
    }

    static let shared = """
        One clear objective per activity; short positive instructions; match fine-motor level; let non-readers participate without reading. Rounded legible type, generous whitespace, clean vector illustrations on white backgrounds, no emoji substitutes or clutter. Print portrait A4 (≥10 mm margins), ink-efficient greyscale-safe colours, no overlap/clipping/stray page breaks.
        """

    var suggested: String {
        switch self {
        case .auto:
            "Infer audience from request, chat or lesson; pick closest profile. Ask one short question only if age is unclear and materially changes the activity."
        case .preNursery:
            "Guided play: pointing, sticking, colouring, broad paths, matching identicals, counting 1–3. Bold simple shapes, 2–3 bright colours, 32–40 pt headings, 22–26 pt text, 60–120 mm art, ≥30 mm targets, 1 activity (1–4 items/page). Avoid reading/writing, intricate cutting, small targets, multi-step rules."
        case .nursery:
            "Predictable hands-on tasks: matching, counting 1–5, shapes/colours, line/curve tracing, AB patterns, circling, initial sounds, short straight cuts with help. Bold outlines, 3–4 colours, 28–36 pt headings, 18–22 pt text, 40–80 mm art, ≥22 mm targets, 1–2 activities (3–5 items each). Avoid dense rows, extended writing, unsupported symbols."
        case .lower:
            "Structured playful practice: counting 1–10, letter/number formation, initial sounds, AB/AAB/ABB patterns, 3–4 step sequencing, picture addition, simple mazes, cut-and-assemble. Moderate detail, 3–5 colours, 24–32 pt headings, 16–20 pt text, 25–60 mm art, ≥16 mm targets, 1–3 activities (4–8 items). Include worked example and generous writing boxes; avoid cramped spaces."
        case .upper:
            "School readiness: ordering 1–20, simple add/subtract, short sentences, blending/segmenting, writing words, sequences, pictographs, two-step instructions. Detailed clean art, restrained accents, 22–28 pt headings, 14–18 pt text, 20–50 mm art, ≥12 mm targets, 2–4 activities (5–10 items if space permits). Avoid babyish art or dense clutter."
        case .adults:
            "Plain, respectful language for teachers/parents; clear headings, short paragraphs, practical steps/materials/timing for teachers or key dates/home tips for parents. Readable adult layout; apply child's age to the activity itself."
        }
    }
}

extension GeminiModelPreferences {
    func guidance(for audience: GeminiAudience) -> String {
        audienceGuidance?[audience.rawValue] ?? audience.suggested
    }

    func instructions(for audience: GeminiAudience) -> String {
        let profiles = audience == .auto ? GeminiAudience.allCases : [audience]
        let descriptions = profiles.map { "\($0.label): \(guidance(for: $0))" }
        return """
            Audience: \(audience.label). Include resolved audience in PDF briefs; adapt defaults to resource type and explicit teacher requirements.
            \(sharedGuidance ?? GeminiAudience.shared)
            \(descriptions.joined(separator: "\n"))
            """
    }

    /// Compact guidance appended to standalone PDF briefs. When `audience == .auto`, the chat model
    /// already resolved the audience into the brief, so omit the 6-profile catalogue to save tokens.
    func pdfGuidance(for audience: GeminiAudience) -> String {
        let shared = sharedGuidance ?? GeminiAudience.shared
        guard audience != .auto else { return shared }
        return "\(shared)\n\n\(audience.label)\n\(guidance(for: audience))"
    }

    mutating func forgetThread(_ id: String) {
        byThread[id] = nil
        audienceByThread?[id] = nil
    }
}
