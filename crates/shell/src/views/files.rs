//! Built-in NexShell File Manager (Phase 1 MVP).
use crate::state::*;
use crate::ui::*;
use smooth_core::files::{breadcrumbs, format_size, PlaceIcon, SortBy};
use smooth_core::i18n::{plural, tr};
use smooth_core::{rect, Rect};

pub const W: f32 = 920.0;
pub const H: f32 = 600.0;

const PAD: f32 = 16.0;
const SIDE_W: f32 = 192.0;
const TOP_H: f32 = 38.0;
const HEAD_H: f32 = 28.0;
const FOOT_H: f32 = 26.0;
const ROW_H: f32 = 34.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 32.0), H.min(ctx.h - 90.0))
}

fn place_glyph(icon: PlaceIcon) -> char {
    match icon {
        PlaceIcon::Home => g::HOME,
        PlaceIcon::Desktop => g::SCREEN,
        PlaceIcon::Downloads => g::DOWNLOAD,
        PlaceIcon::Documents => g::FILE,
        PlaceIcon::Pictures => g::PICTURE,
        PlaceIcon::Music => g::SPEAKER,
        PlaceIcon::Videos => g::WINDOW,
        PlaceIcon::Drive => g::DISK,
    }
}

fn col_widths(total_w: f32) -> (f32, f32, f32, f32) {
    let size_w = 88.0;
    let kind_w = 90.0;
    let mod_w = 136.0;
    let name_w = (total_w - size_w - kind_w - mod_w).max(140.0);
    (name_w, mod_w, kind_w, size_w)
}

