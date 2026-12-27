use {
    super::*,
    crate::{
        app::*,
        command::{
            Command,
            ScrollCommand,
            TriggerType,
        },
        display::{
            Screen,
            W,
        },
        flag::Flag,
        git::{
            ComparisonBase,
            FileGitStatus,
        },
        pattern::InputPattern,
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
    },
    std::{
        borrow::Cow,
        path::{
            Path,
            PathBuf,
        },
    },
    termimad::{
        Area,
        CropWriter,
        SPACE_FILLING,
    },
};

/// an application state dedicated to previewing files.
///
/// It's usually the only state in its panel and is kept when the
/// selection changes (other panels indirectly call `set_selected`).
pub struct PreviewState {
    pub preview_area: Area,
    dirty: bool,          // true when background must be cleared
    source_path: PathBuf, // path to the file whose preview is requested
    source_git_status: Option<FileGitStatus>,
    comparison_base: ComparisonBase, // what the diffs are relative to
    transform: Option<PreviewTransform>,
    preview: Preview,
    pending_pattern: InputPattern, // a pattern (or not) which has not yet be applied
    filtered_preview: Option<Preview>,
    removed_pattern: InputPattern,
    /// last file content pattern received from the tree
    tree_file_pattern: InputPattern,
    /// whether the diff preview was left to look at the file
    left_diff: bool,
    preferred_mode: Option<PreviewMode>,
    tree_options: TreeOptions,
    mode: Mode,
}

impl PreviewState {
    pub fn new(
        source_path: PathBuf,
        source_git_status: Option<FileGitStatus>,
        comparison_base: ComparisonBase,
        tree_file_pattern: InputPattern,
        preferred_mode: Option<PreviewMode>,
        tree_options: TreeOptions,
        con: &AppContext,
    ) -> PreviewState {
        let preview_area = Area::uninitialized(); // will be fixed at drawing time
        let transform = con
            .preview_transformers
            .transform(&source_path, preferred_mode);
        let preview = match &transform {
            // the git status doesn't apply to the transformed file
            Some(transform) => Preview::new(
                &transform.output_path,
                None,
                &ComparisonBase::Head,
                &tree_file_pattern,
                preferred_mode.or(Some(transform.mode)),
                con,
            ),
            None => Preview::new(
                &source_path,
                source_git_status,
                &comparison_base,
                &tree_file_pattern,
                preferred_mode,
                con,
            ),
        };
        let pending_pattern = if preview.accepts_content_search() {
            tree_file_pattern.clone()
        } else {
            InputPattern::none()
        };
        PreviewState {
            preview_area,
            dirty: true,
            source_path,
            source_git_status,
            comparison_base,
            transform,
            preview,
            tree_file_pattern,
            pending_pattern,
            filtered_preview: None,
            removed_pattern: InputPattern::none(),
            left_diff: false,
            preferred_mode,
            tree_options,
            mode: con.initial_mode(),
        }
    }
    pub fn preview_path(&self) -> &Path {
        self.transform
            .as_ref()
            .map(|c| &c.output_path)
            .unwrap_or(&self.source_path)
    }
    /// The git status of the previewed file, which doesn't apply to a transformed file
    fn preview_git_status(&self) -> Option<FileGitStatus> {
        if self.transform.is_some() {
            None
        } else {
            self.source_git_status
        }
    }
    fn vis_preview(&self) -> &Preview {
        self.filtered_preview.as_ref().unwrap_or(&self.preview)
    }
    fn mut_preview(&mut self) -> &mut Preview {
        self.filtered_preview.as_mut().unwrap_or(&mut self.preview)
    }
    fn set_mode(
        &mut self,
        mode: PreviewMode,
        con: &AppContext,
    ) -> Result<CmdResult, ProgramError> {
        if self.preview.get_mode() == Some(mode) {
            return Ok(CmdResult::Keep);
        }
        let preview = Preview::with_mode(
            self.preview_path(),
            mode,
            self.preview_git_status(),
            &self.comparison_base,
            con,
        );
        Ok(match preview {
            Ok(preview) => {
                self.preview = preview;
                self.preferred_mode = Some(mode);
                CmdResult::Keep
            }
            Err(e) => CmdResult::DisplayError(format!("Can't display as {mode:?} : {e:?}")),
        })
    }
    /// Go back to automatically choosing the preview mode
    fn set_auto_mode(
        &mut self,
        con: &AppContext,
    ) -> CmdResult {
        if self.preferred_mode.is_none() {
            return CmdResult::Keep;
        }
        self.preferred_mode = None;
        self.transform = con.preview_transformers.transform(&self.source_path, None);
        self.preview = match &self.transform {
            // the git status doesn't apply to the transformed file
            Some(transform) => Preview::new(
                &transform.output_path,
                None,
                &ComparisonBase::Head,
                &self.pending_pattern,
                Some(transform.mode),
                con,
            ),
            None => Preview::new(
                &self.source_path,
                self.source_git_status,
                &self.comparison_base,
                &self.pending_pattern,
                None,
                con,
            ),
        };
        CmdResult::Keep
    }

