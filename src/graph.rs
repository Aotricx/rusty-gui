//! Commit-graph lane assignment: turns commits listed newest first into rail
//! segments that a view can draw one row at a time.

/// One commit as the graph needs it. Times are display text supplied by the
/// application so the library never reads a clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// Full object id.
    pub id: String,
    /// Parent ids, first parent first.
    pub parents: Vec<String>,
    /// First line of the message.
    pub subject: String,
    /// Author display name.
    pub author: String,
    /// Relative or absolute time, already formatted.
    pub when: String,
    /// Tag names pointing at this commit.
    pub tags: Vec<String>,
    /// Lines added, when known.
    pub additions: Option<u32>,
    /// Lines removed, when known.
    pub deletions: Option<u32>,
    /// Marks bot or automated commits, drawn as small faded nodes.
    pub automated: bool,
}

impl Commit {
    /// A commit with an id, parents and subject; other fields start empty.
    #[must_use]
    pub fn new(id: impl Into<String>, parents: &[&str], subject: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            parents: parents.iter().map(|p| (*p).to_owned()).collect(),
            subject: subject.into(),
            author: String::new(),
            when: String::new(),
            tags: Vec::new(),
            additions: None,
            deletions: None,
            automated: false,
        }
    }

    /// True for commits with more than one parent.
    #[must_use]
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }

    /// The first seven characters of the id.
    #[must_use]
    pub fn short_id(&self) -> &str {
        let end = self
            .id
            .char_indices()
            .nth(7)
            .map_or(self.id.len(), |(i, _)| i);
        &self.id[..end]
    }

    /// Conventional-commit type (`feat`, `fix`, ...) when the subject starts
    /// with `type:`, `type(scope):` or `type!:`.
    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        let head = self.subject.split_once(':')?.0;
        let word = head.split(['(', '!']).next()?;
        let valid = !word.is_empty()
            && word.chars().all(|c| c.is_ascii_lowercase())
            && head[word.len()..].chars().all(|c| c != ' ');
        valid.then_some(word)
    }
}

/// Which part of a row a segment covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    /// From the row top to the node.
    Top,
    /// From the node to the row bottom.
    Bottom,
    /// The whole row height, straight.
    Full,
}

/// A rail piece between two lanes inside one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Lane at the start of the piece (row top or node).
    pub from: usize,
    /// Lane at the end of the piece (node or row bottom).
    pub to: usize,
    /// Colour index; map it with the theme's data palette.
    pub color: usize,
    /// Part of the row covered.
    pub half: Half,
}

/// Rail layout of one commit row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphRow {
    /// Lane holding the commit node.
    pub lane: usize,
    /// Colour index of the node.
    pub color: usize,
    /// Number of lanes used by this row, at least one.
    pub width: usize,
    /// Rail pieces to draw.
    pub segments: Vec<Segment>,
}

/// Most parents waited for at once. Filtered, shallow or hostile histories name
/// parents that never arrive; past this they share the last lane, so each row
/// stays small however long the list is.
const MAX_OPEN_LANES: usize = 32;

/// Assigns lanes to commits fed newest first. Feeding in chunks gives the
/// same rows as feeding everything at once.
#[derive(Clone, Debug, Default)]
pub struct LaneBuilder {
    lanes: Vec<Option<(String, usize)>>,
    next_color: usize,
}

impl LaneBuilder {
    /// An empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn color(&mut self) -> usize {
        let c = self.next_color;
        self.next_color += 1;
        c
    }

    /// A free lane: an empty one, a new one, or once full the last one other
    /// than `keep`, which stops waiting for its parent.
    fn free_lane(&mut self, keep: Option<usize>) -> usize {
        if let Some(i) = self.lanes.iter().position(Option::is_none) {
            return i;
        }
        if self.lanes.len() < MAX_OPEN_LANES {
            self.lanes.push(None);
            return self.lanes.len() - 1;
        }
        let last = MAX_OPEN_LANES - 1;
        let lane = if keep == Some(last) { last - 1 } else { last };
        self.lanes[lane] = None;
        lane
    }

    fn expecting(&self, id: &str) -> Option<usize> {
        self.lanes
            .iter()
            .position(|l| l.as_ref().is_some_and(|(want, _)| want == id))
    }

    /// Lays out the next commit.
    pub fn push(&mut self, commit: &Commit) -> GraphRow {
        let incoming: Vec<usize> = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.as_ref().is_some_and(|(want, _)| *want == commit.id))
            .map(|(i, _)| i)
            .collect();
        let lane = match incoming.first() {
            Some(&i) => i,
            None => self.free_lane(None),
        };
        let color = match incoming.first().and_then(|&i| self.lanes[i].as_ref()) {
            Some((_, c)) => *c,
            None => self.color(),
        };
        let mut segments = Vec::new();
        for (i, slot) in self.lanes.iter().enumerate() {
            let Some((_, c)) = slot else { continue };
            if incoming.contains(&i) {
                segments.push(Segment {
                    from: i,
                    to: lane,
                    color: *c,
                    half: Half::Top,
                });
            } else {
                segments.push(Segment {
                    from: i,
                    to: i,
                    color: *c,
                    half: Half::Full,
                });
            }
        }
        for &i in &incoming {
            self.lanes[i] = None;
        }
        for (k, parent) in commit.parents.iter().enumerate() {
            if let Some(j) = self.expecting(parent) {
                let c = self.lanes[j].as_ref().map_or(color, |(_, c)| *c);
                segments.push(Segment {
                    from: lane,
                    to: j,
                    color: c,
                    half: Half::Bottom,
                });
            } else if k == 0 {
                self.lanes[lane] = Some((parent.clone(), color));
                segments.push(Segment {
                    from: lane,
                    to: lane,
                    color,
                    half: Half::Bottom,
                });
            } else {
                let c = self.color();
                let j = self.free_lane(Some(lane));
                self.lanes[j] = Some((parent.clone(), c));
                segments.push(Segment {
                    from: lane,
                    to: j,
                    color: c,
                    half: Half::Bottom,
                });
            }
        }
        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
        let width = segments
            .iter()
            .map(|s| s.from.max(s.to) + 1)
            .max()
            .unwrap_or(0)
            .max(lane + 1);
        GraphRow {
            lane,
            color,
            width,
            segments,
        }
    }
}

/// Lane layout for a whole list of commits.
#[must_use]
pub fn layout_commits(commits: &[Commit]) -> Vec<GraphRow> {
    let mut b = LaneBuilder::new();
    commits.iter().map(|c| b.push(c)).collect()
}
