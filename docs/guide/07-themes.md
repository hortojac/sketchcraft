# 7. Themes and workspaces

## Themes

![Themes and layouts](../demos/themes-layouts.gif)

**Themes** (top right) sets how SketchCraft looks:

- **Follow system:** light or dark to match your computer, switching live as it does. Light wears Classic and dark wears Midnight.
- **Theme:** Classic (neutral greys, the default, at home if you know
  SketchUp), Classic Color (Classic's greys with friendly colour icons and a
  tray of collapsible panels on the right), Harbor (cool blue-grey, Open Sans, the
  Web layout: at home if you use SketchUp for Web), Harbor Desktop (Harbor with the
  Desktop layout and a daylight sky), Workshop (SketchCraft's own drafting-paper look), Studio,
  Midnight, Blueprint, Drafting Table, Cassette Deck, Synthwave and High
  Contrast. Picking one brings its layout.
- **Layout:** **Classic** docks the tool bars above the model, out of its way.
  **Floating** puts them over the model. **Vertical** stands the tools in a column
  down the left of the model and gives the right sidebar one set of tabs:
  **Outliner**, **Library**, **Views** and **Properties** (the document, style,
  paint and selection details). Each tab uses the whole height of the sidebar, so
  there is no split and less scrolling; a small dot on Properties tells you
  something is selected. The arrow keys move between the tabs, and SketchCraft
  remembers the one you used last. **Desktop** puts the tool bar and document tabs
  above the model and a tray of folding panels on the right. **Web** has a slim
  tool rail on the left, panels that slide out from the right edge, and a status bar
  along the bottom. Change the layout on its own here.
- **Icons:** load your own tool icons: image files named after the tools
  (`line.svg`, `push.png`…; **File names** lists them).

**Edit colors…** on any theme makes your own. **Save as my theme…** writes a
theme file (`.sketchskin`) to share; put one you're given in the themes folder.

## Workspaces

![Workspaces](../demos/workspaces.gif)

The tabs at the top arrange the app for the job:

| Workspace | For |
| --- | --- |
| **Model** | every modeling tool, the way SketchUp lays them out. The right panel has the **Channel Box**, **Attributes** and **Outliner** tabs (see [Getting started](01-getting-started.md#finding-your-way-around)); the **Shape** strip has solids, bevels and rounds. No left panel to start with (**View › Left panel**) |
| **Arch** | walls, rooms, stairs, roofs, doors and windows. The left panel has **Floors** (plans floor by floor) beside **Outliner**, **Library** and **Views**. The right panel sets the sizes for the next thing you draw (**Wall**, **Doors**, **Windows**, **Room**), with **Stairs, roofs and columns** folded away and **Dimensions and notes** below. A **Drawings** strip has **Blueprint…**, **Layout**, **Sheets…** and **Site…**, and a **Setting** menu |
| **Design** | a materials studio: the **Library** on the left; **Fill**, **Finish**, **Textures**, **Placing the texture** and **UVs** on the right (see below) |
| **Previz** | scenes and cameras on the left (**Position camera**, **Look around**, **Walk**); **Live render**, **Sun and shadows**, **Render**, **Animation** and **Environments** on the right. A strip along the top has **+ Scene**, a **Setting** menu, **Timeline** and **Render…** (see [Presenting](06-presenting.md#live-render)) |
| **Layout** | pages of plans, elevations and views, to scale, ready to print: **Pages**, **Outliner** and **Views** on the left, **+ Add page** to start. Your 3D model stays open |

### The Design tab

![The Design tab](../demos/design-tab.gif)

Design is for materials and assets. On the left, the **Library** opens with the model's own
**Textures** (click one to paint the picked faces, or to pick up the Paint Bucket with it), then your library and the
ready-made components. On the right, with or without something picked: **Fill** (colors), **Finish** (matte to glow),
**Textures**, then **Placing the texture** (**Position texture…**, **Project texture…**, **New paint texture…**) and
**UVs** (**UV editor**, **Export texture…**, and a checker you can show on unwrapped faces). The paint tools lead its tool
bar. **Arrange** is folded away. See [Shaping](03-shaping.md) for placing pictures and [Presenting](06-presenting.md) for
painting.

**…** next to the tabs (Customize) picks which tools are on the tool bar and
which panels show.

## Moving tools and panels

On a desktop, every set of tools on the tool bar can be pulled off it. Point at the bar and a dotted handle shows at the
start of each set. Drag it out and the set floats where you let go. Drag it to an edge of the model and that edge lights
up: let go and the set docks there, in a strip beside the model. Drop it back on the bar to put it back. **Esc** while
dragging leaves it where it was.

- The first handle on the bar moves the **whole bar**.
- The **side panels** have a handle at the top, in the middle. They float (drag a corner to resize) or change sides.
- **Click** a handle instead of dragging it for the same choices as a menu: **Float**, **Dock at the left** (right, top,
  bottom), **Back to its usual place**.
- **Window › Lock tools and panels** takes the handles away, so nothing moves by accident.
- **Window › Reset arrangement** puts this layout and workspace back as it came.

Each layout and workspace keeps its own arrangement. In the Web layout, tool sets float but don't dock, and its panels stay
where they are. Phones and tablets keep their layout.

Next: [Plugins](08-plugins.md)
