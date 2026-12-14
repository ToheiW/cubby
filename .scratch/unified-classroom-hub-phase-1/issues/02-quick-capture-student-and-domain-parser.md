# 02: Pure-Rust @Student / #domain Quick-Capture Parser

**What to build:** Deliver the pure-Rust quick-capture parser in `cubby-core` that turns fast classroom notes typed with `@Student` mentions and `#domain` tags into structured student attributions, domain names, ambiguity/unmatched diagnostics, and clean natural prose—plus inline autocomplete trigger detection and completion helpers shared across desktop and iPhone capture flows.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [ ] Resolves `@Student` mentions case-insensitively with full Unicode and CJK support using longest-match against active **Students**' `short_name`, `full_name`, and `aliases` (supporting both quoted multi-word mentions like `@"Leo Chen"` and unquoted multi-word matches).
- [ ] Resolves unambiguous single-word prefixes automatically (e.g., `@Mi` → *Mia*), and reports ambiguous mentions (e.g., two active *Leo*s) as explicit candidate lists rather than guessing silently.
- [ ] Surfaces unmatched `@...` tokens and parsed `#domain` names explicitly in the structured parse result so callers and UI decide how to handle unknown students or new **Learning Domains** without database side effects inside the parser.
- [ ] Strips leading `@mention` prefixes (including `,` / `&` connectors and trailing `:` / `-` / `—` / `,` punctuation), strips all `#domain` tokens (quoted or unquoted), replaces inline `@mention` tokens with the matched **Student**'s readable name, and normalizes surrounding whitespace while preserving raw input access.
- [ ] Exposes inline autocomplete trigger detection (`@query` / `#query`) and completion insertion helpers that quote multi-word student or domain names when needed.
- [x] Covered by comprehensive pure unit tests exercising multi-student captures, leading vs inline mentions, aliases, CJK/Unicode names, punctuation boundaries, ambiguous prefixes, unmatched tokens, duplicate deduplication, and autocomplete helpers.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `75b0004`; post-review CJK boundary, leading `and`/Oxford `, &`, and autocomplete quoting fixes at `b2061f3`).
