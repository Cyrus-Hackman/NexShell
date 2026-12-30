//! Pure file manager state, history, breadcrumbs, sorting, and filtering.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Kind,
    Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceIcon {
    Home,
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
    Drive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub path: String,
    pub icon: PlaceIcon,
    pub free: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub size: u64,
    /// Unix timestamp in seconds.
    pub modified: u64,
    pub kind: String,
}

#[derive(Clone, Debug, Default)]
pub struct Browser {
    pub path: String,
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub places: Vec<Place>,
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub loading: bool,
    pub selected: Option<usize>,
    /// Additional rows selected with Ctrl or Shift.
    pub selected_many: Vec<usize>,
    pub selection_anchor: Option<usize>,
    /// Paths copied or cut inside this file manager.
    pub clipboard: Vec<String>,
    pub clipboard_cut: bool,
    /// Windows clipboard sequence last seen by this file manager.
    pub clipboard_sequence: u32,
    /// A filename is being entered for create or rename.
    pub naming: Option<NameAction>,
    pub sort: SortBy,
    pub ascending: bool,
    pub show_hidden: bool,
    pub editing_path: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAction {
    NewFolder,
    Rename(String),
}

impl Browser {
    pub fn new() -> Self {
        Self { ascending: true, ..Default::default() }
    }

    pub fn navigate(&mut self, target: impl Into<String>) -> bool {
        let target = normalize_path(&target.into());
        if target.is_empty() {
            return false;
        }
        if !self.path.is_empty() && self.path.eq_ignore_ascii_case(&target) {
            return false;
        }
        if !self.path.is_empty() {
            self.back.push(std::mem::take(&mut self.path));
        }
        self.forward.clear();
        self.path = target;
        self.begin_load();
        true
    }

    pub fn go_back(&mut self) -> Option<String> {
        let prev = self.back.pop()?;
        if !self.path.is_empty() {
            self.forward.push(std::mem::take(&mut self.path));
        }
        self.path = prev.clone();
        self.begin_load();
        Some(prev)
    }

    pub fn go_forward(&mut self) -> Option<String> {
        let next = self.forward.pop()?;
        if !self.path.is_empty() {
            self.back.push(std::mem::take(&mut self.path));
        }
        self.path = next.clone();
        self.begin_load();
        Some(next)
    }

    pub fn go_up(&mut self) -> Option<String> {
        let up = parent_of(&self.path)?;
        self.navigate(up.clone()).then_some(up)
    }

    pub fn refresh(&mut self) {
        self.begin_load();
    }

    fn begin_load(&mut self) {
        self.loading = true;
        self.error = None;
        self.selected = None;
        self.selected_many.clear();
        self.selection_anchor = None;
        self.editing_path = false;
    }

    pub fn set_entries(&mut self, path: &str, entries: Vec<Entry>, error: Option<String>) {
        if !normalize_path(path).eq_ignore_ascii_case(&self.path) {
            return;
        }
        self.entries = entries;
        self.error = error;
        self.loading = false;
        self.selected = None;
        self.selected_many.clear();
        self.selection_anchor = None;
    }

    pub fn toggle_sort(&mut self, by: SortBy) {
        if self.sort == by {
            self.ascending = !self.ascending;
        } else {
            self.sort = by;
            self.ascending = !matches!(by, SortBy::Modified | SortBy::Size);
        }
        self.selected = None;
        self.selected_many.clear();
        self.selection_anchor = None;
    }

    pub fn visible(&self, filter: &str) -> Vec<&Entry> {
        let q = filter.trim().to_ascii_lowercase();
        let mut out: Vec<&Entry> = self.entries.iter().filter(|e| (self.show_hidden || !e.is_hidden) && (q.is_empty() || e.name.to_ascii_lowercase().contains(&q))).collect();
        let asc = self.ascending;
        let by = self.sort;
        out.sort_by(|a, b| {
            // Keep folders above files in every sort order.
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                let ord = match by {
                    SortBy::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
                    SortBy::Modified => a.modified.cmp(&b.modified),
                    SortBy::Kind => a.kind.to_ascii_lowercase().cmp(&b.kind.to_ascii_lowercase()),
                    SortBy::Size => a.size.cmp(&b.size),
                };
                if asc { ord } else { ord.reverse() }.then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            })
        });
        out
    }
}

