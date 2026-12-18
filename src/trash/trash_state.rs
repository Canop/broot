use {
    super::{
        item_is_dir,
        trash_sort::*,
        trash_state_cols::*,
    },
    crate::{
        app::*,
        command::*,
        display::*,
        pattern::*,
        program_error::ProgramError,
        tree::TreeOptions,
        verb::*,
    },
    crokey::crossterm::{
        QueueableCommand,
        cursor,
        style::Color,
    },
    std::{
        ffi::OsString,
        path::Path,
    },
    termimad::{
        minimad::Alignment,
        *,
    },
    trash::{
        self as trash_crate,
        TrashItem,
    },
    unicode_width::UnicodeWidthStr,
};

/// an application state showing the content of the trash
pub struct TrashState {
    items: Vec<TrashItem>,
    pattern: Pattern,
    /// indices in items of the displayed items
    visible: Vec<usize>,
    /// its selection is an index in visible
    viewport: Viewport,
    /// id of the selected item when the filtering started
    unfiltered_selection: Option<OsString>,
    tree_options: TreeOptions,
    mode: Mode,
}

impl TrashState {
    /// create a state listing the content of the system's trash
    pub fn new(
        tree_options: TreeOptions,
        con: &AppContext,
    ) -> Result<Self, ProgramError> {
        let mut items = trash::os_limited::list().map_err(|e| ProgramError::Trash {
            message: e.to_string(),
        })?;
        sort(&mut items, &tree_options);
        let visible = (0..items.len()).collect();
        Ok(TrashState {
            items,
            pattern: Pattern::None,
            visible,
            viewport: Viewport::default(),
            unfiltered_selection: None,
            tree_options,
            mode: con.initial_mode(),
        })
    }
    fn modified(
        &self,
        options: TreeOptions,
        message: Option<&'static str>,
        in_new_panel: bool,
        con: &AppContext,
    ) -> CmdResult {
        match Self::new(options, con) {
            Ok(mut ts) => {
                let old_selection = self.selected_item_id();
                ts.select_item_by_id(old_selection.as_ref());
                if in_new_panel {
                    CmdResult::NewPanel {
                        state: Box::new(ts),
                        purpose: PanelPurpose::None,
                        direction: HDir::Right,
                    }
                } else {
                    CmdResult::NewState {
                        state: Box::new(ts),
                        message,
                    }
                }
            }
            Err(e) => CmdResult::error(e.to_string()),
        }
    }
    fn rows(&self) -> UnwrappedRows {
        UnwrappedRows(self.visible.len())
    }
    /// Return the score of the item for the pattern, if it matches
    fn score_of(
        pattern: &Pattern,
        item: &TrashItem,
    ) -> Option<i32> {
        let name = item.name.to_str()?;
        let score = pattern.score_of_string(name).unwrap_or(0)
            + pattern
                .score_of_string(&item.original_parent.to_string_lossy())
                .unwrap_or(0);
        (score > 0).then_some(score)
    }
    /// Recompute the visible items, returning the index in visible
    /// of the best match, if the pattern isn't empty
    fn compute_visible(&mut self) -> Option<usize> {
        self.visible.clear();
        if self.pattern.is_empty() {
            self.visible.extend(0..self.items.len());
            return None;
        }
        let mut best_score = 0;
        let mut best = None;
        for (idx, item) in self.items.iter().enumerate() {
            if let Some(score) = Self::score_of(&self.pattern, item) {
                if score > best_score {
                    best_score = score;
                    best = Some(self.visible.len());
                }
                self.visible.push(idx);
            }
        }
        best
    }
    /// Filter the items, selecting the best match, or keeping the
    /// selected item when the pattern is empty (falling back to the
    /// one selected before filtering)
    fn set_pattern(
        &mut self,
        pattern: Pattern,
    ) {
        let selected = self.selected_item_idx();
        if self.pattern.is_empty() && !pattern.is_empty() {
            self.unfiltered_selection = self.selected_item_id();
        }
        self.pattern = pattern;
        let best = self.compute_visible();
        let selection = if self.pattern.is_empty() {
            selected.or_else(|| {
                let id = self.unfiltered_selection.as_ref()?;
                self.items.iter().position(|i| &i.id == id)
            })
        } else {
            best
        };
        let rows = self.rows();
        self.viewport.set_selection(selection, &rows);
    }
    fn try_scroll(
        &mut self,
        cmd: ScrollCommand,
    ) -> bool {
        let rows = self.rows();
        self.viewport.try_scroll(cmd, &rows)
    }

