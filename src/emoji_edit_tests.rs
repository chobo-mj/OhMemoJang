//! Exercise the actual egui editor with the scalar offsets used by the memo format.
use eframe::egui::{self, text::CCursor, Event, ImeEvent, Key, Modifiers, TextBuffer};

#[test]
fn deletion_and_limited_paste_keep_user_perceived_characters_whole() {
    for cluster in ["👩🏽‍💻", "👍🏿", "❤️", "🇰🇷", "👨‍👩‍👧‍👦", "1️⃣", "가", "가", "a\u{301}"]
    {
        let n = cluster.chars().count();
        for backward in [false, true] {
            let mut text = format!("앞{cluster}뒤");
            let cursor = if backward {
                text.delete_previous_char(CCursor::new(1 + n))
            } else {
                text.delete_next_char(CCursor::new(1))
            };
            assert_eq!(text, "앞뒤", "{cluster} backward={backward}");
            assert_eq!(cursor.index, 1);
        }
        let mut text = String::new();
        let mut caret = CCursor::new(0);
        text.insert_text_at(&mut caret, &format!("A{cluster}"), n);
        assert_eq!(text, "A");
        assert_eq!(caret.index, 1);
    }
    let mut flags = "🇰🇷🇯🇵🇨🇦".to_owned();
    flags.delete_next_char(CCursor::new(2));
    assert_eq!(flags, "🇰🇷🇨🇦");
}

fn edit(
    ctx: &egui::Context,
    text: &mut String,
    events: Vec<Event>,
) -> egui::text_edit::TextEditOutput {
    let mut out = None;
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let id = egui::Id::new("emoji-test");
            ui.memory_mut(|m| m.request_focus(id));
            out = Some(egui::TextEdit::multiline(text).id(id).show(ui));
        });
    });
    out.unwrap()
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn arrow_shift_cut_and_korean_preedit_next_to_emoji() {
    let ctx = egui::Context::default();
    ctx.set_os(egui::os::OperatingSystem::Windows);
    let mut text = "일👩🏽‍💻".to_owned();
    edit(&ctx, &mut text, vec![]);
    let range =
        |out: egui::text_edit::TextEditOutput| out.cursor_range.unwrap().as_sorted_char_range();
    let left = key(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(range(edit(&ctx, &mut text, vec![left.clone()])), 1..1);
    let compose = [
        ImeEvent::Enabled,
        ImeEvent::Preedit("ㅎ".into()),
        ImeEvent::Preedit("한".into()),
        ImeEvent::Commit("한".into()),
        ImeEvent::Disabled,
    ];
    edit(
        &ctx,
        &mut text,
        compose.into_iter().map(Event::Ime).collect(),
    );
    assert_eq!(text, "일한👩🏽‍💻");
    let right = key(Key::ArrowRight, Modifiers::SHIFT);
    assert_eq!(range(edit(&ctx, &mut text, vec![right])), 2..6);
    edit(&ctx, &mut text, vec![Event::Cut]);
    assert_eq!(text, "일한");
    edit(&ctx, &mut text, vec![Event::Paste("🇰🇷❤️".into())]);
    edit(
        &ctx,
        &mut text,
        vec![left, key(Key::Backspace, Modifiers::NONE)],
    );
    assert_eq!(text, "일한❤️");
    edit(&ctx, &mut text, vec![key(Key::Delete, Modifiers::NONE)]);
    assert_eq!(text, "일한");
}

#[test]
fn word_shortcuts_do_not_split_number_keycaps() {
    let ctx = egui::Context::default();
    let mut text = "A1️⃣!".to_owned();
    edit(&ctx, &mut text, vec![]);
    let out = edit(&ctx, &mut text, vec![key(Key::ArrowLeft, Modifiers::CTRL)]);
    assert_eq!(out.cursor_range.unwrap().primary.ccursor.index, 1);
    edit(&ctx, &mut text, vec![key(Key::Home, Modifiers::NONE)]);
    let out = edit(&ctx, &mut text, vec![key(Key::ArrowRight, Modifiers::CTRL)]);
    assert_eq!(out.cursor_range.unwrap().primary.ccursor.index, 4);
    edit(
        &ctx,
        &mut text,
        vec![
            key(Key::End, Modifiers::NONE),
            key(Key::Backspace, Modifiers::CTRL),
        ],
    );
    assert_eq!(text, "A");
}

#[test]
fn separately_delivered_win_period_scalars_stay_before_an_existing_emoji() {
    for (input, existing) in [("👩🏽‍💻", "😀"), ("🇰🇷", "🇨🇦"), ("👨‍👩‍👧‍👦", "🖐🏽")]
    {
        let ctx = egui::Context::default();
        let mut text = format!("앞{existing}뒤");
        edit(&ctx, &mut text, vec![]);
        let left = key(Key::ArrowLeft, Modifiers::NONE);
        edit(&ctx, &mut text, vec![left.clone(), left]);
        for scalar in input.chars() {
            edit(&ctx, &mut text, vec![Event::Text(scalar.to_string())]);
        }
        assert_eq!(text, format!("앞{input}{existing}뒤"));
        edit(&ctx, &mut text, vec![key(Key::Backspace, Modifiers::NONE)]);
        assert_eq!(text, format!("앞{existing}뒤"));
    }
}

#[test]
fn double_click_on_either_half_selects_only_the_emoji_next_to_korean() {
    for (fraction, scale) in [(0.25, 0), (0.75, 0), (0.25, 100), (0.75, 150)] {
        let ctx = egui::Context::default();
        ctx.set_emoji_scale(scale);
        let mut text = "앞👩🏽‍💻뒤".to_owned();
        let out = edit(&ctx, &mut text, vec![]);
        let point = |at| {
            out.galley_pos
                + out
                    .galley
                    .pos_from_ccursor(CCursor::new(at))
                    .center()
                    .to_vec2()
        };
        let pos = point(1).lerp(point(5), fraction);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for click in 0..2 {
            edit(
                &ctx,
                &mut text,
                vec![Event::PointerMoved(pos), button(true)],
            );
            let out = edit(&ctx, &mut text, vec![button(false)]);
            let range = out.cursor_range.unwrap().as_sorted_char_range();
            if click == 0 {
                let stop = if fraction < 0.5 { 1 } else { 5 };
                assert_eq!(range, stop..stop);
            } else {
                assert_eq!(range, 1..5);
            }
        }
        edit(&ctx, &mut text, vec![Event::Text("😀".into())]);
        assert_eq!(text, "앞😀뒤");
    }
}
