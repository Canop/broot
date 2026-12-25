use {
    super::*,
    crate::{
        app::*,
        browser::BrowserState,
        command::*,
        display::*,
        pattern::*,
        program_error::ProgramError,
        task_sync::Dam,
        tree::{
            TreeOptions,
            sanitize_display_name,
        },
        verb::*,
    },
    crokey::crossterm::{
        QueueableCommand,
        cursor,
        style::Color,
    },
    lfs_core::{
        DeviceId,
        Mount,
    },
    std::{
        convert::TryInto,
        path::Path,
    },
    strict::NonEmptyVec,
    termimad::{
        minimad::Alignment,
        *,
    },
};

/// an application state showing the currently mounted filesystems
pub struct FilesystemState {
    mounts: NonEmptyVec<Mount>,
    pattern: Pattern,
    /// indices in mounts of the displayed mounts
    visible: Vec<usize>,
    /// its selection is an index in visible
    viewport: Viewport,
    /// index in mounts of the selection when the filtering started
    unfiltered_selection: Option<usize>,
    tree_options: TreeOptions,
    mode: Mode,
}

impl FilesystemState {
    /// create a state listing the filesystem, trying to select
    /// the one containing the path given in argument.
    /// Not finding any filesystem is considered an error and prevents
    /// the opening of this state.
    pub fn new(
        path: Option<&Path>,
        tree_options: TreeOptions,
        con: &AppContext,
    ) -> Result<FilesystemState, ProgramError> {
        let mut mount_list = MOUNTS.lock().unwrap();
        let show_only_disks = false;
        let mounts = mount_list
            .load()?
            .iter()
            .filter(|mount| {
                if show_only_disks {
                    mount.disk.is_some()
                } else {
                    mount.stats().is_some()
                }
            })
            .cloned()
            .collect::<Vec<Mount>>();
        let mounts: NonEmptyVec<Mount> = match mounts.try_into() {
            Ok(nev) => nev,
            _ => {
                return Err(ProgramError::Lfs {
                    details: "no disk in lfs-core list".to_string(),
                });
            }
        };
        let selection_idx = path
            .and_then(|path| DeviceId::of_path(path).ok())
            .and_then(|device_id| {
                mounts.iter().position(|m| m.info.dev == device_id)
            })
            .unwrap_or(0);
        let visible: Vec<usize> = (0..mounts.len().get()).collect();
        let mut viewport = Viewport::default();
        viewport.set_selection(Some(selection_idx), &UnwrappedRows(visible.len()));
        Ok(FilesystemState {
            mounts,
            pattern: Pattern::None,
            visible,
            viewport,
            unfiltered_selection: None,
            tree_options,
            mode: con.initial_mode(),
        })
    }

    fn rows(&self) -> UnwrappedRows {
        UnwrappedRows(self.visible.len())
    }

    /// Return the best score of the mount's displayed fields, if one matches
    fn score_of(
        pattern: &Pattern,
        mount: &Mount,
    ) -> Option<i32> {
        [
            pattern.score_of_string(&mount.info.fs),
            mount
                .disk
                .as_ref()
                .and_then(|d| pattern.score_of_string(d.disk_type())),
            pattern.score_of_string(&mount.info.fs_type),
            pattern.score_of_string(&mount.info.mount_point.to_string_lossy()),
        ]
        .into_iter()
        .flatten()
        .max()
    }

    /// Filter the mounts, selecting the best match, or keeping the
    /// selected mount when the pattern is empty (falling back to the
    /// one selected before filtering)
    fn set_pattern(
        &mut self,
        pattern: Pattern,
    ) {
        let selected = self
            .viewport
            .selection()
            .and_then(|i| self.visible.get(i).copied());
        if self.pattern.is_empty() && !pattern.is_empty() {
            self.unfiltered_selection = selected;
        }
        self.visible.clear();
        let mut selection = None;
        if pattern.is_empty() {
            self.visible.extend(0..self.mounts.len().get());
            selection = selected.or(self.unfiltered_selection);
        } else {
            let mut best_score = None;
            for (idx, mount) in self.mounts.iter().enumerate() {
                if let Some(score) = Self::score_of(&pattern, mount) {
                    if best_score.is_none_or(|best| score > best) {
                        best_score = Some(score);
                        selection = Some(self.visible.len());
                    }
                    self.visible.push(idx);
                }
            }
        }
        self.pattern = pattern;
        let rows = self.rows();
        self.viewport.set_selection(selection, &rows);
    }

