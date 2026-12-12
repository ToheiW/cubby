use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use lesson_vault_lib::vault::config::VaultConfigStore;
use lesson_vault_lib::vault::{CreateThemeInput, Vault};
use serde_json::{json, Value};
use tempfile::TempDir;

const BIN_PATH: &str = env!("CARGO_BIN_EXE_lesson-vault-mcp");

fn isolated_cmd(fake_home: &Path) -> Command {
    let mut cmd = Command::new(BIN_PATH);
    cmd.env_remove("LESSON_VAULT_PATH");
    cmd.env("HOME", fake_home);
    #[cfg(target_os = "linux")]
    cmd.env("XDG_CONFIG_HOME", fake_home.join(".config"));
    cmd
}

fn app_config_dir_for_home(fake_home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        fake_home
            .join("Library")
            .join("Application Support")
            .join("com.lessonvault.app")
    }
    #[cfg(not(target_os = "macos"))]
    {
        fake_home.join(".config").join("com.lessonvault.app")
    }
}

fn send_stdio_exchange(cmd: &mut Command, requests: &[Value]) -> (Vec<Value>, String) {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn lesson-vault-mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(req).unwrap()).expect("write request");
        }
    }

    let output = child.wait_with_output().expect("wait for child");
    assert!(
        output.status.success(),
        "expected exit 0, got {:?}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let stderr = String::from_utf8(output.stderr).expect("utf8 stderr");
    let responses = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|err| panic!("non-JSON line on stdout: {line:?} ({err})"))
        })
        .collect();
    (responses, stderr)
}

#[test]
fn print_config_outputs_ready_to_paste_mcp_servers_json() {
    let home = TempDir::new().expect("temp home");

    let out = isolated_cmd(home.path())
        .arg("--print-config")
        .output()
        .expect("run --print-config");
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let parsed: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let server = &parsed["mcpServers"]["lesson-vault"];
    let command_path = server["command"].as_str().expect("command string");
    assert!(
        command_path.ends_with("lesson-vault-mcp"),
        "expected executable path, got {command_path}"
    );
    assert_eq!(server["args"], json!([]));

    let vault_arg = home.path().join("CustomVault");
    let out_with_vault = isolated_cmd(home.path())
        .args(["--print-config", "--vault"])
        .arg(&vault_arg)
        .output()
        .expect("run --print-config --vault");
    assert!(out_with_vault.status.success());
    let parsed_with_vault: Value =
        serde_json::from_slice(&out_with_vault.stdout).expect("valid JSON");
    assert_eq!(
        parsed_with_vault["mcpServers"]["lesson-vault"]["args"],
        json!(["--vault", vault_arg.to_string_lossy()])
    );
}

#[test]
fn supports_help_and_version_flags() {
    let home = TempDir::new().expect("temp home");

    let help = isolated_cmd(home.path()).arg("--help").output().expect("help");
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("--vault"));
    assert!(help_text.contains("--print-config"));

    let version = isolated_cmd(home.path())
        .arg("--version")
        .output()
        .expect("version");
    assert!(version.status.success());
    let version_text = String::from_utf8_lossy(&version.stdout);
    assert!(version_text.contains("lesson-vault-mcp"));
}

