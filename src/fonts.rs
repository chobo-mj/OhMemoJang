//! Windows names are stored in documents, never file paths or picker indices.
use eframe::egui;
use memmap2::Mmap;
use std::{collections::BTreeMap, path::PathBuf, sync::OnceLock};
use ttf_parser::{name_id, Face};

const BUNDLED: &[(&str, &[u8])] = &[
    (
        "고운돋움",
        include_bytes!("../assets/fonts/GowunDodum-Regular.ttf"),
    ),
    (
        "개구쟁이",
        include_bytes!("../assets/fonts/Gaegu-Regular.ttf"),
    ),
    (
        "감자꽃",
        include_bytes!("../assets/fonts/GamjaFlower-Regular.ttf"),
    ),
    ("주아", include_bytes!("../assets/fonts/Jua-Regular.ttf")),
    (
        "하이멜로디",
        include_bytes!("../assets/fonts/HiMelody-Regular.ttf"),
    ),
];

// Several old picker labels differ from a file's internal family name.
// Keep them loadable, without creating duplicate aliases in the menu.
const LEGACY: &[(&str, &str)] = &[
    ("휴먼매직체", "HMKMMAG.TTF"),
    ("새굴림", "NGULIM.TTF"),
    ("HY중고딕", "H2GTRM.TTF"),
    ("HY견고딕", "H2GTRE.TTF"),
    ("HY신명조", "H2MJSM.TTF"),
    ("HY궁서B", "H2GSRB.TTF"),
    ("HY헤드라인M", "H2HDRM.TTF"),
    ("휴먼둥근헤드라인", "HMKMRHD.TTF"),
    ("휴먼아미체", "HMKMAMI.TTF"),
    ("휴먼편지체", "HMFMPYUN.TTF"),
    ("Noto Sans KR", "NotoSansKR-VF.ttf"),
];

#[derive(Clone, Copy)]
struct Entry {
    file: usize,
    index: u32,
    rank: (bool, u16),
}

#[derive(Default)]
struct Catalog {
    // Keep the read handle (with no write sharing) for the map's whole life.
    files: Vec<(Mmap, std::fs::File)>,
    regular: BTreeMap<String, Entry>,
    bold: BTreeMap<String, Entry>,
    aliases: BTreeMap<String, Entry>,
}

fn family_name(face: &Face<'_>) -> Option<String> {
    // Windows uses name ID 1 for a family, including separately selectable
    // families like "Arial Narrow". Prefer Korean, then English, on any OS.
    face.names()
        .into_iter()
        .filter(|n| n.name_id == name_id::FAMILY)
        .filter_map(|n| {
            let rank = match n.language_id & 0x3ff {
                0x12 => 0,
                9 => 1,
                _ => 2,
            };
            let name = n.to_string()?.trim().to_owned();
            (!name.is_empty() && !name.chars().any(char::is_control)).then_some((rank, name))
        })
        .min()
        .map(|(_, name)| name)
}

fn consider(map: &mut BTreeMap<String, Entry>, name: String, entry: Entry) {
    let best = map.entry(name).or_insert(entry);
    if entry.rank < best.rank {
        *best = entry;
    }
}

impl Catalog {
    fn discover() -> Self {
        let mut catalog = Self::default();
        if !cfg!(windows) {
            return catalog;
        }
        let mut paths = Vec::new();
        for var in ["SystemRoot", "LOCALAPPDATA"] {
            let Some(base) = std::env::var_os(var) else {
                continue;
            };
            let folder = PathBuf::from(base).join(if var == "SystemRoot" {
                "Fonts"
            } else {
                "Microsoft/Windows/Fonts"
            });
            paths.extend(
                std::fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|item| item.path()),
            );
        }
        paths.sort();
        for path in paths {
            let ext = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "ttf" | "ttc" | "otf" | "otc") {
                continue;
            }
            let mut options = std::fs::File::options();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
                options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
            }
            let Ok(handle) = options.open(&path) else {
                continue;
            };
            // SAFETY: Windows only. The handle denies writers for the entire
            // mapping lifetime, while still allowing replacement by rename.
            let Ok(map) = (unsafe { Mmap::map(&handle) }) else {
                continue;
            };
            let filename = path.file_name().unwrap_or_default().to_string_lossy();
            let file = catalog.files.len();
            let count = ttf_parser::fonts_in_collection(&map).unwrap_or(1);
            let mut used = false;
            for index in 0..count.min(4096) {
                let Ok(face) = Face::parse(&map, index) else {
                    continue;
                };
                if face.tables().cmap.is_none()
                    || (face.tables().glyf.is_none() && face.tables().cff.is_none())
                    || face.ascender() <= face.descender()
                {
                    continue;
                }
                let Some(name) = family_name(&face) else {
                    continue;
                };
                let weight = face.weight().to_number();
                let mut entry = Entry {
                    file,
                    index,
                    rank: (face.is_italic(), weight.abs_diff(400)),
                };
                consider(&mut catalog.regular, name.clone(), entry);
                if index == 0 {
                    for &(alias, old_file) in LEGACY {
                        if filename.eq_ignore_ascii_case(old_file) {
                            catalog.aliases.insert(alias.to_string(), entry);
                        }
                    }
                }
                if face.is_bold() || weight >= 600 {
                    entry.rank.1 = weight.abs_diff(700);
                    consider(&mut catalog.bold, name, entry);
                }
                used = true;
            }
            if used {
                catalog.files.push((map, handle));
            }
        }
        catalog
    }

    fn data(&'static self, entry: Entry) -> egui::FontData {
        let mut data = egui::FontData::from_static(&self.files[entry.file].0);
        data.index = entry.index;
        data
    }
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::discover)
}

