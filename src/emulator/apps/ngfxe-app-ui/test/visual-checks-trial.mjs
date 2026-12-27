// SPDX-License-Identifier: MPL-2.0
// The visual detectors (`./visual-checks.mjs`) held to a page that breaks each rule once beside a twin that keeps it:
// each rule must find the breaking case and stay quiet on its twin. Headless Chrome under a mouse
// (tools/browser/cdp.mjs); no app, no server.
//
//   node test/visual-checks-trial.mjs

import { launch, openPage, until } from "../../../../../tools/browser/cdp.mjs";
import { VISUAL_CHECKS } from "./visual-checks.mjs";

const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";

/** Each rule's two cases: `bad` breaks it, `ok` keeps it (their aria-labels, which the findings name). */
const PAGE = `<!doctype html><meta charset="utf-8"><title>trial</title>
<style>
  :root { --spacing-icon: 16px; --spacing-icon-sm: 14px; --spacing-icon-xs: 12px; --spacing-gap: 8px; font: 14px/20px sans-serif; }
  :root { --focus-width: 2px; --focus-offset: 2px; --focus-offset-inset: -2px; }
  [data-bar-token] :focus-visible { outline-offset: var(--focus-offset-inset); }
  body { margin: 0; padding: 40px; background: #fff; }
  section { margin: 0 0 16px; position: relative; }
  .b { background: #444; color: #fff; border: 0; padding: 0 8px; }
  .ok-state:hover { background: #555; }
  .ok-state:active { background: #666; }
  .grp:hover .grp-part { color: #fff; }
  .tw-part:is(:where(.tw-grp):hover *) { color: #fff; }
  .tw-part:is(:where(.tw-grp):active *) { color: #ccc; }
  [data-bar] :focus-visible { outline-offset: -2px; }
  .grp:active .grp-part { color: #ccc; }
  .row-of:has([data-opens]:hover) { background: #555; }
  .row-of:has([data-opens]:active) { background: #666; }
  aside, [role="menu"] { color: #eee; }
  .hit-band { position: relative; display: inline-block; }
  .dbl { background: #fff; color: #222; border: 1px solid #888; padding: 0 8px; }
  .dbl:hover { background: #eee; }
  .dbl:active { background: #ddd; }
  .dbl-fill { background: #0a58ca; color: #fff; border-color: #0a58ca; }
  .dbl-fill:hover { background: #0b5ed7; }
  .dbl-fill:active { background: #0a53be; }
  .dbl-apart:focus-visible { outline: 2px solid #0a58ca; outline-offset: 2px; }
  .dbl-edge:focus-visible { outline: 2px solid #0a58ca; outline-offset: -1px; }
  .hit-band::after { content: ""; position: absolute; inset: -12px; }
</style>
<section>
  <div aria-label="clip-bad" style="width:60px;overflow:hidden;white-space:nowrap">A label far too long for its box</div>
  <div aria-label="clip-ok" style="width:300px;white-space:nowrap">A label</div>
</section>
<section>
  <div aria-label="truncated-bad" style="width:30px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">Home page</div>
  <div aria-label="truncated-ok" style="width:60px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">A phone instance named at length, cut where room ends</div>
</section>
<section>
  <div aria-label="scrollbar-bad" style="height:60px;width:100px;overflow:auto"><div style="height:62px"></div></div>
  <div aria-label="scrollbar-ok" style="height:60px;width:100px;overflow:auto"><div style="height:300px"></div></div>
</section>
<button aria-label="edge-bad" class="b ok-state" style="position:fixed;left:0;top:300px;height:32px">Edge</button>
<button aria-label="edge-ok" class="b ok-state" style="position:fixed;left:24px;top:350px;height:32px">Inset</button>
<section style="margin-left:200px">
  <div style="overflow:hidden;width:80px"><button aria-label="ring-bad" class="b ok-state focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px">x</button></div>
  <div style="overflow:hidden;padding:8px;width:96px"><button aria-label="ring-ok" class="b ok-state focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px">y</button></div>
  <div data-bar style="overflow:hidden;width:80px"><button aria-label="ring-inset-ok" class="b ok-state focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px">w</button></div>
  <div style="overflow:auto;width:80px;height:32px"><button aria-label="ring-scroll-bad" class="b ok-state focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px">s</button></div>
  <div data-focus-room style="overflow:auto;width:80px;height:32px"><button aria-label="ring-room-ok" class="b ok-state focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px">r</button></div>
  <div><button aria-label="double-bad" class="dbl dbl-apart" style="height:32px">d</button></div>
  <div><button aria-label="double-ok" class="dbl dbl-edge" style="height:32px">e</button></div>
  <div><button aria-label="double-fill-ok" class="dbl dbl-fill dbl-apart" style="height:32px">f</button></div>
  <div style="overflow:hidden;width:80px"><button aria-label="ring-token-bad" class="b ok-state focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset)" style="width:80px;height:32px">t</button></div>
  <div style="overflow:hidden;padding:4px;width:88px"><button aria-label="ring-token-ok" class="b ok-state focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset)" style="width:80px;height:32px">u</button></div>
  <div style="overflow:hidden;width:80px"><button aria-label="ring-token-inset-ok" class="b ok-state focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset-inset)" style="width:80px;height:32px">i</button></div>
  <div data-bar-token style="overflow:hidden;width:80px"><button aria-label="ring-token-bar-ok" class="b ok-state focus-visible:outline-(length:--focus-width) focus-visible:outline-offset-(--focus-offset)" style="width:80px;height:32px">v</button></div>
  <div style="padding:8px;width:96px"><button aria-label="ring-none-bad"class="b ok-state outline-none focus-visible:outline-2 focus-visible:outline-offset-2" style="width:80px;height:32px;--tw-outline-style:none">z</button></div>
</section>
<section>
  <div aria-label="heights-bad" style="display:flex;gap:8px"><button class="b ok-state" style="height:32px">a</button><button class="b ok-state" style="height:36px">b</button></div>
  <div aria-label="heights-ok" style="display:flex;gap:8px"><button class="b ok-state" style="height:32px">a</button><button class="b ok-state" style="height:32px">b</button></div>
</section>
<section>
  <svg aria-label="icon-bad" class="lucide" width="15" height="15" viewBox="0 0 24 24" role="img"><circle cx="12" cy="12" r="8"/></svg>
  <svg aria-label="icon-ok" class="lucide" width="16" height="16" viewBox="0 0 24 24" role="img"><circle cx="12" cy="12" r="8"/></svg>
</section>
<section>
  <div aria-label="spacing-bad" style="display:flex;gap:7px"><span>a</span><span>b</span></div>
  <div aria-label="spacing-ok" style="display:flex;gap:8px"><span>a</span><span>b</span></div>
  <div style="display:flex;width:300px"><span aria-label="margin-bad" style="margin-left:5px">c</span><span aria-label="margin-ok" class="ml-auto" style="margin-left:auto">d</span></div>
  <p style="margin:0">Words <span aria-label="margin-pulled-bad" style="display:inline-block;height:20px;margin:-7px 0">e</span> more</p>
  <p style="margin:0">Words <button aria-label="margin-line-ok" class="b ok-state" style="height:30px;margin:-5px 0">f</button> more</p>
</section>
<section>
  <div aria-label="align-bad" style="display:flex;align-items:flex-start;gap:8px"><span>one</span><span style="padding-top:2px">two</span></div>
  <div aria-label="align-ok" style="display:flex;align-items:flex-start;gap:8px"><span>one</span><span>two</span></div>
  <div aria-label="edges-bad"><p style="margin:0">a</p><p style="margin:0 0 0 2px">b</p><p style="margin:0">c</p></div>
  <div aria-label="edges-ok"><p style="margin:0">a</p><p style="margin:0">b</p><p style="margin:0">c</p></div>
</section>
<section>
  <div aria-label="inset-bad" data-slot="card" style="padding:12px 20px 12px 12px">card</div>
  <div aria-label="inset-ok" data-slot="card" style="padding:12px">card</div>
</section>
<section>
  <button aria-label="states-bad" class="b" style="height:32px">no states</button>
  <button aria-label="states-ok" class="b ok-state" style="height:32px">states</button>
  <button aria-label="group-states-ok" class="b grp" style="height:32px"><span class="grp-part">its part</span></button>
  <button aria-label="tw-group-states-ok" class="b tw-grp" style="height:32px"><span class="tw-part">its part</span></button>
  <div class="row-of"><button data-opens aria-label="row-states-ok" class="b" style="height:32px">its row</button></div>
</section>
<aside aria-label="surface-bad" style="position:fixed;left:800px;top:300px;width:160px;height:120px;background:#2a2a2a">panel</aside>
<div style="position:fixed;left:980px;top:300px;width:161px;height:120px;border-right:1px solid #444;border-left:1px solid #444;border-top:1px solid #444;border-bottom:1px solid #444"><aside aria-label="wrapped-surface-ok" style="width:160px;height:118px;background:#2a2a2a">panel</aside></div>
<aside aria-label="covered-surface-ok" style="position:fixed;left:800px;top:640px;width:160px;height:120px;background:#2a2a2a">panel</aside>
<div role="dialog" aria-label="cover" style="position:fixed;left:780px;top:620px;width:220px;height:170px;background:#3a3a3a;z-index:5"></div>
<aside aria-label="surface-ok" style="position:fixed;left:800px;top:460px;width:160px;height:120px;background:#2a2a2a;border-right:1px solid #444;border-left:1px solid #444;border-top:1px solid #444;border-bottom:1px solid #444">panel</aside>
<div aria-label="z-bad" role="menu" style="position:fixed;left:600px;top:40px;width:120px;height:60px;background:#222;z-index:1">menu</div>
<div style="position:fixed;left:580px;top:20px;width:200px;height:120px;background:#333;color:#eee;z-index:2">page</div>
<div aria-label="z-ok" role="menu" style="position:fixed;left:600px;top:200px;width:120px;height:60px;background:#222;z-index:3">menu</div>
<section>
  <p aria-label="contrast-bad" style="color:#aaa">Grey words on white</p>
  <p aria-label="contrast-ok" style="color:#595959">Darker words on white</p>
  <div style="background:oklch(0.925 0 0)"><p aria-label="contrast-well-bad" style="color:oklch(0.6 0 0)">Muted words on a light well</p></div>
  <div style="background:oklch(0.925 0 0)"><p aria-label="contrast-well-ok" style="color:oklch(0.45 0 0)">Muted words on a light well</p></div>
  <div style="background:#000"><div style="background:rgb(255 255 255 / 0.1)"><p aria-label="contrast-layer-bad" style="color:#444">Words on a translucent fill</p></div></div>
  <div style="background:#000"><div style="background:rgb(255 255 255 / 0.1)"><p aria-label="contrast-layer-ok" style="color:#ddd">Words on a translucent fill</p></div></div>
  <p aria-label="contrast-large-ok" style="color:#888;font-size:24px;line-height:32px">Large words</p>
  <div><input id="trial-off" type="checkbox" disabled style="margin:0"><label for="trial-off" aria-label="contrast-off-label-ok" style="color:#bbb">The words of a check that cannot act</label></div>
  <button aria-label="contrast-disabled-ok" class="b ok-state" disabled style="height:32px;opacity:0.4">Off</button>
</section>
<section>
  <div><input aria-label="boundary-bad" style="border:1px solid #ddd;background:#fff;height:32px"></div>
  <div><input aria-label="boundary-ok" style="border:1px solid #767676;background:#fff;height:32px"></div>
  <div><button role="switch" aria-checked="false" aria-label="boundary-fill-bad" class="ok-state" style="background:#eee;border:0;width:32px;height:18px"></button></div>
  <div data-slot="segmented" role="radiogroup" style="display:inline-flex;border:1px solid #767676;padding:2px"><button role="radio" aria-checked="false" data-slot="segmented-item" aria-label="boundary-segment-ok" class="ok-state" style="background:#fafafa;color:#222;border:0;height:28px">A</button></div>
  <div><button role="switch" aria-checked="false" aria-label="boundary-fill-ok" class="ok-state" style="background:#888;border:0;width:32px;height:18px"></button></div>
</section>
<section>
  <div data-phone-scroll aria-label="fit-bad" style="width:200px;height:60px;overflow:auto"><div style="width:400px;height:40px"></div></div>
  <div data-phone-scroll aria-label="fit-ok" style="width:200px;height:60px;overflow:auto"><div style="width:100px;height:40px"></div></div>
</section>
<section>
  <div data-config-mode="new"><span aria-label="marks-restart-bad">On restart</span></div>
  <div data-config-mode="running"><span aria-label="marks-restart-ok">On restart</span></div>
  <div data-config-mode="running"><span aria-label="marks-live-bad">Live</span></div>
  <div data-config-mode="running"><span aria-label="marks-caption-ok">Can't change later</span></div>
  <p aria-label="marks-legend-bad"><span>Live</span>: at once · <span>On restart</span>: next start · <span>Fixed</span>: can't change</p>
  <p aria-label="marks-sentence-ok">Changes take effect at once.</p>
</section>
<section style="width:520px">
  <div data-slot="form-row" aria-label="row-columns-bad" style="display:grid;grid-template-columns:160px 1fr;column-gap:16px">
    <div data-slot="form-row-label" style="padding-top:2px"><label>Name</label></div>
    <div data-slot="form-row-control"><input style="height:32px;box-sizing:border-box;border:1px solid #767676"></div>
  </div>
  <div data-slot="form-row" aria-label="row-columns-ok" style="display:grid;grid-template-columns:160px 1fr;column-gap:16px">
    <div data-slot="form-row-label" style="padding-top:6px"><label>Name</label></div>
    <div data-slot="form-row-control"><input style="height:32px;box-sizing:border-box;border:1px solid #767676"></div>
  </div>
  <div data-slot="form-row" aria-label="row-stacked-bad" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory</label></div>
    <div data-slot="form-row-control"><label style="display:flex;gap:8px;padding-top:8px"><input type="checkbox" style="margin:2px 0 0"><span>Keep the phone's memory</span></label></div>
  </div>
  <div data-slot="form-row" aria-label="row-stacked-ok" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory</label></div>
    <div data-slot="form-row-control"><label style="display:flex;gap:8px"><input type="checkbox" style="margin:2px 0 0"><span>Keep the phone's memory</span></label></div>
  </div>
  <div data-slot="form-row" aria-label="row-check-bad" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory</label></div>
    <div data-slot="form-row-control"><div style="display:flex;align-items:center;gap:8px"><input type="checkbox" style="margin:0;width:16px;height:16px"><span style="display:flex;flex-direction:column"><label>Keep it</label><span>A note under it</span><span>And a second</span></span></div></div>
  </div>
  <div data-slot="form-row" aria-label="row-check-ok" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory</label></div>
    <div data-slot="form-row-control"><div style="display:flex;align-items:flex-start;gap:8px"><input type="checkbox" style="margin:2px 0 0;width:16px;height:16px"><span style="display:flex;flex-direction:column"><label>Keep it</label><span>A note under it</span><span>And a second</span></span></div></div>
  </div>
  <div data-slot="form-row" aria-label="row-card-bad" style="display:grid;grid-template-columns:160px 1fr;column-gap:16px">
    <div data-slot="form-row-label" style="padding-top:6px"><label>DSP</label></div>
    <div data-slot="form-row-control"><button role="radio" aria-checked="false" data-slot="radio-card" class="ok-state" style="display:flex;flex-direction:column;align-items:flex-start;border:1px solid #767676;padding:1px 12px 5px;background:#fff;color:#222;font:inherit"><span>LLE</span><span>Exact, slower</span></button></div>
  </div>
  <div data-slot="form-row" aria-label="row-card-ok" style="display:grid;grid-template-columns:160px 1fr;column-gap:16px">
    <div data-slot="form-row-label" style="padding-top:6px"><label>DSP</label></div>
    <div data-slot="form-row-control"><button role="radio" aria-checked="false" data-slot="radio-card" class="ok-state" style="display:flex;flex-direction:column;align-items:flex-start;border:1px solid #767676;padding:5px 12px 5px;background:#fff;color:#222;font:inherit"><span>LLE</span><span>Exact, slower</span></button></div>
  </div>
  <div data-slot="form-row" aria-label="row-line-bad" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory card</label></div>
    <div data-slot="form-row-control" style="padding-top:4px"><div style="display:flex;align-items:center;gap:8px"><span>32 MB card in the phone</span><button class="b ok-state" style="height:32px">Change…</button></div></div>
  </div>
  <div data-slot="form-row" aria-label="row-line-ok" style="display:grid;row-gap:6px">
    <div data-slot="form-row-label"><label>Memory card</label></div>
    <div data-slot="form-row-control"><div style="display:flex;align-items:center;gap:8px"><span>32 MB card in the phone</span><button class="b ok-state" style="height:32px">Change…</button></div></div>
  </div>
  <div data-config-row="model" aria-label="row-config-bad" style="display:grid;row-gap:6px">
    <div><span>Model</span></div>
    <div><p style="margin:0;padding-top:8px">Demo Phone</p></div>
  </div>
  <div data-config-row="name" aria-label="row-config-ok" style="display:grid;row-gap:6px">
    <div><span>Name</span></div>
    <div><input style="height:32px;box-sizing:border-box;border:1px solid #767676"></div>
  </div>
</section>
<section>
  <div aria-label="scroll-hit-bad" style="height:60px;width:120px;overflow:auto"><div style="height:40px"></div><a href="#" class="hit-band">The end</a></div>
  <textarea aria-label="scroll-textarea-ok" rows="2" style="width:120px;margin:0">A text far longer than the two rows the box shows, so that it scrolls the way a long text does in any field of its kind</textarea>
  <div aria-label="scroll-hit-ok" style="height:60px;width:120px;overflow:auto"><div style="height:40px"></div><a href="#">The end</a></div>
</section>
<div style="position:fixed;left:700px;top:900px;display:flex;width:400px;height:160px">
  <nav data-menu="rail" style="width:48px;padding-top:8px;display:flex;flex-direction:column;align-items:center;gap:4px"><button class="b ok-state" style="width:28px;height:28px">t</button><span aria-hidden="true" style="height:1px;width:24px;background:#999"></span></nav>
  <div aria-label="panel-head-bad" style="flex:1"><div data-slot="panel-header" style="height:48px;box-shadow:inset 0 -1px 0 #999">Head</div><div style="box-shadow:inset 0 1px 0 #999;height:80px">body</div></div>
</div>
<div style="position:fixed;left:700px;top:1100px;display:flex;width:400px;height:160px">
  <nav data-menu="rail" style="width:48px;display:flex;flex-direction:column;align-items:center"><div style="height:48px;width:48px;box-shadow:inset 0 -1px 0 #999;display:grid;place-items:center"><button class="b ok-state" style="width:28px;height:28px">t</button></div></nav>
  <div aria-label="panel-head-ok" style="flex:1"><div data-slot="panel-header" style="height:48px;box-shadow:inset 0 -1px 0 #999">Head</div><div style="height:80px">body</div></div>
</div>
<div style="position:fixed;left:700px;top:1300px;display:flex;width:400px;height:160px">
  <nav data-menu="rail" style="width:48px;padding-top:8px;display:flex;flex-direction:column;align-items:center;gap:4px"><button class="b ok-state" style="width:28px;height:28px">t</button><span aria-hidden="true" style="height:1px;width:24px;background:#999"></span></nav>
  <div aria-label="panel-rail-bad" style="flex:1"><div data-slot="panel-header" style="height:48px;box-shadow:inset 0 -1px 0 #999">Head</div><div style="height:80px">body</div></div>
</div>
<div style="position:fixed;left:700px;top:1500px;display:flex;width:400px;height:160px">
  <div aria-label="panel-scrolled-ok" style="flex:1;display:flex;flex-direction:column"><div data-slot="panel-header" style="height:48px;flex:none;box-shadow:inset 0 -1px 0 #999">Head</div><div style="height:80px;overflow:auto"><div style="border-top:1px solid #999;height:200px">a section scrolled to the top</div></div></div>
</div>
<script>window.__ngfxe = { state: () => ({ phone: { open: true, fit: true } }) };</script>`;

