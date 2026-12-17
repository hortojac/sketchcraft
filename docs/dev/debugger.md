# God mode: the debugger

↑ ↑ ↓ ↓ ← → ← → B A, typed anywhere but in a text field, opens it; the same again closes it. Code: `app/src/debug/`.
Tests: `app/tests/debuglog.test.ts`, `tools/ui-tests/god-mode.mjs`.

- **`log.ts`** records from the first moment (`startDebugLog` in `main.tsx`), so a bug from before the window was opened is
  there. Each entry has a time, a severity, a subsystem (`engine`, `plugin`, `script`, `app`, `window`), and for an engine
  command its id and how long it took. What feeds it:
  - every engine command, the person's and plugins': `followCommand` around `execHere` and `execPluginHere` (`engine.ts`)
  - the app's own error messages (`say(…, true)` in `App.tsx`) and a script's error (`scripts/runner.ts`)
  - `console.error`, `console.warn`, uncaught errors and rejected promises
- **It is bounded.** Two lists: 300 problems and 1,000 commands, each also capped at 200,000 characters; the oldest go
  first. Problems are apart so that a drag's commands can't push an error out, and each keeps the six commands before it.
  The same problem again raises a count. A command is kept as its name and the length of its longest list, never its
  contents.
- **Private.** In memory only; nothing is saved or sent. `clean` takes out file paths and email addresses before an entry
  is kept. Objects given to `console.error` are noted as their type only. Names people type (a plugin's, a group's in an
  error) can still appear, so the window says to read a report before posting it.
- **`report.ts`** writes the Markdown, in English, under GitHub's 65,536 characters. **`code.ts`** reads the keys; it runs
  before the app's shortcuts and keeps the last B and A from picking a tool.

Not covered: a crash of the whole desktop app (nothing is left to show), and errors inside a plugin that the plugin
catches itself.