fn format_modified(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return "—".into();
    }
    smooth_core::date::Date::of(smooth_platform::util::to_local(unix_secs as i64)).key()
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Top toolbar
    let mut top = a.cut_top(TOP_H);
    let btn = |ui: &mut Ui, r: Rect, glyph: char, label: &str, act: Act, on: bool| {
        if on {
            ui.plate(r, 10.0, c.raised);
        }
        ui.p.icon(glyph, r, 15.0, if on { c.text } else { c.dim });
        ui.spot(r, label, 10.0, act).tip = Some(label.to_string());
    };
    let back_r = top.cut_left(32.0);
    btn(ui, back_r, g::BACK, tr("Back"), Act::FilesBack, false);
    top.cut_left(4.0);
    let fwd_r = top.cut_left(32.0);
    btn(ui, fwd_r, g::RIGHT, tr("Forward"), Act::FilesForward, false);
    top.cut_left(4.0);
    let up_r = top.cut_left(32.0);
    btn(ui, up_r, g::UP, tr("Up"), Act::FilesUp, false);
    top.cut_left(4.0);
    let ref_r = top.cut_left(32.0);
    btn(ui, ref_r, g::REFRESH, tr("Refresh"), Act::FilesRefresh, false);
    top.cut_left(4.0);
    let new_r = top.cut_left(32.0);
    btn(ui, new_r, g::ADD, tr("New folder"), Act::FilesNewFolder, false);
    top.cut_left(6.0);
    let paste_r = top.cut_left(32.0);
    btn(ui, paste_r, g::PASTE, tr("Paste"), Act::FilesPaste, !st.fm.clipboard.is_empty());
    top.cut_left(8.0);

    // Right toolbar buttons
    let close_r = top.cut_right(32.0);
    btn(ui, close_r, g::CLOSE, tr("Close"), Act::Close, false);
    top.cut_right(4.0);
    let exp_r = top.cut_right(32.0);
    btn(ui, exp_r, g::WINDOW, tr("File Explorer"), Act::Url(st.fm.path.clone()), false);
    top.cut_right(4.0);
    let hid_r = top.cut_right(32.0);
    btn(ui, hid_r, if st.fm.show_hidden { g::SEE } else { g::HIDE }, tr("Show hidden files"), Act::FilesHidden, st.fm.show_hidden);
    top.cut_right(10.0);

    let filter_w = (top.w * 0.30).clamp(140.0, 220.0);
    let filter_r = top.cut_right(filter_w);
    ui.field(filter_r, Field::FilesFilter, tr("Filter"), Some(g::SEARCH), 12.0);
    top.cut_right(10.0);

    // Breadcrumb / editable path bar
    if st.fm.naming.is_some() {
        ui.field(top, Field::FilesName, if matches!(st.fm.naming.as_ref(), Some(smooth_core::files::NameAction::Rename(_))) { tr("Rename") } else { tr("New folder") }, Some(g::FILE), 12.0);
    } else if st.fm.editing_path {
        ui.field(top, Field::FilesPath, tr("Path"), Some(g::FOLDER), 12.0);
    } else {
        ui.plate(top, 12.0, c.well);
        let mut bar = top.inset(8.0, 0.0);
        let edit_btn = bar.cut_right(26.0);
        ui.p.icon(g::EDIT, edit_btn, 12.0, c.faint);
        ui.spot(edit_btn, tr("Edit path"), 8.0, Act::FilesEditPath);
        let crumbs = breadcrumbs(&st.fm.path);
        for (i, (label, full)) in crumbs.iter().enumerate() {
            let w = (ui.p.measure(label, 12.5, if i + 1 == crumbs.len() { 600 } else { 400 }) + 14.0).min(bar.w);
            if w < 18.0 {
                break;
            }
            let r = bar.cut_left(w);
            ui.spot(r, label, 8.0, Act::FilesGo(full.clone()));
            ui.center(label, r, 12.5, if i + 1 == crumbs.len() { 600 } else { 400 }, if i + 1 == crumbs.len() { c.text } else { c.dim });
            if i + 1 < crumbs.len() && bar.w > 16.0 {
                let sep = bar.cut_left(12.0);
                ui.p.icon(g::RIGHT, sep, 9.0, c.faint);
            }
        }
    }

    a.cut_top(12.0);

    // Status bar
    let mut foot = a.cut_bottom(FOOT_H);
    a.cut_bottom(8.0);
    let vis = st.fm.visible(st.draft(Field::FilesFilter));
    let count_text = plural(vis.len() as u64, "item", "items");
    ui.text(&count_text, foot.cut_left(ui.p.measure(&count_text, 11.5, 400) + 12.0), 11.5, 400, c.dim);
    if let Some(sel) = st.fm.selected.and_then(|i| vis.get(i)) {
        let info = if sel.is_dir { sel.name.clone() } else { format!("{}  ·  {}", sel.name, format_size(sel.size)) };
        ui.text(&info, foot.cut_left((foot.w * 0.6).max(60.0)), 11.5, 400, c.faint);
    }
    let current_drive = st.fm.places.iter().find(|p| p.icon == PlaceIcon::Drive && st.fm.path.to_ascii_uppercase().starts_with(&p.path[..2].to_ascii_uppercase()));
    if let Some(free) = current_drive.and_then(|d| d.free) {
        let free_text = format!("{} free", format_size(free));
        let fw = ui.p.measure(&free_text, 11.5, 400) + 6.0;
        ui.right(&free_text, foot.cut_right(fw), 11.5, 400, c.dim);
    }

    // Sidebar (Quick Access + Drives)
    let mut side = a.cut_left(SIDE_W);
    ui.plate(side, 16.0, c.well);
    side = side.inset(8.0, 8.0);
    let mut saw_drive = false;
    for place in &st.fm.places {
        if place.icon == PlaceIcon::Drive && !saw_drive {
            saw_drive = true;
            let sep = side.cut_top(13.0);
            ui.p.fill(rect(sep.x + 8.0, sep.cy(), sep.w - 16.0, 1.0), 0.0, c.line);
        }
        if side.h < ROW_H {
            break;
        }
        let r = side.cut_top(ROW_H);
        let active = st.fm.path.eq_ignore_ascii_case(&place.path);
        if active {
            ui.plate(r, 10.0, c.raised);
        }
        let mut q = r.inset(10.0, 0.0);
        let ic = q.cut_left(20.0);
        ui.p.icon(place_glyph(place.icon), ic, 14.0, if active { c.text } else { c.dim });
        q.cut_left(8.0);
        ui.text(&place.name, q, 13.0, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
        ui.spot(r, &place.name, 10.0, Act::FilesGo(place.path.clone()));
    }

    a.cut_left(12.0);

    // Main content: header + scrollable body
    let mut head = a.cut_top(HEAD_H);
    let (name_w, mod_w, kind_w, size_w) = col_widths(head.w);
    let mut header_cell = |r: Rect, label: &str, by: SortBy, right: bool| {
        let active = st.fm.sort == by;
        let arrow = if active {
            if st.fm.ascending {
                " ↑"
            } else {
                " ↓"
            }
        } else {
            ""
        };
        let text = format!("{label}{arrow}");
        if right {
            ui.right(&text, r.inset(8.0, 0.0), 11.5, 600, if active { c.text } else { c.faint });
        } else {
            ui.text(&text, r.inset(8.0, 0.0), 11.5, 600, if active { c.text } else { c.faint });
        }
        ui.spot(r, label, 8.0, Act::FilesSort(by));
    };
    header_cell(head.cut_left(name_w), tr("Name"), SortBy::Name, false);
    header_cell(head.cut_left(mod_w), tr("Date"), SortBy::Modified, false);
    header_cell(head.cut_left(kind_w), tr("Type"), SortBy::Kind, false);
    header_cell(head.cut_left(size_w), tr("Size"), SortBy::Size, true);
    ui.p.fill(rect(a.x, a.y - 1.0, a.w, 1.0), 0.0, c.line);
    a.cut_top(2.0);

    if st.fm.loading && st.fm.entries.is_empty() {
        return ui.empty(a, g::FOLDER, tr("Loading"), &st.fm.path);
    }
    if let Some(err) = &st.fm.error {
        return ui.empty(a, g::HIDE, tr("That did not work"), err);
    }
    if vis.is_empty() {
        let filter = st.draft(Field::FilesFilter);
        if !filter.trim().is_empty() {
            return ui.empty(a, g::SEARCH, tr("Nothing found"), filter);
        }
        return ui.empty(a, g::FOLDER, tr("Empty"), &st.fm.path);
    }

    ui.out.body = Some((a, vis.len() as f32 * ROW_H));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let vis = st.fm.visible(st.draft(Field::FilesFilter));
    let (name_w, mod_w, kind_w, size_w) = col_widths(a.w);
    for (idx, entry) in vis.iter().enumerate() {
        let mut r = a.cut_top(ROW_H);
        let selected = st.fm.selected == Some(idx) || st.fm.selected_many.contains(&idx);
        if selected {
            ui.plate(r, 10.0, c.raised);
        }
        let s = ui.spot(r, &entry.name, 10.0, Act::FilesSelect(idx));
        s.alt = Act::Open(What::Menu(Menu::FmEntry(entry.path.clone(), entry.is_dir)));

        let mut nc = r.cut_left(name_w).inset(8.0, 0.0);
        let ic = nc.cut_left(20.0);
        ui.p.icon(if entry.is_dir { g::FOLDER } else { g::FILE }, ic, 15.0, if entry.is_dir { c.accent } else { c.dim });
        nc.cut_left(8.0);
        ui.text(&entry.name, nc, 13.0, if entry.is_dir { 500 } else { 400 }, if entry.is_hidden { c.faint } else { c.text });

        let mc = r.cut_left(mod_w).inset(8.0, 0.0);
        ui.text(&format_modified(entry.modified), mc, 12.0, 400, c.dim);

        let kc = r.cut_left(kind_w).inset(8.0, 0.0);
        ui.text(&entry.kind, kc, 12.0, 400, c.faint);

        let sc = r.cut_left(size_w).inset(8.0, 0.0);
        let sz = if entry.is_dir { "—".into() } else { format_size(entry.size) };
        ui.right(&sz, sc, 12.0, 400, c.dim);
    }
}