/** The cases under a finger (`target`: a touch's 44 px, its hit band counted): a page of their own, touch emulated. */
const FINGER_PAGE = `<!doctype html><meta charset="utf-8"><title>trial under a finger</title>
<style>
  :root { font: 16px/22px sans-serif; }
  body { margin: 0; padding: 40px; background: #fff; }
  section { margin: 0 0 24px; display: flex; flex-direction: column; align-items: flex-start; gap: 16px; }
  button { border: 0; background: #ddd; }
  button:hover, [cmdk-item]:hover, [role="option"]:hover { background: #ccc; }
  button:active { background: #bbb; }
  input { margin: 0; }
  .hit { position: relative; }
  .hit::after { content: ""; position: absolute; inset: -8px; }
  .row-reach::after { content: ""; position: absolute; inset: 0; }
</style>
<section>
  <button aria-label="target-bad" style="width:28px;height:28px">x</button>
  <button aria-label="target-ok" style="width:44px;height:44px">y</button>
  <button aria-label="target-hit-ok" class="hit" style="width:28px;height:28px">z</button>
  <div style="position:relative;height:44px"><button aria-label="target-row-ok" class="row-reach" style="height:28px">its row</button></div>
  <div cmdk-item="" aria-label="target-cmdk-bad" style="height:32px;width:200px">A command</div>
  <div cmdk-item="" aria-label="target-cmdk-ok" style="height:44px;width:200px">A command</div>
  <div role="option" aria-label="target-option-bad" style="height:32px;width:200px">An option</div>
  <p>Words with <a href="#" aria-label="target-link-bad">a link</a> in them.</p>
  <p>Words with <a href="#" aria-label="target-link-ok" class="hit" style="display:inline-block;padding:3px 0">a link</a> in them.</p>
  <label style="display:flex;align-items:center;gap:8px;min-height:44px;width:300px"><input type="checkbox" aria-label="target-label-ok"> A check's words</label>
</section>`;