#[test]
fn live_stdio_handshake_and_overview_via_vault_flag() {
    let temp = TempDir::new().expect("tempdir");
    let home = TempDir::new().expect("temp home");
    let vault_dir = temp.path().join("KindergartenVault");
    let vault = Vault::create(&vault_dir).expect("create vault");
    vault
        .create_theme(CreateThemeInput {
            name: "The Senses".to_string(),
            icon: "eye".to_string(),
            color: "#10b981".to_string(),
        })
        .expect("create theme");
    drop(vault);

    let mut cmd = isolated_cmd(home.path());
    cmd.arg("--vault").arg(&vault_dir);

    let (responses, _stderr) = send_stdio_exchange(
        &mut cmd,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "smoke-test", "version": "0.1.0" }
                }
            }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "get_vault_overview", "arguments": {} }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "resources/read",
                "params": { "uri": "vault://overview" }
            }),
        ],
    );

    assert_eq!(responses.len(), 4);
    assert_eq!(responses[0]["result"]["serverInfo"]["name"], "lesson-vault-mcp");

    let tools = responses[1]["result"]["tools"].as_array().expect("tools");
    assert!(tools.iter().any(|t| t["name"] == "get_vault_overview"));

    let overview: Value =
        serde_json::from_str(responses[2]["result"]["content"][0]["text"].as_str().unwrap())
            .expect("overview json");
    assert_eq!(overview["name"], "KindergartenVault");
    assert_eq!(overview["themeCount"], 1);
    assert_eq!(overview["themes"][0]["name"], "The Senses");

    let resource_overview: Value =
        serde_json::from_str(responses[3]["result"]["contents"][0]["text"].as_str().unwrap())
            .expect("resource overview json");
    assert_eq!(resource_overview, overview);
}

