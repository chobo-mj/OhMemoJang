//! Places known by their names: a memo that says "신제품 출시" belongs to the
//! project of that name, without a rule for it. What is found here only
//! proposes (자동분류 shows it first); rules come before it.
use super::nav::ProjectStatus;
use super::projects::ProjectLocation;
use super::rules::Why;
use super::visibility::Topology;
use super::*;

/// How much of a memo's text is read, in letters.
const TEXT_READ: usize = 4000;

/// Names to look for, all at once: thousands of memos are read for hundreds
/// of names.
struct Names {
    /// Lowercase letters of each name, and what it is the name of.
    list: Vec<(Vec<char>, usize)>,
    /// Names by first letter, the longest first.
    by_first: HashMap<char, Vec<usize>>,
    /// Whether any name starts with a letter of this kind (its low bits).
    starts: Vec<bool>,
}

fn letters(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

impl Names {
    fn new<'a>(names: impl Iterator<Item = (&'a str, usize)>) -> Self {
        let mut list: Vec<(Vec<char>, usize)> = names
            .map(|(name, id)| (letters(name.trim()), id))
            .filter(|(name, _)| !name.is_empty())
            .collect();
        list.sort_by_key(|(name, id)| (std::cmp::Reverse(name.len()), *id));
        let mut by_first: HashMap<char, Vec<usize>> = HashMap::new();
        let mut starts = vec![false; 1 << 12];
        for (k, (name, _)) in list.iter().enumerate() {
            by_first.entry(name[0]).or_default().push(k);
            starts[name[0] as usize & 0xFFF] = true;
        }
        Self {
            list,
            by_first,
            starts,
        }
    }

    /// Whose names are in the text. Of names within each other ("출시" in
    /// "신제품 출시") only the longest counts there.
    fn found(&self, text: &[char]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let mut next = at + 1;
            if self.starts[text[at] as usize & 0xFFF] {
                let mut length = 0;
                for &k in self.by_first.get(&text[at]).into_iter().flatten() {
                    let (name, id) = &self.list[k];
                    if name.len() < length {
                        break;
                    }
                    if stands(text, at, name) {
                        length = name.len();
                        next = at + length;
                        if !out.contains(id) {
                            out.push(*id);
                        }
                    }
                }
            }
            at = next;
        }
        out
    }
}

/// Whether `name` is written at `at` as a word of its own: "AI" is not in
/// "MAIL", but "회의" is in "주간회의록". A name of one letter stands alone.
fn stands(text: &[char], at: usize, name: &[char]) -> bool {
    if !text[at..].starts_with(name) {
        return false;
    }
    let joined = |a: char, b: char| {
        if name.len() == 1 {
            a.is_alphanumeric() && b.is_alphanumeric()
        } else {
            a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric()
        }
    };
    let end = at + name.len();
    let before = at.checked_sub(1).map(|k| text[k]);
    !before.is_some_and(|c| joined(c, name[0]))
        && !(text.get(end)).is_some_and(|&c| joined(name[name.len() - 1], c))
}

/// The names of all places a memo may be sent to.
pub(super) struct Places {
    folders: Names,
    projects: Names,
    /// The folders inside each project.
    inner: HashMap<usize, Names>,
    top: Topology,
}

impl Places {
    pub(super) fn new(app: &App) -> Self {
        let top = Topology::new(&app.catalog.folders);
        let hidden = top.effective(&app.catalog.hidden_folders);
        let folders = app.catalog.folders.iter().enumerate();
        let folders = folders.filter(|(f, x)| !x.deleted && !hidden[*f]);
        // What is finished takes no new memos by itself.
        let open = |p: usize| {
            app.revamp_rule_place_ok(ProjectLocation::root(Some(p)))
                && !matches!(
                    app.catalog.nav.status(p),
                    ProjectStatus::Done | ProjectStatus::Archived
                )
        };
        let projects = app.data.projects.iter().enumerate();
        let projects = projects.filter(|(p, _)| open(*p));
        let mut inner: HashMap<usize, Vec<(&str, usize)>> = HashMap::new();
        let folders_in = app.catalog.project_folders.iter().enumerate();
        for (f, folder) in folders_in.filter(|(_, x)| !x.deleted) {
            let list = inner.entry(folder.project).or_default();
            list.push((&folder.title, f));
        }
        Self {
            folders: Names::new(folders.map(|(f, x)| (x.title.as_str(), f))),
            projects: Names::new(projects.map(|(p, name)| (name.as_str(), p))),
            inner: inner
                .into_iter()
                .map(|(p, list)| (p, Names::new(list.into_iter())))
                .collect(),
            top,
        }
    }

