use serde_json::Value;

use crate::mcp::protocol::{GetPromptResult, JsonRpcError, PromptDefinition};
use crate::vault::Vault;

pub fn list_prompts() -> Vec<PromptDefinition> {
    Vec::new()
}

pub fn get_prompt(
    _vault: &Vault,
    name: &str,
    _arguments: Option<Value>,
) -> Result<GetPromptResult, JsonRpcError> {
    Err(JsonRpcError::invalid_params(format!(
        "Unknown prompt: {name}"
    )))
}
