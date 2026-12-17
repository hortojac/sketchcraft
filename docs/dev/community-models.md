# Community models (#298)

Someone offers a model, we look at it, and if we merge it, it joins the [warehouse](../../warehouse/README.md) with their
name. **Nothing is listed until a person merges it.** Built so far: packing and checking. Not built: the window that
submits, how a submission becomes a pull request, and listing merged models in the warehouse.

Code: `core/src/community.rs`. Tests: `core/tests/community.rs`, `app/tests/community-pr.test.ts`.

## What is sent

`community_preview {ids?}` shows what would go, and `community_pack {ids?, title, description, by, consent}` makes it. Both
only answer; they send nothing, and plugins and agents can't run them. The answer is one folder with two files:

- `model.sketchcraft`: built from a short list of what a part needs (shape, curves, names of groups and materials, plain
  colours and finish, components). Everything else stays behind: pictures, hidden things, scenes, sheets, notes, scans, map
  location, scripts, plugin data, tags. A field added to `Model` later stays out until `plain` is taught it.
- `submission.json`: title, description, the name to credit, the licence (CC0-1.0), **the exact words the person agreed
  to** (`CONSENT`), and the model's fingerprint, size and faces.

Limits: 20,000 faces, 4 MB, 1 mm to 200 m.

## What is checked

A pull request that adds to `warehouse/community/` runs `community-model.yml`: read-only, no secrets, with the checker
built from our branch and not from the pull request. `sketchcraft check-model FOLDER` packs the model again and compares,
so a file with anything extra in it is refused, as is a record that doesn't match its model. `check-pr.mjs` refuses changes
to anything but new model folders. The run lists every name in the file and keeps a drawing of the model.

## What a person still has to judge

Whether it is theirs to give, whether it is something we want (no brands, no real people, nothing hateful or sexual), what
the names say, whether something is hidden inside it, and which pack it belongs in.
