# Keep Gemini turns running and resume from iPhone checkpoints

A **Planning Chat** can involve several model requests and local tools. A lost stream cannot tell us whether a Vault write succeeded. Cubby checkpoints the active round, remaining calls, completed responses, attachments and pending PDF work in a protected, backup-excluded file beside the local chat database. Each **Vault** has its own checkpoint. Credentials stay in Keychain. On recovery Cubby rebuilds the tool catalog and applies the confirmation gate again. An interrupted write with an unknown outcome requires inspection before repeating it.

Cubby requests iOS background time for the whole turn, including local Vault actions, subsequent model requests and PDF generation. Waiting for confirmation ends that period. Approval starts another period. Lock screen progress uses generic labels.

On supported models, ordinary PDF requests automatically use [Gemini background execution](https://ai.google.dev/gemini-api/docs/background-execution). Google stores the standalone brief and result under its interaction retention policy. Classroom tool history and Unsorted Note prompts route PDFs through standard generation. This routing cannot identify names or other personal details entered in an ordinary chat. Standard generation also sends its input to Google.

## Consequences

After saving an interaction ID, Cubby can fetch the PDF without restarting generation. A connection loss before the ID arrives can still cause another billable generation. Native background time is discretionary. A suspended app may need to reopen to fetch the result, finish local work and post a notification. **Temporary Preview** ownership and explicit save rules remain as described in ADR-0018.

## Device verification

Use synthetic worksheet content and an isolated test Vault. Run without an attached debugger.

1. Enable PDF alerts from the Gemini menu. Request an A4 worksheet based on a Vault lesson and immediately lock the phone. Check that the alert contains no worksheet details and the reopened chat has one readable preview.
2. Refine the preview. After submission, interrupt connectivity, lock the phone and restore connectivity. Reopen Cubby and verify that exactly one new version appears.
3. Repeat with a relaunch during polling. Verify that Cubby retrieves the same interaction and does not submit a second generation.
4. Cancel a request and reopen Cubby. Verify that it stays cancelled. Interrupt a pending destructive confirmation and verify that it still requires approval.
5. Ask Gemini to read a test roster before generating a worksheet. Verify that Cubby skips stored generation. Repeat a standard request on an older iOS version and check recovery after background time expires.
