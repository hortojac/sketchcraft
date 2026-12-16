// A command gets `ctx`: what is selected, forms, messages, and ctx.run to use SketchCraft's modeling commands.
// Sizes are always meters. Everything one run does is one Undo.
sketchcraft.command("posts", async (ctx) => {
  const a = await ctx.ask({
    title: "Row of posts",
    ok: "Build",
    fields: [
      { id: "count", label: "How many", type: "number", value: 5, min: 1, max: 100 },
      { id: "spacing", label: "Spacing", type: "length", value: 1.2 },
      { id: "height", label: "Height", type: "length", value: 1 },
    ],
  });
  if (!a) return; // cancelled

  const size = 0.1;
  for (let i = 0; i < a.count; i++) {
    const x = i * a.spacing;
    await ctx.run({ cmd: "begin_group", name: "Post" }); // each post is its own group
    const base = await ctx.run({ cmd: "polygon", points: [[x, 0, 0], [x + size, 0, 0], [x + size, size, 0], [x, size, 0]] });
    if (base.ok) await ctx.run({ cmd: "pushpull", face: base.face, distance: a.height });
    await ctx.run({ cmd: "end_group" });
    if (!base.ok) return ctx.toast(base.error);
  }
  ctx.toast(`${a.count} posts`);
});