#[test]
fn resolves_vault_with_strict_precedence_cli_env_then_config_json() {
    let temp = TempDir::new().expect("tempdir");
    let home = TempDir::new().expect("temp home");

    let config_vault_dir = temp.path().join("ConfigVault");
    let env_vault_dir = temp.path().join("EnvVault");
    let cli_vault_dir = temp.path().join("CliVault");
    Vault::create(&config_vault_dir).expect("config vault");
    Vault::create(&env_vault_dir).expect("env vault");
    Vault::create(&cli_vault_dir).expect("cli vault");

    let store = VaultConfigStore::new(app_config_dir_for_home(home.path()));
    store
        .save_last_vault_path(&config_vault_dir)
        .expect("save config.json");

    let overview_req = [json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "get_vault_overview", "arguments": {} }
    })];

    // 1. Fallback to config.json last_vault_path
    let mut cmd_config = isolated_cmd(home.path());
    let (res_config, _) = send_stdio_exchange(&mut cmd_config, &overview_req);
    let overview_config: Value =
        serde_json::from_str(res_config[0]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert_eq!(overview_config["name"], "ConfigVault");

    // 2. LESSON_VAULT_PATH overrides config.json
    let mut cmd_env = isolated_cmd(home.path());
    cmd_env.env("LESSON_VAULT_PATH", &env_vault_dir);
    let (res_env, _) = send_stdio_exchange(&mut cmd_env, &overview_req);
    let overview_env: Value =
        serde_json::from_str(res_env[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(overview_env["name"], "EnvVault");

    // 3. --vault overrides LESSON_VAULT_PATH and config.json
    let mut cmd_cli = isolated_cmd(home.path());
    cmd_cli
        .env("LESSON_VAULT_PATH", &env_vault_dir)
        .arg("--vault")
        .arg(&cli_vault_dir);
    let (res_cli, _) = send_stdio_exchange(&mut cmd_cli, &overview_req);
    let overview_cli: Value =
        serde_json::from_str(res_cli[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(overview_cli["name"], "CliVault");
}

#[test]
fn fails_cleanly_on_stderr_with_empty_stdout_for_missing_or_invalid_vault() {
    let temp = TempDir::new().expect("tempdir");
    let home = TempDir::new().expect("temp home");

    // 1. Missing directory
    let missing = temp.path().join("DoesNotExist");
    let out_missing = isolated_cmd(home.path())
        .arg("--vault")
        .arg(&missing)
        .output()
        .expect("run missing");
    assert!(!out_missing.status.success());
    assert!(
        out_missing.stdout.is_empty(),
        "stdout must stay empty on error, got: {:?}",
        String::from_utf8_lossy(&out_missing.stdout)
    );
    let err_missing = String::from_utf8_lossy(&out_missing.stderr);
    assert!(
        err_missing.contains("does not exist") || err_missing.contains("Vault"),
        "unexpected stderr: {err_missing}"
    );

    // 2. Existing directory missing vault.db
    let not_a_vault = temp.path().join("EmptyDir");
    fs::create_dir_all(&not_a_vault).expect("mkdir");
    let out_invalid = isolated_cmd(home.path())
        .arg("--vault")
        .arg(&not_a_vault)
        .output()
        .expect("run invalid");
    assert!(!out_invalid.status.success());
    assert!(out_invalid.stdout.is_empty());
    let err_invalid = String::from_utf8_lossy(&out_invalid.stderr);
    assert!(
        err_invalid.contains("vault.db"),
        "expected vault.db error on stderr, got: {err_invalid}"
    );

    // 3. No configured vault anywhere
    let out_none = isolated_cmd(home.path()).output().expect("run unconfigured");
    assert!(!out_none.status.success());
    assert!(out_none.stdout.is_empty());
    let err_none = String::from_utf8_lossy(&out_none.stderr);
    assert!(
        err_none.contains("--vault") && err_none.contains("LESSON_VAULT_PATH"),
        "expected actionable guidance on stderr, got: {err_none}"
    );
}

#[test]
fn print_plan_token_persists_across_separate_lesson_vault_mcp_processes() {
    use cubby_print::{DriverDialect, LocalPrinterConfigStore, PrinterConfig};

    let temp = TempDir::new().expect("tempdir");
    let home = TempDir::new().expect("temp home");
    let vault_dir = temp.path().join("PrintProcessVault");
    Vault::create(&vault_dir).expect("create vault");

    let pdf_path = temp.path().join("handout.pdf");
    fs::write(
        &pdf_path,
        b"%PDF-1.4\n1 0 obj << /Type /Page >> endobj\n",
    )
    .expect("write pdf");

    // Configure a local printer with no IPP URI, no macOS preset, and a 1-copy safety cap
    // so process 2 validates the persisted plan without ever invoking CUPS `lp`.
    let printer_store =
        LocalPrinterConfigStore::new(app_config_dir_for_home(home.path()).join("printers.json"));
    printer_store
        .save(&[PrinterConfig {
            id: "test-printer".to_string(),
            name: "Test Copier".to_string(),
            cups_queue: "Test_Copier_Queue".to_string(),
            ipp_uri: None,
            macos_preset_name: None,
            driver_dialect: DriverDialect::GenericCups,
            is_default: true,
            max_copies_per_item: 1,
            max_total_sheets_per_batch: 10,
        }])
        .expect("save printers.json");

    // Process 1: plan_file_print_batch issues a plan_token and exits.
    let mut plan_cmd = isolated_cmd(home.path());
    plan_cmd.arg("--vault").arg(&vault_dir);
    let (plan_responses, _) = send_stdio_exchange(
        &mut plan_cmd,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "plan_file_print_batch",
                "arguments": {
                    "items": [{
                        "file_path": pdf_path.to_string_lossy(),
                        "settings": { "copies": 2 }
                    }]
                }
            }
        })],
    );
    assert_eq!(plan_responses.len(), 1);
    assert_eq!(
        plan_responses[0]["result"]["isError"],
        false,
        "plan failed: {}",
        plan_responses[0]
    );
    let plan_payload: Value = serde_json::from_str(
        plan_responses[0]["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .expect("plan json");
    assert_eq!(plan_payload["safetyCapExceeded"], true);
    let token = plan_payload["planToken"]
        .as_str()
        .expect("planToken")
        .to_string();

    // Process 2 (fresh OS process): submit_print_batch loads the persisted token and enforces
    // the plan's safety cap instead of returning "Unknown plan_token".
    let mut submit_cmd = isolated_cmd(home.path());
    submit_cmd.arg("--vault").arg(&vault_dir);
    let (submit_responses, _) = send_stdio_exchange(
        &mut submit_cmd,
        &[json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "submit_print_batch",
                "arguments": { "plan_token": token, "force": true }
            }
        })],
    );
    assert_eq!(submit_responses.len(), 1);
    assert_eq!(submit_responses[0]["result"]["isError"], true);
    let err_text = submit_responses[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        err_text.contains("Safety cap exceeded"),
        "expected persisted plan to be loaded and hit safety cap, got: {err_text}"
    );
    assert!(!err_text.contains("Unknown plan_token"));
}
