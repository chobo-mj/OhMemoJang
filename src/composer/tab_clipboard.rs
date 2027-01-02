//! The clipboard owns the public HTML/text. A private snapshot in the same
//! egui context preserves editable tables, pictures and spans between windows.
use super::*;
use crate::table_edit::{html_escape, table_html};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{fmt::Write, sync::Arc};

#[derive(Clone)]
struct Copied {
    sequence: u32,
    tab: Arc<Tab>,
}

fn clipboard_id() -> Id {
    Id::new("copied-memo-tab")
}

fn current(ctx: &egui::Context) -> Option<Arc<Tab>> {
    let copy = ctx.data(|d| d.get_temp::<Copied>(clipboard_id()))?;
    #[cfg(all(windows, not(test)))]
    // SAFETY: the Windows sequence number is read without opening the clipboard.
    let now = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    #[cfg(any(not(windows), test))]
    let now = copy.sequence;
    if now != copy.sequence {
        ctx.data_mut(|d| d.remove::<Copied>(clipboard_id()));
        return None;
    }
    Some(copy.tab)
}

fn style(f: &Format) -> String {
    let mut css = String::new();
    if f.bold {
        css.push_str("font-weight:bold;");
    }
    if f.italic {
        css.push_str("font-style:italic;");
    }
    if f.underline || f.strike {
        css.push_str("text-decoration:");
        if f.underline {
            css.push_str("underline ");
        }
        if f.strike {
            css.push_str("line-through");
        }
        css.push(';');
    }
    if f.size_pt > 0 {
        let _ = write!(css, "font-size:{}pt;", f.size_pt);
    }
    for (key, color) in [
        ("color", TEXT_COLORS.get(f.color as usize)),
        ("background-color", HIGHLIGHTS.get(f.highlight as usize)),
    ] {
        if let Some((_, c)) = color.filter(|(_, c)| c.a() > 0) {
            let _ = write!(css, "{key}:#{:02x}{:02x}{:02x};", c.r(), c.g(), c.b());
        }
    }
    css
}

fn append_block(b: &Block, html: &mut String, text: &mut String) -> bool {
    match b {
        Block::Table(t) => {
            html.push_str(&table_html(t));
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&t.tsv());
            text.push('\n');
        }
        Block::Picture(p) => {
            let label = if p.name.trim().is_empty() {
                "그림"
            } else {
                p.name.as_str()
            };
            let _ = write!(text, "[{label}]");
            if let Some(bytes) = p.gif.clone().or_else(|| {
                if !p.file.ends_with(".gif") {
                    return None;
                }
                gif::read(&crate::storage::find_image(&p.file)?).map(Arc::from)
            }) {
                let _ = write!(
                    html,
                    "<img alt=\"{}\" src=\"data:image/gif;base64,",
                    html_escape(label)
                );
                STANDARD.encode_string(&*bytes, html);
                html.push_str("\">");
                return true;
            }
            let Ok(bytes) = crate::content_collections::picture_png(p) else {
                let _ = write!(html, "[{}]", html_escape(label));
                return false;
            };
            let _ = write!(
                html,
                "<img alt=\"{}\" src=\"data:image/png;base64,",
                html_escape(label)
            );
            STANDARD.encode_string(bytes, html);
            html.push_str("\">");
        }
    }
    true
}

fn export(tab: &Tab, font: &str, size: f32) -> (String, String, bool) {
    let family = if font.is_empty() {
        String::new()
    } else {
        format!(
            "font-family:'{}';",
            html_escape(&font.replace(['\'', ';', '\\'], ""))
        )
    };
    let mut html = format!(
        "<div style=\"white-space:pre-wrap;{family}font-size:{:.1}pt;\">",
        size * 0.75
    );
    let mut text = String::new();
    let mut complete = true;
    let winners = winning_spans(&tab.spans, tab.body.chars().count());
    let mut current = u32::MAX;
    for (ch, idx) in tab.body.chars().zip(winners) {
        let block = if picture_id(ch).is_some() {
            tab.blocks.iter().find(|b| b.marker() == Some(ch))
        } else {
            None
        };
        if idx != current || block.is_some() {
            if current != u32::MAX {
                html.push_str("</span>");
            }
            current = u32::MAX;
            if let Some(block) = block {
                complete &= append_block(block, &mut html, &mut text);
                continue;
            }
            if let Some(span) = tab.spans.get(idx as usize) {
                let _ = write!(html, "<span style=\"{}\">", style(&span.format));
                current = idx;
            }
        }
        text.push(ch);
        match ch {
            '\n' => html.push_str("<br>"),
            '\r' => {}
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '&' => html.push_str("&amp;"),
            _ => html.push(ch),
        }
    }
    if current != u32::MAX {
        html.push_str("</span>");
    }
    for b in tab.blocks.iter().filter(|b| b.marker().is_none()) {
        complete &= append_block(b, &mut html, &mut text);
    }
    html.push_str("</div>");
    (html, text, complete)
}