/** Each rule's pair: the label of the case that breaks it and of its twin. */
const CASES = [
  ["clip", "clip-bad", "clip-ok"],
  ["truncated", "truncated-bad", "truncated-ok"],
  ["scrollbar", "scrollbar-bad", "scrollbar-ok"],
  ["edge", "edge-bad", "edge-ok"],
  ["ring", "ring-bad", "ring-ok"],
  ["ring", "ring-none-bad", "ring-ok"],
  ["ring", "ring-bad", "ring-inset-ok"],
  ["ring", "ring-scroll-bad", "ring-room-ok"],
  // the tokens' ring (`--focus-width` past `--focus-offset`, 4 px): cut with no room, whole with 4 px; inside by its
  // own token or a rule's (`var(--focus-offset-inset)`), nothing to cut
  ["ring", "ring-token-bad", "ring-token-ok"],
  ["ring", "ring-token-bad", "ring-token-inset-ok"],
  ["ring", "ring-token-bad", "ring-token-bar-ok"],
  // a ring beside a control's own line is two lines; over it, or apart from a fill in its colour, one
  ["double", "double-bad", "double-ok"],
  ["double", "double-bad", "double-fill-ok"],
  ["heights", "heights-bad", "heights-ok"],
  ["icon", "icon-bad", "icon-ok"],
  ["spacing", "spacing-bad", "spacing-ok"],
  ["spacing", "margin-bad", "margin-ok"],
  // a control as tall as a button pulled into a line of text by margins that keep the line's height
  ["spacing", "margin-pulled-bad", "margin-line-ok"],
  ["align", "align-bad", "align-ok"],
  ["align", "edges-bad", "edges-ok"],
  ["inset", "inset-bad", "inset-ok"],
  ["states", "states-bad", "states-ok"],
  ["states", "states-bad", "group-states-ok"],
  ["states", "states-bad", "tw-group-states-ok"],
  ["states", "states-bad", "row-states-ok"],
  ["z", "z-bad", "z-ok"],
  ["surface", "surface-bad", "surface-ok"],
  ["surface", "surface-bad", "wrapped-surface-ok"],
  ["surface", "surface-bad", "covered-surface-ok"],
  // text against its ground: plain, in oklch on a light well, on a translucent fill; large text and a disabled control
  // need less
  ["contrast", "contrast-bad", "contrast-ok"],
  ["contrast", "contrast-well-bad", "contrast-well-ok"],
  ["contrast", "contrast-layer-bad", "contrast-layer-ok"],
  ["contrast", "contrast-bad", "contrast-large-ok"],
  ["contrast", "contrast-bad", "contrast-disabled-ok"],
  ["contrast", "contrast-bad", "contrast-off-label-ok"],
  ["boundary", "boundary-bad", "boundary-ok"],
  ["boundary", "boundary-fill-bad", "boundary-fill-ok"],
  ["boundary", "boundary-bad", "boundary-segment-ok"],
  ["fit", "fit-bad", "fit-ok"],
  ["marks", "marks-restart-bad", "marks-restart-ok"],
  ["marks", "marks-live-bad", "marks-caption-ok"],
  ["marks", "marks-legend-bad", "marks-sentence-ok"],
  ["form-row", "row-columns-bad", "row-columns-ok"],
  ["form-row", "row-stacked-bad", "row-stacked-ok"],
  ["form-row", "row-config-bad", "row-config-ok"],
  ["form-row", "row-check-bad", "row-check-ok"],
  ["form-row", "row-card-bad", "row-card-ok"],
  // words beside a control on the control's line: the line's edge is the control's box, not the words' own line
  ["form-row", "row-line-bad", "row-line-ok"],
  ["scrollbar", "scroll-hit-bad", "scroll-hit-ok"],
  ["scrollbar", "scroll-hit-bad", "scroll-textarea-ok"],
  ["panel-head", "panel-head-bad", "panel-head-ok"],
  ["panel-head", "panel-rail-bad", "panel-head-ok"],
  ["panel-head", "panel-head-bad", "panel-scrolled-ok"],
];

