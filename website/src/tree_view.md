
# Introduction

The tree view gives you an overview of the current directory, fitting into your screen even when there are millions of files.

It does so with a parallel trimming of child directories to give you a balanced view:

![tree view basic](img/tree_view-basic.png)

This basic representation will probably be the one you'll most frequently use but you'll also want at times

- to show hidden files, or ignored ones
- to show the many properties of the files and directories
- to sort files
- to disable trimming
- to show git work information
- to show the device's occupation
- to trim or not

# hidden & ignored files

With default configuration, hidden files (the ones whose name starts with a dot), ignored files (due to a `.ignore` or `.gitignore` file) are initially hidden.

If you don't want to hide those files, you may either

1. launch broot with flags: `br -hi` would show both categories, try `br --help` to see the description of those flags
2. set the flags directly in your config file: see [default flags](../conf_file/#default-flags)
3. toggle hiding when in the application

The toggle commands are `:toggle_hidden` (shortcut: `:h`)  and `:toggle_ignore` (shortcut: `:gi`).

If you use those toggles frequently enough, you'll remember the <kbd>alt</kbd><kbd>h</kbd> <kbd>alt</kbd><kbd>i</kbd> key combinations.

And if you forget the combinations, have a look at [the help](../help/#verbs).

**Details:**

The files applicable to a directory are:

- the global `.gitignore` file (if any)
- all the `.ignore` files found in the current directory and in parents
- the `.git/info/exclude` file of the current git repository
- all the `.gitignore` files found in the current directory and in parents but not outside  the current git repository (i.e. not in git repositories containing the current git repository)

Deeper files have a bigger priority.

`.ignore` files have a bigger priority than `.gitignore` files.

Later rules override previous rules.

# File Properties

File properties are shown with "toggle" commands, which have shortcuts and which can be [bound](../conf_verbs/#keyboard-key) to key combinations if you want.

## Owner and Permissions

Use `:toggle_perm` (shortcut: `:perm`) to show unix permissions (depending on your system):

![perm](img/tree-perm.png)

(you could have them from the start by launching broot with `br -p`)

## Sizes

Use `:toggle_sizes` (shortcut: `:size`) to show the size of files and directories.

The size of directories is computed in background: if you have a great number of files in some directories, their size may not be displayed immediately but you can go on using broot while the computation is done (results are cached so you may move around and come back to find the sizes already here).

![size](img/tree-sizes.png)

To the right of the name of the root directory, you'll notice some disk information: type, total size, occupation. This is the disk holding the root directory (and most usually also its children).

**Note:**
The displayed size on Unix is the space the file takes on disk, that is the number of blocks multiplied by the size of a block. If a file is sparse, a little 's' is displayed next to the size.

## Last Modification Dates

The last modification date is computed in a very similar way: it's the max modification date of a directory's content.

You display it with `:toggle_dates` (shortcut: `:dates`).

![date](img/tree-dates.png)

## Counts

Similar again is the number of files in directories (or `1` for files).

Here it is, combined with the sizes:

![size](img/tree-sizes-and-counts.png)

# Sort

By default, files are sorted with a rough alpha order.

To see the available sorts, type `:sort`: broot proposes you the possible completions (you may rotate between them with the <kbd>tab</kbd> key):

![sorts](img/sorts.png)

There are 4 kinds of sort:

* sort by date
* sort by count
* sort by size
* sort by type, with directories either first or last

The 3 first kinds involve that only one level of files is displayed, there's no visible file hierarchy.

Here's for example all files of my home directory sorted by date (this is a cool way to find out on Monday morning what you were doing before the week-end):

![sort_by_date](img/sort_by_date.png)

## Whale Mode

Sorting by size is the basis of the "whale mode" (dedicated to finding the big fat files).
This mode involves also showing all files.

You start it with `br -w` and it sports bars to make relavive sizes more obvious:

![br -w](img/br-w.png)


# Git information

With `:toggle_git_file_info` (shortcut: `:gf`) you can see the git state of files: `N` untracked, `A` staged addition, `S` staged modification, `M` modified in the working tree, `R` staged rename, `C` conflict, `I` ignored, `?` other change.

The top line tells you on what branch you are, how many commits it is ahead (`↑`) or behind (`↓`) its upstream branch, and how many lines were added and removed in tracked files since the last commit:

![gf](img/gf.png)

<kbd>tab</kbd> and <kbd>shift</kbd><kbd>tab</kbd> jump from file with a git status to file with a git status, and the [preview panel](../panels/#diff-preview) shows the changes of the selected file.

With `:toggle_git_status` (shortcut: `:gs`, key <kbd>alt</kbd><kbd>g</kbd>) only the files having a git status are shown, hidden ones included whatever the `:toggle_hidden` setting.

Toggling off either `:gs` or `:gf` removes all git information.

With [some customization](https://dystroy.org/blog/gg/) you have the perfect tool for reviewing your changes before a commit.

## Review a branch

Launch broot with `br --git-base main` to see what changed since the current branch diverged from `main`, instead of since the last commit.

Both commits and uncommitted changes are included, but not the commits made on `main` since the divergence.

Statuses, line counts, and [diff previews](../panels/#diff-preview) are then all relative to this point, which is reminded on the top line, for example `(main → my-branch)`. `A` is for files which aren't in `main` at this point and `M` for modified ones, whether the changes are committed, staged, or neither.

You may give another branch, a tag, or a commit. When a repository doesn't have it, broot refuses to open it. Outside of any repository, this option has no effect.

This option implies `-gg`.

# Auto-Refresh

With `:toggle_watch`) (shortcut: `:watch`) you can ask broot to watch for changes in the current directory and its descendants, and to automatically refresh the view.

When broot is watching, an eye is visible to the left of the status line:

![watch](img/watch.png)

On some platforms, it's possible for broot to be unable to watch some huge directories.
In such cases, broot simply leaves watch mode, the eye disappears, and you can try again watching after having moved to a smaller directory.

# All Toggles

Each of those toggles lets you alternate between 2 or 3 modes.

 | name                 | shortcut |  key  |description
 |----------------------|----------|-------|----------------------------------------------
 | toggle_counts        | counts   |       | toggle showing deep counts of files in directories
 | toggle_dates         | dates    |       | toggle showing last modified dates (deep computed)
 | toggle_files         | files    |       | toggle showing files (or just folders)
 | toggle_git_file_info | gf       |       | toggle display of git file information
 | toggle_git_status    | gs       | <kbd>alt</kbd><kbd>g</kbd> | toggle showing only the files having a git status
 | toggle_ignore        | gi       | <kbd>alt</kbd><kbd>i</kbd> | toggle use of .gitignore and .ignore
 | toggle_hidden        | h        | <kbd>alt</kbd><kbd>h</kbd> | toggle showing hidden files
 | toggle_perm          | perm     |       | toggle showing file permissions (Unix only)
 | toggle_sizes         | sizes    |       | toggle showing sizes
 | toggle_trim_root     | t        |       | toggle removing nodes at first level too
 | toggle_tree          | tree     |       | toggle showing file tree (when not affected by sorting mode)
 | toggle_watch         | watch    | <kbd>alt</kbd><kbd>w</kbd> | toggle refreshing on file/directory changes

To apply one, type a space (or `:`), then the start of its shortcut, then hit <kbd class=b>⏎</kbd>.

For example typing `:s` then enter will show file and directory sizes.

Those toggles may also be defined with [launch option syntax](../launch#display-toggles) (ie type a space, then `-hi` then <kbd>enter</kbd>) and the [default_flags preference](../conf_file/#default-flags). And you can see them in the application with <kbd>?</kbd>.

