# LatticeCut desktop

Open Source die-cutting app: import SVGs, organise pieces, lay them out on mats,
and cut mat by mat.

## Stack

- **Rust core** (Cargo workspace at the repo root): document model, file I/O,
  SVG import, geometry, cut-job building, the device interfaces and the driver
  plugin host.
- **Tauri 2 shell** (`desktop/src-tauri`): commands, events, menus and dialogs.
- **Vue 3 + TypeScript + Tailwind 4 UI** (`desktop/`): the live document,
  undo/redo (Pinia + immer patches), and an SVG-DOM canvas.

## Repository Layout

```
crates/
  latticecut-core/     document model, .lcut + TOML I/O, SVG import,
                       transforms, flattening, CutJob builder
  latticecut-device/   Driver/Device traits, capabilities, status and job-stage
                       events, driver registry
  latticecut-plugin/   driver plugins: manifest, stdio protocol, host and
                       plugin side
  latticecut-sim/      simulated device for development and tests, also built
                       as a reference plugin (latticecut-sim-plugin)
desktop/
  src/                 Vue frontend
  src-tauri/           Tauri app crate
```

## Machine independence

The app, the document model and the `.lcut` format never refer to a specific
machine. The app hands a device a generic `CutJob`: a material with a force, the
mat size, and ordered passes of polylines in inches, each pass for a tool kind
(blade, scorer or pen). A driver handles everything else for its own machine:

- tool slots;
- converting force into the machine's pressure setting;
- blade-offset compensation;
- encoding paths into its wire format;
- its step-by-step flow, which it reports as generic job stages (load material,
  press start, change tool, running, unloading, done).

