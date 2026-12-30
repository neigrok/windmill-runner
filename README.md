# windmill-runner

Feeds a [Windmill](https://windmill.works) roadmap to your coding agent, one node at a time.

It is a thin wrap around the agent. You start `windmill-runner` in a terminal, and start Claude Code, OpenCode or another
agent inside it. The agent looks and works as it always does, with your own settings. The runner adds two things:

- **a status line** under the agent: the roadmap, how the polling goes, and the node being worked;
- **the next node**, typed into the agent when it is ready for one, in a fresh conversation.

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

Go to your project's folder, in a plain terminal or in one of [herdr](https://herdr.dev/download/)'s, and start
`windmill-runner`. It opens a menu at the step that is next:

1. **Sign in** to Windmill, in the browser.
2. **Choose a roadmap** in a tree of your folders, the roadmaps in them, and the roadmaps inside their nodes. `/`
   searches all of them, closed branches too: type any part of a title, in capitals or not, or paste an id or an address.
3. **Choose the kind of node** for your agent. The list shows how many of each are ready.
4. **Start the agent**: `claude` or `opencode`, whichever is installed, or another command with its arguments, such as
   `claude --model opus`.

```
Start your agent on developer nodes of My roadmap
❯ claude
  opencode
  Another command
  Another roadmap
  Sign in again
  Leave
↑↓ move · Enter choose · Esc back · Ctrl-C leave
```

The tree of roadmaps shows how many nodes of each are done:

```
Choose a roadmap
  ▾ Work  folder of 2
    ▾ My roadmap  18 of 41 done
❯       The import  3 of 9 done
    ▸ Another roadmap  46 of 52 done
    Learn to sail  6 of 17 done
/ search · ↑↓ move · ←→ open · Enter choose · r reload · Esc back · Ctrl-C leave
```

| Sign | |
|---|---|
| `▸` `▾` | a branch, closed and open |
| `…` | it is not known yet whether there are roadmaps inside. The top of the tree shows at once, and the rest is read a few at a time. The last line says how many are left, because a search can miss those |
| `✗` | what is inside could not be read, and why. The others are not affected. `r` tries again |

The sign-in is remembered, and so are the roadmap, the kind and the agent for each folder. The next time the menu opens
at the last step with the agent used last marked, so Enter starts it. The tree opens at the roadmap chosen last.

| Key | |
|---|---|
| `↑` `↓` | move. A list longer than the window scrolls |
| `→` `←` | open a branch of the tree, and close it. `←` on a closed one goes to the branch above |
| Enter | choose. On a folder, open or close it |
| `/` | search the roadmaps. Esc closes the search and shows the whole tree again |
| `r` | read the roadmaps again |
| Esc | one step back. From the sign-in, which is the first step, it leaves |
| Ctrl-C | leave |

When the agent ends you are back in the menu.

## What happens then

- The agent gets the first available node of your kind, with the guides above it. It is asked to mark the node complete
  when it is done, or to put a node of yours in front of it when it needs you.
- When it is done, the runner starts a fresh conversation and types the next node into it.
- When it needs you, write the answer on your node in Windmill and complete it. The agent is told that its node can be
  worked again, and gets other nodes meanwhile.
- When it stops and has done neither, you may be talking to it, so nothing is typed. Once nobody has pressed a key for 10
  minutes it is reminded that its node is still open. That happens once for each time it gets a node, and not
  while a text of yours may stand unsent in its input.
- You can type to the agent at any time. The runner never types into text you have not sent yet.

It looks at the roadmap every 30 seconds, and at once when the agent gets ready.

The runner knows that an agent is ready because the agent says so, with the status reports (OSC 7501) that Claude Code
and OpenCode send to their terminal. An agent that sends none runs as well, but gets no nodes: the line says
`the agent has not said it is ready`.

Inside herdr those reports go on to herdr, so it shows the agent's state as if the runner were not there.

### Fresh conversations

A node that is done only fills the agent's context. So before a node that is not the one it handed over last, the runner
types the agent's own command for a fresh conversation: `/clear` in Claude Code, `/new` in OpenCode.

| The node | The conversation |
|---|---|
| the first one after the agent starts | stays: you may have resumed or prepared it |
| a new one after another | is cleared |
| the same one again, with none in between | stays: the agent still remembers the node |
| one it had before, with others in between | is cleared. The agent gets the whole node and its guides again, and reads there what was done and answered |

Nothing is lost by it. The agent keeps the old conversation, and you can open it again with `/resume` in Claude Code and
`/sessions` in OpenCode. If the command does not work, the node is typed in all the same. Any other agent is left as it
is, and gets every node in one conversation.

## What the line says

| | |
|---|---|
| `● … polling, 3 ready` | connected; so many nodes of your kind are available |
| `✗ … not signed in` | the sign-in ended. Leave the agent and choose `Sign in again` |
| `✗ …` with another reason | Windmill could not be read. It tries again by itself |
| `handing it over` | the node is being typed in |
| `did not start on it` | the node was typed in three times and the agent did not begin. It may be signed out, or its provider refused it |
| `waits until you send your text` | you have typed something and not sent it |
| `waits for you` | the agent asks you something, such as a permission |
| `stopped, its node is still open` | the agent ended its turn without completing the node. It is reminded once, after 10 minutes without a key of yours. If it stops again, tell it how to go on |

In a narrow window the titles are shortened, the roadmap's first. What the agent does stays.

## What it keeps

Two files in `~/.local/share/windmill-runner` (or in `$XDG_DATA_HOME/windmill-runner`):

- `credentials.json`: the sign-in, which only you can read. The runner may read your roadmaps and change nothing. Delete
  the file to sign out.
- `places.json`: the roadmap, the kind and the agent chosen last in each folder.

`WINDMILL_ENDPOINT` names another Windmill than `https://windmill.works/mcp`.

## Work on the runner

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`AGENTS.md` holds the rules for the code.
