# Editor

Both apps edit a note's markdown directly; neither converts it to another model. `spec/markdown.md` pins the dialect, titles, editing keys and the reveal rule, with fixtures both parsers pass. This page is how the two editors meet it.

- **Web:** CodeMirror 6 with Lezer's markdown and GFM parsers, plus our own decorations and widgets. CodeMirror because its document is plain text; a tree editor (ProseMirror and the like) would re-serialize the markdown on every round trip.
- **Mac:** TextKit 2, styled from the spans biko-core finds with pulldown-cmark (`biko_core::markdown`).
- **Shared behaviour lives in biko-core:** Enter, Tab and ⌘B (`doc/md.rs`), titles (`doc/title.rs`), the outline (`outline.rs`). Anything both editors need goes there, not into both.
- **Where the caret stops** on a line's markers is the exception: each editor works it out from its own parse, as it does what to hide. On the Mac, Up and Down keep their column themselves, since TextKit loses it.
- **Views:** rendered, raw and split all edit the same text, and switching changes neither the text, the selection nor the undo history. Raw shows every marker in mono with line numbers; with authors on (⇧⌘B), each line has a strip in its last writer's colour.
- **Blank lines** between blocks are half height, so paragraphs sit like typeset text, but the note's last line stays whole: the next text is typed there. A caret on a blank line is as tall as on text; the browser's always is, and the Mac stands its own up.
- **Undo** undoes only this device's own edits, even while someone else types: remote changes never enter the local history.

## Revealing never moves text

When markers appear, the text they belong to stays where it was:

- A heading's `#`s hang in the left gutter, in the heading's face and size, faint and on its baseline, and fade in.
- A quote's `>` hangs left of its text.
- List markers sit in a fixed column. The text starts after it, wrapped lines align with the text, and each level of nesting steps in one column, whatever the source's indentation.
- Inline markers (`**`, backticks, link brackets) are the exception: they push their line's text aside.
