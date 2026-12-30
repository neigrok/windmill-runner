use std::fs;

use serde_json::{Value, json};

#[test]
fn windmill_sessions_may_do_what_is_written_here_and_nothing_else() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/projects/windmill/permissions.json"
    );
    let list: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();

    let expected = json!({"permissions": {
        "allow": [
            "Edit(./**)",
            "Agent",
            "mcp__windmill__roadmap_get_tree",
            "mcp__windmill__roadmap_get_nodes",
            "mcp__windmill__roadmap_find_nodes",
            "mcp__windmill__roadmap_get_progress",
            "mcp__windmill__roadmap_get_diagnostics",
            "mcp__windmill__roadmap_list_trees",
            "mcp__windmill__roadmap_update_nodes",
            "mcp__windmill__roadmap_change_edges",
            "mcp__windmill__roadmap_create_node",
            "mcp__windmill__roadmap_add_kind",
            "mcp__windmill__roadmap_update_kind",
            "Bash(git add *)",
            "Bash(git commit *)",
            "Bash(git fetch origin)",
            "Bash(git ls-remote origin)",
            "Bash(git merge origin/main)",
            "Bash(git push -u origin HEAD)",
            "Bash(git push origin HEAD)",
            "Bash(gh pr create *)",
            "Bash(gh pr edit *)",
            "Bash(gh pr view *)",
            "Bash(gh pr diff *)",
            "Bash(gh pr checks *)",
            "Bash(gh run list *)",
            "Bash(gh run view *)",
            "Bash(gh run watch *)",
            "Bash(cargo build *)",
            "Bash(cargo check *)",
            "Bash(cargo test *)",
            "Bash(cargo clippy *)",
            "Bash(cargo fmt *)",
            "Bash(npm ci)",
            "Bash(npm test *)",
            "Bash(npm run *)",
            "Bash(mkdir *)"
        ],
        "deny": [
            "Edit(./.github/**)",
            "mcp__windmill__gym_*",
            "mcp__windmill__roadmap_delete_*",
            "mcp__windmill__roadmap_remove_kind",
            "mcp__windmill__roadmap_import_subgraph",
            "AskUserQuestion",
            "CronCreate",
            "CronDelete",
            "EnterPlanMode",
            "EnterWorktree",
            "ExitPlanMode",
            "ExitWorktree",
            "ListAgents",
            "Monitor",
            "PushNotification",
            "RemoteTrigger",
            "SavePlugin",
            "ScheduleWakeup",
            "SendMessage",
            "WebFetch",
            "WebSearch",
            "Workflow"
        ],
        "disableBypassPermissionsMode": "disable",
        "disableAutoMode": "disable"
    }});
    assert_eq!(list, expected);
}
