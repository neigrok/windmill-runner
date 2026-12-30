# windmill-runner

Feeds a [Windmill](https://windmill.works) roadmap to a coding agent, one node at a time. It opens Claude Code or
OpenCode on the next available node, waits until the agent has finished or is waiting for you, and hands over the next.

How the agent works is up to the agent. It runs with your own settings, permissions, model and instructions, as if you
had started it yourself.

## Install

It has been tried on macOS only. You need [Rust](https://rustup.rs) with rustup, git, [herdr](https://herdr.dev/download/)
and [Claude Code](https://code.claude.com/docs/en/setup) or [OpenCode](https://opencode.ai/docs/) 2.

```sh
git clone https://github.com/neigrok/windmill-runner
cd windmill-runner
cargo install --locked --path .
```

To update, run `git pull` and the last command again, then restart the runner.

## Set up

**1. Connect your coding agent to Windmill**, so it can read its node and mark it complete:

```sh
claude mcp add --scope user --transport http windmill https://windmill.works/mcp     # then /mcp in Claude Code
opencode mcp add --global windmill --url https://windmill.works/mcp                  # then opencode mcp auth windmill
```

**2. Make a key for the runner**, which reads the roadmap by itself. In Windmill, open
[Connect AI tools](https://windmill.works/app/connect), then *For clients without sign-in*, and create a key. It is
shown once. Put it in the Keychain, in a Terminal window:

```sh
security add-generic-password -U -a "$USER" -s windmill-agent-dev-1 -w
```

It asks for the key twice and shows nothing as you paste. Check that all 43 characters arrived:

```sh
security find-generic-password -s windmill-agent-dev-1 -w | tr -d '\n' | wc -c
```

**3. Write the config.** Copy `config.example.json`, for example to `~/agents/dev-1.json`, and fill it in:

| Field | |
|---|---|
| `endpoint` | Windmill's MCP endpoint |
| `keyCommand` | a command that prints the runner's key |
| `tree` | the roadmap's id, `t_…`, from its address |
| `kind` | the kind of node the agent takes, by the label the roadmap's legend shows |
| `repository` | a clone of the project. Its remote is `origin` and its main branch `main` |
| `workspace` | a folder of the runner's own, outside the repository |
| `codingAgent` | `claude` or `opencode` |
| `command` | optional: how you start it, such as `["claude", "--model", "opus"]` |
| `herdr` | optional: the program, where it is not `herdr-core` |

Paths are absolute.

Nobody is there to answer when the agent asks for permission. Set it up so that it does not have to, or answer in its
terminal: the runner tells you when it waits.

## Use

```sh
caffeinate -i windmill-runner ~/agents/dev-1.json
```

`caffeinate -i` keeps the Mac awake. The runner prints a line when it does something, and nothing while the agent works.

- **Watch.** Each node has a terminal in herdr's app, in a space named after the roadmap. You can type to it at any time.
- **Answer.** When the agent needs you, it puts a node of yours in front of its own. Write the answer on it and complete
  it, and the same session goes on. The runner hands out other nodes meanwhile.
- **Stop** with Ctrl-C. The sessions stay open, and the next start finds them again.
- **Several agents** are several configs, each with a kind and a workspace of its own.

## How it works

Every 30 seconds it looks at its terminals and the roadmap, then does one step.

- A node it holds that can be worked again comes first. Otherwise it is the first available node of its kind, in the
  roadmap's order, that opens no roadmap. One is worked at a time.
- Each node gets a git worktree, `<workspace>/<roadmap>/worktrees/<node>`, on the branch `agent/<roadmap>/<node>` from a
  fresh `origin/main`. When the node is done the worktree goes and the branch stays. A worktree with uncommitted work
  stays.
- The agent is told its node, the guides above it, and to complete the node or put a node of yours in front of it when
  it stops. If it stops without either it is reminded once, and then the runner tells you.

## When something is wrong

| It says | What to do |
|---|---|
| `keyCommand: it printed no key` | run the command yourself. The Keychain may be locked, or the name differs |
| `Windmill refused the agent's key` | check its length as in step 2. If it is right, make a new key |
| `the roadmap's legend has no kind with the agent's label` | the kind was renamed. Change `kind` in the config, or the legend |
| `its program ended before the session started` | the screen's text follows. Run `claude` or `opencode` once yourself |
| `its session waits for you` | open its terminal in herdr and answer |
| `its session stopped twice` | look at its terminal: it may lack something, or its provider refused it |
| `its session was closed` | start the runner again to go on with it |
| `another runner is at work in …` | two runners share a `workspace`. Give each its own |

## Work on the runner

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`AGENTS.md` holds the rules for the code.
