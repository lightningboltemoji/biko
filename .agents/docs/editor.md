# Editor

Both apps edit a note's markdown directly; neither converts it to another model. `spec/markdown.md` pins the dialect, titles, editing keys and the reveal rule, with fixtures both parsers pass. This page is how the two editors meet it.

- **Web:** CodeMirror 6 with Lezer's markdown and GFM parsers, plus our own decorations and widgets. CodeMirror because its document is plain text; a tree editor (ProseMirror and the like) would re-serialize the markdown on every round trip.
- **Mac:** TextKit 2, styled from the spans biko-core finds with pulldown-cmark (`biko_core::markdown`).
- **Shared behaviour lives in biko-core:** Enter, Tab and ⌘B (`doc/md.rs`), titles (`doc/title.rs`), the outline (`outline.rs`). Anything both editors need goes there, not into both.
- **Where the caret stops** on a line's markers is the exception: each editor works it out from its own parse, as it does what to hide. On the Mac, Up and Down keep their column themselves, since TextKit loses it.
- **Views:** rendered, raw and split all edit the same text, and switching changes neither the text, the selection nor the undo history. Raw shows every marker in mono with line numbers; with authors on (⇧⌘B), each line has a strip in its last writer's colour.
- **Blank lines** are as tall as a line of text, on both. The caret stands on them, and a caret is as tall as its line: spacing shorter than a line belongs only where the caret can't go.
- **Code**, inline and in blocks, sits on one background. Inline, it's padded either side; revealed backticks take the padding's place, and code that wraps is cut square where the line breaks. A block is its lines and a code line's padding above and below, fenced or indented; a fence is that padding, shown or folded. The language sits at the end of the first line of code, which wraps short of it.
- **The selection** is one column behind the text on both, edge to edge through blank lines, code and tables. Only shown markers that hang left of the column are highlighted outside it. A fill behind text (code's) has to be translucent, or it hides it. The web draws its own (`selection.ts`), except on iOS, where the browser's comes with its handles; the Mac narrows TextKit's (`ColumnLayoutManager`).
- **Undo** undoes only this device's own edits, even while someone else types: remote changes never enter the local history.

## Revealing never moves text

When markers appear, the text they belong to stays where it was, and so does everything after it:

- A heading's `#`s hang in the left gutter, in the heading's face and size, faint and on its baseline, and fade in.
- A quote's `>` hangs left of its text.
- List markers sit in a fixed column. The text starts after it, wrapped lines align with the text, and each level of nesting steps in one column, whatever the source's indentation.
- A code block's fences show together, each in the padding it is while folded.
- A rule shows its `---` on the line it's drawn on.
- An attachment's image or file card sits below its line, which its source shows on; an image that isn't loaded is a box that fits its line.
- A line of nothing but markers (an empty item, quote line or heading) is as tall as one with text, its markers shown or hidden.
- Inline markers (`**`, backticks, link brackets) are the exception: they push their line's text aside.

## Tables

Each editor draws its own grid; `biko_core::doc::table` reads the table and makes every change to it, so the two agree on what a cell holds and how a change lands.

- **Web:** a block widget (`table.ts`) holds an HTML table. The cell being edited is a `<textarea>` in place of its runs, and a `<colgroup>` of the columns' measured widths holds them still. CodeMirror ignores events and DOM changes inside a widget, so the textarea keeps the keyboard; what's typed goes in as `input.type` transactions, which the history groups. The widget is `eq` only for the same source in the same place, so a table that moved hears where it is through `updateDOM`. The row being edited is its line's start, mapped through every change, so others' rows added above don't move the edit.
- **Mac:** the table's first line's `BlockFragment` draws `TableGrid`. `TableEditor` lays a `CellField` (an NSTextView) over the cell being edited, and `TableChrome`, a view over the text view that takes clicks only on the handles, draws them. While a cell is edited the Styler keeps its columns' widths and measures its row by its markdown, so the row grows as on the web.
- **The handles** show while the pointer is on the grid or within reach of it, where they sit, and go with a row, column or table that's dropped.
- **The note's caret** waits on the line after the table while a cell is edited: where undo puts it back, instead of inside the source, where it would show the source.

