# Keep generated versions with the Planning Chat until the teacher saves them

Saving every generated PDF as a synced **Asset** fills the **Vault** with discarded experiments, while deleting previews on dismissal loses work teachers need offline. Following ADR-0016, general and contextual **Planning Chats** own their **Temporary Previews** and version history on the iPhone, outside **Vault** sync, until chat deletion. An explicit save or attachment creates an independent **Asset** that survives chat deletion.

## Consequences

The app must retain preview files across launches and clean them up with the conversation. Preview, sharing and printing must work before an **Asset** exists. The native preview print action uses the direct-print checks in ADR-0017 while keeping embedded MCP printing restricted to **Assets** and excluding arbitrary file paths.
