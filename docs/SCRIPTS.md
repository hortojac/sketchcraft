# Scripts

**Window › Scripts** opens a workbench under the model: your scripts at the left, the code in the middle, and what the
last run said under it. Press **Run**, or ⌘+Enter (Ctrl+Enter on Windows and Linux). One Undo takes a run back.

Three scripts are there to start from: *Spiral stair* (an object with values), *Louvre panel* (SketchUp Ruby) and
*Count parts* (reads the model and prints).

## JavaScript

A script is plain JavaScript, with `await` at the top level. These are there:

| | |
|---|---|
| `run({ cmd, … })` | send the engine a command, the same ones [plugins](PLUGINS.md) use. It gives the reply, and **stops the script** if the command is refused (in a plugin, `ctx.run` gives `{ ok: false, error }` instead) |
| `print(…)` | a line in the output |
| `selection`, `units` | what is picked (`{ faces, edges, groups, instances }`, lists of ids) and the model's unit |
| `ask(form)`, `pickFile(options)` | a form to fill in, or a file the person picks |
| `select(things)`, `toast(text)` | highlight things, say something |

Lengths are in meters.

```js
const size = 1;   // [0.1:0.1:5]

const { face } = await run({ cmd: "rect", from: [0, 0, 0], to: [size, size, 0] });
await run({ cmd: "pushpull", face, distance: size });
```

## SketchUp Ruby

Choose **SketchUp Ruby** and write against SketchUp's API. What is covered is in
[SketchUp Ruby scripts](dev/sketchup-ruby.md). A script can't start a tool of its own here; an extension can.

## Values

Every `name = value` line before the first line of other code becomes a field in the **Script** tab at the right. A comment
after it says what it may be:

| In the script | The field |
|---|---|
| `const steps = 14;` | a number |
| `const steps = 14; // [10:18]` | a slider from 10 to 18 |
| `const width = 0.9; // [0.6:0.05:1.2]` | a slider in steps of 0.05 |
| `const wood = "oak"; // [oak, ash]` | a choice |
| `const rail = true;` | a check box |

In Ruby the comment starts with `#`. Changing a field rewrites its line in the code. Once you have run the script, it also
rebuilds the object.

## Build as one object

With this on (the start), what a script makes becomes one component. Running it again replaces what is inside, so the object
stays where you moved or turned it, and its copies change too. If the script fails or makes nothing, the object is left as
it was. Edits made by hand inside it are replaced.

Turn it off for a script that changes things already in the model.

The object carries its script (up to 20,000 characters), in the file too. Pick one and **Open this object's script** brings
the script back. Nothing in a file runs until you press Run. A script shared this way can be read by anyone with the file.

## Save as plugin

**Save as plugin…** turns a script into a plugin: a command in **File › Plugins** that anyone can run without seeing code.
The values at the top become a form that asks for them each time.

- **Add to my plugins** installs it here. Saving the script again offers to replace it, with the next version number.
- **Save .zip…** makes a file to give to someone. They add it with **File › Plugins › Manage plugins… › Install from file…**.

The zip holds `plugin.json` and your code in `main.js` (or `script.rb`), so you can carry on from there by hand: see
[Writing a plugin](PLUGINS.md), and [how to publish one](PUBLISH-A-PLUGIN.md). SketchUp Ruby plugins can be shared as a
file but not listed in the library.

Differences from running it as a script: each run builds a new object (it doesn't replace the last one), and a Ruby plugin
builds straight into the model.

## Limits

A script runs in the sandbox plugins run in: no network and no files except one you pick, modeling and inspection commands
only, at most 10,000 commands and a minute a run. Scripts are kept on this computer, in the app's own storage.