    /// change the selection
    fn move_line(
        &mut self,
        internal_exec: &InternalExecution,
        input_invocation: Option<&VerbInvocation>,
        dir: i32, // -1 for up, 1 for down
        cycle: bool,
    ) -> CmdResult {
        let count = get_arg(input_invocation, internal_exec, 1);
        let rows = self.rows();
        self.viewport.move_selection(dir * count, cycle, &rows);
        CmdResult::Keep
    }

    fn select_first(&mut self) -> CmdResult {
        let rows = self.rows();
        self.viewport.select_first(&rows);
        CmdResult::Keep
    }

    fn select_last(&mut self) -> CmdResult {
        let rows = self.rows();
        self.viewport.select_last(&rows);
        CmdResult::Keep
    }

    fn try_scroll(
        &mut self,
        cmd: ScrollCommand,
    ) -> bool {
        let rows = self.rows();
        self.viewport.try_scroll(cmd, &rows)
    }

    fn selected_mount(&self) -> Option<&Mount> {
        self.viewport
            .selection()
            .and_then(|i| self.visible.get(i))
            .map(|&i| &self.mounts[i])
    }
}

impl PanelState for FilesystemState {
    fn get_type(&self) -> PanelStateType {
        PanelStateType::Fs
    }

    fn set_mode(
        &mut self,
        mode: Mode,
    ) {
        self.mode = mode;
    }

    fn get_mode(&self) -> Mode {
        self.mode
    }

    fn selected_path(&self) -> Option<&Path> {
        self.selected_mount().map(|m| m.info.mount_point.as_path())
    }

    fn tree_options(&self) -> TreeOptions {
        self.tree_options.clone()
    }

    fn with_new_options(
        &mut self,
        _screen: Screen,
        change_options: &dyn Fn(&mut TreeOptions) -> &'static str,
        _in_new_panel: bool, // TODO open tree if true
        _con: &AppContext,
    ) -> CmdResult {
        change_options(&mut self.tree_options);
        CmdResult::Keep
    }

