# Build the diagram

The diagram, in the *Topology* panel, is your vehicle. Each box is a part,
and each line is a wire that carries electric power or a turning shaft.

## Add a part

- From the *Components* panel: type its name in **Search components…**,
  then drag it onto the diagram, or double-click it to add it in the middle.
  Without a search, the parts sit in five groups (*Vehicle & road*,
  *Electric*, *Engine & fuel cell*, *Driveline & wheels*, *Control &
  signals*): click a group's name to open it, or the button beside the
  search box to open them all, and they stay as you left them.
- On the diagram: double-click an empty spot (or press Shift+A with the
  pointer over it), type part of its name and press Enter.

## Wire parts together

Each part has ports, the small dots on its edges; rest the pointer on one
to read its name. Drag from one port to another. A wire joins two ports of
the same kind: electrical to electrical, mechanical to mechanical.

- Drag from a port to an empty spot to add a new part already wired: the
  box lists only the parts that fit.
- To join three or more parts at one point, add an **Electric Node** or a
  **Mechanical Node**. Right-click it and choose **Add a port** when it
  needs another.
- The Vehicle needs no wire: the wheels push it along.

Commands and readings, such as the target speed or the battery's charge,
are not drawn on the diagram. Link them in *Data Bus Connections*
([Wire control signals](wire-control-signals.md)).

## Change the diagram

- Drag a part to move it; its wires find their own way.
- Double-click a part to set its values. Right-click it to rename, copy or
  delete it.
- Select parts or wires and press Delete. Ctrl+Z brings them back.
- Hold Shift and drag a port to move it round its part. Right-click a port
  with no wire or signal link and choose **Hide port**; right-click the
  part and choose **Show hidden ports** to bring it back.

More keys: [Keyboard shortcuts](../reference/keyboard-shortcuts.md#on-the-diagram).

## See what is missing

*Problems*, a tab in the panel under the diagram, lists what the model
still needs ([Fix problems](fix-problems.md)). What each part does is in
[Components](../reference/components/index.md), and
[Your first electric car](../tutorials/first-electric-car.md) builds one
step by step.