    fn no_opt_selection(&self) -> Selection<'_> {
        match self.transform.as_ref() {
            // When there's a transform, we can't assume the line number makes sense
            Some(transform) => Selection::new(&transform.output_path, SelectionType::File),
            None => Selection::new(&self.source_path, SelectionType::File)
                .with_line(self.vis_preview().get_selected_line_number().unwrap_or(0))
                .with_git_status(self.source_git_status),
        }
    }

    /// do the preview filtering if required and not yet done
    fn do_pending_search(
        &mut self,
        con: &AppContext,
        dam: &mut Dam,
    ) -> Result<(), ProgramError> {
        let old_selection = self
            .filtered_preview
            .as_ref()
            .and_then(|p| p.get_selected_line_number())
            .or_else(|| self.preview.get_selected_line_number());
        let pattern = self.pending_pattern.take();
        self.filtered_preview = time!(
            Info,
            "preview filtering",
            self.preview
                .filtered(self.preview_path(), pattern, dam, con),
        ); // can be None if a cancellation was required
        if let Some(ref mut filtered_preview) = self.filtered_preview {
            if let Some(number) = old_selection {
                filtered_preview.try_select_line_number(number);
            }
        }
        Ok(())
    }
}

impl PanelState for PreviewState {
    fn get_type(&self) -> PanelStateType {
        PanelStateType::Preview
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

    fn get_pending_task(&self) -> Option<&'static str> {
        if self.preview.is_partial() {
            Some("loading")
        } else if self.pending_pattern.is_some() {
            Some("searching")
        } else {
            None
        }
    }

    fn on_pattern(
        &mut self,
        pat: InputPattern,
        _app_state: &AppState,
        _con: &AppContext,
    ) -> Result<CmdResult, ProgramError> {
        if pat.is_none() {
            if let Some(filtered_preview) = self.filtered_preview.take() {
                let old_selection = filtered_preview.get_selected_line_number();
                if let Some(number) = old_selection {
                    self.preview.try_select_line_number(number);
                }
                self.removed_pattern = filtered_preview.pattern();
            }
        } else if !self.preview.is_filterable() {
            return Ok(CmdResult::error("this preview can't be searched"));
        }
        self.pending_pattern = pat;
        Ok(CmdResult::Keep)
    }

    fn do_pending_task(
        &mut self,
        _app_state: &mut AppState,
        _screen: Screen,
        con: &AppContext,
        dam: &mut Dam,
    ) -> Result<(), ProgramError> {
        if self.preview.is_partial() {
            self.preview.complete_loading(con, dam)?;
        } else if self.pending_pattern.is_some() {
            self.do_pending_search(con, dam)?;
        }
        Ok(())
    }

    fn selected_path(&self) -> Option<&Path> {
        Some(&self.source_path)
    }

    fn set_selected(
        &mut self,
        path: PathBuf,
        git_status: Option<FileGitStatus>,
        comparison_base: ComparisonBase,
        con: &AppContext,
    ) {
        self.comparison_base = comparison_base;
        let same_path = self.preview_path() == path;
        let selected_line_number = if same_path {
            self.vis_preview().get_selected_line_number()
        } else {
            self.left_diff = false;
            None
        };
        // the current filter is kept on the same file, and on a new file when
        // it was typed in the preview; otherwise the tree's one applies
        let current = match self.filtered_preview.take() {
            Some(fp) => fp.pattern(),
            None => self.pending_pattern.take(),
        };
        let kept = same_path || (current.is_some() && current != self.tree_file_pattern);
        let wanted = if kept {
            current
        } else {
            self.tree_file_pattern.clone()
        };
        self.transform = con
            .preview_transformers
            .transform(&path, self.preferred_mode);
        self.preview = match &self.transform {
            // the git status doesn't apply to the transformed file
            Some(transform) => Preview::new(
                &transform.output_path,
                None,
                &ComparisonBase::Head,
                &wanted,
                self.preferred_mode.or(Some(transform.mode)),
                con,
            ),
            None => Preview::new(
                &path,
                git_status,
                &self.comparison_base,
                &wanted,
                self.preferred_mode,
                con,
            ),
        };
        self.pending_pattern = if kept || self.preview.accepts_content_search() {
            wanted
        } else {
            InputPattern::none()
        };
        if let Some(number) = selected_line_number {
            self.preview.try_select_line_number(number);
        }
        self.source_path = path;
        self.source_git_status = git_status;
    }

