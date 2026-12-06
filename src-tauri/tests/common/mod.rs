#![allow(dead_code)]

use std::io::Cursor;

use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::vault::{
    SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput, Vault,
};
use serde_json::Value;

pub fn run_stdio_session(vault: Vault, messages: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for msg in messages {
        input.push_str(&serde_json::to_string(msg).expect("serialize request"));
        input.push('\n');
    }

    let mut output = Vec::new();
    let mut server = McpServer::new(vault);
    server
        .serve(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve stdio");

    String::from_utf8(output)
        .expect("utf8 stdout")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
        .collect()
}

pub fn parse_tool_ok(response: &Value) -> Value {
    assert!(
        response.get("error").is_none(),
        "unexpected JSON-RPC error: {response}"
    );
    assert_eq!(
        response["result"]["isError"], false,
        "expected tool success, got error: {response}"
    );
    serde_json::from_str(
        response["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text"),
    )
    .expect("valid JSON tool payload")
}

pub fn sample_template_input() -> SaveScheduleTemplateInput {
    SaveScheduleTemplateInput {
        active_weekdays: vec![1, 2, 3, 4, 5],
        rows: vec![
            ScheduleTemplateRowInput {
                id: None,
                start_time: "08:30".to_string(),
                end_time: Some("09:00".to_string()),
                default_label: Some("Circle Time".to_string()),
                slots: vec![],
            },
            ScheduleTemplateRowInput {
                id: None,
                start_time: "10:30".to_string(),
                end_time: Some("11:15".to_string()),
                default_label: Some("IB".to_string()),
                slots: vec![
                    ScheduleTemplateSlotInput {
                        weekday: 2,
                        label_override: Some("P.E.".to_string()),
                        no_plan_needed: true,
                    },
                    ScheduleTemplateSlotInput {
                        weekday: 4,
                        label_override: Some("Music".to_string()),
                        no_plan_needed: false,
                    },
                ],
            },
        ],
    }
}

pub fn sample_three_row_template_input() -> SaveScheduleTemplateInput {
    let mut template = sample_template_input();
    template.rows.push(ScheduleTemplateRowInput {
        id: None,
        start_time: "14:00".to_string(),
        end_time: None,
        default_label: Some("Music".to_string()),
        slots: vec![],
    });
    template
}
