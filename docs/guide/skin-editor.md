<!-- SPDX-License-Identifier: MPL-2.0 -->

# The skin editor

The skin editor draws and corrects a skin's outlines on its picture: the keys, screens, lights and moves of each view,
as [the skin format](../formats/skin.md) stores them, and keeps your work as you go. [Adding a skin](adding-a-skin.md)
covers the package around it: the pictures, the README, the checks and how a skin ships.

The editor is in the web app and the desktop app alike.

## Opening a skin

Open the Skin editor with *Skin editor* on Home's bar (or the command palette's *Skin editor*).

- A built-in skin has *Edit* on its card. Your changes never touch the built-in skin: *Save a copy…* saves them as a
  skin of your own, asking for its title and id.
- One of your own (under *My skins*) has *Edit* too. To start from a built-in skin without editing it, *Duplicate* it
  first.
- *New skin…* in *My skins*' head makes one from nothing: its name, the phone it fits, and how it starts, from a photo
  of the phone's front or in colours only. It opens in the editor, ready for the keys to be placed on the photo or the
  colours set. Its photo is credited "My photo": give its credit, licence and source before you share it.
- A draft (under *Drafts*) is a skin you changed and did not save: *Resume* opens the editor on it, *Discard* drops it
  after asking.

The editor fills the window below the app's bar:

- The top row: *Back to Skin editor*, the skin's title, the look and the view shown (*Blue* ▾ › *Front* ▾, each a menu
  of the others with *Add look…* and *Add view…*; on a phone that opens, the pose first: *Open · Front*), the save
  state, *Undo* and *Redo* (their tooltips name the step), the check's count, *Save* or *Save a copy…*, and *More for
  this skin* (⋯). On a narrow window the look, the view and the save state take a line of their own.
- The structure at the left, the canvas in the middle, the properties at the right, and at the foot the hint line,
  which says what a press would do, or why one did nothing.

At 1024 px and wider (wherever the canvas keeps 480 px) both side panels stand open. *Fold the structure* and *Fold the
properties* fold each to a rail at the window's edge, Ctrl+\ folds or opens both, and the editor remembers. Drag the
line between a panel and the canvas to make the panel wider or narrower (or focus it and use the arrow keys); a
double-click puts the panel back to its usual size. On a narrower window the structure stays and *Show the properties*
opens the properties over the canvas, the structure on its rail while they stand there; with the structure folded the
properties take its column, and *Show the structure* sends them back to their rail. In a window too narrow even for the
structure, it too opens over the canvas from its rail. The canvas keeps the picture clear of a panel over it. A press on
a row of such a panel (or its Place, or a command of its ⋯) closes the panel, and so does Escape. Under a finger every
control is a finger's size. In a phone's window the skin is read-only: *Editing needs a larger window.*

## The tools

The strip at the canvas's top left holds the tools, each with its letter:

| Tool | Key | What it does |
|---|---|---|
| *Select* | V | Click a shape to select it, drag to move it; Shift+click adds or takes out a shape; a drag from nothing selects the shapes wholly inside its box (Shift adds, Alt takes away). The selection's eight square handles scale it (a corner: Shift keeps its proportions; Alt: about its middle), and the round knob above it turns it (Shift: 15° steps). |
| *Points* | A | Edit an outline's points, handles, corners and sides (below). Enter goes back to Select. |
| *Reshape* | W | Drag a selected outline to pull a stretch of it, the pull fading along the outline; Shift pulls along its normal, and `[` and `]` set how far it reaches (a magenta ring). |
| *Pen* | P | Draw an outline point by point (below). |
| *Box* | R | Drag from corner to corner: a box of sharp corners. Shift: a square; Alt: from the middle. |
| *Rounded box* | U | The same with rounded corners: the radius of *New corners* ([below](#drawing-with-the-pen)), else a quarter of the box's shorter side. |
| *Ellipse* | E | Drag from corner to corner: an ellipse. Shift: a circle; Alt: from the middle. |
| *Frame*, *Scale* | | The view's frame, and its scale from two points a known distance apart; each used once, then back to Select. |
| *Hand* | H | Drag to pan (or hold Space with any tool). |

A drawing tool draws the row of the structure being placed ([Place](#place-and-the-chain)); with none it says
*Nothing to draw: place a row of the structure first*. Placing a display arms the *Screen* tool, which draws the
display's box from corner to corner in the display's shape. With Box, Rounded box, Ellipse or Screen, a click with no
drag places a shape the size of the last one drawn, centred on the click.

Snapping holds a drag to the shapes' edges and middles and to the view's centre line; a magenta line with its gap in
pixels (and millimetres, where the view has a scale) shows what it holds to. *Snap* in the bar beside the strip turns
it on and off, and its ▾ (*What snaps*) chooses *Shapes* and *Centre line*. Hold Ctrl (⌘) to drag without snapping;
Shift constrains.

## Drawing with the Pen

- A click places a corner.
- A press and a drag places a smooth point where you let go, its handles taken from its neighbours.
- A double-click on a placed point switches it between a corner and a smooth point; a press-and-drag on one moves it.
- To close the outline, click the first point once three are placed (a ring shows over it), press Enter, or
  double-click away from the placed points (the first click places the last point).
- Backspace or Ctrl+Z takes the last point back, Ctrl+Shift+Z puts it back. Escape gives the outline up, asking first
  when three or more points are placed.

New corners are sharp. To round them as they are placed, set *New corners* › *Radius (px)* in the properties, shown
while a tool that draws corners is in hand (*0: sharp corners.*); the Pen and the rounded box use it. The Pen rounds
each corner so the rounding passes under your click, and leaves a corner sharper than 60° sharp.

## Rounding corners

With *Points*, select or point at a corner whose two sides are straight: its radius dot ◎ appears on the corner's
bisector.

- Drag ◎ to round the corner: the arc's middle follows the pointer, and the radius shows beside the dot to hundredths
  (*1.11 px*). It stops at what the sides allow (*Radius 25 px (maximum)*). Shift rounds every such corner of the
  outline alike.
- `[` and `]` step the selected corners' radius by 0.5 px.
- A double-click on ◎ makes the corner sharp again.

A rounded corner is marked by a square with one rounded corner, on its arc's middle.

## Bending sides

With *Points*:

- Drag a side to bend it: the spot you grabbed follows the pointer, and a straight side becomes a curve.
- Drag a handle (an orange dot on its line) to change a curve. A smooth point's other handle turns with it, and its
  only handle stays along the side beside it; Shift: 15° steps. To part a smooth point's handles, set its *Kind* to
  *Curve* in the properties, or double-click it to make it a corner. Whatever else you do to a smooth point, its
  handles stay in line.
- A click on a side selects its two ends. A double-click on a side adds a point there; on a point it switches corner
  and smooth; on a rounded corner's arc it writes the corner as curve points and adds a point there.
- Shift+L straightens the side between the selected points, or the one under the pointer.
- A run of smooth points that is one even curve (as the fit writes a fitted key) shows its control points, orange
  diamonds on a polygon around it: drag one to reshape the whole curve evenly; its points stay smooth.
- Bending a side beside a rounded corner writes that corner as curve points, and the hint line says so (*A rounded
  corner beside the curve became curve points · Undo: Ctrl+Z*).
- A drag on empty picture selects the points within its box. The arrows nudge the selected points (Shift: 10 px, Alt:
  0.1 px), Tab and Shift+Tab step through them, and Delete deletes them, the hint line offering Undo.

## Mirror mode

A phone's keys are mostly in pairs across its keypad's centre line. In mirror mode every edit of a shape is also made
on its partner, mirrored across the view's axis: moving, drawing, rounding, deleting, placing. Mirror mode is on as a
skin opens wherever the editor finds that axis, drawn in teal with a knob at its top. With Select, drag the knob to
tilt the axis (Shift: upright again), or its line where no shape is to move it across; a double-click on either resets
it.

- *Mirror* in the bar (M) turns mirror mode on and off; turn it off to edit one side alone.
- *Mirror options* (its ▾) holds: *Mirror mode*, the same switch; the axis in words, as it was found or *set by hand, a
  plain reflection*; *Set axis*, with *Axis x* (where it crosses the frame's middle height) and *Angle (°)* (its lean
  from upright, at most 45°), applied on Enter; *Lock the axis*, so a press on it takes nothing; *Reset axis*; *Find
  again*, offered when the outlines now give another axis; what mirrors the selection (*4 ⇋ 6*, or *5 ⇔ symmetric*), or
  why it does not, with the fixes that make it mirror (*Make 6 the mirror of 4*); and *Make symmetric* (Shift+M),
  *Flip* (Shift+H) and *Select partner*.

While you drag a shape or its points in mirror mode, its partner is drawn dashed in teal as it will be; while you draw a
key whose partner is not placed, the partner is drawn too, and placed with it. A shape with no partner, or one that is
its own partner but not symmetric (the foot's line says *0 is not symmetric*), changes alone; the hint line says why
(*power has no mirror partner*; *0 is not symmetric (2.3 px off at point 3): its other side won't follow · Shift+M: make
it symmetric*), and a mirror image is drawn dashed beside it while you drag. The foot's line says what mirrors the
selection (*4 and 6 mirror each other*).

## Copy, cut and paste

With *Select* or *Points*:

- Ctrl+C (⌘C) copies the selected shapes, never the frame: each with its row and its outline, a cap with its hole, and
  in mirror mode each one's partner too.
- Ctrl+X cuts them: copied and deleted in one step, the hint line offering Undo.
- Ctrl+V pastes the copy, which stays while you change tools or views, in one step, the pasted shapes selected. While a
  row is placed and one shape was copied, it becomes that row's, where the copy was; otherwise each shape is its own
  row again, 10 px right and down of where it was on its own view, and where it was on another view.

The hint line says why when nothing is selected, only the frame is, nothing was copied, or the copy does not fit the
row placed (a screen's for a key, a key's for a screen).

## Place and the chain

A row of the structure that the view leaves out has *Place* beside it. Place arms the tool that draws it (the Pen; for a
display, the Screen tool) and brings where it is expected into view: a key whose partner is placed is expected at that
partner's mirror image. Draw it, and the chain goes on to the next row of its group the view leaves out.

While a row is placed, the chip at the canvas's foot says so (*Placing 6 · Pen · Sharp corners*):

- *Skip* (N) leaves the row and goes on to the next.
- Ctrl+D places a copy of the last outline you drew as this row's, where the row is expected, in one step.
- *Stop* (Escape) ends placing and goes back to Select.
- Once a shape is drawn, the hint line says *Key 5 placed · next: 6 · A: edit it*: A edits it with Points, and placing
  stops there.

A placed row's ⋯ holds *Zoom to*, which selects its shape and brings it into view; *Redraw*, which arms its tool again
(*Placing 5 again*), the old outline in sight until the new one is closed; and *Delete outline*, which deletes the
shape (its partner too, in mirror mode), its row then offering Place.

## The structure

The structure, at the left, shows the skin in two parts.

The skin, its looks and their views, above: the skin (its title and the phones it fits), each look (its kind's icon, its
swatch, and what it holds: *1 view*, *colours*), and each picture look's views (*Front*; on a phone that opens, *Open ·
Front*). A bar at their left marks the look and the view the canvas shows.

- Press a look or a view to show it on the canvas; press the skin to see its details in the properties.
- *+* on the skin adds a look: *Picture look from a file…* (its front's picture and rights, and outlines copied from
  another view or none), *Like* another look (its views and outlines, each picture a copy to replace), or a *Generic
  look*. *+* on a picture look adds a view of a side (and on a phone that opens, a pose) it has not got.
- ⋯ on a look (or a right-click, a long press, Shift+F10) holds *Rename* (F2), *Duplicate* (Ctrl+D), *Add view…*, its
  *Kind*, *Move up* and *Move down* (Alt+↑, Alt+↓, or a mouse drag: the order a chooser lists the looks in) and *Delete
  look…*. ⋯ on a view holds *Copy outlines from…* (another view's, mapped from its frame to this one's, filling what
  this view leaves out or replacing it), *Duplicate as another side…* and *Delete view…*.
- Deleting a look or a view, or making a picture look generic, asks first where outlines or pictures would go with it,
  and says what goes; with nothing placed it is done at once. Undo brings any of it back. A skin keeps at least one
  look, and a picture look its front view.

What the view shown places, below, by the phone's own names once the skin is checked: *Frame*, *Screens*, *Keys*
(*20 of 27*), *Caps*, *Lights*; on a phone that opens, *Moves*: a row for each pose the view does not show (*to open*).
Each list has its count, an eye that shows or hides it on the canvas (as the View menu's layers do), a lock (the canvas
neither takes nor snaps to a locked list's shapes, and says so; the structure still selects them), and *+*, which places
its next name not placed. The eyes and the locks are kept with the draft. Each row says its state: *placed*, *not
placed*, *placed twice*, *not on this phone*, or, for a move, *a pose this view shows*. A placed row's ⋯ holds *Zoom
to*, *Redraw*, *Rename…* (F2: another of the phone's names its list leaves out, the outline kept) and *Delete outline*.

- A click on a row selects its shapes (Shift or Ctrl adds or takes one) and brings them into view; the selection's rows
  are marked, in mirror mode their partners' rows in the mirror's colour, and a shape selected on the canvas brings its
  row into sight.
- Each part is one Tab stop, walked with the arrow keys, Home and End. Enter shows a look or a view, places a row not
  placed, or brings a placed one into view; Delete deletes a look, a view or a shape; Shift+F10 opens a row's ⋯.
- *Filter the rows*, the field above the lists, keeps the rows whose name or function holds what you type (*5* finds key
  5); Escape clears it.

## The check and its findings

The skin is checked as it opens and after each change. The top row gives the result (*Checking…*, *All checks
pass*, or *3 to fix*), and its tooltip a line, notes counted too.

- Press the count to open the findings over the canvas's right edge; *Close the findings*, the count again or Escape
  closes them. The picture fits beside them, or below them where that leaves it larger (a narrow window).
- Each finding is numbered, marked an error or a note, and said in the check's words. Press one to show its view and
  its shape, selected and in view.
- On the picture, a shape a finding is about is ringed in red with the finding's number: errors always, notes while the
  findings are open.
- F8 or `'` shows the next finding, with Shift the one before, open or not.

An error keeps a skin from being saved (*Fix this first: …*); your changes are still kept as a draft.

## The properties

The properties, at the right, show what is selected, each number as the skin's file writes it, typed in exactly. A field
takes what you type on Enter or when you leave it, one step each (Undo takes it back); Escape puts the value back, and
what a field does not take is said under it. A number field takes ↑ and ↓ (Shift: by 10) and a sum on the value shown
(`+10`, `-3`, `*2`, `/2`). In mirror mode an outline's partner follows what you type, as it follows a drag.

- Nothing selected (or the frame, or a view in the structure): the view's side, pose (several joined by commas), frame
  and *Scale (pixels per mm)*, and its picture's file and rights. A built-in skin's picture keeps its publisher's
  credit and terms. *Replace picture…* clears the old picture's credit, terms, licence, sources, original and cutout,
  and asks for the new picture's own.
- The skin (in the structure): its title, author, description and the phones it fits (type a designator, `RH-20`,
  and *Add*; the last one stays); its id and version are shown only.
- A look: its kind, title, id (lower-case words joined by hyphens) and swatch (`#rrggbb`); a generic look's colours; a
  picture look's views, with *Add view…* and *Copy outlines from…*.
- A shape: what it is by the phone's names; for a key or a cap, *Set by hand* (the fit does not move it); its place and
  size (*x* and *y* move an outline, *w* and *h* stretch it; a screen's box is in whole pixels); and under *Advanced*,
  its *Outline (JSON)*, a point a line (Shift+Enter: a new line).
- Points of an outline (with *Points*): each point's kind (*Corner*, *Rounded*, *Smooth*, *Curve*), place, radius and
  handles. Several points show what they share, and a value typed goes to each.

## Outlines as SVG

From *More for this skin* (⋯):

- *Export outlines as SVG…* saves the view's outlines as an SVG drawing the size of its picture
  (`<package>-<look>-<side>.svg`; on a phone that opens, the pose after the side: `…-front-open.svg`), each shape named
  after what it is (`key-5`, `screen-main`), to trace and correct in another editor.
- *Import outlines from SVG…* reads such a drawing back: choose the *SVG drawing* and see what it does over the view
  (the imported outlines drawn over the view's own, and *Replaced*, *Added*, *Left alone* and *Refused* listed, a
  refusal with its reason), then *Import* applies it as one step, or *Cancel*. A drawing that cannot be read at all
  (not SVG, or not in the picture's pixels) says why, and nothing is imported.

The names a drawing's shapes take are [the format's](../formats/skin.md#outlines-from-svg).

## Zoom and the pixels

- The wheel pans; Ctrl (⌘) with the wheel, or a touchpad's pinch, zooms about the pointer; two fingers pan and pinch.
  A middle drag, a drag with Space held or the Hand pans.
- + and − zoom, up to 64:1; 0 or Shift+1 shows the whole view; Shift+0 shows 1:1; Shift+2 brings the selection into
  view; Page Down and Page Up step to the next shape and the one before.
- A photograph's pixels are drawn as squares from 4:1 and ruled by a faint grid from 8:1; a drawn (SVG) picture stays
  sharp at every zoom.
- The foot shows where the pointer is on the picture, in pixels and, where the view has a scale, in millimetres.
- Under a finger, a press held still shows a loupe above it.

## Working by touch

A finger cannot hold Ctrl or Shift, so under a finger the bar beside the strip adds *No snap* and *Constrain*, each on
until pressed again, and *Previous point* and *Next point* (◀ ▶), which step through the selected shape's points as
Tab and Shift+Tab do. The hint line then says what a finger does: a tap for a click, a double-tap for a double-click,
*Constrain* and *No snap* for Shift and Ctrl held, two fingers to pan and a pinch to zoom, the top row's Undo (↶); it
leaves out what only a key does (Alt, Enter, Escape, Tab, `[` and `]`).

In [the structure](#the-structure), a list's eye, lock and *+* are in its ⋯, and a look moves by its ⋯ menu's *Move up*
and *Move down* ([known limits](#known-limits)).

## Keys

Press `?` (or *More for this skin* › *Keyboard shortcuts…*) for the sheet of every key the editor takes, and the marks'
legend: a blue square a corner (with one corner round, a rounded corner, on its arc), a blue circle a smooth point, an
orange dot on its line a handle, an orange diamond on its polygon a fair curve's control point, ◎ a corner's radius,
teal the mirror, magenta a snap target, solid where selected. Its switch, *Single-key shortcuts*, turns off the keys
pressed alone (a letter, a digit, a mark); the keys held with Ctrl and the named keys still act.

## Saving and drafts

- *Save* (Ctrl+S) saves one of your own skins. For a built-in skin it is *Save a copy…*, which asks for the copy's
  title and id; *Save a copy…* in the ⋯ menu does the same for your own.
- Nothing is lost between saves. A second after a change settles, the editor keeps it as a draft: the top row says
  *Unsaved changes*, then *Draft kept*. A draft is kept at once when you leave the editor or the page.
- Opening a skin that has a draft asks first: *Resume the draft* (with the time it was kept) or *Open the saved skin*.
  The Skin editor's *Drafts* list has *Resume* and *Discard* too.
- *Discard changes* in the ⋯ menu drops your changes since the last save, as one step: *Undo* brings them back.
- A draft kept by an older ngfxe cannot be read: it is discarded, and the editor says so.
- One tab edits a skin at a time: opening it in another asks to *Take it over here*.

*Skin details* in the ⋯ menu shows the skin's details in [the properties](#the-properties). *Export…* saves the skin as
it was last saved, as a file to share; a built-in skin as it ships. It is off while a picture lacks a credit or a
licence that allows redistribution, each said under it (a press picture is exported only in a built-in skin). A copy of
a built-in skin, corrected and exported, is written back over the built-in by `cargo xtask skins take`
([correcting a built-in skin](adding-a-skin.md#correcting-a-built-in-skin)).

## Known limits

- A look moved (*Move up*, *Move down*, Alt+↑, Alt+↓ or a drag) is shown at its first view, whichever look or view the
  canvas showed before.
- Under a finger, a look's row is not dragged: move it with its ⋯ menu's *Move up* and *Move down*.
- A generic look is not drawn: the canvas says it is drawn from colours and shows none of it; its colours are in
  [the properties](#the-properties).
- 3D model looks cannot be added: the app draws no models, so *3D model look* is shown off in the *+* menu and the
  *Kind* field.