    /// The folders whose name is in the text: a folder in another one that
    /// is named as well stands for both.
    fn folders_in(&self, text: &[char]) -> Vec<usize> {
        let found = self.folders.found(text);
        let above: HashSet<usize> = (found.iter())
            .flat_map(|&f| self.top.ancestors(f))
            .collect();
        found.into_iter().filter(|f| !above.contains(f)).collect()
    }

    /// The projects whose name is in the text, each with a folder of it that
    /// is named there too.
    fn projects_in(&self, text: &[char], app: &App) -> Vec<ProjectLocation> {
        let place = |p: usize| {
            let mut inner = (self.inner.get(&p)).map_or(Vec::new(), |names| names.found(text));
            let folders = &app.catalog.project_folders;
            // A parent is older than what is in it (anything else is damage).
            let parent = |&f: &usize| folders[f].parent.filter(|&p| p < f);
            let above: HashSet<usize> = (inner.iter())
                .flat_map(|f| std::iter::successors(parent(f), parent))
                .collect();
            inner.retain(|f| !above.contains(f));
            ProjectLocation {
                project: Some(p),
                folder: (inner.len() == 1).then(|| inner[0]),
            }
        };
        self.projects.found(text).into_iter().map(place).collect()
    }

    /// Where the memo's title, or else its text, says it belongs: folders
    /// and projects, as far as asked for.
    #[allow(clippy::type_complexity)]
    pub(super) fn of(
        &self,
        app: &App,
        id: usize,
        folder: bool,
        project: bool,
    ) -> (Vec<(usize, Why)>, Vec<(ProjectLocation, Why)>) {
        let note = &app.data.notes[id];
        let title = letters(&note.title);
        let mut folders = Vec::new();
        let mut projects = Vec::new();
        if folder {
            folders = self.folders_in(&title);
        }
        if project {
            projects = self.projects_in(&title, app);
        }
        let mut why = (Why::Title, Why::Title);
        if (folder && folders.is_empty()) || (project && projects.is_empty()) {
            let tabs = note.document.tabs.iter().skip(1).map(|t| t.body.as_str());
            let text: Vec<char> = std::iter::once(note.body.as_str())
                .chain(tabs)
                .flat_map(|t| t.chars().chain(['\n']))
                .take(TEXT_READ)
                .flat_map(char::to_lowercase)
                .collect();
            if folder && folders.is_empty() {
                folders = self.folders_in(&text);
                why.0 = Why::Text;
            }
            if project && projects.is_empty() {
                projects = self.projects_in(&text, app);
                why.1 = Why::Text;
            }
        }
        (
            folders.into_iter().map(|f| (f, why.0)).collect(),
            projects.into_iter().map(|p| (p, why.1)).collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(names: &[&str], text: &str) -> Vec<usize> {
        let names = Names::new(names.iter().enumerate().map(|(k, n)| (*n, k)));
        names.found(&letters(text))
    }

    #[test]
    fn names_are_found_as_words_and_the_longest_counts() {
        assert_eq!(found(&["회의"], "주간회의록"), [0]);
        assert_eq!(found(&["AI"], "MAIL 정리"), [] as [usize; 0]);
        assert_eq!(found(&["ai"], "사내 AI도구"), [0]);
        assert_eq!(found(&["출시", "신제품 출시"], "신제품 출시 일정"), [1]);
        assert_eq!(
            found(&["출시", "신제품 출시"], "신제품 출시, 다음 출시"),
            [1, 0]
        );
        // Two of the same name: both.
        assert_eq!(found(&["회의", "회의"], "회의"), [0, 1]);
        // One letter is a word of its own or nothing.
        assert_eq!(found(&["집"], "집중 근무"), [] as [usize; 0]);
        assert_eq!(found(&["집"], "집 수리"), [0]);
        assert_eq!(found(&["", " "], "아무 글"), [] as [usize; 0]);
    }
}
