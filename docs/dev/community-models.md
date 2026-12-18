# Community models (#298)

Someone offers a model, we look at it, and if we merge it, it joins the [warehouse](../../warehouse/README.md) with their
name. **Nothing is listed until a person merges it.** Not built yet: listing merged models in the warehouse.

Code: `core/src/community.rs` (pack, check), `core/src/community_send.rs` (GitHub), `app/src/sharemodel.ts` and
`sharemodelui.tsx` (the window, **File › Share a model**). Tests: `core/tests/community.rs`,
`core/tests/community_send.rs` (a stand-in for GitHub), `app/tests/sharemodel.test.ts`, `app/tests/community-pr.test.ts`,
`tools/ui-tests/share-model.mjs`.

## What is sent

`community_preview {ids?}` shows what would go, and `community_pack {ids?, title, description, by, consent}` makes it. Both
only answer; they send nothing, and plugins and agents can't run them. The answer is one folder with two files:

- `model.sketchcraft`: built from a short list of what a part needs (shape, curves, names of groups and materials, plain
  colours and finish, components). Everything else stays behind: pictures, hidden things, scenes, sheets, notes, scans, map
  location, scripts, plugin data, tags. A field added to `Model` later stays out until `plain` is taught it.
- `submission.json`: title, description, the name to credit, the licence (CC0-1.0), **the exact words the person agreed
  to** (`CONSENT`), and the model's fingerprint, size and faces.

Limits: 20,000 faces, 4 MB, 1 mm to 200 m.

## How it is sent

Desktop only (a browser page can't reach GitHub's sign-in, and phones have no curl). `CLIENT_ID` in `community_send.rs`
names SketchCraft's OAuth app on GitHub (owned by jasonsutter87, **Enable Device Flow** on). It is public, and no client
secret is made or needed. Without one the menu item is hidden. `SKETCHCRAFT_TRY_GITHUB=1 cargo test -p sketchcraft-core
--test community_send` checks that the real GitHub still knows it.

1. **Sign in.** The person types a short code on github.com/login/device. GitHub gives a key with `public_repo`, which can
   write to all their public repositories: GitHub has nothing narrower that can open a pull request from a fork. So the key
   stays in the app's memory. It is never saved, never given to the page, never on a command line (curl reads it from
   stdin), sent only to api.github.com, and gone when the app closes. Plugins, scripts and agents can't call any of this.
2. **Look again.** The model is packed once more; if its fingerprint isn't the one in the window, nothing is sent.
3. **Their copy.** The person's fork is made if there is none, and the branch `community/<folder>` starts from the fork's
   own default branch, however old. (Bringing in newer commits could bring newer workflow files, which GitHub refuses from
   an app without the `workflow` permission. A pull request compares with the common ancestor, so an old start is fine.)
4. **Only the model.** GitHub's comparison with `develop` must show the two files and nothing else, or it stops.
5. **The pull request**, to `develop`, in their name. Sending the same model again finds the one it has.

The repository's owner can't fork it, so for them the branch is made in the repository itself.

## What is checked

A pull request that adds to `warehouse/community/` runs `community-model.yml`: read-only, no secrets, with the checker
built from our branch and not from the pull request. `sketchcraft check-model FOLDER` packs the model again and compares,
so a file with anything extra in it is refused, as is a record that doesn't match its model. `check-pr.mjs` refuses changes
to anything but new model folders. The run lists every name in the file and keeps a drawing of the model.

## What a person still has to judge

Whether it is theirs to give, whether it is something we want (no brands, no real people, nothing hateful or sexual), what
the names say, whether something is hidden inside it, and which pack it belongs in.
