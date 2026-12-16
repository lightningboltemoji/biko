# Markdown (v1)

A note is a string of markdown. Both editors edit that string; neither converts it to anything else. This page pins the dialect, how titles come from it, how both editors behave, and the fixtures they share.

## 1. Dialect

- [CommonMark 0.31](https://spec.commonmark.org/0.31.2/).
- GFM extensions: tables, task list items (`- [ ]`, `- [x]`), strikethrough (`~~`), extended autolinks.
- Nothing else: no subscript, superscript, emoji shortcodes, footnotes, math or wiki links.
- `attachment:<id>` is a URL scheme for links and images, where `<id>` is a 22-character base64url attachment ID: `![Sketch](attachment:01JD8Q3VZ5…)`. An image link to an image attachment shows the image; any other attachment link shows a file card.
- Raw HTML is never rendered. `<b>bold</b>` displays as those eleven characters.
- Only `http:`, `https:`, `mailto:` and `attachment:` links open. Anything else (`javascript:`, `file:`, relative paths) is styled text and does nothing.
- Images from anywhere but `attachment:` are not loaded; they show their alt text. The page's content security policy would block them anyway.

The web editor parses with Lezer (`@lezer/markdown`, CommonMark plus its `GFM` extension set). The Mac editor parses with pulldown-cmark (tables, task lists and strikethrough enabled) through `biko_core::markdown`.

## 2. Titles

- The title is the text of an **ATX level-1 heading on the first non-blank line**: up to three spaces of indent, one `#`, then a space, a tab or the end of the line. An optional closing sequence of `#`s, preceded by a space, is not part of it. Setext headings (`Title` over `===`) don't count.
- Inline markdown in the heading is stripped: emphasis, strong and strikethrough delimiters, code-span backticks, link and image syntax (their text is kept), autolink brackets and backslash escapes. Raw HTML stays as typed.
- Otherwise the node's `name` is the title, and if that's empty too, "Untitled".
- Renaming a note replaces the heading's text when the note has one, escaping characters that would otherwise start inline markup, so the new title reads back exactly as typed. Without a heading it sets `name`.
- When a local edit removes the heading line, its last text becomes the `name`. When it only empties the heading (`# ` is left, as New note makes it), the `name` is cleared, so the title is "Untitled", as the editor shows it.

`biko_core::doc::title` implements this; both editors call it.

## 3. Editing behaviour

`biko_core::doc::md` implements these, and both editors call it, so they behave the same. Positions are UTF-16 code units.

| Input                          | Effect                                                                                                    |
| ------------------------------ | --------------------------------------------------------------------------------------------------------- |
| Enter in a list item           | A new item with the same marker and indent (`1.` → `2.`, a task gets `[ ]`)                               |
| Enter in a quote               | A new line starting with the same `>` markers                                                             |
| Enter on an empty item or quote | Ends it: the marker is removed, leaving a blank line so the next text is a new paragraph (inside a quote, one level out instead) |
| Tab / Shift-Tab on list lines  | Indent / outdent every selected item by the width of the item above's marker (2–4 spaces)                  |
| Click a checkbox               | `[ ]` ↔ `[x]` in the text                                                                                 |
| ⌘B / ⌘I                        | Wrap the selection in `**` / `*`, or unwrap it. A `**` run is never taken for `*`; `***` counts as both.   |
| ⇧⌘K                            | `[selection](url)` with `url` selected; a selected `https://…` becomes `[](https://…)`                     |

## 4. Rendered view

- A construct's **markers** are the characters the rendered view hides: `#`s and the space after them, emphasis delimiters, backticks, `[` and `](url)`, a list marker with its following space, a task's `- [ ] `, a quote's `> `, a code fence line, a rule.
- **Reveal rule:** a construct's markers show (in a faint colour) while the editor has focus and any selection range touches any of them, edges included, and are hidden otherwise, so an unfocused note shows none; a heading's `#`s show while a selection range touches any of the heading. Hidden markers are atomic: the cursor steps over them. Typing `## ` at the start of a line shows a faint `## ` from then on while the cursor stays on that line.
- **The caret on a line's markers** (its indentation, quote marks, list or task marker, or heading `#`s, and the spaces after each; before code in a quote only the first space, as the rest are the code's) stops only at the line's start, at its text, and between two of a marker's characters, as in `12.` or `##`. Up and Down that would land on them land at the text, keeping their column for the lines after. Moving to the start of the line (⌘←, ⌃A, Home) goes to the text first, and from there to the line's start.
- Widgets replace source while untouched: a bullet glyph for `- `, a checkbox for a task's markers, a rule, a file card for an `attachment:` link. An `attachment:` image (or its file card) shows below its line, whether its source shows or not. A table is a grid even while it's edited (below).
- **Links** open on a second click, since opening leaves the app. The first places the caret as in any text, tints the link and shows a bubble under the clicked line with where it goes (an attachment's name; the address without a leading `https://` or `mailto:`). The bubble stays for a second, and for as long as the pointer is on it. A second click on the link or the bubble opens it, and so does a double-click, even one whose first click revealed the link's `[` and moved it.
- Switching views (⌘E) changes neither the text, the selection nor the undo history. From a table's cell, the caret goes on in the cell's markdown.

### Tables

A table shows as a grid and is edited as one. `biko_core::doc::table` reads it (each cell's markdown, and the runs it shows) and makes every change to it with as few characters changed as it can, so what others type into its other cells still merges.

- **Cells.** A click edits the cell under it in place, showing its markdown, with the caret where the click landed. What's typed goes into the note as it's typed. The row grows to fit, but the columns keep their widths until the cell is left. A cell is one line: a newline in it is a space, and its `|`s are written `\|`. It keeps its padding where its text leaves room, so a table whose pipes line up stays lined up while it can.
- **Handles.** A handle beside the row and one above the column pointed at (or being edited) open a menu to insert, align or delete, and drag the row or column. A row dragged to the top is the header; deleting the header makes the first row it. The corner's handle drags the table to between two top-level blocks, with a blank line either side, and its menu has Edit as markdown and Delete table. Bars below and to the right add a row or a column.
- **Source** shows, in mono, for a selection that ends inside the table (as find or undo can leave one), and after Edit as markdown, until the selection leaves it.
- **The note's caret** never rests on a grid's source. On the grid's first or last character, it goes to the line beside it; where the note starts or ends with the grid, what's typed there gets a paragraph of its own.

| Key in a cell     | Effect                                                                                                  |
| ----------------- | ------------------------------------------------------------------------------------------------------- |
| Tab / ⇧Tab        | The next / previous cell, its text selected; Tab in the last cell adds a row                            |
| Return / ⇧Return  | The cell below / above; out of the table from the last row (starting a paragraph if the note ends there) or the header |
| ↑ / ↓             | On the cell's first / last line: the cell above / below, or out of the table                            |
| ← / →             | At the cell's start / end: the previous / next cell, or out of the table                                |
| Esc               | Out of the table, the caret after it                                                                    |
| ⌘Z, ⇧⌘Z, ⌘B, ⌘I   | As in the note                                                                                          |

From the note, keys that would step into a table's source go into its cells: ↓ from the line above (the header, in the column under the caret), ↑ from the line below (the last row), → from the end of the line before, ← from the start of the line after, and Backspace or Delete that would join a line to the table.

## 5. Shared fixtures

[`fixtures/markdown.json`](fixtures/markdown.json) lists inputs and the constructs each editor's parser must find in them. Each span is:

```
{ kind, from, to, marks: [[from, to], …], level?, url?, checked?, lang? }
```

Offsets are UTF-16 code units into `text`. Spans are compared as a set, sorted by `(from, kind)`. The kinds and their extents:

| Kind            | `from`–`to`                                         | `marks`                                   | Extra      |
| --------------- | --------------------------------------------------- | ----------------------------------------- | ---------- |
| `heading`       | The heading line, without its newline              | Leading `#`s plus spaces; a closing run with the spaces before it | `level`    |
| `emphasis`, `strong`, `strikethrough` | The whole construct          | The two delimiter runs                     |            |
| `code`          | The code span with its backticks                   | The two backtick runs                      |            |
| `link`, `image` | The whole construct                                | `[` (or `![`) and `](…)`                   | `url`      |
| `autolink`      | `<…>`                                              | `<` and `>`                                | `url`      |
| `url`           | A bare URL or email address (GFM's extended autolinks, as Lezer's GFM extension finds them) | none | `url`: `https://` added before `www.`, `mailto:` before an email address |
| `bullet`, `ordered`, `task` | The item's first line                  | The marker and the space after it (for a task, through `] `) | `level` (1 in a top-level list, 2 in a list inside it…), `checked` |
| `quote`         | The blockquote                                     | Each line's `>` and the space after it     |            |
| `codeblock`     | Opening fence to closing fence; for indented code, its text, from past the first line's indent | The two fence lines, past any quote's marks; none for indented code | `lang`, if fenced |
| `rule`          | The rule line                                      | The same range                             |            |
| `table`         | The table                                          | none                                       |            |

An empty bullet nested under an item's text (`- a\n  - `, as Return then Tab leaves it) is an item one level in, as Lezer has it, though CommonMark won't let an empty item interrupt a paragraph; biko-core adds it to what pulldown-cmark finds.

The web suite (`web/tests/markdown.test.ts`) checks Lezer's tree against these. biko-core's (`markdown::tests`) checks pulldown-cmark's events, which drive the Mac editor. A case both parsers can't agree on doesn't belong in the fixtures; it belongs in this page as a known difference.