    /// change the selection
    fn move_line(
        &mut self,
        internal_exec: &InternalExecution,
        input_invocation: Option<&VerbInvocation>,
        dir: i32, // -1 for up, 1 for down
        cycle: bool,
    ) -> CmdResult {
        if dir < 0 && self.viewport.selection().is_none() {
            return self.select_last();
        }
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

    /// Return the index in items of the selected item
    fn selected_item_idx(&self) -> Option<usize> {
        self.viewport
            .selection()
            .and_then(|i| self.visible.get(i).copied())
    }
    fn selected_item(&self) -> Option<&TrashItem> {
        self.selected_item_idx().map(|i| &self.items[i])
    }
    fn selected_item_id(&self) -> Option<OsString> {
        self.selected_item().map(|i| i.id.clone())
    }
    fn select_item_by_id(
        &mut self,
        id: Option<&OsString>,
    ) {
        let selection = id
            .and_then(|id| self.items.iter().position(|i| &i.id == id))
            .and_then(|idx| self.visible.iter().position(|&i| i == idx));
        let rows = self.rows();
        self.viewport.set_selection(selection, &rows);
    }

    /// Remove the selected item from the list, keeping the selection
    /// at the same position
    fn take_selected_item(&mut self) -> Option<TrashItem> {
        let sel = self.viewport.selection()?;
        let idx = *self.visible.get(sel)?;
        let item = self.items.remove(idx);
        self.compute_visible();
        let selection = self.visible.len().checked_sub(1).map(|last| sel.min(last));
        let rows = self.rows();
        self.viewport.set_selection(selection, &rows);
        Some(item)
    }
}

impl PanelState for TrashState {
    fn get_type(&self) -> PanelStateType {
        PanelStateType::Trash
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

    /// We don't want to expose path to verbs because you can't
    /// normally access files in the trash
    fn selected_path(&self) -> Option<&Path> {
        None
    }

    fn tree_options(&self) -> TreeOptions {
        self.tree_options.clone()
    }

    fn with_new_options(
        &mut self,
        _screen: Screen,
        change_options: &dyn Fn(&mut TreeOptions) -> &'static str,
        in_new_panel: bool,
        con: &AppContext,
    ) -> CmdResult {
        let mut options = self.tree_options.clone();
        let message = change_options(&mut options);
        let message = Some(message);
        self.modified(options, message, in_new_panel, con)
    }

    /// We don't want to expose path to verbs because you can't
    /// normally access files in the trash
    fn selection(&self) -> Option<Selection<'_>> {
        None
    }