/** The finger page's pairs. */
const FINGER_CASES = [
  ["target", "target-bad", "target-ok"],
  ["target", "target-bad", "target-hit-ok"],
  ["target", "target-bad", "target-row-ok"],
  ["target", "target-cmdk-bad", "target-cmdk-ok"],
  ["target", "target-option-bad", "target-ok"],
  ["target", "target-link-bad", "target-link-ok"],
  ["target", "target-bad", "target-label-ok"],
];

/** Each pair of `cases` held to `found`: the case that breaks its rule found, its twin quiet. The failures' count. */
function judge(found, cases) {
  const names = (rule, label) => found.filter((f) => f.rule === rule && f.el.includes(`"${label}`));
  let failed = 0;
  for (const [rule, bad, ok] of cases) {
    const hit = names(rule, bad).length > 0;
    const quiet = names(rule, ok).length === 0;
    if (!hit || !quiet) failed++;
    console.log(
      `${hit && quiet ? "ok  " : "FAIL"} ${rule}: ${bad} ${hit ? "found" : "NOT found"}, ${ok} ${quiet ? "quiet" : "FOUND"}`,
    );
  }
  const strays = found.filter((f) => !cases.some(([, bad]) => f.el.includes(`"${bad}`)));
  console.log(`${found.length} finding(s), ${strays.length} beyond the cases made to break${strays.length ? ":" : ""}`);
  for (const f of strays) console.log(`  ${f.rule}: ${f.el} — ${f.detail}`);
  return failed;
}

/** The detectors' findings on `html`, in a browser of `args`; `touch`: a finger's touch emulated. */
async function findings(html, args, touch = false) {
  const b = await launch({ args });
  try {
    const p = await openPage(b.cdp, `data:text/html;charset=utf-8,${encodeURIComponent(html)}`);
    if (touch) await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
    await until(() => p.eval("document.readyState === 'complete' || null"), 10000, "the trial's page");
    if (touch && !(await p.eval("matchMedia('(any-pointer: coarse)').matches")))
      throw new Error("the finger page has no coarse pointer");
    return JSON.parse(await p.eval(VISUAL_CHECKS));
  } finally {
    await b.close();
  }
}

// a window tall enough for every case at once (the detectors look at what the window shows)
let failed = judge(await findings(PAGE, ["--window-size=1280,3200", MOUSE]), CASES);
failed += judge(await findings(FINGER_PAGE, ["--window-size=820,1180"], true), FINGER_CASES);
process.exit(failed > 0 ? 1 : 0);