fn copy(ui: &egui::Ui, doc: &mut Document, index: usize) {
    doc.leave_cells(ui.input(|v| v.time));
    let mut tab = doc.tabs[index].clone();
    tab.blocks.retain(|b| doc.tabs[index].shows(b));
    let (html, text, complete) = export(&tab, &doc.font_name, doc.font_size);
    if put_on_clipboard(Some(html), text).is_err() {
        doc.status = "클립보드가 사용 중이에요. 다시 복사해 주세요.".into();
        return;
    }
    let sequence = *crate::clipboard_copy::LAST_WRITE
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            clipboard_id(),
            Copied {
                sequence,
                tab: Arc::new(tab),
            },
        )
    });
    doc.status = if complete {
        "탭을 복사했어요"
    } else {
        "탭을 복사했지만 일부 그림을 외부로 내보내지 못했어요"
    }
    .into();
}

impl Document {
    pub(crate) fn copy_tab_at(&mut self, slot: usize, source: &Tab, now: f64) {
        let doc = self;
        doc.leave_cells(now);
        let mut tab = source.clone();
        let mut suffix = 2;
        while doc.tabs.iter().any(|t| t.title == tab.title) {
            tab.title = format!("{} {suffix}", source.title);
            suffix += 1;
        }
        for block in &mut tab.blocks {
            match block {
                Block::Table(t) => t.instance = new_block_instance(),
                Block::Picture(p) => *p = p.duplicate(),
            }
        }
        tab.hidden = false;
        doc.import_tabs(slot, vec![tab]);
        doc.select_after_transfer(slot);
    }
}

pub(super) fn menu(ui: &mut egui::Ui, doc: &mut Document, index: usize) {
    if ui.button("탭 복사").clicked() {
        copy(ui, doc, index);
        ui.close_menu();
    }
    let copied = current(ui.ctx());
    if ui
        .add_enabled(copied.is_some(), egui::Button::new("탭 붙여넣기"))
        .on_disabled_hover_text("먼저 복사할 탭에서 ‘탭 복사’를 선택하세요")
        .clicked()
    {
        if let Some(tab) = copied {
            doc.copy_tab_at(index + 1, &tab, ui.input(|v| v.time));
            doc.status = "새 탭으로 붙여넣었어요".into();
        }
        ui.close_menu();
    }
    ui.separator();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_export_preserves_order_escaping_and_plain_fallback() {
        let mut tab = Tab::new("테스트".into());
        tab.body = "가👍&<\n끝".into();
        tab.spans.push(Span {
            range: 0..2,
            format: Format {
                bold: true,
                underline: true,
                highlight: 1,
                ..Default::default()
            },
        });
        tab.insert_table(5..5, Table::new(1, 2));
        tab.insert_picture(
            4..4,
            Picture::from_rgba(0, "그림".into(), vec![200; 4], [1, 1], 1., true),
        );
        let (html, text, ok) = export(&tab, "주아", 16.);
        assert!(ok && html.contains("font-weight:bold") && html.contains("background-color:#"));
        assert!(html.contains("가👍</span>&amp;&lt;"));
        assert!(html.find("data:image/png;base64,").unwrap() < html.find("<table").unwrap());
        assert!(text.starts_with("가👍&<[그림]") && text.ends_with('끝'));
    }
    #[test]
    fn paste_keeps_original_and_allocates_independent_ids_and_names() {
        let mut source = Tab::new("자료".into());
        source.insert_table(0..0, Table::new(1, 1));
        let mut doc = Document::default();
        for i in 0..3 {
            doc.copy_tab_at(i + 1, &source, 1.);
        }
        assert_eq!(
            doc.tabs
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["본문", "자료", "자료 2", "자료 3"]
        );
        assert_eq!(doc.active, 3);
        assert_ne!(doc.tabs[1].id, doc.tabs[2].id);
        assert_ne!(
            doc.tabs[1].blocks[0].identity(),
            doc.tabs[2].blocks[0].identity()
        );
    }
}