pub fn normalize_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('/', "\\");
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve drive roots like "C:\".
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}\\", trimmed.to_ascii_uppercase());
    }
    if bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return trimmed.to_ascii_uppercase();
    }
    trimmed.trim_end_matches('\\').to_string()
}

pub fn parent_of(path: &str) -> Option<String> {
    let p = normalize_path(path);
    if p.is_empty() {
        return None;
    }
    let bytes = p.as_bytes();
    if bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return None;
    }
    let idx = p.rfind('\\')?;
    if idx == 2 && bytes.len() > 2 && bytes[1] == b':' {
        Some(p[..3].to_string())
    } else if idx == 0 {
        None
    } else {
        Some(p[..idx].to_string())
    }
}

pub fn breadcrumbs(path: &str) -> Vec<(String, String)> {
    let p = normalize_path(path);
    if p.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    if p.len() >= 3 && p.as_bytes()[1] == b':' && p.as_bytes()[2] == b'\\' {
        let root = p[..3].to_string();
        out.push((p[..2].to_string(), root.clone()));
        let mut cur = root;
        for part in p[3..].split('\\').filter(|s| !s.is_empty()) {
            if !cur.ends_with('\\') {
                cur.push('\\');
            }
            cur.push_str(part);
            out.push((part.to_string(), cur.clone()));
        }
        return out;
    }
    let mut cur = String::new();
    for part in p.split('\\').filter(|s| !s.is_empty()) {
        if !cur.is_empty() {
            cur.push('\\');
        }
        cur.push_str(part);
        out.push((part.to_string(), cur.clone()));
    }
    out
}

pub fn extension_kind(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "Folder".into();
    }
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some(ext) if !ext.is_empty() && ext.len() <= 8 => ext.to_ascii_uppercase(),
        _ => "File".into(),
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else if b < TB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.1} TB", b / TB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool, is_hidden: bool, size: u64, modified: u64) -> Entry {
        Entry { name: name.into(), path: format!(r"C:\test\{name}"), is_dir, is_hidden, size, modified, kind: extension_kind(name, is_dir) }
    }

    #[test]
    fn navigation_history_works() {
        let mut b = Browser::new();
        assert!(b.navigate(r"C:\Users"));
        assert!(b.navigate(r"C:\Users\Downloads"));
        assert_eq!(b.go_back().as_deref(), Some(r"C:\Users"));
        assert_eq!(b.go_forward().as_deref(), Some(r"C:\Users\Downloads"));
        assert_eq!(b.go_up().as_deref(), Some(r"C:\Users"));
        assert_eq!(b.go_up().as_deref(), Some(r"C:\"));
        assert_eq!(b.go_up(), None);
    }

    #[test]
    fn breadcrumbs_split_windows_paths() {
        assert_eq!(
            breadcrumbs(r"C:\Users\me\Downloads\"),
            vec![("C:".into(), r"C:\".into()), ("Users".into(), r"C:\Users".into()), ("me".into(), r"C:\Users\me".into()), ("Downloads".into(), r"C:\Users\me\Downloads".into()),]
        );
        assert_eq!(breadcrumbs(r"d:"), vec![("D:".into(), r"D:\".into())]);
    }

    #[test]
    fn sorting_and_filtering_keep_folders_first() {
        let mut b = Browser::new();
        b.path = r"C:\test".into();
        b.entries = vec![entry("b.txt", false, false, 200, 2), entry("a.pdf", false, false, 500, 1), entry(".hidden", false, true, 10, 5), entry("Docs", true, false, 0, 3)];
        let names: Vec<_> = b.visible("").into_iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Docs", "a.pdf", "b.txt"]);

        b.show_hidden = true;
        b.toggle_sort(SortBy::Size);
        let names: Vec<_> = b.visible("").into_iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Docs", "a.pdf", "b.txt", ".hidden"]);

        let filtered: Vec<_> = b.visible("pdf").into_iter().map(|e| e.name.as_str()).collect();
        assert_eq!(filtered, vec!["a.pdf"]);
    }

    #[test]
    fn format_size_scales_units() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }
}
