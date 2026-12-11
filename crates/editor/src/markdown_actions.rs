use super::*;

impl Editor {
    pub fn toggle_markdown_block_quote(
        &mut self,
        _: &ToggleBlockQuote,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.manipulate_mutable_lines_in_markdown(window, cx, |lines| {
            let all_lines_quoted = lines.iter().all(|line| line.starts_with('>'));

            for line in lines.iter_mut() {
                let stripped_line = match line.strip_prefix("> ").or_else(|| line.strip_prefix('>'))
                {
                    Some(rest) => rest.to_string(),
                    None => line.to_string(),
                };

                *line = if all_lines_quoted {
                    Cow::Owned(stripped_line)
                } else if stripped_line.trim().is_empty() {
                    Cow::Borrowed(">")
                } else {
                    Cow::Owned(format!("> {stripped_line}"))
                };
            }
        });
    }

    pub fn toggle_markdown_bold(
        &mut self,
        _: &ToggleBold,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_markdown_emphasis("**", window, cx);
    }

    pub fn toggle_markdown_italic(
        &mut self,
        _: &ToggleItalic,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_markdown_emphasis("_", window, cx);
    }

    /// Wraps every selection in `marker`. If every selection is already wrapped
    /// (the markers are either the selection's own ends or right outside it),
    /// removes the markers instead. The selections keep covering the same text.
    fn toggle_markdown_emphasis(
        &mut self,
        marker: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only(cx) || !self.is_in_markdown_language(cx) {
            return;
        }

        let display_snapshot = self.display_snapshot(cx);
        let snapshot = &display_snapshot.buffer;
        let selections = self.selections.all::<MultiBufferOffset>(&display_snapshot);
        let marker_length = marker.len();

        let wrapped_marker_ranges = selections
            .iter()
            .map(|selection| {
                let start = selection.start;
                let end = selection.end;
                let markers_inside = end.0 >= start.0 + 2 * marker_length
                    && snapshot.contains_str_at(start, marker)
                    && snapshot.contains_str_at(end.saturating_sub_usize(marker_length), marker);
                if markers_inside {
                    return Some((
                        start..start + marker_length,
                        end.saturating_sub_usize(marker_length)..end,
                    ));
                }
                let opening_start = start.saturating_sub_usize(marker_length);
                let closing_end = end + marker_length;
                // In `snake_case_name`, the underscores around `case` aren't emphasis markers.
                let is_word_character = |character: Option<char>| {
                    character.is_some_and(|c| c.is_alphanumeric() || c == '_')
                };
                let markers_outside = start.0 >= marker_length
                    && snapshot.contains_str_at(opening_start, marker)
                    && snapshot.contains_str_at(end, marker)
                    && !is_word_character(snapshot.reversed_chars_at(opening_start).next())
                    && !is_word_character(snapshot.chars_at(closing_end).next());
                markers_outside.then(|| (opening_start..start, end..closing_end))
            })
            .collect::<Option<Vec<_>>>();

        let mut edits = Vec::with_capacity(selections.len() * 2);
        let mut inner_ranges = Vec::with_capacity(selections.len());
        match wrapped_marker_ranges {
            Some(marker_ranges) => {
                for (opening, closing) in marker_ranges {
                    inner_ranges.push((
                        snapshot.anchor_after(opening.end),
                        snapshot.anchor_before(closing.start),
                    ));
                    edits.push((opening, String::new()));
                    edits.push((closing, String::new()));
                }
            }
            None => {
                for selection in &selections {
                    // The anchors end up inside the markers once they are inserted.
                    let start = snapshot.anchor_after(selection.start);
                    let end = snapshot.anchor_before(selection.end);
                    inner_ranges.push((start, end));
                    edits.push((selection.start..selection.start, marker.to_string()));
                    edits.push((selection.end..selection.end, marker.to_string()));
                }
            }
        }

        self.transact(window, cx, |this, window, cx| {
            let snapshot = this.buffer.update(cx, |buffer, cx| {
                buffer.edit(edits, None, cx);
                buffer.snapshot(cx)
            });
            let new_selections = inner_ranges
                .into_iter()
                .map(|(start, end)| {
                    let start = start.to_offset(&snapshot);
                    let end = end.to_offset(&snapshot);
                    // An empty selection that was wrapped keeps the cursor between the markers.
                    if start > end {
                        end + marker_length..end + marker_length
                    } else {
                        start..end
                    }
                })
                .collect::<Vec<_>>();
            this.change_selections(Default::default(), window, cx, |selections| {
                selections.select_ranges(new_selections);
            });
        });
    }

    fn manipulate_mutable_lines_in_markdown<Fn>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        callback: Fn,
    ) where
        Fn: FnMut(&mut Vec<Cow<'_, str>>),
    {
        if !self.is_in_markdown_language(cx) {
            return;
        }

        self.manipulate_mutable_lines(window, cx, callback);
    }

    fn is_in_markdown_language(&self, cx: &mut App) -> bool {
        let snapshot = self.buffer.read(cx).snapshot(cx);
        let head = self
            .selections
            .newest::<MultiBufferOffset>(&self.display_snapshot(cx))
            .head();
        snapshot
            .language_at(head)
            .is_some_and(|language| language.name() == "Markdown")
    }
}
