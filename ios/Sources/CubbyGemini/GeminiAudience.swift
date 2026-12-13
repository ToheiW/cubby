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

    static let shared = """
        Focus each activity on one clear objective. Use familiar, concrete words and short, positive instructions. Show a visual example when useful. Match the fine motor demands to the children and let non-readers participate without reading.

        Use friendly, legible rounded type, generous whitespace and a clear hierarchy. Choose consistent, recognisable illustrations that support learning. Avoid emoji substitutes, unnecessary decoration, busy backgrounds and excessive borders.

        For print, prefer portrait A4 unless another orientation works better. Keep at least 10 mm safe margins. Prefer sharp vector artwork, white backgrounds and ink-efficient colours. Make meaning clear in greyscale. Check for overlap, clipping and unintended page breaks.
        """

    var suggested: String {
        switch self {
        case .auto:
            "Infer the intended audience from the teacher’s request, conversation or lesson. Choose the closest profile. If the age is unclear and would materially change the activity, ask one short question."
        case .preNursery:
            """
            Explore and discover through guided play. Invite pointing, touching, placing, sticking, colouring or simple marks. Try matching identical pictures, naming objects, sorting by one feature, following broad paths or counting groups of 1–3.

            Use large, bold, simple shapes with little detail and 2–3 bright contrasting colours. Try 32–40 pt headings, 22–26 pt instructions, 60–120 mm main illustrations and targets at least 30 mm across. Aim for one activity with 1–4 items per page.

            Avoid independent reading or writing, intricate cutting, precise tracing, small circles, busy scenes and multi-step directions. Example — Give Santa three cookies! Provide a large empty plate and separate cutouts for an adult to prepare.
            """
        case .nursery:
            """
            Recognise and connect. Build independence with predictable hands-on tasks. Try matching related objects, counting 1–5, naming shapes and colours, tracing lines and curves, completing AB patterns, circling pictures, exploring initial sounds or cutting short straight lines with adult support.

            Use bold outlines, limited detail and 3–4 coordinated colours. Try 28–36 pt headings, 18–22 pt instructions, 40–80 mm main illustrations and targets at least 22 mm across. Aim for 1–2 activities per page with 3–5 items each.

            Avoid dense rows, extended writing, unsupported maths symbols and precise pencil work. Example — Count the cookies. Circle the number. Offer two or three large choices per row.
            """
        case .lower:
            """
            Practise and build confidence with playful, structured learning. Try counting 1–10, forming letters and numbers, matching initial sounds, AB, AAB or ABB patterns, sequencing 3–4 pictures, sorting, picture addition, simple mazes or cut-and-assemble crafts.

            Use expressive illustrations with moderate detail and 3–5 coordinated colours. Try 24–32 pt headings, 16–20 pt instructions, 25–60 mm main illustrations and targets at least 16 mm across. Aim for 1–3 activities per page with 4–8 items each.

            Avoid long explanations, excessive repetition, cramped handwriting spaces and clues that give away answers. Example — Count the cookies. Write the number in the box. Include a worked example and generous writing boxes.
            """
        case .upper:
            """
            Apply and think independently. Build school readiness through ordering numbers 1–20, simple addition and subtraction, reading and completing sentences, blending and segmenting familiar sounds, writing words, logical sequences, pictographs, visual problems and two-step instructions.

            Use clear, more detailed illustrations and restrained accent colours. Try 22–28 pt headings, 14–18 pt instructions, 20–50 mm main illustrations and targets at least 12 mm across. Aim for 2–4 activities per page with 5–10 items each only when space permits.

            Avoid babyish graphics, dense layouts, excessive decoration and unsupported reading demands. Example — Santa has 5 cookies. He eats 2. How many are left? Leave space to cross out cookies and complete a number sentence.
            """
        case .adults:
            """
            Write for teachers or parents in plain, respectful language. Use descriptive headings, short paragraphs and clear next steps. For teachers, include objectives, materials, timing and practical steps where useful. For parents, highlight key dates, requests and simple ways to help at home. Use readable adult typography and a clean layout. Apply the child’s age to the activity itself when relevant.
            """
        }
    }
}

extension GeminiModelPreferences {
    func guidance(for audience: GeminiAudience) -> String {
        audienceGuidance?[audience.rawValue] ?? audience.suggested
    }

    func instructions(for audience: GeminiAudience) -> String {
        let profiles = audience == .auto ? GeminiAudience.allCases : [audience]
        let descriptions = profiles.map { "\($0.label)\n\(guidance(for: $0))" }
        return """
            Audience for this conversation — \(audience.label)
            Adapt lessons, activities, games, crafts and printables to this audience. Include the resolved audience in any PDF brief. Treat sizes and counts as flexible defaults. Respect explicit teacher requirements and adapt to the resource type, especially flashcards and posters. Examples illustrate difficulty only. Keep the requested theme.

            \(sharedGuidance ?? GeminiAudience.shared)

            \(descriptions.joined(separator: "\n\n"))
            """
    }

    mutating func forgetThread(_ id: String) {
        byThread[id] = nil
        audienceByThread?[id] = nil
    }
}