    fn refresh(
        &mut self,
        _screen: Screen,
        _con: &AppContext,
    ) -> Command {
        let old_selection = self.selected_item_id();
        if let Ok(mut items) = trash::os_limited::list() {
            sort(&mut items, &self.tree_options);
            self.items = items;
            self.compute_visible();
            self.select_item_by_id(old_selection.as_ref());
        }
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
        let items: Vec<&TrashItem> = self.visible.iter().map(|&i| &self.items[i]).collect();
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
        //- width computations
        let width = area.width as usize;
        let available_width = if con.show_selection_mark {
            width - 1
        } else {
            width
        };

        let cols = get_cols(&items, available_width, &self.tree_options);
        let first_col_width = cols.iter().filter_map(|c| c.size()).next().unwrap_or(0);

        //- titles
        w.queue(cursor::MoveTo(area.left, area.top))?;
        let mut cw = CropWriter::new(w, width);
        if con.show_selection_mark {
            cw.queue_char(&styles.default, ' ')?;
        }
        let mut added = false;
        for col in &cols {
            let Some(size) = col.size() else {
                continue;
            };
            if added {
                cw.queue_char(border_style, '│')?;
            } else {
                added = true;
            }
            let title = col.content().title();
            let title = if title.len() > size {
                &title[..size]
            } else {
                title
            };
            cw.queue_g_string(&styles.default, format!("{:^size$}", title))?;
        }
        cw.fill(border_style, &SPACE_FILLING)?;

        //- horizontal line
        w.queue(cursor::MoveTo(area.left, 1 + area.top))?;
        let mut cw = CropWriter::new(w, width);
        if con.show_selection_mark {
            cw.queue_char(&styles.default, ' ')?;
        }
        let mut added = false;
        for col in &cols {
            let Some(size) = col.size() else {
                continue;
            };
            if added {
                cw.queue_char(border_style, '┼')?;
            } else {
                added = true;
            }
            cw.queue_g_string(border_style, format!("{:─>width$}", "", width = size))?;
        }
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
            if let Some(item) = items.get(idx) {
                let is_dir = item_is_dir(item);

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
                let mut added = false;
                for col in &cols {
                    let Some(size) = col.size() else {
                        continue;
                    };
                    if added {
                        cw.queue_char(border_style, '│')?;
                    } else {
                        added = true;
                    }
                    let value = col.content().value_of(item, &self.tree_options);
                    let style = col.content().style(is_dir, styles);
                    let mut cloned_style;
                    let style = if selected {
                        cloned_style = *style;
                        if let Some(c) = styles.selected_line.get_bg() {
                            cloned_style.set_bg(c);
                        }
                        &cloned_style
                    } else {
                        style
                    };
                    let mut matched_string = MatchedString::new(
                        self.pattern.search_string(&value),
                        &value,
                        style,
                        match_style,
                    );
                    if value.width() > size {
                        cw.queue_char(txt_style, '…')?;
                        matched_string.cut_left_to_fit(size - 1);
                        matched_string.queue_on(&mut cw)?;
                    } else {
                        matched_string.fill(size, Alignment::Left);
                        matched_string.queue_on(&mut cw)?;
                    }
                }
                idx += 1;
            } else {
                if con.show_selection_mark {
                    cw.queue_char(&styles.default, ' ')?;
                }
                cw.queue_g_string(
                    border_style,
                    format!("{: >width$}", '│', width = first_col_width + 1),
                )?;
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
        use Internal::*;
        Ok(match internal_exec.internal {
            Internal::restore_trashed_file => {
                if let Some(item) = self.selected_item() {
                    match trash_crate::os_limited::restore_all([item.clone()]) {
                        Ok(_) => {
                            let path = item.original_path();
                            self.take_selected_item();
                            CmdResult::Message(format!(
                                "File *{}* restored",
                                path.to_string_lossy(),
                            ))
                        }
                        Err(trash_crate::Error::RestoreCollision { path, .. }) => {
                            CmdResult::DisplayError(format!(
                                "collision: *{}* already exists",
                                path.to_string_lossy(),
                            ))
                        }
                        Err(e) => {
                            CmdResult::DisplayError(format!("restore failed: {}", e))
                        }
                    }
                } else {
                    CmdResult::DisplayError("an item must be selected".to_string())
                }
            }
            Internal::delete_trashed_file => {
                if let Some(item) = self.selected_item() {
                    match trash_crate::os_limited::purge_all([item.clone()]) {
                        Ok(_) => {
                            let path = item.original_path();
                            self.take_selected_item();
                            CmdResult::Message(format!(
                                "File *{}* deleted",
                                path.to_string_lossy(),
                            ))
                        }
                        Err(e) => {
                            CmdResult::DisplayError(format!("deletion failed: {}", e))
                        }
                    }
                } else {
                    CmdResult::DisplayError("an item must be selected".to_string())
                }
            }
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
                // it would probably be a good idea to bind enter to restore_trash_file ?
                CmdResult::DisplayError("can't open a file from the trash".to_string())
            }
            Internal::panel_left_no_open => CmdResult::HandleInApp(Internal::panel_left_no_open),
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
