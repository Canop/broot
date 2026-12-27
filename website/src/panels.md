Broot can display two panels. Most frequent uses are:

* previewing files
* copying or moving files between two locations

# Keyboard shortcuts

The <kbd>ctrl</kbd><kbd>←</kbd> and <kbd>ctrl</kbd><kbd>→</kbd> shortcuts (<kbd>alt</kbd><kbd>←</kbd> and <kbd>alt</kbd><kbd>→</kbd> [on macOS](../common-problems/#ctrl-arrows-or-alt-arrows)) should be enough to support all common panel related operation:

* When there's only one panel, use <kbd>ctrl</kbd><kbd>←</kbd> to open a panel to the left, and <kbd>ctrl</kbd><kbd>→</kbd> to open one to the right
* When two panels are open, you may go to the panel left of the current one with <kbd>ctrl</kbd><kbd>←</kbd> and to the panel to the right with <kbd>ctrl</kbd><kbd>→</kbd>
* When two panels are open, you may close the non selected one by going the opposite direction (i.e. if you're in the left panel, you may close the right one with <kbd>ctrl</kbd><kbd>←</kbd>)

The type of open panel depends on the selection:

* If the current selection is a directory, the new panel will be a file tree
* If the current selection is a regular file, the new panel will be a preview

You may also close the current panel with <kbd>ctrl</kbd><kbd>W</kbd>, which is a shortcut for `:close_panel` (you can [change all bindings](../conf_verbs/#keyboard-key)).

**Note:**
<kbd>alt</kbd><kbd>←</kbd> and <kbd>alt</kbd><kbd>→</kbd> are bound too, because macOS captures the ctrl-arrows combinations by default, see [Ctrl-arrows or alt-arrows](../common-problems/#ctrl-arrows-or-alt-arrows). If your terminal doesn't let any of those key bindings reach broot, you should [rebind](../conf_verbs/#keyboard-key) the `:panel_left_no_open` and `:panel_right` internals.

# Use a verb to open a panel

Another way to open a panel is to add a bang (`!`) to a verb. It tells broot to show the result in a new panel.

For example, while `:focus ~` navigates to your home directory in the current panel, you can use `:!focus ~` or `:focus! ~` to open a new panel on your home.

# The preview panel

![preview](img/20200716-preview.png)

It's not immediately focused on creation, because most often you'll want to preview a few files and it's convenient to stay in the tree to navigate.

To focus it, for example to scroll it or to do a search, do <kbd>ctrl</kbd><kbd>→</kbd> again.

Long lines are wrapped to the panel's width. If you prefer them truncated, use the `:toggle_preview_wrap` verb (shortcut `:wrap`) or set `wrap_previews: false` in [the conf](../conf_file/#wrap).

Files that can't be interpreted as text or image are shown as binary:

![binary](img/2020081609-preview-binary.png)

You can search with fuzzy patterns or regular expressions inside a text preview panel:

![search-preview](img/20200727-search-preview.png)

You can go from the selected matched line to the unfiltered text, at the right place, with <kbd>ctrl</kbd><kbd>→</kbd> (and then back to the list of matching lines with <kbd>ctrl</kbd><kbd>←</kbd>).

When the tree is filtered by a content search, for example `c/test`, a text preview shows the matching lines, and follows the search when it changes.

Hopefully [this blog post](https://dystroy.org/blog/broot-c-search/) should make the complete search workflow look natural.

## Diff preview

When [git statuses](../tree_view/#git-information) are displayed, a file with a git change (modified, staged, added, renamed, or in conflict) is previewed as a unified diff between the working tree and the last commit (or the [`--git-base`](../tree_view/#review-a-branch)):

* <kbd>tab</kbd> and <kbd>shift</kbd><kbd>tab</kbd> jump from change to change
* typing a pattern filters the diff, and <kbd>tab</kbd> then jumps from match to match
* <kbd>ctrl</kbd><kbd>→</kbd> opens the file at the selected change, and <kbd>ctrl</kbd><kbd>←</kbd> brings you back to the diff

A renamed file is compared to the original one, whose path is displayed on the title line.

When there's no changed line to show (file only renamed, mode change, binary file), the content of the file is displayed instead of the diff.

The `:preview_diff` verb shows this diff for any file, and `:preview_text` shows the plain content instead.

The text preview of such a file marks the changes in its gutter: `+` for an added line, `~` for a modified one, `_` when lines were removed after this one, and `‾` when lines were removed at the start of the file. <kbd>tab</kbd> and <kbd>shift</kbd><kbd>tab</kbd> jump from change to change.

When the preview is opened with a content search (for example `c/test` in the tree, then <kbd>alt</kbd><kbd>→</kbd>), the matching lines are shown instead of the diff.

# Copy & move between panels

When exactly two panels are displayed, `{other-panel-file}` `{other-panel-directory}`, and `{other-panel-parent}` are available for verbs.

Two built-in verbs use those arguments: `:copy_to_panel` (alias `:cpp`) and `:move_to_panel` (alias `:mvp`). By having two panels displayed you can thus copy (or move) the current panel's selection to the other one:

![cpp](img/20200525-cpp.png)

The default configuration file contains this that you may uncomment to add <kbd>F5</kbd> and <kbd>F6</kbd> shortcuts:


```Hjson
# {
#     key: F5
#     internal: "copy_to_panel"
# }
# {
#     key: F6
#     internal: "move_to_panel"
# }
```
```TOML
# [[verbs]]
# key = "F5"
# internal = "copy_to_panel"
#
# [[verbs]]
# key = "F6"
# internal = "move_to_panel"
```

You may define other shortcuts, or your own bi-panels verbs.

# Edit a verb argument

Assuming you started from just one panel and wanted to execute a command taking a path as argument. You may use tab-completion to type it faster but you may also hit <kbd>ctrl</kbd><kbd>P</kbd> to create a panel and select it. Here's the complete workflow.

* Start with selecting a file and typing the verb of your choice:
![image](img/20200520-ctrlp-1.png)

* hit ctrl-p. This opens a new panel which becomes the focused panel:
![image](img/20200520-ctrlp-2.png)

* navigate to the desired destination using standard broot features:
![image](img/20200520-ctrlp-3.png)

* hit ctrl-p again, which closes the panel and updates the input in the first panel:
![image](img/20200520-ctrlp-4.png)

You may now hit enter to execute the command, maybe after having completed the path.

This workflow is based on the `:start_end_panel` verb which can be bound to another key if desired.

# More panels

The default configuration limits the number of panels to two, because most people never needs more and it makes it easier to alternate between one or two panels.

But if you want more panels, for a specific configuration of for your main one, you may change the value of `max_panels_count` in the configuration file.

If your terminal is wide enough, you may then open more panels:

![image](img/20200526-3-panels.png)

# Resize panels

3 verbs are at your disposal if you ever need to change the width of panels:

* `move_panel_divider`: eg `move_panel_divider 0 -4` moves the first divider 4 cells to the left, making the second panel wider
* `set_panel_width`: eg `set_panel_width 1 50` sets to 50 cells the width of the second panel
* `default_layout` removes the previous resizing instructions

You may bind keyboard shortcuts, eg (in the `verbs` array of verbs.hjson)

```hjson
{
    invocation: move_divider_left
    key: alt-<
    internal: "move_panel_divider 0 -1"
}
{
    invocation: move_divider_right
    key: alt->
    internal: "move_panel_divider 0 1"
}
```
```toml
[[verbs]]
invocation = "move_divider_left"
key = "alt-<"
internal = "move_panel_divider 0 -1"

[[verbs]]
invocation = "move_divider_right"
key = "alt->"
internal = "move_panel_divider 0 1"
```

Resizing instructions can also be provided in a configuration file, eg

```hjson
layout_instructions: [
    { panel: 1, width: 80 }
]
```
```toml
layout_instructions = [
    { panel = 1, width = 80 },
]
```

or

```hjson
layout_instructions: [
    { divider: 0, dx: 5 }
]
```
```toml
layout_instructions = [
    { divider = 0, dx = 5 },
]
```
