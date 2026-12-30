# windmill-runner

Runs one agent on a [Windmill](https://windmill.works) roadmap by itself. It takes the next available node of the
agent's kind, has Claude Code work it in a [herdr](https://herdr.dev) terminal and a git worktree of its own, and takes
the next.

```sh
cargo build --release
caffeinate -i target/release/windmill-runner ~/agents/windmill-dev-1.json
```

`caffeinate -i` keeps the Mac awake while it runs. Copy `projects/windmill/config.example.json` for the config:

| Field | |
|---|---|
| `endpoint` | Windmill's MCP endpoint |
| `keyCommand` | a command that prints the agent's MCP key, such as one that reads it from the Keychain |
| `tree` | the roadmap's id |
| `kind` | the kind of node the agent takes, by the label the legend shows |
| `repository` | the clone its worktrees are made from. Open Claude Code there once and trust the folder |
| `workspace` | a folder of the runner's own, outside the repository |
| `settings` | what a session may do: `projects/windmill/permissions.json` |
| `model` | the model its sessions use |
| `claude`, `herdr` | the two programs, where they are not `claude` and `herdr-core` |

Paths are absolute.

## What it does

Every 30 seconds it looks at its terminals and the roadmap, then does one step.

- **Which node.** A node it holds that can be worked again comes first. Otherwise it is the first available node of its
  kind, in the roadmap's order, that opens no roadmap. It works one at a time.
- **Where.** `<workspace>/<roadmap>/worktrees/<node>`, on the branch `agent/<roadmap>/<node>`, from a fresh
  `origin/main`. When the node is done the worktree goes, with the files git ignores in it, and
  the branch stays. A worktree with uncommitted work stays.
- **A question.** The session puts an Owner node in front of its own and stops. The runner takes other nodes meanwhile,
  and the same session goes on once its node is available again.
- **A session that stops early** is reminded once. After that the runner says it needs you.
- **A restart.** Stopping the runner leaves its sessions open, and the next start finds them again.
- **A lost conversation.** Claude Code deletes old ones. A new session then takes over in the same worktree.

The sessions show up in herdr's app in a space of their own. You can read along and type to one at any time.

## What a session may do

`permissions.json` is the whole list, and everything else is refused without asking. A session cannot merge, pushes only
its own branch, cannot edit `.github`, cannot delete nodes or roadmaps, and sees none of gym's tools.

The list is no wall. A build or a test runs code the session wrote, with everything your user account may do. That
includes the key, which today opens the whole Windmill account, and writing the workflow its list keeps it from
editing. A pushed workflow runs before anybody has reviewed it, so protect `main` in the repository's settings.

Sessions run on the Claude subscription this Mac is signed in to. The runner cannot see one move on to paid extra usage,
so turn that off in your Claude account if you do not want it.
