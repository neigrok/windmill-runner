# windmill-runner

Runs a coding agent on a [Windmill](https://windmill.works) roadmap by itself. It takes the next available node of the
agent's kind, has Claude Code or OpenCode work it in a terminal and a git worktree of its own, and takes the next. When
a session needs a decision it puts a question on the roadmap, and goes on once you have answered.

- [Install](#install)
- [Set up an agent](#set-up-an-agent)
- [Use it](#use-it)
- [How it works](#how-it-works)
- [What a session may do](#what-a-session-may-do)
- [When something is wrong](#when-something-is-wrong)

## Install

It has been tried on macOS only. You need:

| | |
|---|---|
| [Rust](https://rustup.rs) | with rustup, which picks the version this repository names |
| git and [GitHub's `gh`](https://cli.github.com) | signed in, with `gh auth login` |
| [herdr](https://herdr.dev/download/) | keeps the sessions' terminals. The app sets up `herdr-core`, which the runner uses. For `herdr-core` alone: `curl -fsSL https://releases.herdr.dev/core/install.sh \| sh` |
| a coding agent | [Claude Code](https://code.claude.com/docs/en/setup), signed in to a subscription, or [OpenCode](https://opencode.ai/docs/) 2, with a provider added by `opencode auth login` |

Then:

```sh
git clone https://github.com/neigrok/windmill-runner
cd windmill-runner
cargo install --locked --path .
```

Keep the clone: the lists of what a session may do are in it. To update, run `git pull` and the last command again, then
restart the runner.

## Set up an agent

**1. Make its key.** Sign in to Windmill, open [Connect AI tools](https://windmill.works/app/connect), then *For clients
without sign-in*, and create a key. It is shown once. Put it in the Keychain, in a Terminal window:

```sh
security add-generic-password -U -a "$USER" -s windmill-agent-dev-1 -w
```

It asks for the key twice and shows nothing as you paste, so the key stays out of your shell's history. Check that all
43 characters arrived:

```sh
security find-generic-password -s windmill-agent-dev-1 -w | tr -d '\n' | wc -c
```

The key opens your whole Windmill account, not one roadmap.

**2. Protect `main`** in the GitHub repository the agent works on. Without that, what a session pushes can reach `main`
through a workflow before you have seen it.

**3. Choose a clone** for the worktrees to be made from. Its remote is called `origin` and its main branch `main`. For
Claude Code, run `claude` there once and trust the folder.

**4. Write the config.** Copy the example for your coding agent and fill it in:

```sh
mkdir -p ~/agents
cp projects/windmill/claude.example.json ~/agents/windmill-dev-1.json     # or opencode.example.json
```

| Field | |
|---|---|
| `endpoint` | Windmill's MCP endpoint |
| `keyCommand` | a command that prints the agent's key |
| `tree` | the roadmap's id, `t_…`, from its address |
| `kind` | the kind of node the agent takes, by the label the roadmap's legend shows |
| `repository` | the clone from step 3 |
| `workspace` | a folder of the runner's own, outside the repository |
| `codingAgent` | `claude` or `opencode` |
| `settings` | what a session may do: `claude-permissions.json` or `opencode-permissions.json` |
| `model` | `opus` for Claude Code, `provider/model` for OpenCode (`opencode models` lists them) |
| `program`, `herdr` | optional: the two programs, where they are not `claude` or `opencode`, and `herdr-core` |

Paths are absolute. The lists in `projects/windmill` are written for Windmill's own repository, which uses cargo and npm.
For another project, copy one and change its commands.

**On the model:** a session has to notice when it should ask you. In a trial, GPT-5.4 nano made up an answer that only
the owner knew, and GLM 5.3 Flash asked. Try a small model on a roadmap that does not matter first.

## Use it

**Prepare the roadmap.** The runner takes nodes of its kind that are available, in the roadmap's order. A session knows
only what its node and the guides say, so write each node to stand alone, with how to tell that it is done.

**Start it:**

```sh
caffeinate -i windmill-runner ~/agents/windmill-dev-1.json
```

`caffeinate -i` keeps the Mac awake. The runner prints a line when it does something, and nothing while a session works:

```
write-greeting: session 3368097b-01be-4176-917b-045e498eb31e is open in herdr
write-greeting: no longer the agent's, so it is let go
```

**Watch.** The sessions are in herdr's app, in a space named after the roadmap, one tab for each node. You can read along
and type to one at any time.

**Answer.** A question is a node of the kind *Owner* in front of the session's own node. A pull request that is ready to
merge is asked for in the same way. Write your answer on the node and complete it. The same session then goes on. If you
complete it without writing anything, the choice the session recommended stands.

**Stop it** with Ctrl-C. Its sessions stay open, and the next start finds them again.

**Several agents** are several configs, each with a kind and a workspace of its own.

## How it works

Every 30 seconds it looks at its terminals and the roadmap, then does one step.

- **Which node.** A node it holds that can be worked again comes first. Otherwise it is the first available node of its
  kind, in the roadmap's order, that opens no roadmap. It works one at a time.
- **Where.** `<workspace>/<roadmap>/worktrees/<node>`, on the branch `agent/<roadmap>/<node>`, from a fresh
  `origin/main`. When the node is done the worktree goes, with the files git ignores in it, and the branch stays. A
  worktree with uncommitted work stays.
- **A question.** The runner takes other nodes while a session waits for you.
- **A session that stops early** is reminded once. After that the runner says it needs you.
- **A lost conversation.** Claude Code deletes old ones, and a new session then takes over in the same worktree. OpenCode
  starts an empty conversation instead, and its rules tell it to read the node and its branch first.

## What a session may do

The list in `settings` decides, and what is not on it is refused without asking. Claude Code also lets common commands
through that only read, such as `ls` and `git log`. On Windmill's lists a session cannot
merge, pushes only its own branch, cannot edit `.github`, cannot delete nodes or roadmaps, and sees none of gym's tools.

The list is no wall. A build or a test runs code the session wrote, with everything your user account may do. That
includes the key, and writing the workflow its list keeps it from editing.

| | Claude Code | OpenCode |
|---|---|---|
| Your own settings and MCP servers | left out | left out |
| The repository's own settings | read | read, but they cannot loosen the list |
| The key | read from the Keychain by Claude Code | held by a small program between OpenCode and Windmill, `windmill-runner bridge` |
| What it costs | your Claude subscription | your account with the provider |

Claude Code can move on to paid extra usage when the subscription's limit is reached, and the runner cannot see that.
Turn it off in your Claude account if you do not want it.

An OpenCode list starts from nothing: what no rule allows is refused, and the last rule that matches decides. `ask` is
not accepted, since nobody would answer.

## When something is wrong

| It says | What to do |
|---|---|
| `keyCommand: it printed no key` | run the command yourself. The Keychain may be locked, or the name differs |
| `Windmill refused the agent's key` | check its length as in step 1. If it is right, make a new key and put it in the Keychain under the same name |
| `the roadmap's legend has no kind with the agent's label` | the kind was renamed. Change `kind` in the config, or the legend |
| `its program ended before the session started` | the screen's text follows. Run `claude` or `opencode` once yourself |
| `its session waits for you` | open its tab in herdr and answer |
| `its session stopped twice` | type to it in herdr, or look at what its node is missing. With OpenCode this is also how a used-up balance shows |
| `its session was closed` | start the runner again to go on with it |
| `another runner is at work in …` | two runners share a `workspace`. Stop one, or give it its own |

## Work on the runner

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`AGENTS.md` holds the rules for the code.
