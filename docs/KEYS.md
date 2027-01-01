# Keyboard editing

Press F1 for the keyboard guide and Ctrl+Shift+P for commands. Command replaces Ctrl for standard application bindings on macOS. Alt-click adds cursors, Alt-drag selects a rectangle, Ctrl+D adds the next match and Ctrl+U undoes a selection change. Switch between Standard, Vim and Select via the status bar.

Choose **Edit → Insert snippet** or search for it in Commands. Try `emit(${1:name}, ${2:value}, $1)$0`. Typing changes both occurrences of the first field. Tab and Shift+Tab move between numbered fields. Tab from the last field jumps to `$0` and ends the session. Esc leaves field navigation. The same controls work after accepting a server completion. Undo or a selection outside the current field stops navigation. Use flat defaults, numeric placeholders and backslash escapes. Nested expressions, choices, variables and transforms are unsupported.

In dev.6, press Alt+B in Open path, Open folder or Save as to browse. Type to filter, use the arrow keys and Enter to explore a folder and Alt+Up for the parent. Choose Ctrl+Enter to use the current directory in Open folder or Save as. Escape returns to path entry. Dotfiles are hidden until you check Dotfiles or start your filter with a dot. Scans stop at 4,096 entries and omit linked and special files.

In dev.6, enable an installed selection transform and look for `Extension / Name` in the palette or shortcut editor. `Run profile script` reads transform.lua again for each explicit invocation in a trusted workspace. See the [example bindings](EXTENSIONS.md).

The following modal commands are a subset. The key interpreter is in crates/app/src/keys.rs. Use `cargo test -p sigil-editor keys::tests` to run its compatibility fixtures.

Mode | Examples
---|---
Vim | h j k l, w b e, 0 and $, gg and G, counts, i a I A, o O, v V, R, d c y p, u U, m and apostrophe for marks, q and @ for macros, slash search, colon commands, dot repeat
Select | x extends to a line, s selects by regex, K filters selections, % selects all, comma keeps the primary, ) rotates, d deletes, c changes and y copies
Shared commands | Use the palette for number selections, upper and lower case and Pipe. Review command execution and trust first

### dev.8 branch commands

- In Vim, use `2d3w` to delete six words. Use `diw`, `daW`, `ci(`, `yi[`, `vi{` or `di"` for words, whitespace-delimited words, paired delimiters and escaped quotes. A count selects enclosing pairs. Delimiter search is lexical, limited to 65,536 characters on each side. Quote objects stay on one line. A missing target at any cursor cancels the operator.
- Use `f`, `F`, `t`, `T` followed by a character. Semicolon repeats and comma reverses. `gg`, `G` and numbered jumps feed Back and Forward. In Normal mode Ctrl+O returns and Ctrl+I goes forward. An explicit Open path binding wins. Use `n` and `N` after a literal search.
- **Ctrl+Q** enters rectangular selection from Vim Normal, including with an empty clipboard. Ctrl+V also works when the backend delivers clipboard text. Use `hjkl` and then `d`, `y` or `c`. Visual line and character selections retain the original corner when reversing direction.
- Prefix operations with `"a` for a named register, `"A` to append or `"_` to discard. Use `"0p` for the last yank and `"1p` through `"9p` for recent deletions. Record with `qa`, stop with `q`, then use `2@a` or `@@` to replay. Macro recording is limited to text and Escape events.
- In Select mode, `S` splits on a regex and drops empty fields, `s` selects matches, `K` keeps matching selections and `J` excludes them. Use parentheses to rotate the primary selection, `v` to reverse direction and `"#p` to replace selections with their one-based index.
- **Ctrl+Shift+E** expands every selection to its enclosing named syntax node in the current parse tree. In Select mode `E` does the same. Ctrl+U restores the previous selections.
- In Vim or Select, type `:s/old/new/` for the current line or `:%s/old/new/gi` for the whole buffer. Use Rust regex syntax and `$1` for a capture. Escape a slash with `\/`. The closing slash is required. The g flag replaces every match on each line and i ignores case. One undo reverses the transaction. The 10,000-match and 8 MiB output limits reject the entire edit on overflow.

Full Vim and Helix parity, recursive mappings, language-aware text objects, unrestricted macros and the rest of Ex remain open. Trust external shell commands before piping private text into them.

## Panes in dev.4

Use **View → Split right** or **Split down** to split the active pane. Each split shows the next tab outside the current layout or creates an untitled buffer. The shared tab strip can put another document into the active pane. Choosing a visible document focuses it in place. Drag a divider to resize or double-click it to balance the two sides.

Keys | Action
---|---
Ctrl+Backslash | Toggle between one pane and a side-by-side split
Ctrl+Alt+Backslash | Split right, including inside an existing split
Ctrl+Shift+Backslash | Split below
F6 and Shift+F6 | Next and previous pane
Ctrl+Alt+W | Close the pane while keeping its tab
Ctrl+W | Close the document with an unsaved-change check
Ctrl+Alt+F | Toggle focus mode with tabs and status visible
Ctrl+Alt+Z | Toggle Zen mode
F11 | Toggle fullscreen

The view temporarily falls back to the active pane when the window is too small. Up to 16 file-backed tabs reopen at startup. The active file, visible panes and pins have priority. Unsaved content stays in the separate recovery workflow. An explicit startup file or `--new-window` skips session restoration. A document can appear in only one pane at a time.

### Terminal focus in dev.8

While the terminal grid has focus, Ctrl+W, Ctrl+D, Ctrl+P, function keys and modified arrows are delivered to its foreground program. Ctrl+Shift+P and the terminal toggle still reach SIGIL. Shift-drag selects text instead of sending a mouse report. Multiline paste continues to require confirmation. Click the document to restore the editor shortcuts.
