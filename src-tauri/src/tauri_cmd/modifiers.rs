#[cfg(target_os = "macos")]
fn query_command_key_pressed() -> bool {
    // kCGEventSourceStateCombinedSessionState = 1
    const K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION_STATE: i32 = 1;
    // kCGEventFlagMaskCommand = 1 << 20 = 0x0010_0000
    const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state_id: i32) -> u64;
    }

    // SAFETY: CGEventSourceFlagsState is a read-only macOS CoreGraphics query that
    // inspects the combined session modifier flags without requiring Accessibility permissions.
    let flags = unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION_STATE) };
    (flags & K_CG_EVENT_FLAG_MASK_COMMAND) != 0
}

#[cfg(not(target_os = "macos"))]
fn query_command_key_pressed() -> bool {
    false
}

#[tauri::command]
#[specta::specta]
pub fn is_command_key_pressed() -> bool {
    query_command_key_pressed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_key_query_executes_safely_and_returns_bool() {
        let pressed: bool = is_command_key_pressed();
        #[cfg(not(target_os = "macos"))]
        assert!(!pressed);
        let _ = pressed;
    }
}
