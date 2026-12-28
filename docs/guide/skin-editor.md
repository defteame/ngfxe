<!-- SPDX-License-Identifier: MPL-2.0 -->

# The skin editor

The skin editor draws and corrects a skin's outlines on its picture, and keeps your work as you go. This page is for
people who draw or correct a skin's outlines.

A skin's outlines are the keys, screens, lights and moves of each view, as [the skin format](../formats/skin.md) stores
them. The editor is in the web app and the desktop app alike. [Adding a skin](adding-a-skin.md) covers the package
around a skin: the pictures, the README, the checks and how a skin ships.

On this page:

- [Opening a skin](#opening-a-skin), the editor's window and its panels
- [The tools](#the-tools) and [Place and the chain](#place-and-the-chain)
- [Drawing with the Pen](#drawing-with-the-pen), [rounding corners](#rounding-corners) and
  [bending sides](#bending-sides)
- [Mirror mode](#mirror-mode) and [copy, cut and paste](#copy-cut-and-paste)
- [The structure](#the-structure), [the check and its findings](#the-check-and-its-findings) and
  [the properties](#the-properties)
- [Saving and drafts](#saving-and-drafts), and exporting a skin
- [Outlines as SVG](#outlines-as-svg)
- [Zoom and the pixels](#zoom-and-the-pixels), [working by touch](#working-by-touch) and [keys](#keys)
- [Known limits](#known-limits)

## Opening a skin

Open the Skin editor with *Skin editor* in the bar of *All phones* (or the command palette's *Skin editor*).

- A built-in skin has *Edit* on its card. Your changes never touch the built-in skin. *Save a copy…* saves them as a
  skin of your own, and asks for its title and id.
- One of your own (under *My skins*) has *Edit* too. To start from a built-in skin without editing it, *Duplicate…*
  it first.
- A draft (under *Drafts*) is a skin you changed and did not save. *Resume* opens the editor on it. *Discard…* drops
  it after asking.

To make a skin from nothing, use *New skin…* in *My skins*' head. It asks for the skin's name, the phone it fits, and
how it starts: from a photo of the phone's front, or in colours only. The skin opens in the editor, ready for the keys
to be placed on the photo or the colours set. Its photo is credited "My photo". Give its credit, licence and source
in [the properties](#the-properties) before you share it.

### The editor's window

The editor fills the window below the app's bar. It has:

- the top row;
- the structure at the left ([the structure](#the-structure));
- the canvas in the middle;
- the properties at the right ([the properties](#the-properties));
- the hint line at the foot, which says what a press would do, or why one did nothing.

The app's bar above the editor holds the way back: *All phones* › *Skin editor* (on a very narrow window, an arrow back
to the Skin editor).

The top row holds:

- the skin's title;
- the look and the view shown (*Blue* ▾ › *Front* ▾). Each is a menu of the others, the look's with the ways to add a
  look and the view's with *Add view…*. On a phone that opens, the pose comes first: *Open · Front*.
- the save state;
- *Undo* and *Redo*, their tooltips naming the step;
- the check's count ([the check and its findings](#the-check-and-its-findings));
- *Save* or *Save a copy…*;
- *More for this skin* (⋯).

On a narrow window the look and the view take a line of their own.

### Panels and window sizes

At 1024 px and wider (wherever the canvas keeps 480 px), both side panels stand open.

- *Fold the structure* and *Fold the properties* fold each to a rail at the window's edge.
- Ctrl+\ folds or opens both.
- The editor remembers each panel folded or open.
- To make a panel wider or narrower, drag the line between it and the canvas, or focus the line and use the arrow
  keys. A double-click on the line puts the panel back to its usual size.

On a narrower window:

- The structure stays, and *Show the properties* opens the properties over the canvas. While they stand there, the
  structure is on its rail.
- With the structure folded, the properties take its column. *Show the structure* sends them back to their rail.
- In a window too narrow even for the structure, it too opens over the canvas from its rail.

The canvas keeps the picture clear of a panel over it. A press on a row of [what the view places](#what-the-view-places)
(or a *Place*, or *Zoom to*, *Redraw* or *Delete outline* in a row's ⋯) closes the panel, and so does Escape.

In a phone's window the skin is read-only, and the editor says so: *Editing needs a larger window.*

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

A drawing tool draws the row of the structure being placed ([Place](#place-and-the-chain)). With no row being placed,
it says *Nothing to draw: place a row of the structure first*.

Placing a display arms the *Screen* tool. It draws the display's box from corner to corner, in the display's shape.

With *Box*, *Rounded box*, *Ellipse* or *Screen*, a click with no drag places a shape the size of the last one drawn,
centred on the click.

### Snapping

Snapping holds a drag to the shapes' edges and middles, and to the view's centre line. A magenta line shows what it
holds to, with its gap in pixels (and millimetres, where the view has a scale).

- *Snap*, in the bar beside the strip, turns it on and off.
- *Snap*'s ▾ (*What snaps*) chooses *Shapes* and *Centre line*.
- Hold Ctrl (⌘) to drag without snapping.
- Shift constrains.

## Place and the chain

A row of the structure that the view leaves out has *Place* beside it.

1. Press *Place*. It arms the tool that draws the row (the *Pen*; for a display, the *Screen* tool) and brings where
   the row is expected into view.
2. Draw it. The chain goes on to the next row of its group that the view leaves out.

A key whose partner is placed is expected at that partner's mirror image.

While a row is placed, the chip at the canvas's foot says so (*Placing 6 · Pen · Sharp corners*).

| Key | Does |
|---|---|
| *Skip* (N) | leaves the row and goes on to the next |
| Ctrl+D | places a copy of the last outline you drew as this row's, where the row is expected, in one step |
| *Stop* (Escape) | ends placing and goes back to *Select* |

Once a shape is drawn, the hint line says *Key 5 placed · next: 6 · A: edit it*. A edits the shape with *Points*, and
placing stops there.

A placed row's ⋯ holds:

- *Zoom to*, which selects its shape and brings it into view;
- *Redraw*, which arms its tool again (*Placing 5 again*), the old outline in sight until the new one is closed;
- *Delete outline*, which deletes the shape (its partner too, in mirror mode). Its row then offers *Place*.

## Drawing with the Pen

| Key or gesture | Does |
|---|---|
| a click | places a corner |
| a press and a drag | places a smooth point where you let go, its handles taken from its neighbours |
| a double-click on a placed point | switches it between a corner and a smooth point |
| a press-and-drag on a placed point | moves it |
| Backspace or Ctrl+Z | takes the last point back |
| Ctrl+Shift+Z | puts it back |
| Escape | gives the outline up, asking first when three or more points are placed |

To close the outline, do one of these:

- click the first point once three are placed (a ring shows over it);
- press Enter;
- double-click away from the placed points (the first click places the last point).

New corners are sharp. To round them as they are placed, set *New corners* › *Radius (px)* in the properties
(*0: sharp corners.*). The properties show it while a tool that draws corners is in hand. The *Pen* and the
*Rounded box* use it.

The *Pen* rounds each corner so the rounding passes under your click. It leaves a corner sharper than 60° sharp.

## Rounding corners

With *Points*, select a corner whose two sides are straight, or point at one. Its radius dot ◎ appears on the corner's
bisector.

- Drag ◎ to round the corner. The arc's middle follows the pointer, and the radius shows beside the dot to hundredths
  (*1.11 px*). It stops at what the sides allow (*Radius 25 px (maximum)*). Shift rounds every such corner of the
  outline alike.
- `[` and `]` step the selected corners' radius by 0.5 px.
- A double-click on ◎ makes the corner sharp again.

A rounded corner is marked by a square with one rounded corner, on its arc's middle.

## Bending sides

With *Points*:

- Drag a side to bend it. The spot you grabbed follows the pointer, and a straight side becomes a curve.
- Drag a handle, an orange dot on its line, to change a curve (Shift: 15° steps). A smooth point's other handle turns
  with it, and its only handle stays along the side beside it.
- To part a smooth point's handles, set its *Kind* to *Curve* in the properties, or double-click it to make it a
  corner. Whatever else you do to a smooth point, its handles stay in line.
- A click on a side selects its two ends.
- A double-click:
  - on a side adds a point there;
  - on a point switches corner and smooth;
  - on a rounded corner's arc writes the corner as curve points and adds a point there.
- Shift+L straightens the side between the selected points, or the one under the pointer.
- A run of smooth points that is one even curve (as the fit writes a fitted key) shows its control points: orange
  diamonds on a polygon around it. Drag one to reshape the curve near it, the run staying one even curve. Its points
  stay smooth.
- Bending a side beside a rounded corner writes that corner as curve points. The hint line says so (*A rounded corner
  beside the curve became curve points · Undo: Ctrl+Z*).
- A drag on empty picture selects the points within its box.
- The arrows nudge the selected points (Shift: 10 px, Alt: 0.1 px). Tab and Shift+Tab step through the selected
  shape's points and handles, one at a time, and Delete deletes the selected points, the hint line offering Undo.

## Mirror mode

A phone's keys are mostly in pairs across its keypad's centre line. In mirror mode every edit of a shape is also made
on its partner, mirrored across the view's axis: moving, drawing, rounding, deleting, placing.

Mirror mode is on as a skin opens, wherever the editor finds that axis. The axis is drawn in teal, with a knob at its
top. With *Select*:

- drag the knob to tilt the axis (Shift: upright again);
- drag its line where no shape is, to move it across;
- double-click either to reset it.

In the bar:

- *Mirror* (M) turns mirror mode on and off. Turn it off to edit one side alone.
- *Mirror options* (its ▾) holds:
  - *Mirror mode*, the same switch;
  - the axis in words, as it was found or *set by hand, a plain reflection*;
  - *Set axis*, with *Axis x* (where it crosses the frame's middle height) and *Angle (°)* (its lean from upright, at
    most 45°), applied on Enter;
  - *Lock the axis*, so a press on it takes nothing;
  - *Reset axis*;
  - *Find again*, offered when the outlines now give another axis;
  - what mirrors the selection (*4 ⇋ 6*, or *5 ⇔ symmetric*), or why it does not, with the fixes that make it mirror
    (*Make 6 the mirror of 4*);
  - *Make symmetric* (Shift+M), *Flip* (Shift+H) and *Select partner*.

While you drag a shape or its points in mirror mode, its partner is drawn dashed in teal as it will be. While you draw
a key whose partner is not placed, the partner is drawn too, and placed with it.

A shape with no partner changes alone, and so does one that is its own partner but not symmetric (the foot's line says
*0 is not symmetric*). When a shape changes alone:

- the hint line says why (*power has no mirror partner*; *0 is not symmetric (2.3 px off at point 3): its other side
  won't follow · Shift+M: make it symmetric*);
- a mirror image is drawn dashed beside it while you drag.

The foot's line says what mirrors the selection (*4 and 6 mirror each other*).

## Copy, cut and paste

With *Select* or *Points*:

| Key | Does |
|---|---|
| Ctrl+C (⌘C) | copies the selected shapes, never the frame: each with its row and its outline, a cap with its hole, and in mirror mode each one's partner too |
| Ctrl+X | cuts them: copied and deleted in one step, the hint line offering Undo |
| Ctrl+V | pastes the copy in one step, the pasted shapes selected |

The copy stays while you change tools or views. Where the pasted shapes go:

- While a row is placed and one shape was copied, the shape becomes that row's, where the copy was.
- Otherwise each shape is its own row again: 10 px right and down of where it was on its own view, and where it was on
  another view.

The hint line says why when:

- nothing is selected;
- only the frame is;
- nothing was copied;
- the copy does not fit the row placed (a screen's for a key, a key's for a screen).

## The structure

The structure, at the left, shows the skin in two parts.

### Looks and views

The upper part shows the skin, its looks and their views:

- the skin: its title;
- each look: its kind's icon, its swatch, and what it holds (*1 view*, *colours*);
- each picture look's views (*Front*; on a phone that opens, *Open · Front*).

A bar at their left marks the look and the view the canvas shows.

- Press a look or a view to show it on the canvas. Press the skin to see its details in the properties.
- ⋯ on the skin holds *Skin details* and the ways to add a look:
  - *Picture look from a file…*: its front's picture and rights, and outlines copied from another view or none;
  - *Like* another look: its views and outlines, each picture a copy to replace;
  - a *Generic look*.
- *Add view…* in a picture look's ⋯ adds a view of a side (and on a phone that opens, a pose) it has not got.
- ⋯ on a look (or a right-click, a long press, Shift+F10) holds:
  - *Rename* (F2);
  - *Duplicate* (Ctrl+D);
  - *Add view…*;
  - its *Kind*;
  - *Move up* and *Move down* (Alt+↑, Alt+↓, or a mouse drag): the order a chooser lists the looks in;
  - *Delete look…*.
- ⋯ on a view holds:
  - *Copy outlines from…*: another view's, mapped from its frame to this one's, filling what this view leaves out or
    replacing it;
  - *Duplicate as another side…*;
  - *Delete view…*.

Deleting a look or a view, or making a picture look generic, asks first when outlines or pictures would go with it,
and says what goes. When neither would go, it is done at once. Undo brings any of it back.

A skin keeps at least one look, and a picture look its front view.

### What the view places

The lower part shows what the view shown places, by the phone's own names once the skin is checked:

- *the frame*, a row of its own;
- *Screens*;
- *Keys* (*20 of 27*);
- *Caps*;
- *Lights*;
- on a phone that opens, *Moves*: a row for each pose the view does not show (*to open*).

Each list has its count. Its ⋯ holds, for *Keys*:

- an eye, *Hide Keys* or *Show Keys*, that hides or shows the list on the canvas (as the *View* menu's layers do);
- a lock, *Lock Keys* or *Unlock Keys*. The canvas neither takes nor snaps to a locked list's shapes, and says so. The
  structure still selects them.
- *Place 6*, which places its next name not placed.

A list hidden or locked says so in its count's place. Under a mouse, a press there shows or unlocks it again.

The eyes and the locks are kept with the draft.

Each row says its state: *placed*, *not placed*, *placed twice*, *not on this phone*, or, for a move, *a pose this view
shows*. A placed row's ⋯ holds *Zoom to*, *Redraw*, *Rename…* (F2: another of the phone's names its list leaves out,
the outline kept) and *Delete outline*.

A click on a row selects its shapes (Shift or Ctrl adds or takes one) and brings them into view. The selection's rows
are marked, in mirror mode their partners' rows in the mirror's colour. A shape selected on the canvas brings its row
into sight.

*Filter the rows*, the field above the lists, keeps the rows whose name or function holds what you type (*5* finds
key 5). Escape clears it.

### Keys in the structure

Each of the two parts is one Tab stop, walked with the arrow keys, Home and End.

| Key | Does |
|---|---|
| Enter | shows a look or a view, places a row not placed, or brings a placed one into view |
| Delete | deletes a look, a view or a shape |
| Shift+F10 | opens a row's ⋯, except the skin's |

## The check and its findings

The skin is checked as it opens and after each change. The top row gives the result: *Checking…*, *All checks pass*,
or *3 to fix*. Its tooltip gives a line, notes counted too.

- Press the count to open the findings over the canvas's right edge. *Close the findings*, the count again or Escape
  closes them.
- The picture fits beside them, or below them where that leaves it larger (a narrow window).
- Each finding is numbered, marked an error or a note, and said in the check's words. Press one to show its view and
  its shape, selected and in view.
- On the picture, a shape a finding is about is ringed in red with the finding's number: errors always, notes while
  the findings are open.
- F8 or `'` shows the next finding, with Shift the one before, open or not.

An error keeps a skin from being saved (*Fix this first: …*). Your changes are still kept as a draft.

## The properties

The properties, at the right, show what is selected, each number as the skin's file writes it, typed in exactly.

- A field takes what you type on Enter or when you leave it, one step each (Undo takes it back).
- Escape puts the value back.
- What a field does not take is said under it.
- A number field takes ↑ and ↓ (Shift: by 10), and a sum on the value shown (`+10`, `-3`, `*2`, `/2`).
- In mirror mode an outline's partner follows what you type, as it follows a drag.

What they show, by what is selected:

- Nothing selected (or the frame, or a view in the structure): the view's side, pose (several joined by commas), frame
  and *Scale (pixels per mm)*, and its picture's file and rights.
  - A built-in skin's picture keeps its publisher's credit and terms.
  - *Replace picture…* clears the old picture's credit, terms, licence, sources, original and cutout, and asks for the
    new picture's own.
- The skin (in the structure): its title, author, description and the phones it fits. To add a phone, type a
  designator (`RH-20`) and press *Add*. The last one stays. Its id and version are shown only.
- A look: its kind, title, id (lower-case words joined by hyphens) and swatch (`#rrggbb`); a generic look's colours;
  a picture look's views, with *Add view…* and *Copy outlines from…*.
- A shape:
  - what it is, by the phone's names;
  - for a key or a cap, *Set by hand* (the fit does not move it);
  - its place and size: *x* and *y* move an outline, *w* and *h* stretch it, and a screen's box is in whole pixels;
  - under *Advanced*, its *Outline (JSON)*, a point a line (Shift+Enter: a new line).
- Points of an outline (with *Points*): each point's kind (*Corner*, *Rounded*, *Smooth*, *Curve*), place, radius and
  handles. Several points show what they share, and a value typed goes to each.

*Skin details* in the ⋯ menu shows the skin's details in the properties.

## Saving and drafts

*Save* (Ctrl+S) saves one of your own skins. For a built-in skin it is *Save a copy…*, which asks for the copy's title
and id. *Save a copy…* in the ⋯ menu does the same for your own.

Nothing is lost between saves. A second after a change settles, the editor keeps it as a draft. The top row says
*Unsaved changes*, then *Draft kept*. A draft is kept at once when you leave the editor or the page.

Opening a skin that has a draft asks first: *Resume the draft* (with the time it was kept) or *Open the saved skin*.
The Skin editor's *Drafts* list has *Resume* and *Discard…* too.

*Discard changes* in the ⋯ menu drops your changes since the last save, as one step. *Undo* brings them back.

Notes:

- A draft kept by an older ngfxe cannot be read. It is discarded, and the editor says so.
- One tab edits a skin at a time. Opening it in another asks to *Take it over here*.

### Exporting a skin

*Export…*, in the ⋯ menu, saves the skin as it was last saved, as a file to share. It saves a built-in skin as it
ships.

*Export…* is off while a picture lacks a credit or a licence that allows redistribution, or has one but no source, each
said under it. A press picture is exported only as a built-in skin's picture, in that skin or in a copy of it.

You type a picture's credit, licence and source in [the properties](#the-properties), with nothing selected.
[The licence rule](../formats/skin.md#pictures) lists the licences.

A copy of a built-in skin, corrected and exported, is written back over the built-in by `cargo xtask skins take`
([correcting a built-in skin](adding-a-skin.md#correcting-a-built-in-skin) gives the steps).

## Outlines as SVG

From *More for this skin* (⋯):

- *Export outlines as SVG…* saves the view's outlines as an SVG drawing the size of its picture, to trace and correct
  in another editor. The file is named `<package>-<look>-<side>.svg`. On a phone that opens, the pose comes after the
  side: `…-front-open.svg`. Each shape is named after what it is (`key-5`, `screen-main`).
- *Import outlines from SVG…* reads such a drawing back:
  1. Choose the *SVG drawing*.
  2. See what it does over the view. The imported outlines are drawn over the view's own, and *Replaced*, *Added*,
     *Left alone* and *Refused* are listed, a refusal with its reason.
  3. Choose *Import* to apply it as one step, or *Cancel*.

A drawing that cannot be read at all (not SVG, or not in the picture's pixels) says why, and nothing is imported.

The names a drawing's shapes take are [the format's](../formats/skin.md#outlines-from-svg).

## Zoom and the pixels

| Key or gesture | Does |
|---|---|
| the wheel | pans |
| Ctrl (⌘) with the wheel, or a touchpad's pinch | zooms about the pointer |
| two fingers | pan and pinch |
| a middle drag, a drag with Space held, or the *Hand* | pans |
| + and − | zoom, up to 64:1 |
| 0 or Shift+1 | shows the whole view |
| Shift+0 | shows 1:1 |
| Shift+2 | brings the selection into view |
| Page Down and Page Up | step to the next shape and the one before |

- A photograph's pixels are drawn as squares from 4:1, and ruled by a faint grid from 8:1. A drawn (SVG) picture stays
  sharp at every zoom.
- The foot shows where the pointer is on the picture, in pixels and, where the view has a scale, in millimetres.
- Under a finger, a press held still that may place a point by dragging shows a loupe, above it where there is room.

## Working by touch

Under a finger every control is a finger's size.

A finger cannot hold Ctrl or Shift. So under a finger the canvas's foot adds:

- *No snap* and *Constrain*, each on until pressed again;
- *Previous point* and *Next point* (‹ Point ›), which step through the selected shape's points as Tab and
  Shift+Tab do.

The hint line then says what a finger does:

- a tap for a click, a double-tap for a double-click;
- *Constrain* and *No snap* for Shift and Ctrl held;
- two fingers to pan and a pinch to zoom;
- the top row's *Undo* (↶).

It leaves out what only a key does (Alt, Enter, Escape, Tab, `[` and `]`).

Under a finger, a look in [the structure](#the-structure) moves by its ⋯ menu's *Move up* and *Move down*
([known limits](#known-limits)).

## Keys

Press `?` (or *More for this skin* › *Keyboard shortcuts…*) for the sheet of every key the editor takes, and the marks'
legend:

| Mark | Is |
|---|---|
| a blue square | a corner |
| a blue square with one corner round, on its arc | a rounded corner |
| a blue circle | a smooth point |
| an orange dot on its line | a handle |
| an orange diamond on its polygon | a fair curve's control point |
| ◎ | a corner's radius |
| teal | the mirror |
| magenta | a snap target |

Marks are solid where selected.

The sheet's switch, *Single-key shortcuts*, turns off the keys pressed alone (a letter, a digit, a mark). The keys held
with Ctrl and the named keys still act.

## Known limits

- A look moved (*Move up*, *Move down*, Alt+↑, Alt+↓ or a drag) is shown at its first view, whichever look or view the
  canvas showed before.
- Under a finger, a look's row is not dragged. Move it with its ⋯ menu's *Move up* and *Move down*.
- A generic look is not drawn. The canvas says it is drawn from colours and shows none of it. Its colours are in
  [the properties](#the-properties).
- 3D model looks cannot be added. The app draws no models, so *3D model look* is shown off among the ways to add a
  look and under *Kind* in a look's ⋯, as is *3D* in the properties' *Kind*.
