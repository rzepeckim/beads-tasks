//! Back and forward between the tasks that were looked at, like in a browser.

use std::path::PathBuf;

const LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub project: PathBuf,
    pub id: String,
}

#[derive(Default)]
pub struct Trail {
    back: Vec<Place>,
    current: Option<Place>,
    forward: Vec<Place>,
}

impl Trail {
    /// Looking at something new drops whatever was ahead.
    pub fn visit(&mut self, place: Place) {
        if self.current.as_ref() == Some(&place) {
            return;
        }
        self.back.extend(self.current.replace(place));
        self.forward.clear();
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
    }

    pub fn back(&mut self) -> Option<Place> {
        let place = self.back.pop()?;
        self.forward.extend(self.current.replace(place));
        self.current.clone()
    }

    pub fn forward(&mut self) -> Option<Place> {
        let place = self.forward.pop()?;
        self.back.extend(self.current.replace(place));
        self.current.clone()
    }

    /// The places looked at, newest first, each once.
    pub fn recent(&self, limit: usize) -> Vec<&Place> {
        let mut list: Vec<&Place> = Vec::new();
        for place in self.current.iter().chain(self.back.iter().rev()) {
            if list.len() < limit && !list.contains(&place) {
                list.push(place);
            }
        }
        list
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, Trail};

    fn place(id: &str) -> Place {
        Place {
            project: "/p".into(),
            id: id.into(),
        }
    }

    #[test]
    fn goes_back_and_forward_and_drops_the_future() {
        let mut trail = Trail::default();
        for id in ["a", "b", "b", "c"] {
            trail.visit(place(id));
        }
        assert_eq!(trail.back(), Some(place("b")));
        assert_eq!(trail.back(), Some(place("a")));
        assert_eq!(trail.back(), None);
        assert_eq!(trail.forward(), Some(place("b")));
        trail.visit(place("d"));
        assert!(!trail.can_go_forward());
        assert_eq!(trail.back(), Some(place("b")));
        assert_eq!(trail.recent(5), [&place("b"), &place("a")]);
    }
}
