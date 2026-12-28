# The branch with Gemini

`gemini-assistant` is the official [Smooth](https://github.com/fursonek/smooth) plus a chat with Gemini. It has the version number of the
official release it is built on.

## Using it

Paste a key from [Google AI Studio](https://aistudio.google.com/apikey) under *Settings → Gemini*. The star then appears left of the pill.
Without a key, *Show this island* on the same page brings it too, and a click on it asks for the key.

| Keys | |
|---|---|
| <kbd>Win</kbd>+<kbd>C</kbd> or the Copilot key | open the chat, or close it. Stays with Windows until there is a key or the island is on the bar |
| the same, held for half a second | talk without opening the chat. The star glows blue while it listens and thinks; the chat opens with the answer and leaves the keyboard where it is. Held again, it stops listening and sends. If the star is not on the bar, the chat opens at once |
| <kbd>Ctrl</kbd>+<kbd>M</kbd> | talk; it ends when you pause |
| <kbd>Esc</kbd> | stop what it is doing, then close |

With *Keep the chat closed for spoken answers* a question asked by holding the key is only answered aloud. The chat still opens when there is
no voice to read with, or when something goes wrong.

The conversation, your voice while you talk to it, the time and your language go to Google. With a free key Google may use them to improve
its products. The key is in `%LOCALAPPDATA%\Smooth\gemini.key`, encrypted by Windows for your user. The conversation is never written to the disk.

It only answers: it cannot see the screen, open files, run anything or search the web.

## A new official version

```
.\tools\upstream.ps1 -Push       merge it; GitHub tests, builds and publishes it on this fork
.\tools\upstream.ps1 -Install    merge it, build it here and install it
.\tools\upstream.ps1             only merge it
```

If Windows does not run scripts, put `powershell -ExecutionPolicy Bypass -File` in front.

`-Push` needs Actions switched on once in the fork, under its *Actions* tab. Copies built from this branch look for new versions in the fork,
not at the original, so *Update now* never takes the assistant away.

If both sides changed the same lines, the script names the files and stops. `git merge --abort` goes back to how it was. If it merges but the
tests fail, nothing is published or installed.

## Keeping it easy to merge

- What belongs to the assistant is in files of its own, most of them called `gemini…`; `chat.rs`, `secret.rs` and `voice.rs` are the others.
  A file next to an official one is included from it with `#[path]`, so that it can use what is private there.
- In official files there are only single lines, and in lists they stand in the middle: new entries of the original come at the end.
- `Cargo.toml` and `Cargo.lock` at the top, `CHANGELOG.md`, `README.md`, `docs/DESIGN.md` and `lang/` stay exactly as they are in the original. They change with every version.
- Its texts are in `crates/core/src/gemini.txt`. A language that is not in there shows them in English.
