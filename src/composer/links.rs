//! Web addresses are opened where they stand in the text: Ctrl+click where
//! it can be written, a plain click where it can only be read.
use super::*;

/// The address drawn at `at`, a place in the galley.
pub(super) fn under(galley: &egui::Galley, at: Vec2) -> Option<String> {
    if !galley.job.text.contains("://") {
        return None;
    }
    let mut before = 0;
    for row in &galley.rows {
        if row.rect.y_range().contains(at.y) {
            if at.x >= row.rect.right() {
                return None;
            }
            // Letters are placed on whole pixels: there can be gaps.
            let column = row.glyphs.iter().rposition(|g| g.pos.x <= at.x)?;
            if row.glyphs[column].chr.is_whitespace() {
                return None;
            }
            return url_at(&galley.job.text, before + column);
        }
        before += row.char_count_including_newline();
    }
    None
}

/// Lets the address under the mouse be opened. `write`: the text can be
/// written, a plain click is for the caret.
pub(super) fn open_under_mouse(
    ui: &egui::Ui,
    response: &egui::Response,
    galley: &egui::Galley,
    origin: egui::Pos2,
    write: bool,
) {
    if !response.hovered() {
        return;
    }
    let Some(mouse) = response.hover_pos() else {
        return;
    };
    let Some(url) = under(galley, mouse - origin) else {
        return;
    };
    let ready = !write || ui.input(|i| i.modifiers.command);
    if ready {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if response.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
        }
    }
    let tip = |ui: &mut egui::Ui| {
        ui.label(short(&url, 60));
        if write {
            crate::ui::caption(ui, "Ctrl+클릭으로 열기");
        }
    };
    if write && ready {
        let id = response.id.with("link_tip");
        egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), id, tip);
    } else {
        response.clone().on_hover_ui_at_pointer(tip);
    }
}

/// Text that is only read: its addresses open with a click, and a right
/// click on one [`offer`]s it to the label's own menu.
pub(super) fn label(ui: &mut egui::Ui, job: LayoutJob) -> egui::Response {
    let label = egui::Label::new(job).selectable(true);
    let (at, galley, response) = label.layout_in_ui(ui);
    if ui.is_rect_visible(response.rect) {
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &response,
            at,
            galley.clone(),
            ui.visuals().text_color(),
            Stroke::NONE,
        );
    }
    open_under_mouse(ui, &response, &galley, at, false);
    if response.secondary_clicked() {
        let mouse = response.interact_pointer_pos();
        offer(ui, response.id, mouse.and_then(|p| under(&galley, p - at)));
    }
    response
}

/// Keeps the address the menu of `owner` is opened on.
pub(super) fn offer(ui: &egui::Ui, owner: Id, link: Option<String>) {
    ui.data_mut(|d| d.insert_temp(owner.with("menu_link"), link));
}

/// The entries for that address. True once it was copied.
pub(super) fn menu(ui: &mut egui::Ui, owner: Id) -> bool {
    let link = ui.data(|d| d.get_temp::<Option<String>>(owner.with("menu_link")));
    let Some(url) = link.flatten() else {
        return false;
    };
    if ui.button("링크 열기").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
        ui.close_menu();
    }
    let copy = ui.button("링크 주소 복사").clicked();
    if copy {
        ui.ctx().copy_text(url);
        ui.close_menu();
    }
    ui.separator();
    copy
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.com/a";

    /// Runs frames of an editor and gives back the addresses that opened.
    fn opened(
        text: &str,
        write: bool,
        at: egui::Pos2,
        modifiers: Modifiers,
    ) -> (Vec<String>, egui::CursorIcon, String) {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let mut body = text.to_owned();
        doc.tabs[0].body = body.clone();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let mut found = vec![];
        let mut cursor = Default::default();
        let mut drawn = String::new();
        for (n, events) in [
            vec![],
            vec![egui::Event::PointerMoved(at)],
            // The tooltip finds its size.
            vec![],
            vec![],
            vec![button(true)],
            vec![button(false)],
        ]
        .into_iter()
        .enumerate()
        {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(500., 300.),
                )),
                time: Some(n as f64 * 0.05),
                modifiers,
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if write {
                        content(ui, &mut body, &mut doc, "links");
                    } else {
                        view(ui, &body, &doc, "links");
                    }
                });
            });
            if n == 3 {
                cursor = out.platform_output.cursor_icon;
            }
            for command in out.platform_output.commands {
                if let egui::OutputCommand::OpenUrl(open) = command {
                    found.push(open.url);
                }
            }
            drawn.clear();
            for shape in out.shapes {
                if let egui::Shape::Text(t) = shape.shape {
                    drawn.push_str(t.galley.text());
                    drawn.push('|');
                }
            }
        }
        (found, cursor, drawn)
    }

    #[test]
    fn a_link_is_opened_where_it_stands_and_adds_no_row() {
        let text = format!("{URL} 뒤\n다음 줄");
        let on = egui::pos2(60., 20.);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let (open, cursor, drawn) = opened(&text, true, on, ctrl);
        assert_eq!(open, [URL]);
        assert_eq!(cursor, egui::CursorIcon::PointingHand);
        assert!(drawn.contains("Ctrl+클릭"), "{drawn}");
        // A plain click only sets the caret.
        let (open, cursor, drawn) = opened(&text, true, on, Modifiers::NONE);
        assert!(open.is_empty());
        assert_eq!(cursor, egui::CursorIcon::Text);
        assert_eq!(drawn.matches(URL).count(), 1, "{drawn}");
        // Beside the address, and on the next line, there is nothing to open.
        for beside in [egui::pos2(400., 20.), egui::pos2(30., 40.)] {
            assert!(opened(&text, true, beside, ctrl).0.is_empty());
        }
    }

    #[test]
    fn a_link_in_text_that_is_only_read_opens_with_a_click() {
        let text = format!("{URL} 뒤");
        let (open, cursor, drawn) = opened(&text, false, egui::pos2(60., 15.), Modifiers::NONE);
        assert_eq!(open, [URL]);
        assert_eq!(cursor, egui::CursorIcon::PointingHand);
        assert_eq!(drawn.matches(URL).count(), 1, "{drawn}");
        assert!(opened(&text, false, egui::pos2(400., 15.), Modifiers::NONE)
            .0
            .is_empty());
    }
}
