# Write a plugin in 10 minutes, and publish it

A plugin is a little JavaScript that adds commands to SketchCraft. You can do all of this in the browser.

## Write it

1. Open the [plugin template](https://github.com/jasonsutter87/sketchcraft-plugin-template) and choose **Use this template ›
   Create a new repository**. Make it public.
2. In `plugin.json`, change the name, author and description. The name is what people see, and nobody else in the library
   may have it.
3. Download your repository (**Code › Download ZIP**) and put its folder in `Documents/SketchCraft/Plugins/`. In SketchCraft,
   open **File › Plugins**: your command is there.
4. Change `main.js` and run the command again to see what it does now. The sample builds a row of posts from a form:

```js
sketchcraft.command("posts", async (ctx) => {
  const a = await ctx.ask({ title: "Row of posts", fields: [{ id: "count", label: "How many", type: "number", value: 5 }] });
  if (!a) return; // cancelled
  for (let i = 0; i < a.count; i++) {
    const base = await ctx.run({ cmd: "polygon", points: [[i, 0, 0], [i + 0.1, 0, 0], [i + 0.1, 0.1, 0], [i, 0.1, 0]] });
    if (base.ok) await ctx.run({ cmd: "pushpull", face: base.face, distance: 1 });
  }
});
```

Sizes are meters, and everything one run does is one Undo. [Writing a plugin](PLUGINS.md) has the rest: forms, tools that
follow the cursor, files, downloads and tool bar buttons. Our own plugins are examples to copy from:
[core/plugins](../core/plugins).

## Publish it

1. Put your changes in your repository (**Add file › Upload files**).
2. **Actions › release › Run workflow.** It tests the plugin, zips it and makes a release. The release page shows the
   **entry** for the library, filled in.
3. In [sketchcraft-plugins](https://github.com/jasonsutter87/sketchcraft-plugins), **Add file › Create new file**. Name it
   `plugins/<id>.json`, paste the entry, and propose the change.
4. Add a picture of what it does to the same pull request: `pictures/<id>-1.jpg`.

A bot downloads the zip and says what it found, and what to change if something is wrong. When a maintainer merges it, people
can find it under **Manage plugins… › Browse**, and they get your updates there too.

For a new version, change the version in `plugin.json`, run the release again, and edit your entry.

## What the bot checks

- The zip installs in SketchCraft: `plugin.json` and `main.js`, at most 64 files and 8 MB.
- `main.js` loads, and adds every command `plugin.json` names.
- `plugin.json` has a name nobody else has, a version, a description, and `requires`: the oldest SketchCraft you tried it with.
- The hosts under `network` are real host names. People see them before they install.
- The entry's version and SHA-256 are the zip's, and the zip is attached to a release of the repository it names.

You can run the same check yourself: `sketchcraft check-plugin my-plugin.zip`.

## Community and Reviewed

A new plugin is **Community**: the app says nobody has read its code, and asks before installing it. When a maintainer has
read the code of that exact zip it is **Reviewed**. A new version is Community again until it has been read.

Either way a plugin runs in a sandbox: it can use modeling commands, read only files the person picks, and download only from
the hosts it lists.

SketchUp Ruby extensions aren't listed: people install those with **Install from file…**.
