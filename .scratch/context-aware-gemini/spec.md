# Context-aware Gemini on iPhone

Status: ready-for-agent

## Problem Statement

A teacher with five minutes before class has already put the aims, resources and timing into Cubby. Asking Gemini for a shorter activity means leaving the Lesson and explaining those details again. If the teacher experiments with three worksheets, Cubby currently saves all three PDFs to the Vault. The teacher needs to use the right teaching context, compare drafts and keep only the useful materials.

## Solution

Open **More → Ask Gemini** from a Lesson. A sheet shows what Gemini will receive and lets the teacher edit a shortcut or write a request. A Lesson opened from Thursday’s 15-minute Slot carries Thursday’s timing, even if the same Lesson also runs for 30 minutes on Monday.

The teacher can dismiss the sheet to continue teaching, then return to the result from a banner or the Gemini tab. Both general and contextual Planning Chats keep generated versions available offline. The teacher can print or share a version immediately and decide separately whether to save it.

## User Stories

### Starting from a Lesson

1. As a teacher, I want to configure my key in the Gemini tab before Ask Gemini appears elsewhere, so that optional AI controls stay out of my way.
2. As a teacher, I want Ask Gemini alongside Text Size and Keep Screen Awake in More, so that Print stays within one tap and the toolbar stays compact.
3. As a teacher, I want a partially expanded sheet I can enlarge or swipe away, so that I can refer to the Lesson and return to my reading position.
4. As a teacher, I want to start a fresh Planning Chat after each previous conversation, so that unrelated instructions stay separate.
5. As a teacher, I want a dismissed first draft restored for the same scheduled Lesson, so that an accidental swipe costs me no work.
6. As a teacher, I want separate drafts for different Slots and weeks, so that I can plan different uses of the same Lesson.
7. As a teacher, I want a separate draft when opening a Lesson without a Slot, so that I can prepare before scheduling.
8. As a teacher, I want to open the Gemini tab directly for general planning, so that I can work without bringing along the last Lesson I viewed.

### Reviewing what Gemini receives

9. As a teacher, I want to expand or remove the Planning Context card above the composer, so that I control what accompanies my message.
10. As a teacher, I want the Lesson’s aims, instructions and notes ready, so that I can ask a short question without copying text.
11. As a teacher, I want Gemini to see the date, time, duration, label and notes of the Slot I opened, so that its suggestions fit this class.
12. As a teacher, I want required Props listed separately from resources, so that Gemini can suggest how to use them without assuming they are on hand.
13. As a teacher, I want linked Asset details listed by default, so that Gemini knows what exists without receiving every file.
14. As a teacher, I want collapsible Asset Groups with individual members, so that related files stay together and I can select a single example.
15. As a teacher, I want to include selected files with my request, so that Gemini can use a particular worksheet immediately.
16. As a teacher, I want to see which linked Asset Gemini inspects on demand, so that I can follow its work without approving every read.
17. As a teacher, I want local changes reflected in my draft with a notice, so that I can use a recently synced Lesson without losing my instructions.
18. As a teacher, I want the context sent with a message preserved, so that later edits do not change the meaning of past replies.
19. As a teacher, I want Auto audience selection with an override before sending, so that I can adapt a reusable Lesson to another age group.

### Requesting help

20. As a teacher, I want editable shortcut prompts, so that I can add constraints before anything is sent.
21. As a teacher, I want worksheets and homework ready for A4 printing, so that I can distribute them immediately.
22. As a teacher, I want cutting guides on printable flashcards, so that I can prepare a set quickly.
23. As a teacher, I want differentiation, five-minute activities and backup ideas as readable replies, so that I can teach directly from my phone.
24. As a teacher, I want to override the format or choose Create PDF later, so that I can decide when I need paper.
25. As a teacher, I want chat titles to identify the Lesson and request, so that I can find a previous result in the Gemini tab.
26. As a teacher, I want generation to continue when I dismiss the sheet, so that I can use Cubby while I wait.
27. As a teacher, I want a discreet completion banner that returns to the right conversation, so that I can review a result when ready.
28. As a teacher, I want a separate review banner for a paused action, so that printing or a destructive change waits for my decision.
29. As a teacher, I want to return to or explicitly cancel the active request before starting another, so that switching Lessons never silently loses work.
30. As a teacher, I want to compose offline and choose when to send after reconnecting, so that an unfinished draft stays private.

### Keeping useful materials

