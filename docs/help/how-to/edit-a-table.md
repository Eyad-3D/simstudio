# Edit a table or a map

Some parameters are tables: a value against one input, such as a motor's
drag torque against its speed, or against several inputs, such as a
motor's power loss against its speed and torque (a map). Drive profiles
are tables too, and so are a Map block's outputs
([Use a Map block](use-a-map-block.md)). Each input is an *axis*, and the
numbers along it, where the table has a value, are its *breakpoints*. A
table can have any number of axes. Double-click a part to open
its parameters in a window of their own: every table there is a grid,
with a toolbar above it and a plot under it.

## Change cells

1. Click a cell and type a number. **Enter** keeps it and moves down,
   **Tab** moves right, **Esc** cancels the edit.
2. To change a number without typing it again, double-click the cell (or
   press F2) and edit the text in it.

The cell you are typing in is drawn raised, with a blue edge. Text that
is not a number turns the cell red and the line under the grid says why:
nothing is kept until it is a number. A breakpoint must be new on its
axis; one typed out of order moves its row or column so that the axis
keeps increasing.

**Delete** clears the selected cells: in a one-axis table a value becomes
0, in a map the cell is left empty (no value at that point; **Data
Checks** names the empty cells, since each column is then read only
across the values it has). **Add row**
and **Delete row(s)** in the toolbar add a row at the end or delete the
selected rows; a map has a button for each of its axes. Every change is
in the project at once and is one step for **Undo** (Ctrl+Z).

## Change many cells at once

Select cells and right-click them (or press Shift+F10) for:

- **Set to…**: every selected cell gets the value you type. You can also
  type a value and press **Ctrl+Enter**, as in Excel.
- **Multiply by…** and **Add…**: scale the selected cells by a factor, or
  add a value to them (a negative one subtracts).
- **Interpolate between the edges**: the cells inside the selection are
  filled in a straight line between its first and last cells. In a block
  of three or more rows and columns, they are filled from all four edges.
  The steps follow the breakpoints' values, as the simulation reads the
  table. The edge cells are not changed.

Right-click a row or column header to insert a row or column before or
after it, or to delete it (or all the selected ones). A new breakpoint
sits midway between its neighbours, and its values are interpolated from
theirs, so the table means the same until you change it. At an end, it
continues the last step and copies the edge values. In a table of three
or more axes, the new breakpoint is added to every slice. Every axis
keeps at least one breakpoint.

Values are typed in the units the table shows. Each of these actions is
one step for **Undo**.

**Shade** in the toolbar colours the cells from purple for the lowest
values to yellow for the highest, so a value out of line stands out. The
colours run evenly, and people with the common kinds of colour blindness
can read them. It is on at first for maps and off for single curves (the
plot shows those). LightSim remembers your choice.

## Copy and paste

The toolbar's **Copy** and **Paste** buttons do what Ctrl+C and Ctrl+V do
in the grid, in the same text that Excel and other spreadsheets copy and
paste.

- **Copy** copies the selected cells. With one cell selected, or none,
  it copies the whole table with its headers.
- **Paste** pastes from the selected cell on, to the right and down. A
  block larger than the table adds rows (and, in a map, columns). The
  line under the grid says how many were added, and a breakpoint the
  paste did not give continues the last step. In a map of two axes, a
  new cell the paste did not reach is left empty, and the line says how
  many. In a curve, a new row whose value the paste did not give holds
  the value above it, and the line says at which breakpoints. A paste is
  one step for
  **Undo**. A whole
  table copied from LightSim goes back where it came from, wherever the
  selection is: copy a table, change it in Excel, copy it there and click
  **Paste**.

Cells with titles or units, numbers written with a decimal comma, a table
with its own axes, or a block that does not fit the table shown are not
pasted into the cells: the import's preview opens instead, says why, and
shows how LightSim reads them, in any layout
([Import a table from a file](import-a-table-from-a-file.md#by-pasting)).
A plain block with a breakpoint twice changes nothing, and the line under
the grid says which cell is wrong. If LightSim is not allowed to read the
clipboard, **Paste** says so under the grid: click a cell and press
Ctrl+V instead.

## Read the plot

The plot under the grid draws the table as it is now: it follows each
edit, paste and undo, in the units the table shows. The axis titles name
each axis and its unit.

- A one-axis table is one curve, with a point at each breakpoint.
- A map is a curve per breakpoint of one axis. **Along x** chooses the
  axis that runs along the plot's x axis; the curves are the breakpoints
  of another axis, each named in the legend under the plot by its value
  and unit (*Speed 3000 1/min*).
- The point of the selected cell has a ring around it, and the line under
  the plot names it with its value. Click a point on the plot to select
  its cell. In a table of three or more axes, the grid moves to that
  point's slice.
- Point at a curve: the other curves fade, and a line under the plot
  gives its value at that place along x. Drag a box to zoom into it, or turn the mouse wheel; a double-click shows the whole table again, and with
  the plot selected the + and − keys zoom and the arrow keys move along x.

**Hide plot** folds the plot away, for more room; **Show plot** brings it
back.

## Tables of three or more axes

The grid shows two axes at a time, and every other axis is held at one of
its breakpoints, so the grid is one *slice* of the table:

1. Pick the axes in **Rows** and **Columns** above the grid.
2. Each other axis has a list above the grid, named with its unit: pick
   the breakpoint to hold it at. The grid, the plot and **Copy** and
   **Paste** all work on that slice.
3. To add a breakpoint on a held axis, click **Add** beside its list, type
   the value in the unit shown and press **Enter**. Its slice starts
   interpolated between its neighbours, so the table does not change
   (past an end, a copy of the edge), and the line under the lists says
   which. **Remove** removes the breakpoint shown and its slice.

**Add** *axis* and **Row(s)**, **Col(s)** in the toolbar add and delete
breakpoints of the axes shown, in every slice: a new one copies the last.
Every cell of such a table has a value: **Delete** sets the cells to 0.

## Units

The line joined to the top of the grid gives the unit of each axis and of
the values. Click a unit for its chooser. In a one-axis table you can
also double-click a column's header (or select it and press Enter); in a
map, the top-left cell names the values and their unit, and opens their
chooser the same way. A held axis has its unit in the units line too. See [Work in other units](work-in-other-units.md).

To read a whole table from an Excel, CSV or text file, click **Import…**
in the toolbar: see [Import a table from a file](import-a-table-from-a-file.md).