Machine drivers are not part of this repository: each is a separate
[driver plugin](#driver-plugins).

### Running a job

The device layer works like this (`latticecut-device`):

1. **Connect.** `DriverRegistry::discover()` lists devices from every driver.
   `DriverRegistry::connect()` checks the driver's connection parameters and
   returns a `Box<dyn Device>`.
2. **Subscribe.** The UI calls `Device::subscribe()` to receive `DeviceEvent`s:
   - `Status`: the status bar (connection, material, motion, tool, progress,
     error);
   - `Stage`: the cut-view stepper;
   - `Log`: messages from the driver.
3. **Run.** `job_control()` makes a `JobHandle` and `JobControl` pair. The
   device takes the `JobControl` in `Device::run_job()`. The UI keeps the
   `JobHandle`:
   - it calls `confirm()` to answer `JobStage::Waiting { prompt }`;
   - it calls `abort()` to stop the job;
   - dropping the handle also aborts.
4. **Validate.** Before starting, `run_job()` calls `CutJob::validate()` to
   check the job against the device's `Capabilities`: mat sizes, tool slots and
   force range. It also checks that every point is on the mat and inside the
   paper area. A rejected job emits no events.

The simulator (`latticecut-sim`, driver id `sim`) behaves like a real machine:

- It has two tool slots and asks for a tool change when a pass needs a tool that
  isn't loaded.
- It loads and measures the material, then asks for start.
- It moves at a configurable speed and reports progress.
- It records every path it runs (`SimDevice::trace()`).
- It can be told to fail at a given pass (`SimConfig::fail_on_pass`).

Its tests run on paused tokio time, so they finish instantly.

## Project file (`.lcut`)

The project file is versioned JSON. Units are inches, with the y axis pointing
down.

The model lives in `latticecut-core::project`; reading and writing is in
`latticecut-core::file`.

```jsonc
{
  "format": "latticecut",
  "schema_version": 1,
  "cut_settings": { "material": "vinyl" },           // only the fields set here
  "nodes": [
    { "kind": "group", "id": "…", "name": "Box", "attached": true,
      "canvas_transform": { "x": 1, "y": 1, "rotation": 0, "scale_x": 1, "scale_y": 1 },
      "children": [
        { "kind": "piece", "id": "…", "name": "score fold", "path": "M0 0 L1 0",
          "color": "#ff0000", "action": "score", "canvas_transform": { … } }
      ] }
  ],
  "layouts": [
    { "id": "…", "name": "Layout 1", "cut_settings": {},
      "mats": [ { "id": "…", "name": "Red", "color": "#ff0000", "image": null,
                  "cut_settings": { "margin": 0.5 }, "completed": false } ],
      "instances": [ { "id": "…", "node_id": "<unit id>", "mat_id": "…",
                       "x": 1, "y": 1, "rotation": 0 } ] }
  ]
}
```

- **Pieces:** a tree of groups and pieces. A piece's `path` is SVG path data in
  its local coordinates. A transform is applied as scale, then rotate (degrees,
  clockwise on screen), then translate; a flip is a negative scale. A node's
  world transform is its parent's world transform times its own.
- **Units and attachments:** in a layout, the things that get placed are
  _units_. A group with `attached: true` is an attachment: the top-most one is a
  single unit, and its pieces can't be moved separately in a layout. Every piece
  outside an attachment is its own unit. Plain groups only organize the canvas.
- **Instances and copies:** a layout holds `instances`, each one a copy of a
  unit on a mat with its own position, rotation and flip. A unit can have any
  number of instances, on the same mat or on different ones; a unit with none is
  left out of that layout.
- **Shape comes from the canvas.** An instance has no scale: a unit always keeps
  its canvas shape, including any scaling or flip, so canvas edits carry into
  every layout. On top of that, each instance can be flipped on its own
  (`flipped`); that mirrors only that copy, never the canvas piece or its other
  copies. A new instance starts unflipped, so it looks like the canvas piece.
- **Placing an instance:** the unit's _origin_ is the top-left of the bounds of
  all its path points, curve control points included, in canvas coordinates. The
  instance moves that origin to (`x`, `y`) on the mat, then rotates about it; a
  flipped instance is first mirrored top to bottom about the origin (a left to
  right flip is that plus a half turn). Rust (`Project::unit_origin`,
  `instance_affine`, `mat_pieces`) and TypeScript (`model/layout.ts`) must
  compute this identically. Control points are used instead of the exact outline
  because they're trivial to reproduce on both sides.
- **Mats:**
  - The paper sits in the mat's top-left corner, and pieces must stay inside the
    paper minus the margin. The margin is a cut setting (default 0.25 in), so it
    cascades like the others. Older files stored `margin` on each mat; loading
    moves it into that mat's cut settings.
  - A mat's size isn't stored on the mat; it comes from the cut-settings
    cascade, so it can be set once for a whole layout or project. This differs
    from the spec, which listed a size on each mat.
- **Loading checks:**
  - The header is checked first, so a file written by a newer version reports
    its version instead of failing on whatever field it doesn't understand.
  - References are then checked: ids must be unique, and every instance must
    point at a unit (not a piece inside an attachment) and at a mat in its own
    layout.
- **Saving** writes to a temporary file and renames it over the original, so a
  crash mid-save leaves the old file intact.

## SVG import

`latticecut_core::import_svg()` reads an SVG into one group named after the
file. `Project::add_import()` then adds that group to the project and assigns
its pieces to mats in a layout. The Tauri command `import_svg` does both in one
call.

**Reading the SVG:**

- `usvg` normalizes the document: shapes become paths, `<use>` is expanded,
  styles and units are resolved, and the viewBox is applied. Lengths come out in
  CSS pixels, which are converted at 96 per inch, so `in`, `mm` and unitless
  documents all import at their true size.
- Each `<g>` becomes a group, including Inkscape layers. Each visible path or
  shape becomes a piece.
- Every transform is baked into the piece's path data. The path is shifted so
  the piece's top-left corner is its local origin, and the canvas transform
  holds its position. Groups get identity transforms.
- **Names:** `inkscape:label`, read with `roxmltree` because `usvg` drops it,
  then the element `id`, then a numbered name such as "Path 3" or "Group 1".
- **Label patterns:** actions, attachments and exclusions come from regular
  expressions in `settings.toml` (`[import.regexes]`, also editable in Edit >
  Preferences), matched against each name ignoring case. A blank pattern turns
  its rule off. `print_front` and `print_back` are tried first, then `score`,
  `draw`, `cut`, `guide` and `print`. The defaults are described below.
- **Actions:** a name that starts with `score`, `draw`, `cut`, `guide` or
  `print`, or ends with `score`, `draw`, `guide` or `print`, sets the piece's
  action. A name with `front` or `back` next to `print` gives `print_front` or
  `print_back`. `cut` is only a prefix, so names like "shortcut" stay neutral. A
  piece without such a name takes the action of its nearest group that has one,
  and otherwise defaults to cut. `guide` goes beyond the spec, which only
  mentions `score` and `cut`. A clone (`<use>`) takes its own name's action,
  then its source's, then its layer's.
- **Images:** images become print pieces: the outline is the image's box, and
  the picture is stored with its placement.
  - Embedded (`data:`) PNG, JPEG, GIF and WebP images are kept as data URIs.
  - Images linked to files (`xlink:href="photo.png"`, or a `file:` URL) stay
    linked: the piece keeps the file's absolute path, resolved against the SVG's
    folder (`import_svg_in`). The app shows them through Tauri's asset protocol;
    after editing a file, **View > Reload Linked Images** (Alt+R) shows the new
    picture in every view. It is drawn in the same box and outline as before.
    Moving the file breaks the link. A dropped SVG has no known folder, so only
    absolute links resolve there. Missing files are listed in an import warning.
    Print pieces are shown and placed like any other piece but are never sent to
    the cutter; see [Print view](#print-view).
- **Clipped images:** an image inside a clip (`clip-path`, e.g. Inkscape's
  Object > Clip) takes the clip's shape as its outline. Its bounds are the
  clip's, and the picture keeps its full size and placement, drawn clipped to
  the outline everywhere (canvas, layout, thumbnails, print). Every image piece
  is drawn clipped to its outline; an unclipped image's outline is its box.
  Shapes other than images inside a clip are imported unclipped, with a warning.
- **Masked prints:** one image holding the art for many pieces. An image whose
  name, or that of a group or layer around it (or of its clone source), matches
  the `mask` pattern (default `mask`) makes no piece of its own. Instead each
  cut unit it covers gets a print piece with its part of the picture, so Auto
  Place can move the pieces while they keep their art (`mask.rs`).
  - A cut unit is a top-most attachment with cut pieces in it, or a cut piece
    outside any attachment, which becomes an attachment with the piece's name.
    The print goes at the bottom of the attachment's children.
  - The print's outline is the union of the unit's cut shapes, grown by
    `[import] masked_bleed` (default 0.125 in, up to 1 in, also in Edit >
    Preferences), and limited to the mask's own box or clip. Growing rounds the
    corners, so the bleed is the same distance everywhere; notches and holes
    narrower than twice the bleed close. Wider holes stay, shrunk by the bleed.
    Open cut paths count as closed, e.g. a flap whose last side is a score line.
  - Each mask overlapping the grown outline adds its own print piece, stacked
    like the masks. It prints on the mask's side: from the image's name, then
    its clone source's, then its group's (`mask print front`), else both.
  - Linked pictures stay linked and whole. Embedded ones are cropped to the
    piece and stored as PNG, unless that would be larger, so projects don't hold
    a full copy per piece.
  - Only images can be masked prints. Vector prints named like one are skipped,
    and so are masks that cover no cut shape, each with a warning. Cut, score,
    draw and guide shapes ignore the `mask` pattern.
- **Colors:** the stroke color, otherwise the fill color, otherwise black.
  Gradients and patterns import as black, with a warning.
- **Skipped content:** text (convert it to paths first), embedded SVG images,
  and hidden elements. The import report includes a warning for each kind
  skipped.
- **Excluded:** an element whose name starts with `#` is left out, with
  everything inside it. Clones of it elsewhere still import.
- **Attachments:** a group whose name starts with `&`, or with `attach`
  (ignoring case), imports as an attachment.

**Margin:** anything reaching outside a mat's usable area (the paper inset by
the margin) is still allowed on the mat, with a warning in the layout and cut
views; the job builder clips paths to that area, so only the parts inside are
cut.

**Placing:** import only adds the group to the piece tree. It creates no mats
and no instances, so new pieces show as "Not placed" in every layout until you
place them (one by one, or with Auto Place in the layout view).

**Ways to import:**

- File > Import SVG… (Ctrl+I) can import several files at once.
- Drop SVG files onto the canvas. The file is read in the page and sent to Rust
  as text (the `import_svg_text` command).
- Native drag-and-drop is turned off for the window (`dragDropEnabled: false`).
  On Windows it otherwise blocks the HTML5 drag-and-drop the pieces tree and mat
  list use.
- Drop pictures (PNG, JPEG, GIF, WebP, BMP) onto the canvas to print them. Each
  becomes a `print` piece at the top of the piece tree, with a rectangular
  outline the picture's size, centered where it was dropped (several are offset
  1/4" from each other). Like imports, they are not placed on mats.
  - The size comes from the file's resolution (`model/image.ts`): PNG `pHYs`,
    JPEG JFIF (else Exif), WebP Exif, or the BMP header. A file without one (and
    every GIF) is sized at 96 pixels per inch, like SVG import, with a notice.
  - The picture is embedded as a data URI: a dropped file has no path to link.
- A file dropped anywhere other than the canvas is ignored, so the webview
  doesn't navigate away from the project.
- Importing several files is a single undo step.

## Canvas editor

**How editing works:**

- **The project is immutable.** `stores/document.ts` holds the project in a
  `shallowRef`, and every edit goes through `mutate(label, recipe)`, which uses
  immer `produceWithPatches`. Undo and redo apply the recorded patches.
- **Drags make one undo step.** A drag is a gesture: on every pointer move, the
  recipe is re-run against the state from the start of the drag, and only the
  final result is recorded.
- **Unsaved changes** are detected by comparing the top of the undo stack with
  the one recorded at save.

**Geometry:**

- **Shared editor.** `canvas/CanvasStage.vue` handles pointer input for both
  views and edits a _scene_ (`canvas/scene.ts`). The canvas scene's items are
  nodes; the layout scene's items are the instances on one mat. The scene
  supplies the shapes, selection, bounds and a transformer. Toolbar actions and
  shortcuts act on the active scene (`editor.scene`).
- **World transforms.** `canvasGeometry()` computes each node's canvas matrix
  and bounds. `transformNodes()` applies a world-space change and folds it back
  into each node's local transform.
- **Skew is lost.** A transform holds only position, rotation and scale, so
  non-uniform scaling of a rotated group loses any skew.
- **Path bounds** come from `geometry/path.ts`, which flattens path data and
  caches the result.

**On the canvas:**

- **Selecting:** click a piece to select it; Shift or Ctrl-click toggles it in
  the selection. Drag on empty space for a marquee.
- **Moving:** drag selected pieces to move them. Moves snap to the grid
  (top-left corner) and to other pieces' edges and centers, with fuchsia guide
  lines. Hold Alt to move without snapping.
- **Resizing and rotating:**
  - Corner handles scale proportionally; Shift scales freely.
  - Edge handles scale one axis.
  - The top handle rotates the selection about its center; Shift snaps to 15°.
- **Navigating:** the mouse wheel zooms about the cursor and Shift+wheel pans.
  Middle-drag or Space+drag also pans. The view fits the content when a project
  is opened.

**Toolbar:**

- Align (needs 2+ items) and distribute (needs 3+).
- Flip horizontally and vertically, and rotate ±90°.
- Grid on/off, grid size, and grid and object snapping. These settings are
  remembered per machine in local storage.
- Zoom and fit.

**Pieces tree:**

- Click to select, Ctrl-click to toggle, Shift-click to select a range.
- Double-click to rename.
- Drag to reorder, or drop onto the middle of a group to move into it.

**Properties panel:** name, color and action. Position, size (with Keep
proportions) and rotation are in inches and degrees, in view coordinates.

- **None and Palette actions:** pieces with either stay on the canvas but are
  left out of layouts entirely: not listed, placed, auto placed or sent
  (`model/palette.ts`, `Action::is_hidden_in_layout`). A `palette` piece names
  its color: the piece's name is the color's name in the file-wide palette (the
  first such piece wins for a color). Import never sets these actions yet.
- **Color picker** (`ColorDialog`, used for piece colors on the canvas and mat
  colors in Layout): the palette's named colors first, then the other colors
  pieces use, most used first, then any other color. Mat lists (Layout, Print,
  Cut and Move to Mat) show a mat color's palette name.

**Keyboard** (`app/shortcuts.ts`; ignored while typing in a field, except
Ctrl+Tab):

| Keys                          | Action                                                                                                                                                      |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Delete / Backspace            | Delete (canvas) or remove from the layout (layout)                                                                                                          |
| Arrows, Shift+Arrows          | Nudge 1/16", or 1/4"                                                                                                                                        |
| Ctrl+[ / Ctrl+]               | Rotate 90° counter-clockwise / clockwise                                                                                                                    |
| H / V                         | Flip the selection horizontally / vertically (canvas, or placed copies in layout)                                                                           |
| Ctrl+G                        | Group the selection (canvas)                                                                                                                                |
| Ctrl+Shift+G                  | Ungroup the selected groups (canvas)                                                                                                                        |
| Alt+A                         | Group the selection as an attachment; a single selected group just becomes one                                                                              |
| Ctrl+D                        | Duplicate the selected pieces and groups (canvas) or placed copies (layout)                                                                                 |
| Ctrl+X / Ctrl+C / Ctrl+V      | Cut / copy / paste: pieces and groups (canvas), placed copies onto the current mat (layout), or mats (layout, mat list focused). Each has its own clipboard |
| F2                            | Rename the selected canvas item, or the current mat (layout, mat list focused)                                                                              |
| Ctrl+= / Ctrl+-               | Zoom in / out                                                                                                                                               |
| G                             | Toggle the grid (over the mat in layout and cut, over the page in print)                                                                                    |
| Ctrl+R                        | Toggle rulers (window edges on the canvas, around the mat or page elsewhere)                                                                                |
| W                             | Toggle wireframe: outlines only, no fills or images. In print, each print item's whole outline                                                              |
| F                             | Toggle the fill of vector shapes; images stay visible. Off in wireframe                                                                                     |
| Alt+R                         | Reload all linked images from their files                                                                                                                   |
| Ctrl+Tab / Ctrl+Shift+Tab     | Next / previous view (Canvas, Layout, Print, Cut)                                                                                                           |
| Ctrl+A, Escape                | Select all, clear selection                                                                                                                                 |
| Ctrl+Z, Ctrl+Y / Ctrl+Shift+Z | Undo, redo                                                                                                                                                  |

Every view (canvas, layout, print, cut) zooms and pans the same way, and
remembers its own grid, ruler, wireframe and fill settings. Layout draws fills
at half opacity; cut draws pieces' fills and pictures at half opacity under the
cut paths, with only front-printed art shown.

Grouping keeps canvas positions: the new group goes where the first selected
node was, and each node's transform is rewritten relative to it. Ungrouping
folds the group's transform into its children (`model/grouping.ts`).

Copying on the canvas (Ctrl+C) remembers the selected pieces and groups; each
paste (Ctrl+V) adds new, independent copies where they were on the canvas,
stepping 1/4" down and right if they would land exactly on something already
there. They go first (so they draw on top) in the selected group, the top-most
one if several are selected; with no group selected, in the selected piece's
group; with nothing selected, at the top level. Pasted copies start out not
placed on any mat. The canvas clipboard is separate from the layout one.

Duplicating on the canvas makes new, independent pieces: each copy (with
everything inside it, for a group) goes right after its original in the same
group, offset by 1/4", and starts out not placed on any mat. In the layout view
it adds another placed copy of the same piece instead.

**Panels:** side panels in every view can be resized by dragging the splitter
next to them, or with the arrow keys once it has focus. Double-click a splitter
to reset its panel. Widths are remembered in local storage.

**Files and menu:**

- The native menu has File (New, Open, Open Recent, Save, Save As, Import SVG,
  Load Demo Project, Properties, Exit) and Edit (Undo, Redo, Preferences).
  Clicks are sent to the frontend as a `menu` event.
- A new file opens straight to the empty canvas; there is no start screen.
- F5, Ctrl+F5, Ctrl+R and Ctrl+Shift+R are swallowed, since reloading the
  webview would lose the open project.
- Recent files are kept in `settings.toml`, and the menu is rebuilt when they
  change.
- **Edit > Preferences** (Ctrl+,) edits the default cut settings in
  `settings.toml`; "Default" on a field means the bundled default. It can also
  clear the recent files.
- **File > Properties** shows the file's path and contents and edits the
  file-level cut settings. Edits are undoable.
- Undo and redo shortcuts are handled by the frontend, so text fields keep their
  own undo.
- Closing the window or opening another file asks before discarding unsaved
  changes.

**Browser preview:** `pnpm --dir desktop dev` runs the UI without the backend.
Header buttons stand in for the menu (Demo, Properties, Preferences); file
actions need the desktop app.

## Layout view

**Layout bar** (top of the left panel, above the mats): pick, rename, add,
duplicate or delete layouts. A new layout (and a new project) starts with one
empty, uncolored mat. Duplicating copies the mats and instances with new ids,
and resets the "cut" marks.

**Mats (left):**

- Each mat shows a thumbnail, its order number, item count, size and a color
  swatch on the right (click it to change the mat's color). Click a mat to make
  it current; that also clears the piece selection. Drag to reorder, or use the
  up/down chevrons in the Mats header; use + to add a mat.
- **Rename** in place: F2, or double-click the mat.
- **Cut, copy, paste, duplicate, delete** (Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+D, Del,
  or the mat's right-click menu) act on the current mat while the mat list has
  focus, that is after clicking a mat, until pieces are selected or the mat
  canvas is clicked. A copied mat brings its settings and placements; it pastes
  above the current mat, in this layout or another one, as a new mat that isn't
  marked cut ("copy" is added to a name already in use). Duplicate puts the copy
  right below. Mats have their own clipboard.
- **Auto Place** (`model/autoplace.ts`, packers in `model/nesting.ts`) opens a
  dialog; the last settings are remembered per machine. It places pieces and
  attachments that have something other than guides in them (guides inside such
  an attachment come along); guide-only pieces and attachments are never placed.
  New mats are named after the largest piece or attachment on them (by bounding
  box area); existing mats keep their names. Settings:
  - **Algorithm:** _Nesting_ rasterizes each piece's real outline on a 1/32"
    grid (closed outlines filled solid) and puts each one where it fits with its
    center pulled furthest toward the mat's top-left, so irregular pieces
    interlock. A few piece orders are tried while time allows (well under a
    second) and the one with the fewest mats wins. _Rows_ is the old packer:
    bounding boxes in rows, tallest first.
  - **Copies:** instances of every unit placed.
  - **Separate colors:** one set of mats per color (claiming empty uncolored
    mats first), or every piece on shared, uncolored mats.
  - **Rotation:** _Fixed_ (never turned), _90°_ (any quarter turn), or _Any_
    (every 15°, plus the angle giving the unit's smallest bounding box). Rows
    uses only the least tall of these.
  - **Padding** (default 0.12"): the minimum gap between pieces. Pieces may
    touch the edge of the usable area; the margin already keeps them off the
    paper's edge.
  - **Keep existing:** leave mats and placed items untouched and place only
    unplaced units, around what is there (Rows starts below it). Whether a mat
    has been cut makes no difference. Off removes every mat and places
    everything again.
  - Pieces too big for a mat go alone on a new mat, at its top-left.
- **Mat settings:** the mat's cut settings (material, mat size, tools, paper
  size, cut and print margins). Each cut setting can be left as Default to inherit from the
  layout, file or app settings. The layout's cut settings are below; the file's
  are under File > Properties.
- The trash button in the Mats header deletes the selected mat and its
  instances.

**Mat canvas:**

- The mat is drawn to scale: the paper in the mat's color, and the margin as a
  dashed line. (Mat images from older files are no longer shown or set.)
- The toolbar shows X, Y, W and H of the selection and its rotation (one item);
  they're disabled while nothing is selected. W and H come from the canvas and
  can't be changed here.
- Right-click placed pieces for **Move to Mat**, a submenu of the layout's other
  mats.
- Instances can be selected, moved (with snapping), rotated and flipped (H / V).
  There are no scale handles. Flipping a copy doesn't flip the canvas piece or
  its other copies.
- Copy (Ctrl+C) and paste (Ctrl+V) placed copies, onto the same mat, another mat
  or a mat in another layout. Pasted copies keep their positions, rotation and
  flip, stepping 1/4" down and right if they would land exactly on copies
  already there. Layouts have their own clipboard, separate from the canvas's
  (and from the system clipboard): what you copy here can't be pasted on the
  canvas, and canvas copies can't be pasted onto a mat.
- Moves are clamped to the usable area (paper minus margin).
- **Show back** (toolbar) adds a second canvas with the back of the paper,
  mirrored left to right (as when the sheet is turned over). Both canvases edit
  the same instances, so they stay in sync; dragging on the back moves the
  mirrored way on the front. Print images show only on the sides they print on.

**Right panel:**

- **On this mat:** the instances on the current mat, with a paperclip for
  attachments, ×N for units with several copies, and their rotation.
- **Pieces:** every unit, with a Place button that adds another copy to the
  current mat, ×N for copies already placed, and how many are not placed.
- **Placement:** for the selected instances, the mat (to move them to another
  mat), X/Y and rotation, Duplicate (Ctrl+D) and Remove (Delete). It also shows
  "copy n of N".

**Keeping layouts consistent:** after every edit, including undo, gestures and
canvas changes, `normalizeLayouts()` brings each layout back in line with the
piece tree:

- **Attaching a group:** an instance of a piece now inside an attachment becomes
  an instance of the attachment, re-anchored so nothing moves. Only one inner
  unit's copies are converted, so the number of copies doesn't multiply. An
  attachment that already has instances keeps just those.
- **Detaching a group:** each instance of it splits into one instance per unit
  inside, keeping their positions on the mat.
- **Deletions:** instances of deleted nodes, or on deleted mats, are dropped.
- **Clamping:** every instance is pushed back inside its mat's usable area, for
  example after a canvas edit makes a piece bigger.

The canvas tree shows a paperclip on attached groups, and on the others when you
hover. Clicking it toggles the attachment; the canvas inspector has an
"Attached" checkbox as well.

## Print view

Between Layout and Cut, for print then cut. The left panel is the same mat list
as the Cut view (`MatPicker`), but each thumbnail is the mat's printed page (the
front, or the back if only that prints); mats with nothing to print are grayed
out.

- **Actions:** `print` prints on both sides, mirrored on the back as if seen
  through the paper; `print_front` and `print_back` print on one side only. None
  of them is ever sent to the cutter.
- **Back side:** drawn as seen when the sheet is turned over left to right:
  positions mirror about the paper's vertical center line. `print_back` art is
  flipped back about its own center so it reads correctly (`model/print.ts`).
- **Preview:** the front and back pages side by side: white paper with every
  print item on top (images, or filled paths for vector print pieces).
- **Printing:** Print front, Print back, or Print double-sided (two pages; set
  the printer to flip on the long edge). The pages are an HTML document with
  `@page` at the paper size, printed from a hidden iframe at real size. WebKitGTK
  (Linux) ignores `@page` and shrinks pages into the printer's margins, so there
  the app sets the paper size with no margins itself (`src-tauri/src/print.rs`);
  changing the paper size in the print dialog brings the margins back.
- **Export to PDF:** every mat's pages as Print all prints them (front then back
  for each if any mat prints a back), in one PDF. `src-tauri/src/pdf.rs` draws
  it from the pages' items (`pdfPages`), not through the webview, so it is
  always real size, and stores each picture once. The file asks viewers not to
  scale it and to print double-sided on the long edge; not every viewer listens.
- **Print margin:** `print_margin`, a cut setting (default 0.25 in) that
  cascades like the others, is the edge of the paper left unprinted. Each page
  (printed or PDF), the preview and the mat thumbnails are cropped to the paper
  inset by it (`croppedSvg`; `margin` in `pdf.rs`), after any print offset.
  Nothing is moved or scaled, so the print still lines up with the cut, and
  pieces can still be placed there. The preview shows it as a dashed line. Set
  it to at least the printer's own margin.
- **Print offsets:** `print_offsets` in `settings.toml` (Edit > Preferences)
  shifts each printed side, front and back, both given as seen from the front of
  the sheet, to cancel where the printer puts it. A duplex printer may put the
  back a few millimetres off the front; a back that prints 4 mm right of the
  front takes back x = −0.157 in. The back page is drawn as seen from the back,
  so its x shift is reversed (`pageShift`). The preview is not shifted.
- **Registration:** scan alignment marks (see Cut jobs) line the cut up with the
  front print.

## Cut jobs and preview

`latticecut_core::build_job()` (Tauri command `build_job`) turns one mat of a
layout into a device-independent `CutJob`:

1. **Settings.** The cut settings are resolved through the cascade, and the
   material must exist in the presets. Its key, name and force go into the job.
2. **Pieces.** Every piece of every instance on the mat (`Project::mat_pieces`)
   is flattened into polylines in mat coordinates, to within 0.0002 in. Guides
   are left out.
3. **Passes.** Draws come first, with the pen, then scores, with the score tool.
   Cuts come last, with the cut tool, so the material is still whole for the
   other passes.
4. **Order within a pass.** Paths follow a greedy nearest-neighbour tour from
   the mat origin. A closed path may start at any vertex, and an open path at
   either end.
5. **Inside first.** Cuts never cut a path before every path inside it, so holes
   are cut while the material around them is still held.

The job is an error if the layout, mat or material is unknown, or if there's
nothing to cut.

### Scan alignment

Three cut settings, set and overridden like the others (app, file, layout, mat):
**Scan alignment** (on/off, default off), **Width** `w` (default 1 in) and
**Line thickness** `t` (default 1/16 in). When on:

- **Marks** (`latticecut_core::alignment`, mirrored for drawing in
  `model/alignment.ts`). In each paper corner, against the paper edges and
  ignoring the margin, there is a white tile 1.5 w square with its inner 0.5 w
  square cut away. On it is a black L of thickness `t`, whose bars are centered
  0.5 w from the paper edges and run to the tile's edge. The top-left mark is
  mirrored into the other corners, so every L opens toward the middle. Only the
  top-left L has a gap at its corner (the bars start 1.4 t past the corner
  point) holding a small triangle pointing at the top edge, to show the sheet's
  orientation. Each L is one polygon, never overlapping bars, so the print's
  even-odd fill can't punch a hole where they meet. The marks are fixed: they
  are drawn above everything on the layout's front view (not selectable) and
  printed on the front page over everything else.
- **Scans.** The job gets a `CutJob::alignment` with the four marks in order
  (top left, top right, bottom right, bottom left). Each mark has two x scans at
  w from the top or bottom edge, 0.25 w → 0.75 w and back (for w = 1 in the
  first starts at (0.25, 1) and moves 0.5 in), and two y scans the same way at w
  from the side edge. A scan stops at the first edge, so each pair sees both
  sides of a bar, and their mean is the bar's center line: the mark's reference
  point is expected at (0.5 w, 0.5 w) from its corner.
- **Running.** A device that `Capabilities::scans` runs a **Print alignment**
  stage (`JobStage::Aligning { mark, marks }`) after Start and before the first
  pass. A device without a scanner refuses the job. Each mark's x and y are the
  means of its scans. The result (`JobReport::alignment`) holds each mark's
  expected and found point and the mean error over the marks. A mark whose scans
  miss an edge fails the job. The Cut view shows the scans and reference points
  in red, the stage in the job steps and as a card above the passes in the Job
  pane, and the per-corner error after the job.
- **Correcting the cut.** As vendor cutting software does, the correction is
  applied to the cut paths on the host, and nothing is written to the machine.
  `AlignmentResult::correction` fits a least-squares affine map from the
  expected to the found mark positions, which catches shift, rotation, scale and
  skew; with fewer than three marks it is just the mean shift.
  `CutJob::corrected` applies it to every path, keeping points on the paper. The
  **print alignment offset** (`alignment_offset` in `settings.toml`, in Edit >
  Preferences, default 0) is added on top. It calibrates where this machine's
  blade cuts relative to its sensor, and goes into the job as
  `Alignment::offset` when the job is built. `AlignmentResult::applied` records
  what was used, and the Cut view shows it.
- **Checks.** The marks must fit: 3 w no larger than the paper's shorter side,
  and `t` under w / 4 (the scans start a quarter width from the line). Otherwise
  the job is an error and the settings show a warning.

**Cut view:**

- **Left:** the layout's mats in order; a cut mat has a green check to its
  right.
- **Centre:** a preview of the selected mat's job. Blade paths are teal, score
  paths amber and dashed, pen paths blue. Optional dotted lines show tool-up
  travel, a dot marks where each path starts, and a "Run order" slider steps
  through the paths in order.
- **Right:** a job summary: material and force, mat and paper size, travel, and
  each pass with its tool, path count and length.
- **Rebuilding:** the job rebuilds, debounced, whenever the project or the
  selection changes.
- **Browser preview:** with no backend, it shows an approximate job built in
  TypeScript (`model/job.ts`): no run order, and clearly labelled.

## Cutting with a device

**Feedback is optional.** Devices declare what they can report in
`Capabilities`:

- `reports_position`: the tool position on the mat (`DeviceStatus::position`,
  inches) while working.
- `reports_progress`: job progress. `JobStage::Running` carries an optional
  `progress` (0 to 1) and `path` (the index of the path being run, counting
  through all passes in order).

A device that reports neither still sends `Running`, with both set to `None`,
and switches `motion` between busy and idle.

**Simulator connection options** (choices in the connect form, built from the
driver's `ParamSpec`s):

- _Feedback:_ "Position and progress", or "Busy only" to behave like a machine
  that reports neither.
- _Speed:_ "Real time" or "10× faster".

When reporting, the simulator updates the position about every 50 ms of motion,
and progress at most every 1%.

**Device manager** (`desktop/src-tauri/src/device.rs`):

- It holds one device at a time.
- `drivers.rs` registers the simulator and every installed driver plugin.

| Command                                                 | Does                                                            |
| ------------------------------------------------------- | --------------------------------------------------------------- |
| `list_drivers`                                          | Drivers and their connect forms                                 |
| `discover_devices`                                      | Devices found by every driver, plus plugins that failed to load |
| `connect_device`, `disconnect_device`, `device_session` | Connection                                                      |
| `start_job`                                             | Runs a `CutJob` in a background task                            |
| `confirm_prompt`, `abort_job`                           | Answer the current prompt, or stop the job                      |

**Events sent to the frontend:**

- `device://event`: every `DeviceEvent`.
- `device://session`: on connect and disconnect.
- `device://job-finished`: a `JobFinished` (done with a report, aborted, or
  failed).

While a job runs it holds the device, so status is cached from events.

**Cut view:**

- **Device bar:** before connecting, a device picker and the driver's connect
  form. Once connected, live status: material, working or idle, tool, and the
  X/Y position, or "No position feedback".
- **"Cut <mat>" button:** sends the mat's job to the device.
- **Steps:** Load mat, Measure, Start, Cut, Unload, Done follow the job's
  stages. Prompts show what to do and a Continue button.
- **Progress:** a percentage bar when the device reports it, otherwise an
  indeterminate "Cutting…" bar.
- **Abort** stops the job.
- **Preview:** while cutting, it shows the job that was sent, with paths already
  cut drawn bright (from `path`), and a marker at the live tool position when
  the device reports one.
- **Finishing:** when a job finishes, the mat is marked cut (one undo step) and
  the view moves on to the next mat not yet cut. A device log is at the bottom
  of the right panel.

**Browser preview:** with no backend, `device/previewSim.ts` stands in for the
Rust simulator, with the same prompts, feedback modes and timing, so the cut
view can be exercised in a browser. `device/backend.ts` chooses between it and
the Tauri commands.

## Driver plugins

LatticeCut has no machine drivers built in apart from the simulator. A machine's
driver is a **plugin**: an executable that LatticeCut starts and talks to over
its stdin and stdout (`crates/latticecut-plugin`). Drivers live in their own
repositories and are installed into LatticeCut, not compiled into it.

**Installing a plugin.** A plugin is a folder holding the executable and a
`plugin.toml`:

```toml
id = "example"              # driver id, as in DeviceInfo::driver
display_name = "Example"    # name in the device picker
exec = "example-plugin"     # executable, relative to the folder (.exe optional)
args = []                   # optional extra arguments
protocol = 1                # plugin protocol version
```

LatticeCut looks for plugin folders in `plugins/` in its config folder
(`%APPDATA%\LatticeCut\plugins\<id>\` on Windows), and first in the folders
listed in `LATTICECUT_PLUGIN_PATH` (the platform's path-list syntax; each entry
may be a plugin folder or a folder of them), which is handy while developing a
driver. When two plugins have the same id, the first found wins. A manifest that
can't be read is reported with the device search results and in the app log.

**Discovery.** LatticeCut only finds _plugins_. Each plugin finds its own
_devices_: on Refresh the device manager sends `discover` to every driver at
once (`DriverRegistry::discover`) and lists what they return. A driver that
fails or takes longer than 20 s (`DISCOVER_TIMEOUT`) only adds an error line for
its id; the others are still listed. Connecting goes back to the driver that
found the device.

**Lifecycle.** Plugins start when the device picker first asks for drivers
(`list_drivers`), which is when LatticeCut learns each one's connect form. A
plugin that stopped is started again on the next request; a device it held
reports a connection error and its job fails. Closing LatticeCut closes the
plugins' stdin, and they disconnect their devices and exit. Each plugin gets
`--log-dir <app log folder>` and `--config-dir <config>/plugins/<id>` (its own
settings, e.g. a calibration override); its stderr goes to the app log.

**Protocol** (`latticecut_plugin::wire`): newline-delimited JSON-RPC 2.0. The
host sends requests `hello` (protocol version check, driver id, display name and
connect form), `discover`, `connect`, `run_job`, `disconnect` and `diagnostics`,
and notifications `confirm`, `abort` and `release` (a device dropped without
disconnecting). The plugin sends `event` notifications with a device handle and
a `DeviceEvent`; the `connect` reply always comes before that device's events.
Errors carry the `DeviceError`. All payloads are the `latticecut-device` types,
so a plugin is any program that speaks this; a Rust driver calls
`latticecut_plugin::serve(driver)` from `main`.

**Writing a driver.** Depend on `latticecut-device` and `latticecut-plugin`,
implement `Driver` and `Device`, and serve the driver from a small binary.
`crates/latticecut-sim/src/bin/latticecut-sim-plugin.rs` is the reference
plugin; `crates/latticecut-sim/tests/plugin.rs` runs jobs, aborts and a crashing
plugin through it. Machine-specific extras, such as a control dashboard, belong
in the driver's own repository.

## Packaging

`pnpm --dir desktop tauri build` builds the release app and the Windows
installers. The bundle settings are in `desktop/src-tauri/tauri.conf.json`.

**Installers:**

- An NSIS setup `.exe` and an MSI, both installing per user (no admin) with a
  Start menu folder "LatticeCut".
- WebView2 is installed by the setup if it is missing (Windows 11 includes it).
- Both register the `.lcut` extension as "LatticeCut project".
- The Tauri CLI downloads NSIS and WiX the first time it builds them.

**Linux:** the Release workflow also builds an AppImage with
`tauri build --bundles appimage`, on the oldest Ubuntu that has WebKitGTK 4.1 so
it runs on older systems too. It bundles WebKitGTK and doesn't register `.lcut`
files.

**Opening files:** double-clicking a `.lcut` file starts LatticeCut with the
path as an argument. The backend keeps the first `.lcut` argument, and the
frontend asks for it once at startup (`take_startup_file`) and opens it. A
second double-click opens a second window; there is no single-instance handling
yet.

**Default config:** `settings.toml` and `materials.toml` are compiled into the
binary (`crates/latticecut-core/defaults/`). They are written to the config
directory on first run and can be edited there.

**Release profile:** LTO, one codegen unit, and stripped symbols (root
`Cargo.toml`).

**Help menu:** Help > About LatticeCut shows the version.

The icons in `desktop/src-tauri/icons/` are placeholders, generated with
`pnpm --dir desktop tauri icon <1024px png>`.

## Theme

The app is always dark. `index.html` sets `class="dark"`, Tailwind's `dark:`
variant is bound to that class, and `color-scheme: dark` makes native controls
such as dropdown lists dark too. The Tauri window theme is also set to `Dark`.

## Settings and materials

Cut settings (material, mat size, cut tool, score tool) cascade from the app
settings to the project, then the layout, then the mat. Each level only stores
the fields it overrides (`CutSettingsOverride`), and
`Project::cut_settings_for()` resolves them for a mat.

The app config directory holds two TOML files. Each is created from the bundled
defaults (`crates/latticecut-core/defaults/`) the first time it's read:

- `settings.toml`: default cut settings, recent files and the last device.
- `materials.toml`: presets keyed by a stable name, each with a display `name`,
  a `type` that groups the material picker, and a `force` in grams-force. The
  defaults cover copy paper and light, medium and heavy cardstock:

  ```toml
  [materials.light_cardstock]
  name = "Light Cardstock - 65 lb (176 gsm)"
  type = "Cardstock"
  force = 200
  ```

  Cut settings name a material by key. A name from before keys ("Medium
  Cardstock") still finds its preset, and a `materials.toml` in the old
  `[[material]]` format is kept as `materials.old.toml` and replaced. Drivers
  keep their own per-material values by the same key.

## TypeScript types

Rust types shared with the UI derive `ts_rs::TS`. `cargo test --workspace`
writes them to `desktop/src/generated/`, where they are covered by the frontend
typecheck. Commit the regenerated files along with the Rust change.

## Milestones

| #   | Work                                                                    |
| --- | ----------------------------------------------------------------------- |
| M0  | Scaffold the workspace and `desktop/`, set up tooling rules ✔           |
| M1  | `latticecut-device` traits + `latticecut-sim` ✔                         |
| M2  | Document model, `.lcut` and TOML I/O, settings cascade ✔                |
| M3  | SVG import (Inkscape labels/layers, action prefixes, mats by color) ✔   |
| M4  | Canvas view (tree, inspector, transforms, snapping, undo/redo, menus) ✔ |
| M5  | Layout view (mats, attachments, copies, clamping, multiple layouts) ✔   |
| M6  | `CutJob` builder + preview ✔                                            |
| M7  | Cut view + device manager, full cycle against the simulator ✔           |
| M8  | First machine driver (now a separate plugin repository) ✔               |
| M9  | Windows installer ✔                                                     |

## Development

The Rust toolchain needs rustup with the MSVC target, plus the Visual Studio C++
Build Tools. WebView2 ships with Windows 11.

```bash
pnpm --dir desktop install
pnpm --dir desktop tauri dev
```

Checks:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir desktop typecheck
pnpm --dir desktop test
```
