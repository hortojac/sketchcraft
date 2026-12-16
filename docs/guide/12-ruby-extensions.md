# SketchUp extensions: what runs

SketchCraft runs SketchUp Ruby scripts and extensions (`.rb`, `.rbz`) in its plugin sandbox: no files, no network,
no way out ([how it works](../dev/sketchup-ruby.md)). This page says which popular free extensions run today. It is
kept honest: **"works" means the real extension, unchanged, was loaded and driven in a test**; anything else says
what was and wasn't checked.

How to read the status:

- **works**: the real extension loads and does its main job in the tests.
- **partly**: the real extension loads and some of it works; the notes say what doesn't.
- **doesn't load**: it stops before it can do anything; the notes say why.
- **calls covered**: we have not run the real extension (it is encrypted, paid, or needs a login to download), but a
  test fixture written for this project makes the same Ruby API calls it is known for, and they pass. This is
  *not* a promise that the real one runs.
- **not tested yet**: nobody has tried it.

The list below is the extensions SketchUp itself and the community point new people to first. It is an editorial
list, **not a download-count ranking** (the Extension Warehouse doesn't publish one); the first five are the ones
issue [#37](https://github.com/jasonsutter87/sketchcraft/issues/37) named.

## The table

Tested with SketchCraft 0.3.10 plus the work for #37. Versions are the ones tested.

| # | Extension | Version tested | Status | Notes |
| --- | --- | --- | --- | --- |
| 1 | **CleanUp³** (Thomas Thomassen; MIT, source on GitHub) | 3.4.6 | **works** (checked) | Install **TT_Lib²** too (row 10): CleanUp³ loads its library from there. All its commands run: Clean…, Clean with Last Settings, Erase Hidden Geometry, Erase Stray Edges, Geometry to Layer0, Merge Faces, Merge Materials, Repair Edges. Its options window is asked as a SketchCraft form. It works on the model and what is in groups; what is inside components is left alone. The first time, it takes up to a minute to get ready. |
| 2 | **Solid Inspector²** (Thomas Thomassen; MIT, source on GitHub) | 2.5.2 | **works** (checked) | Loads with its bootstrap, error reporter and settings; registers its menu item and toolbar; clicking a group or component inspects it, and a cube with its top missing is reported as a hole / surface border, through its panel's `list_errors` call. Not working yet: the panel isn't shown in the app (its HTML and calls are recorded), its labels' text, and "fix" buttons that edit single edges. |
| 3 | **Bezier Spline** (Fredo6) | — | **calls covered** | Fredo6's extensions ship encrypted (`.rbe`) with a shared library (LibFredo6); we can't read them, so the real one is expected not to load. The fixture is a click-to-add-control-points tool with a segment count in the VCB and Return to finish, drawing the curve with `add_curve`. |
| 4 | **s4u Make Face** (Sketchup4u) | — | **calls covered** | Paid after a trial (SketchUp's own list prices it), so it isn't tested. The fixture reads the faces of the model, builds a face from its outline in a group, and sweeps a profile along an outline with Follow Me. |
| 5 | **Add Height from Datum** (SketchUcation) | — | **calls covered** | The download needs a SketchUcation login, so it isn't tested. The fixture keeps a datum as a model attribute, takes it from an input box, and labels a clicked point with `add_text`. The datum is kept in the model. |
| 6 | FredoScale (Fredo6) | — | not tested yet | Encrypted like Bezier Spline; expected not to load. |
| 7 | Round Corner (Fredo6) | — | not tested yet | As above. |
| 8 | JointPushPull Interactive (Fredo6) | — | not tested yet | As above. |
| 9 | Curviloft (Fredo6) | — | not tested yet | As above. |
| 10 | **TT_Lib²** (Thomas Thomassen; MIT, source on GitHub) | 2.16.0 | **works** (checked with CleanUp³) | The library CleanUp³ and most of Thomas's older extensions load from. Its few files of compiled Windows and Mac code are replaced by small stand-ins of ours. |
| 11 | Material Replacer (Thomas Thomassen) | — | not tested yet | Needs TT_Lib². |
| 12 | Selection Toys (Thomas Thomassen) | — | not tested yet | Needs TT_Lib²; selects by reading the model, which now works for faces. |
| 13 | Quad Face Tools (Thomas Thomassen) | — | not tested yet | Needs TT_Lib²; edits edges. |
| 14 | Eneroth Upright Extruder (Eneroth3) | — | not tested yet | A mouse tool plus Follow Me; the pieces it needs exist now. |
| 15 | Eneroth Auto Weld (Eneroth3) | — | not tested yet | Uses an entities observer. |
| 16 | Eneroth Solid Tools (Eneroth3) | — | not tested yet | SketchCraft has its own Solid command. |
| 17 | SketchUp STL (SketchUp Team) | — | not tested yet | Writes files; scripts can't. Use File › Export instead. |
| 18 | Instant Road (Didier Bur) | — | not tested yet | |
| 19 | Flowify (Didier Bur) | — | not tested yet | |
| 20 | 1001bit Tools, free edition (Fredo6) | — | not tested yet | Encrypted like the other Fredo6 extensions. |

## Running the real ones yourself

The tests never contain other people's code. To run them against a copy you downloaded, put each in its own folder
(treat downloads as untrusted: the sandbox is what keeps them from harming anything, but don't unpack them in a
folder you care about) and name the folder:

```sh
cd app
SC_EXT_SOLID_INSPECTOR2=/path/to/solid-inspector/src npx vitest run tests/rubycompat.test.ts
SC_EXT_CLEANUP=/path/to/cleanup/src SC_EXT_TT_LIB2=/path/to/tt-library-2 npx vitest run tests/rubycompat.test.ts
```

Solid Inspector² is at <https://github.com/thomthom/solid-inspector> (MIT) and CleanUp³ at
<https://github.com/thomthom/cleanup> (MIT), and TT_Lib² at <https://github.com/thomthom/tt-library-2> (MIT). Without
the variables the tests are skipped.

## What the Ruby layer can do now

Added for this work, on top of what the [Ruby guide](../dev/sketchup-ruby.md) lists:

- **`Sketchup::Tool`** with `activate`, `deactivate`, `suspend`, `resume`, `onMouseMove`, `onLButtonDown`, `onLButtonUp`,
  `onLButtonDoubleClick`, `onRButtonDown`, `onKeyDown`, `onKeyUp`, `onUserText`, `onReturn`, `onCancel` and `draw`;
  `model.select_tool`, `model.tools.push_tool` / `pop_tool`; the view (`inputpoint`, `pick_helper`, `invalidate`,
  the drawing calls, which draw nothing yet), `Sketchup::InputPoint`, `Sketchup::PickHelper`, the status bar and VCB.
- **Reading the model**: the faces (and their edges and vertices, joined up) and groups as they were when the script
  started, `entities.grep`, `face.edges`, `edge.faces`, `all_connected`, `classify_point`. Changes to what's there go
  by the real id (`face.pushpull` on an existing face pulls that face).
- **Observers**: selection, entities, model, tools and app observers, called for selection changes, new entities and
  committed operations.
- **`UI::HtmlDialog` and `UI::WebDialog`**: HTML, callbacks and `execute_script` are recorded and callbacks are
  called by events; **`UI.start_timer`** (fired by a tick event); `UI.toolbar`, command tooltips and icons.
- **Follow Me** (`face.followme(edges or points)`) and **textures** (`material.texture = [data_url, width, height]`).
- A few library pieces extensions lean on: `JSON`, `String#unpack`, `Array#pack`, `Set` operations, `Sketchup.read_default`.

- **Tools run in the app**: pick the extension's command and its tool stays in hand. It gets the mouse, double-clicks,
  Shift/Ctrl/Alt, the arrow keys, Enter and what you type in the Measurements box; its status text is the hint, and the
  lines it draws show in the model (a filled shape shows as its outline; text it draws doesn't show). Each click is one
  undo step. Esc goes to the tool first (start over), and again to put it down. A form it opens in the middle of a click
  works too.
- **Editing what is there**: `erase!` and `erase_entities` on the model's own edges and faces. Erasing the edge between
  two faces that lie flat together makes them one face, any other edge takes its faces with it, and a corner left in the
  middle of a straight line goes, all by the same rules as in the app. `soft=`, `smooth=`, `layer=` (on groups and
  components), and reading every edge (loose ones too), tags, materials and the contents of groups
  (`group.definition.entities`, `model.definitions`).
- **Libraries**: an extension can load files from another installed extension (`require 'TT_Lib2/core'`).
- **What an extension remembers**: attributes on the model are saved in the file, `write_default` values on this computer.

What is **not** there yet: the app doesn't show panels (`UI::HtmlDialog`); scripts can't read image or other files, so
textures come as `data:` URLs; what is inside a component already in the model can't be read; edges have no material;
`Sketchup::Overlay`; attributes on
faces, edges and groups aren't saved.
