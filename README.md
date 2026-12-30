# windmill-runner

Feeds a [Windmill](https://windmill.works) roadmap to your coding agent, one node at a time.

It is a thin wrap around the agent. You start `windmill-runner` in a terminal, and start Claude Code, OpenCode or another
agent inside it. The agent looks and works as it always does, with your own settings. The runner adds two things:

- **a status line** under the agent: the roadmap, how the polling goes, and the node being worked;
- **the next node**, typed into the agent when it is ready for one.

```
● My roadmap · polling, 3 ready │ Write the import · working
```

How the agent does its work is between you and the agent.

## Install

It has been tried on macOS only. You need [Rust](https://rustup.rs) with rustup.

```sh
git clone https://github.com/neigrok/windmill-runner
cd windmill-runner
cargo install --locked --path .
```

To update, run `git pull` and the last command again.

Your agent needs its own connection to Windmill, so that it can read its node and mark it complete. Once:

```sh
claude mcp add --scope user --transport http windmill https://windmill.works/mcp     # then /mcp in Claude Code
opencode mcp add --global windmill --url https://windmill.works/mcp                  # then opencode mcp auth windmill
```

## Use

Go to your project's folder, in a plain terminal or in one of [herdr](https://herdr.dev/download/)'s, and start it:

```
$ windmill-runner
Sign in first: `login`
windmill> login
Signed in.
Choose a roadmap: `roadmap`
windmill> roadmap
   1  My roadmap (4 of 12 done)
Which one, by number or id? 1
My roadmap
   1  owner (2 ready)
   2  developer (3 ready)
Which kind of node is for your agent? 2
My roadmap · developer nodes. Start your agent, such as `claude` or `opencode`
windmill> claude
```

The sign-in and each folder's roadmap are remembered: the next time, only the last line is left.

| Command | |
|---|---|
| `login` | sign in to Windmill in the browser |
| `roadmap` | choose the roadmap and the kind of node, for this folder |
| `roadmap <id>` | the same, for a roadmap by its id, such as one inside a node |
| `help`, `exit` | |
| anything else | is started as your agent, with its arguments: `claude --model opus` |

When the agent ends you are back at `windmill>`.

## What happens then

- The agent gets the first available node of your kind, with the guides above it. It is asked to mark the node complete
  when it is done, or to put a node of yours in front of it when it needs you.
- When it is done, the next node is typed into the same conversation.
- When it needs you, write the answer on your node in Windmill and complete it. The agent is told that its node can be
  worked again, and gets other nodes meanwhile.
- When it stops and has done neither, nothing is typed. You may be talking to it.
- You can type to the agent at any time. The runner never types into text you have not sent yet.

It looks at the roadmap every 30 seconds, and at once when the agent gets ready.

The runner knows that an agent is ready because the agent says so, with the status reports (OSC 7501) that Claude Code
and OpenCode send to their terminal. An agent that sends none runs as well, but gets no nodes: the line says
`the agent has not said it is ready`.

Inside herdr those reports go on to herdr, so it shows the agent's state as if the runner were not there.

## What the line says

| | |
|---|---|
| `● … polling, 3 ready` | connected; so many nodes of your kind are available |
| `✗ … not signed in` | the sign-in ended. Leave the agent and type `login` |
| `✗ …` with another reason | Windmill could not be read. It tries again by itself |
| `handing it over` | the node is being typed in |
| `did not start on it` | the node was typed in three times and the agent did not begin. It may be signed out, or its provider refused it |
| `waits until you send your text` | you have typed something and not sent it |
| `waits for you` | the agent asks you something, such as a permission |
| `stopped, its node is still open` | the agent ended its turn without completing the node. Tell it how to go on |

## What it keeps

Two files in `~/.local/share/windmill-runner` (or in `$XDG_DATA_HOME/windmill-runner`):

- `credentials.json`: the sign-in, which only you can read. The runner may read your roadmaps and change nothing. Delete
  the file to sign out.
- `places.json`: the roadmap and the kind chosen in each folder.

`WINDMILL_ENDPOINT` names another Windmill than `https://windmill.works/mcp`.

## Work on the runner

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`AGENTS.md` holds the rules for the code.