    fn selection(&self) -> Option<Selection<'_>> {
        self.selected_path()
            .map(|path| Selection::new(path, SelectionType::Directory))
    }

    fn refresh(
        &mut self,
        _screen: Screen,
        _con: &AppContext,
    ) -> Command {
        Command::empty()
    }

    fn on_pattern(
        &mut self,
        pattern: InputPattern,
        _app_state: &AppState,
        _con: &AppContext,
    ) -> Result<CmdResult, ProgramError> {
        self.set_pattern(pattern.pattern);
        Ok(CmdResult::Keep)
    }

    fn display(
        &mut self,
        w: &mut W,
        disc: &DisplayContext,
    ) -> Result<(), ProgramError> {
        let area = &disc.state_area;
        let con = &disc.con;
        let rows = self.rows();
        self.viewport.set_layout(
            area.height as usize - 2,
            area.width as usize,
            Overflow::NoWrap,
            &rows,
        );
        let scrollbar = self.viewport.scrollbar(area, &rows);
        let mounts: Vec<&Mount> = self.visible.iter().map(|&i| &self.mounts[i]).collect();
        //- style preparation
        let styles = &disc.panel_skin.styles;
        let selection_bg = styles
            .selected_line
            .get_bg()
            .unwrap_or(Color::AnsiValue(240));
        let match_style = &styles.char_match;
        let mut selected_match_style = styles.char_match;
        selected_match_style.set_bg(selection_bg);
        let border_style = &styles.help_table_border;
        let mut selected_border_style = styles.help_table_border;
        selected_border_style.set_bg(selection_bg);
        //- width computations and selection of columns to display
        let width = area.width as usize;
        let w_fs = mounts
            .iter()
            .map(|m| m.info.fs.chars().count())
            .max()
            .unwrap_or(0)
            .max("filesystem".len());
        let mut wc_fs = w_fs; // width of the column (may include selection mark)
        if con.show_selection_mark {
            wc_fs += 1;
        }
        let w_dsk = 5; // max width of a lfs-core disk type
        let w_type = mounts
            .iter()
            .map(|m| m.info.fs_type.chars().count())
            .max()
            .unwrap_or(0)
            .max("type".len());
        let w_size = 4;
        let w_use = 4;
        let mut w_use_bar = 1; // min size, may grow if space available
        let w_use_share = 4;
        let mut wc_use = w_use; // sum of all the parts of the usage column
        let w_free = 4;
        let w_mount_point = mounts
            .iter()
            .map(|m| m.info.mount_point.to_string_lossy().chars().count())
            .max()
            .unwrap_or(0)
            .max("mount point".len());
        let w_mandatory = wc_fs + 1 + w_size + 1 + w_free + 1 + w_mount_point;
        let mut e_dsk = false;
        let mut e_type = false;
        let mut e_use_bar = false;
        let mut e_use_share = false;
        let mut e_use = false;
        if w_mandatory + 1 < width {
            let mut rem = width - w_mandatory - 1;
            if rem > w_use {
                rem -= w_use + 1;
                e_use = true;
            }
            if e_use && rem > w_use_share {
                rem -= w_use_share; // no separation with use
                e_use_share = true;
                wc_use += w_use_share;
            }
            if rem > w_dsk {
                rem -= w_dsk + 1;
                e_dsk = true;
            }
            if e_use && rem > w_use_bar {
                rem -= w_use_bar + 1;
                e_use_bar = true;
                wc_use += w_use_bar + 1;
            }
            if rem > w_type {
                rem -= w_type + 1;
                e_type = true;
            }
            if e_use_bar && rem > 0 {
                let incr = rem.min(9);
                w_use_bar += incr;
                wc_use += incr;
            }
        }
        //- titles
        w.queue(cursor::MoveTo(area.left, area.top))?;
        let mut cw = CropWriter::new(w, width);
        cw.queue_g_string(&styles.default, format!("{:wc_fs$}", "filesystem"))?;
        cw.queue_char(border_style, '│')?;
        if e_dsk {
            cw.queue_g_string(&styles.default, "disk ".to_string())?;
            cw.queue_char(border_style, '│')?;
        }
        if e_type {
            cw.queue_g_string(&styles.default, format!("{:^w_type$}", "type"))?;
            cw.queue_char(border_style, '│')?;
        }
        if e_use {
            cw.queue_g_string(
                &styles.default,
                format!(
                    "{:^width$}",
                    if wc_use > 4 { "usage" } else { "use" },
                    width = wc_use
                ),
            )?;
            cw.queue_char(border_style, '│')?;
        }
        cw.queue_g_string(&styles.default, "free".to_string())?;
        cw.queue_char(border_style, '│')?;
        cw.queue_g_string(&styles.default, "size".to_string())?;
        cw.queue_char(border_style, '│')?;
        cw.queue_g_string(&styles.default, "mount point".to_string())?;
        cw.fill(border_style, &SPACE_FILLING)?;
        //- horizontal line
        w.queue(cursor::MoveTo(area.left, 1 + area.top))?;
        let mut cw = CropWriter::new(w, width);
        cw.queue_g_string(border_style, format!("{:─>width$}", '┼', width = wc_fs + 1))?;
        if e_dsk {
            cw.queue_g_string(border_style, format!("{:─>width$}", '┼', width = w_dsk + 1))?;
        }
        if e_type {
            cw.queue_g_string(
                border_style,
                format!("{:─>width$}", '┼', width = w_type + 1),
            )?;
        }
        cw.queue_g_string(
            border_style,
            format!("{:─>width$}", '┼', width = w_size + 1),
        )?;
        if e_use {
            cw.queue_g_string(
                border_style,
                format!("{:─>width$}", '┼', width = wc_use + 1),
            )?;
        }
        cw.queue_g_string(
            border_style,
            format!("{:─>width$}", '┼', width = w_free + 1),
        )?;
        cw.fill(border_style, &BRANCH_FILLING)?;
        //- content
        let mut idx = self.viewport.scroll().line;
        for y in 2..area.height {
            w.queue(cursor::MoveTo(area.left, y + area.top))?;
            let selected = self.viewport.is_selected(idx);
            let mut cw = CropWriter::new(w, width - 1); // -1 for scrollbar
            let txt_style = if selected {
                &styles.selected_line
            } else {
                &styles.default
            };
            if let Some(mount) = mounts.get(idx) {
                let match_style = if selected {
                    &selected_match_style
                } else {
                    match_style
                };
                let border_style = if selected {
                    &selected_border_style
                } else {
                    border_style
                };
                if con.show_selection_mark {
                    cw.queue_char(txt_style, if selected { '▶' } else { ' ' })?;
                }
                // fs
                let s = &mount.info.fs;
                let sanitized = sanitize_display_name(s.as_str());
                let mut matched_string = MatchedString::new(
                    self.pattern.search_string(s),
                    &sanitized,
                    txt_style,
                    match_style,
                );
                matched_string.fill(w_fs, Alignment::Left);
                matched_string.queue_on(&mut cw)?;
                cw.queue_char(border_style, '│')?;
                // dsk
                if e_dsk {
                    if let Some(disk) = mount.disk.as_ref() {
                        let s = disk.disk_type();
                        let mut matched_string = MatchedString::new(
                            self.pattern.search_string(s),
                            s,
                            txt_style,
                            match_style,
                        );
                        matched_string.fill(5, Alignment::Center);
                        matched_string.queue_on(&mut cw)?;
                    } else {
                        cw.queue_g_string(txt_style, "     ".to_string())?;
                    }
                    cw.queue_char(border_style, '│')?;
                }
                // type
                if e_type {
                    let s = &mount.info.fs_type;
                    let mut matched_string = MatchedString::new(
                        self.pattern.search_string(s),
                        s,
                        txt_style,
                        match_style,
                    );
                    matched_string.fill(w_type, Alignment::Center);
                    matched_string.queue_on(&mut cw)?;
                    cw.queue_char(border_style, '│')?;
                }
                // size, used, free
                if let Some(stats) = mount.stats().filter(|s| s.size() > 0) {
                    let share_color = styles.good_to_bad_color(stats.use_share());
                    // used
                    if e_use {
                        cw.queue_g_string(
                            txt_style,
                            format!("{:>4}", file_size::fit_4(stats.used())),
                        )?;
                        if e_use_share {
                            cw.queue_g_string(
                                txt_style,
                                format!("{:>3.0}%", 100.0 * stats.use_share()),
                            )?;
                        }
                        if e_use_bar {
                            cw.queue_char(txt_style, ' ')?;
                            let pb = ProgressBar::new(stats.use_share() as f32, w_use_bar);
                            let mut bar_style = styles.default;
                            bar_style.set_bg(share_color);
                            cw.queue_g_string(&bar_style, format!("{pb:<w_use_bar$}"))?;
                        }
                        cw.queue_char(border_style, '│')?;
                    }
                    // free
                    let mut share_style = *txt_style;
                    share_style.set_fg(share_color);
                    cw.queue_g_string(
                        &share_style,
                        format!("{:>4}", file_size::fit_4(stats.available())),
                    )?;
                    cw.queue_char(border_style, '│')?;
                    // size
                    if let Some(stats) = mount.stats() {
                        cw.queue_g_string(
                            txt_style,
                            format!("{:>4}", file_size::fit_4(stats.size())),
                        )?;
                    } else {
                        cw.repeat(txt_style, &SPACE_FILLING, 4)?;
                    }
                    cw.queue_char(border_style, '│')?;
                } else {
                    // used
                    if e_use {
                        cw.repeat(txt_style, &SPACE_FILLING, wc_use)?;
                        cw.queue_char(border_style, '│')?;
                    }
                    // free
                    cw.repeat(txt_style, &SPACE_FILLING, w_free)?;
                    cw.queue_char(border_style, '│')?;
                    // size
                    cw.repeat(txt_style, &SPACE_FILLING, w_size)?;
                    cw.queue_char(border_style, '│')?;
                }
                // mount point
                let s = &mount.info.mount_point.to_string_lossy();
                let sanitized = sanitize_display_name(s.as_ref());
                let matched_string = MatchedString::new(
                    self.pattern.search_string(s),
                    &sanitized,
                    txt_style,
                    match_style,
                );
                matched_string.queue_on(&mut cw)?;
                idx += 1;
            }
            cw.fill(txt_style, &SPACE_FILLING)?;
            let scrollbar_style = if ScrollCommand::is_thumb(y, scrollbar) {
                &styles.scrollbar_thumb
            } else {
                &styles.scrollbar_track
            };
            scrollbar_style.queue_str(w, "▐")?;
        }
        Ok(())
    }

    fn on_internal(
        &mut self,
        w: &mut W,
        invocation_parser: Option<&InvocationParser>,
        internal_exec: &InternalExecution,
        input_invocation: Option<&VerbInvocation>,
        trigger_type: TriggerType,
        app_state: &mut AppState,
        cc: &CmdContext,
    ) -> Result<CmdResult, ProgramError> {
        let screen = cc.app.screen;
        let con = &cc.app.con;
        use Internal::*;
        Ok(match internal_exec.internal {
            Internal::back => {
                if self.pattern.is_some() {
                    self.set_pattern(Pattern::None);
                    CmdResult::Keep
                } else {
                    CmdResult::PopState
                }
            }
            Internal::line_down => self.move_line(internal_exec, input_invocation, 1, true),
            Internal::line_up => self.move_line(internal_exec, input_invocation, -1, true),
            Internal::line_down_no_cycle => {
                self.move_line(internal_exec, input_invocation, 1, false)
            }
            Internal::line_up_no_cycle => {
                self.move_line(internal_exec, input_invocation, -1, false)
            }
            Internal::select_first => self.select_first(),
            Internal::select_last => self.select_last(),
            Internal::open_stay => {
                let Some(path) = self.selected_path() else {
                    return Ok(CmdResult::error("no selected filesystem"));
                };
                let path = path.to_path_buf();
                let in_new_panel = input_invocation
                    .map(|inv| inv.bang)
                    .unwrap_or(internal_exec.bang);
                let dam = Dam::unlimited();
                let mut tree_options = self.tree_options();
                tree_options.show_root_fs = true;
                CmdResult::from_optional_browser_state(
                    BrowserState::new(path, tree_options, screen, con, &dam),
                    None,
                    in_new_panel,
                )
            }
            Internal::panel_left => {
                let areas = &cc.panel.areas;
                let path = self
                    .selected_path()
                    .filter(|_| areas.is_first() && areas.nb_pos < con.max_panels_count);
                if let Some(path) = path {
                    // we ask for the creation of a panel to the left
                    internal_focus::new_panel_on_path(
                        path.to_path_buf(),
                        screen,
                        self.tree_options(),
                        PanelPurpose::None,
                        con,
                        None,
                        HDir::Left,
                    )
                } else {
                    // we ask the app to focus the panel to the left
                    CmdResult::HandleInApp(Internal::panel_left_no_open)
                }
            }
            Internal::panel_left_no_open => CmdResult::HandleInApp(Internal::panel_left_no_open),
            Internal::panel_right => {
                let areas = &cc.panel.areas;
                let path = self
                    .selected_path()
                    .filter(|_| areas.is_last() && areas.nb_pos < con.max_panels_count);
                if let Some(path) = path {
                    // we ask for the creation of a panel to the right
                    internal_focus::new_panel_on_path(
                        path.to_path_buf(),
                        screen,
                        self.tree_options(),
                        PanelPurpose::None,
                        con,
                        None,
                        HDir::Right,
                    )
                } else {
                    // we ask the app to focus the panel to the right
                    CmdResult::HandleInApp(Internal::panel_right_no_open)
                }
            }
            Internal::panel_right_no_open => CmdResult::HandleInApp(Internal::panel_right_no_open),
            Internal::page_down => {
                if self.try_scroll(ScrollCommand::Pages(1)) {
                    CmdResult::Keep
                } else {
                    self.select_last()
                }
            }
            Internal::page_up => {
                if self.try_scroll(ScrollCommand::Pages(-1)) {
                    CmdResult::Keep
                } else {
                    self.select_first()
                }
            }
            open_leave => CmdResult::PopStateAndReapply,
            _ => self.on_internal_generic(
                w,
                invocation_parser,
                internal_exec,
                input_invocation,
                trigger_type,
                app_state,
                cc,
            )?,
        })
    }

    fn on_click(
        &mut self,
        _x: u16,
        y: u16,
        _screen: Screen,
        _con: &AppContext,
    ) -> Result<CmdResult, ProgramError> {
        if y >= 2 {
            let rows = self.rows();
            self.viewport.try_select_y(y - 2, &rows);
        }
        Ok(CmdResult::Keep)
    }
}
