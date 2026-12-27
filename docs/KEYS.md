# Keyboard editing

Press F1 for the keyboard guide and Ctrl+Shift+P for commands. Command replaces Ctrl for standard application bindings on macOS. Alt-click adds cursors, Alt-drag selects a rectangle, Ctrl+D adds the next match and Ctrl+U undoes a selection change. Switch between Standard, Vim and Select via the status bar.

The following modal commands are a subset. The key interpreter is in crates/app/src/keys.rs. Use `cargo test -p sigil-editor keys::tests` to run its compatibility fixtures.

Mode | Examples
---|---
Vim | h j k l, w b e, 0 and $, gg and G, counts, i a I A, o O, v V, R, d c y p, u U, m and apostrophe for marks, q and @ for macros, slash search, colon commands, dot repeat
Select | x extends to a line, s selects by regex, K filters selections, % selects all, comma keeps the primary, ) rotates, d deletes, c changes and y copies
Shared commands | Use the palette for number selections, upper and lower case and Pipe. Review command execution and trust first

Mappings, leader substitution and operators have limited combinations. Complete visual block behavior, text objects, jump lists, register semantics, recursive mappings, Ex commands and Helix/Kakoune parity remain open. Shell output is external data. Review the result and undo before saving if necessary.