31. As a teacher, I want the same Temporary Previews in all Planning Chats, so that experimentation leaves the Vault uncluttered.
32. As a teacher, I want to print or share a preview without saving it, so that I can use a one-off resource.
33. As a teacher, I want Regenerate to reuse the instructions, so that I can compare alternatives quickly.
34. As a teacher, I want Refine to start from the displayed version, so that I can build on an earlier idea without losing newer attempts.
35. As a teacher, I want chronological navigation and a source label on refinements, so that I can tell how each version was made.
36. As a teacher, I want to save the version I am looking at as an Asset, so that the right file syncs to my MacBook.
37. As a teacher, I want Attach to Lesson to use the source Lesson or offer a picker, so that I can file a result from either kind of chat.
38. As a teacher, I want a previously saved version linked without creating a duplicate, so that I maintain a single copy.
39. As a teacher, I want explicit requests to save or attach fulfilled directly, so that I do not repeat an instruction.
40. As a teacher, I want useful titles, inherited Themes and sensible print defaults, so that saving needs no metadata form.
41. As a teacher, I want Gemini to suggest existing Tags and create new ones only on request, so that my vocabulary stays manageable.
42. As a teacher, I want to revisit previews offline across launches, so that I can reprint a worksheet later.
43. As a teacher, I want deleting a Planning Chat to remove its previews while preserving saved Assets, so that I can clean up conversations safely.

## Implementation Decisions

### Entry and ownership

- Extend the native Lesson detail screen and existing Gemini composer, store and local chat database. Keep the toolbar button count unchanged. Use the selected More menu design, preserve the existing reading controls and keep Print directly accessible. Hide Ask Gemini without a configured key. Keep key handling in Keychain.
- Pass the originating Timetable Week and Slot through Lesson navigation when present. Today the detail presentation passes only the Lesson ID. Never infer a Slot by searching for the Lesson or choosing the nearest date.
- Present the shared composer at medium and large sheet heights. Preserve the underlying Lesson’s navigation and scroll position. The Gemini tab can reopen sent conversations. Opening it directly does not attach screen context.
- Scope a first-message draft to the local Vault, Lesson and optional Week and Slot identity. Restore the matching draft, including instructions, audience, selected files and context removal. Keep general drafts separate. A sent first message ends draft restoration for that entry point. Keep prior conversations intact.
- With a configured key, allow offline composition, local review and history access. Disable Send while offline and require a new tap after reconnection. Preserve the existing retry behaviour if connectivity fails mid-send. A late result must never clear a newer draft.

### Context and requests

- Assemble Planning Context locally from Lesson detail and the originating Slot. Include Lesson title, aims, instructions, notes and required Props. Describe Props as requirements. Include date, start time, duration, label and notes only for an explicitly supplied Slot.
- Show a removable, expandable card above the composer. Include linked Asset titles, descriptions, Tags and types. Preserve each Asset Group’s title, membership and group-owned Tags under ADR-0006. Let teachers expand a group and select individual files. Send file contents initially only for files the teacher selected.
- Opening, editing or refreshing a draft sends no draft or Vault content to Gemini. Refresh attached context from the local Vault before sending. Preserve typed instructions and show “Lesson updated since you started this draft” when relevant. Never silently reattach removed context or substitute another Slot or file. If the source is unavailable, preserve the draft and explain what can no longer be included.
- Preserve the context actually sent with each message in local history. Later tool reads may retrieve current information. After Send, permit supported on-demand reads through the existing embedded inspection tool, showing the Asset name in activity. Removing the card removes automatic inclusion and leaves the general chat’s existing tools available.
- Start new chats with the existing Auto audience and visible selector. Retain per-chat model and audience choices. Name a contextual chat “Lesson title · Request type” or use a shortened first message after the Lesson title for freeform requests.
- Shortcuts fill the editable composer and wait for Send. Explicit format instructions take precedence. Offer Create PDF on formatted replies.

| Shortcut | Default output |
| --- | --- |
| Worksheet | Printable A4 PDF |
| Flashcards | Printable A4 PDF with cutting guides |
| Differentiate | Formatted chat response |
| Five-minute activity | Formatted chat response |
| Homework | Printable A4 PDF |
| Backup activity | Formatted chat response |

### Request lifetime

- Keep a single active request across both presentations, including a paused confirmation. The existing store cancels work on chat selection. Resolve the teacher’s choice before any such transition. Offer return to the active request or explicit cancellation followed by a fresh chat. Dismissing that choice changes nothing.
- Dismissing the sheet while Cubby is open leaves generation running. Route “Worksheet ready · View” or an equivalent result banner to the originating conversation. Guard callbacks by Vault, conversation and request identity so a cancelled or superseded turn cannot redirect the teacher.
- For printing and destructive tools retain native confirmation. While the sheet is closed, show “Gemini needs your confirmation · Review”. Review opens the pending card. Dismissing the banner leaves the action paused. Never interpret dismissal as consent.

### Generated materials and Vault writes

