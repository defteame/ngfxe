// SPDX-License-Identifier: MPL-2.0
// The tools' machines the canvas runs (`model/skin-edit/tools/`), each tool's by its id, as the editing model gives
// them. A tool with none here is the canvas's own: a click selects the shape under it.

import { ellipseTool, frameTool, rectTool, roundedTool, screenTool } from "../../model/skin-edit/tools/draw";
import { handTool } from "../../model/skin-edit/tools/hand";
import { penTool } from "../../model/skin-edit/tools/pen";
import { pointsTool } from "../../model/skin-edit/tools/points";
import { reshapeTool } from "../../model/skin-edit/tools/reshape";
import { scaleTool } from "../../model/skin-edit/tools/scale";
import { selectTool } from "../../model/skin-edit/tools/select";
import type { Tool, ToolId } from "../../model/skin-edit/tools/tool";

/** Each tool's machine, where the editing model has one. */
export const MACHINES: Partial<Record<ToolId, Tool<unknown>>> = {
  select: selectTool,
  points: pointsTool,
  pen: penTool,
  reshape: reshapeTool,
  rect: rectTool,
  rounded: roundedTool,
  ellipse: ellipseTool,
  screen: screenTool,
  frame: frameTool,
  scale: scaleTool,
  hand: handTool,
};