pub fn choices() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<_> = catalog().regular.keys().cloned().collect();
        names.extend(BUNDLED.iter().map(|&(name, _)| name.to_owned()));
        names.sort_by_cached_key(|name| {
            let priority = if name == "맑은 고딕" {
                0
            } else if BUNDLED.iter().any(|&(n, _)| name == n) {
                1
            } else if name.chars().any(|c| ('가'..='힣').contains(&c)) {
                2
            } else {
                3
            };
            (priority, name.to_lowercase())
        });
        names.dedup();
        names
    })
}

/// The list may be filtered and virtualized. Follow the selection by
/// name, even when its old row is no longer drawn.
pub(crate) fn step(ui: &egui::Ui, rows: &[&str], value: &mut String) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    let delta = ui.input_mut(|i| {
        let m = egui::Modifiers::NONE;
        i.count_and_consume_key(m, egui::Key::ArrowDown) as isize
            - i.count_and_consume_key(m, egui::Key::ArrowUp) as isize
    });
    if delta == 0 {
        return None;
    }
    let index = rows
        .iter()
        .position(|s| *s == value.as_str())
        .map_or(if delta > 0 { 0 } else { rows.len() - 1 }, |k| {
            k.saturating_add_signed(delta).min(rows.len() - 1)
        });
    rows[index].clone_into(value);
    Some(index)
}

pub(crate) fn picker(ui: &mut egui::Ui, value: &mut String, default: bool) -> bool {
    let mut rows: Vec<_> = choices().iter().map(String::as_str).collect();
    if default {
        rows.insert(0, "");
    }
    let moved = step(ui, &rows, value);
    let mut picked = false;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    for (i, name) in rows.into_iter().enumerate() {
        let r = ui.selectable_label(
            name == value.as_str(),
            if name.is_empty() {
                "기본 글꼴"
            } else {
                name
            },
        );
        if moved == Some(i) {
            r.scroll_to_me(None);
        }
        if r.clicked() {
            name.clone_into(value);
            picked = true;
        }
    }
    if picked || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        ui.close_menu();
    }
    moved.is_some() || picked
}

pub fn install(fonts: &mut egui::FontDefinitions) {
    use egui::{FontData, FontFamily};
    let catalog = catalog();
    let korean = catalog
        .regular
        .get("맑은 고딕")
        .map(|&entry| catalog.data(entry))
        .unwrap_or_else(|| FontData::from_static(BUNDLED[0].1));
    fonts.font_data.insert("korean".into(), korean.into());
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "korean".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("korean".into());
    if let Some(&entry) = catalog.regular.get("Segoe UI Symbol") {
        fonts
            .font_data
            .insert("signs".into(), catalog.data(entry).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("signs".into());
        }
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut bind = |name: &str, data: FontData| {
        // Namespace keys so a system font cannot overwrite an egui fallback.
        let key = format!("memo/{name}");
        fonts.font_data.insert(key.clone(), data.into());
        let mut chain = vec![key];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), chain);
    };
    for (name, &entry) in catalog.aliases.iter().chain(&catalog.regular) {
        bind(name, catalog.data(entry));
    }
    for (name, &entry) in &catalog.bold {
        bind(&format!("{name} Bold"), catalog.data(entry));
    }
    for &(name, bytes) in BUNDLED {
        bind(name, FontData::from_static(bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn arrow_selection_follows_filtered_order_and_stops_at_ends() {
        let ctx = egui::Context::default();
        let mut name = String::new();
        for (key, wanted) in [
            (egui::Key::ArrowDown, "B"),
            (egui::Key::ArrowDown, "D"),
            (egui::Key::ArrowDown, "D"),
            (egui::Key::ArrowUp, "B"),
        ] {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        step(ui, &["B", "D"], &mut name);
                    });
                },
            );
            assert_eq!(name, wanted);
        }
    }

    #[test]
    fn every_choice_is_unique_and_bound_with_korean_fallback() {
        let mut definitions = egui::FontDefinitions::default();
        install(&mut definitions);
        let names = choices();
        assert_eq!(names.len(), names.iter().collect::<HashSet<_>>().len());
        for name in names {
            let chain = &definitions.families[&egui::FontFamily::Name(name.as_str().into())];
            assert!(chain.iter().any(|key| key == "korean"));
            assert!(chain
                .iter()
                .all(|key| definitions.font_data.contains_key(key)));
        }
        for &(name, bytes) in BUNDLED {
            assert!(names.iter().any(|n| n == name));
            let face = Face::parse(bytes, 0).unwrap();
            assert!(face.glyph_index('한').is_some(), "{name}");
        }
    }

    #[test]
    fn collection_faces_and_bold_weights_are_distinct() {
        let fonts = catalog();
        if let Some(gulim) = fonts.regular.get("굴림") {
            if let Some(dotum) = fonts.regular.get("돋움") {
                assert_ne!((gulim.file, gulim.index), (dotum.file, dotum.index));
            }
        }
        for (name, regular) in &fonts.regular {
            let bytes = &fonts.files[regular.file].0;
            let face = Face::parse(bytes, regular.index).unwrap();
            assert_eq!(family_name(&face).as_ref(), Some(name));
            if let Some(bold) = fonts.bold.get(name) {
                let heavy = Face::parse(&fonts.files[bold.file].0, bold.index).unwrap();
                assert!(heavy.is_bold() || heavy.weight().to_number() >= 600);
            }
        }
    }
}