- Follow ADR-0018. Separate PDF creation from the current automatic Asset save for both direct generation and HTML rendering. Keep validated A4 output and version data in private iPhone storage tied to the local Planning Chat. Keep existing saved result cards readable. No synced Vault schema change is planned.
- Use one preview card per material with previous and next controls and a position such as “Version 3 of 3”. Regenerate repeats the selected instructions. Refine accepts changes to the displayed version. Both append chronologically. Refining V1 after V3 creates V4 labelled “Refined from V1” and keeps V2 and V3 accessible.
- Preview, Print, Share, Save and Attach act on the displayed version. Use the native share sheet. Pass the selected local PDF through native print preparation, preflight and confirmation under ADR-0017 without manufacturing an Asset, recording prep completion or exposing arbitrary paths to MCP.
- Generate a preview by default. Honour an explicit save or attachment request directly. Apply the same rule to embedded tool calls so file-generation tools cannot accidentally bypass the preview workflow. An ambiguous destination needs resolution before attachment.
- Save to Vault creates a new Asset through the Rust Vault. Attach to Lesson uses the source Lesson if available and otherwise presents a picker. Resolve the destination before writing. Reuse the saved Asset for the same version and link it through Rust. Expose the existing Rust linking behaviour through the mobile client as needed. Saving a different version creates a separate Asset.
- Use a descriptive generated title and Vault print defaults. Inherit the attached Lesson’s Themes, preserving existing metadata when linking a saved version. Suggest relevant existing Tags. The current generated-file tool creates unknown Tags, so resolve suggestions against existing Tags before writing and allow new names only on explicit teacher instruction.
- Keep previews offline until chat deletion. Delete only chat-owned data. Saved Assets remain independent and follow normal Vault sync. A failed save must leave the preview available for retry.

## Testing Decisions

Use observable teacher outcomes, captured requests and the resulting real Vault state. Avoid assertions about private state layout, exact model prose or incidental sequences of internal calls.

- **Primary boundary** — Extend GeminiStoreEndToEndTests and PlanningChatTests using Swift Testing, per-test temporary directories, the real three-slice CubbyCore XCFramework, CubbyClient, embedded MCP and local chat database. Script GeminiTransport and substitute only thin external seams such as Keychain and PDF rendering. Never emulate Vault behaviour in Swift.
- **Context** — Follow TimetableAndLessonDetailTests and GeminiAudienceTests. Schedule the same Lesson twice, open it outside the Timetable too, and verify three independent drafts. Capture the first outbound request, including grouped metadata, selected files, Props and correct timing. Cover removal, a synced edit before Send, missing resources, on-demand inspection, audience overrides, shortcut defaults, titles and history after reopening.
- **Lifecycle** — Exercise dismissal during a delayed response, completion and confirmation banners, ignored confirmation, explicit cancellation, a second request and a late first response. Verify offline launch, no automatic submission on reconnect and retry without overwriting newer input.
- **Persistence** — Follow GeminiPDFTests and the existing multi-turn tool tests for both PDF paths and general and contextual chats. Verify zero new Assets before saving, V1 → V4 refinement, exact displayed file contents after save, explicit save and attach, picker cancellation, repeated attachment, new versions, Theme inheritance and Tag restrictions. Reopen offline and delete the chat. Verify preview cleanup and surviving saved Assets.
- **Direct print** — Extend PrintBatchStoreTests and DirectPrintingIntegrationTests for an unsaved PDF. Verify selected bytes, preflight failure, cancellation, confirmation and unchanged Vault and Prep Checklist state without sending a real classroom print job.
- **Native UI** — Reserve XCUIApplication tests for behaviours best verified on screen. Check key-gated menu visibility, reading controls, sheet expansion and dismissal, scroll restoration, editable shortcuts, banner routing, version navigation, sharing and the Lesson picker. Use Swift Testing for non-UI behaviour.

## Out of Scope

- Launching directly from a Slot, Asset or Timetable Week. The first release opens from a Lesson and can use its originating Slot.
- Replacing an existing Asset file, changing Already Made or resetting Prep Steps. Roadmap item 7 covers replacement.
- Concurrent or queued Gemini requests, guaranteed execution while iOS suspends Cubby, system notifications and automatic send on reconnect.
- Syncing Planning Chats, drafts or previews, a separate recently generated materials browser, and general-purpose bulk sharing.
- Desktop Gemini UI, student records and changes to the established printing or destructive-action approval rules.

## Further Notes

The More menu prototype illustrates placement and the sheet workflow. The product decisions above govern persistence and real tool behaviour. ADR-0016 governs the native companion and embedded MCP. ADR-0017 governs direct printing. ADR-0018 records the lifetime of generated materials.
