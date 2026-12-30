use std::fs;

use serde_json::{Value, json};

#[test]
fn claude_sessions_on_windmill_may_do_what_is_written_here_and_nothing_else() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/projects/windmill/claude-permissions.json"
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

#[test]
fn opencode_sessions_on_windmill_may_do_what_is_written_here_and_nothing_else() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/projects/windmill/opencode-permissions.json"
    );
    let list: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();

    let expected = [
        ["read", "*", "allow"],
        ["glob", "*", "allow"],
        ["grep", "*", "allow"],
        ["edit", "*", "allow"],
        // OpenCode counts removing a worktree as an edit of its folder.
        ["edit", "/*", "deny"],
        ["edit", "../*", "deny"],
        ["edit", ".", "deny"],
        ["edit", ".github/*", "deny"],
        ["edit", ".opencode/*", "deny"],
        ["edit", "opencode.json*", "deny"],
        ["subagent", "*", "allow"],
        ["windmill_roadmap_get_tree", "*", "allow"],
        ["windmill_roadmap_get_nodes", "*", "allow"],
        ["windmill_roadmap_find_nodes", "*", "allow"],
        ["windmill_roadmap_get_progress", "*", "allow"],
        ["windmill_roadmap_get_diagnostics", "*", "allow"],
        ["windmill_roadmap_list_trees", "*", "allow"],
        ["windmill_roadmap_update_nodes", "*", "allow"],
        ["windmill_roadmap_change_edges", "*", "allow"],
        ["windmill_roadmap_create_node", "*", "allow"],
        ["windmill_roadmap_add_kind", "*", "allow"],
        ["windmill_roadmap_update_kind", "*", "allow"],
        ["shell", "ls *", "allow"],
        ["shell", "git status *", "allow"],
        ["shell", "git log *", "allow"],
        ["shell", "git diff *", "allow"],
        ["shell", "git show *", "allow"],
        ["shell", "git branch --show-current", "allow"],
        ["shell", "git add *", "allow"],
        ["shell", "git commit *", "allow"],
        ["shell", "git fetch origin", "allow"],
        ["shell", "git ls-remote origin", "allow"],
        ["shell", "git merge origin/main", "allow"],
        ["shell", "git push -u origin HEAD", "allow"],
        ["shell", "git push origin HEAD", "allow"],
        ["shell", "gh pr create *", "allow"],
        ["shell", "gh pr edit *", "allow"],
        ["shell", "gh pr view *", "allow"],
        ["shell", "gh pr diff *", "allow"],
        ["shell", "gh pr checks *", "allow"],
        ["shell", "gh run list *", "allow"],
        ["shell", "gh run view *", "allow"],
        ["shell", "gh run watch *", "allow"],
        ["shell", "cargo build *", "allow"],
        ["shell", "cargo check *", "allow"],
        ["shell", "cargo test *", "allow"],
        ["shell", "cargo clippy *", "allow"],
        ["shell", "cargo fmt *", "allow"],
        ["shell", "npm ci", "allow"],
        ["shell", "npm test *", "allow"],
        ["shell", "npm run *", "allow"],
        ["shell", "mkdir *", "allow"],
        ["shell", "*>*", "deny"],
        ["shell", "*<*", "deny"],
        ["shell", "*`*", "deny"],
        ["shell", "*$(*", "deny"],
        ["shell", "*--output*", "deny"],
    ];
    let expected = expected.map(|[action, resource, effect]| {
        json!({"action": action, "resource": resource, "effect": effect})
    });
    assert_eq!(list, json!({"permissions": expected.to_vec()}));
}