    fn set_tree_file_pattern(
        &mut self,
        pattern: InputPattern,
    ) {
        if pattern == self.tree_file_pattern {
            return;
        }
        self.tree_file_pattern = pattern;
        self.removed_pattern = InputPattern::none();
        if let Some(filtered_preview) = self.filtered_preview.take() {
            if let Some(number) = filtered_preview.get_selected_line_number() {
                self.preview.try_select_line_number(number);
            }
        }
        self.pending_pattern = if self.preview.accepts_content_search() {
            self.tree_file_pattern.clone()
        } else {
            InputPattern::none()
        };
    }

    fn selection(&self) -> Option<Selection<'_>> {
        Some(self.no_opt_selection())
    }

    fn comparison_base(&self) -> &ComparisonBase {
        &self.comparison_base
    }

    fn tree_options(&self) -> TreeOptions {
        self.tree_options.clone()
    }

    fn is_previewing_image(&self) -> bool {
        self.vis_preview().get_mode() == Some(PreviewMode::Image)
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

    fn refresh(
        &mut self,
        _screen: Screen,
        con: &AppContext,
    ) -> Command {
        self.dirty = true;
        self.set_selected(
            self.source_path.clone(),
            self.source_git_status,
            self.comparison_base.clone(),
            con,
        );
        Command::empty()
    }

    fn on_click(
        &mut self,
        _x: u16,
        y: u16,
        _screen: Screen,
        _con: &AppContext,
    ) -> Result<CmdResult, ProgramError> {
        if y >= self.preview_area.top && y < self.preview_area.top + self.preview_area.height {
            let y = y - self.preview_area.top;
            self.mut_preview().try_select_y(y);
        }
        Ok(CmdResult::Keep)
    }

    fn display(
        &mut self,
        w: &mut W,
        disc: &DisplayContext,
    ) -> Result<(), ProgramError> {
        let state_area = &disc.state_area;
        if state_area.height < 3 {
            warn!("area too small for preview");
            return Ok(());
        }
        let mut preview_area = state_area.clone();
        preview_area.height -= 1;
        preview_area.top += 1;
        if preview_area != self.preview_area {
            self.dirty = true;
            self.preview_area = preview_area;
        }
        if self.dirty {
            disc.panel_skin.styles.default.queue_bg(w)?;
            disc.screen.clear_area_to_right(w, state_area)?;
            self.dirty = false;
        }
        let styles = &disc.panel_skin.styles;
        w.queue(cursor::MoveTo(state_area.left, 0))?;
        let mut cw = CropWriter::new(w, state_area.width as usize);
        if let Some(git_status) = self.source_git_status {
            cw.queue_char(styles.git_status_style(git_status), git_status.letter())?;
            cw.queue_char(&styles.preview_title, ' ')?;
        }
        let file_name = self
            .source_path
            .file_name()
            .map(|n| sanitize_display_name(n.to_string_lossy()))
            .unwrap_or(Cow::Borrowed("???"));
        cw.queue_str(&styles.preview_title, &file_name)?;
        let info_area = Area::new(
            state_area.left + state_area.width - cw.allowed as u16,
            state_area.top,
            cw.allowed as u16,
            1,
        );
        cw.fill(&styles.preview_title, &SPACE_FILLING)?;
        let preview = self.filtered_preview.as_mut().unwrap_or(&mut self.preview);
        preview.display_info(w, disc.screen, disc.panel_skin, &info_area)?;
        if let Err(err) = preview.display(w, disc, &self.preview_area) {
            warn!("error while displaying file: {:?}", err);
            if preview.get_mode().is_some() {
                // means it's not an error already
                if let ProgramError::Io { source } = err {
                    // we mutate the preview to Preview::IOError
                    self.preview = Preview::IoError(source);
                    return self.display(w, disc);
                }
            }
            return Err(err);
        }
        Ok(())
    }

    fn no_verb_status(
        &self,
        sc: &StatusContext,
    ) -> Status {
        let mut ssb = sc.con.standard_status.builder(
            PanelStateType::Preview,
            self.no_opt_selection(),
            sc.width,
        );
        ssb.has_previous_state = sc.has_previous_state;
        ssb.is_filtered = self.filtered_preview.is_some();
        ssb.has_removed_pattern = self.removed_pattern.is_some();
        ssb.preview_is_diff = self.vis_preview().get_mode() == Some(PreviewMode::Diff);
        ssb.preview_from_diff = self.left_diff;
        ssb.status()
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
        let con = &cc.app.con;
        match internal_exec.internal {
            Internal::back => {
                if self.filtered_preview.is_some() {
                    self.on_pattern(InputPattern::none(), app_state, con)
                } else {
                    Ok(CmdResult::PopState)
                }
            }
            Internal::copy_line => {
                #[cfg(not(feature = "clipboard"))]
                {
                    Ok(CmdResult::error(
                        "Clipboard feature not enabled at compilation",
                    ))
                }
                #[cfg(feature = "clipboard")]
                {
                    Ok(match self.mut_preview().get_selected_line() {
                        Some(line) => match terminal_clipboard::set_string(line) {
                            Ok(()) => CmdResult::Keep,
                            Err(_) => CmdResult::error("Clipboard error while copying path"),
                        },
                        None => CmdResult::error("No selected line in preview"),
                    })
                }
            }
            Internal::line_down => {
                let count = get_arg(input_invocation, internal_exec, 1);
                self.mut_preview().move_selection(count, true);
                Ok(CmdResult::Keep)
            }
            Internal::line_up => {
                let count = get_arg(input_invocation, internal_exec, 1);
                self.mut_preview().move_selection(-count, true);
                Ok(CmdResult::Keep)
            }
            Internal::line_down_no_cycle => {
                let count = get_arg(input_invocation, internal_exec, 1);
                self.mut_preview().move_selection(count, false);
                Ok(CmdResult::Keep)
            }
            Internal::line_up_no_cycle => {
                let count = get_arg(input_invocation, internal_exec, 1);
                self.mut_preview().move_selection(-count, false);
                Ok(CmdResult::Keep)
            }
            Internal::page_down => {
                self.mut_preview().try_scroll(ScrollCommand::Pages(1));
                Ok(CmdResult::Keep)
            }
            Internal::page_up => {
                self.mut_preview().try_scroll(ScrollCommand::Pages(-1));
                Ok(CmdResult::Keep)
            }
            //Internal::restore_pattern => {
            //    debug!("restore_pattern");
            //    self.pending_pattern = self.removed_pattern.take();
            //    Ok(CmdResult::Keep)
            //}
            Internal::panel_left if self.removed_pattern.is_some() => {
                self.pending_pattern = self.removed_pattern.take();
                Ok(CmdResult::Keep)
            }
            Internal::panel_left_no_open if self.removed_pattern.is_some() => {
                self.pending_pattern = self.removed_pattern.take();
                Ok(CmdResult::Keep)
            }
            Internal::panel_left | Internal::panel_left_no_open if self.left_diff => {
                // back to the diff, on the hunk of the selected line
                let line_number = self.preview.get_selected_line_number();
                self.preview = Preview::diff(self.preview_path(), &self.comparison_base, con);
                if let Some(number) = line_number {
                    self.preview.try_select_line_number(number);
                }
                self.left_diff = false;
                Ok(CmdResult::Keep)
            }
            Internal::panel_right if self.filtered_preview.is_some() => {
                self.on_pattern(InputPattern::none(), app_state, con)
            }
            Internal::panel_right_no_open if self.filtered_preview.is_some() => {
                self.on_pattern(InputPattern::none(), app_state, con)
            }
            Internal::panel_right | Internal::panel_right_no_open
                if self.preview.get_mode() == Some(PreviewMode::Diff) =>
            {
                // dive into the file, at the selected line
                let line_number = self.preview.get_selected_line_number();
                self.preview = Preview::unfiltered_text(
                    self.preview_path(),
                    self.preview_git_status(),
                    &self.comparison_base,
                    con,
                );
                if let Some(number) = line_number {
                    self.preview.try_select_line_number(number);
                }
                self.left_diff = true;
                Ok(CmdResult::Keep)
            }
            Internal::select_first => {
                self.mut_preview().select_first();
                Ok(CmdResult::Keep)
            }
            Internal::select_last => {
                self.mut_preview().select_last();
                Ok(CmdResult::Keep)
            }
            Internal::previous_match => {
                self.mut_preview().previous_match();
                Ok(CmdResult::Keep)
            }
            Internal::next_match => {
                self.mut_preview().next_match();
                Ok(CmdResult::Keep)
            }
            Internal::preview_auto => Ok(self.set_auto_mode(con)),
            Internal::preview_image => self.set_mode(PreviewMode::Image, con),
            Internal::preview_text => self.set_mode(PreviewMode::Text, con),
            Internal::preview_tty => self.set_mode(PreviewMode::Tty, con),
            Internal::preview_binary => self.set_mode(PreviewMode::Hex, con),
            Internal::preview_diff => self.set_mode(PreviewMode::Diff, con),
            _ => self.on_internal_generic(
                w,
                invocation_parser,
                internal_exec,
                input_invocation,
                trigger_type,
                app_state,
                cc,
            ),
        }
    }

    fn get_flags(&self) -> Vec<Flag> {
        vec![]
    }

    fn get_starting_input(&self) -> String {
        if let Some(preview) = &self.filtered_preview {
            preview.pattern().raw
        } else {
            self.pending_pattern.raw.clone()
        }
    }
}
