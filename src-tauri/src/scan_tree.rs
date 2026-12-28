//! Pure hierarchical scan navigation, shared by grid and item techniques.
#[derive(Debug, Clone, PartialEq)]
pub enum Node<T> {
    Branch(Vec<Node<T>>),
    Group { id: String, children: Vec<Node<T>> },
    Leaf(T),
}

impl<T> Node<T> {
    fn normalized(self) -> Option<Self> {
        match self {
            Self::Leaf(_) => Some(self),
            Self::Group { id, children } => {
                let children: Vec<_> = children.into_iter().filter_map(Self::normalized).collect();
                match children.len() {
                    0 => None,
                    _ => Some(Self::Group { id, children }),
                }
            }
            Self::Branch(children) => {
                let mut children: Vec<_> =
                    children.into_iter().filter_map(Self::normalized).collect();
                match children.len() {
                    0 => None,
                    1 => children.pop(),
                    _ => Some(Self::Branch(children)),
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Selection<T> {
    None,
    Entered,
    Escaped,
    Leaf(T),
}

pub struct Navigator<T> {
    roots: Vec<Node<T>>,
    path: Vec<usize>,
    index: usize,
    escaping: bool,
}

impl<T: Clone> Navigator<T> {
    pub fn new(roots: Vec<Node<T>>) -> Self {
        Self {
            roots: roots.into_iter().filter_map(Node::normalized).collect(),
            path: vec![],
            index: 0,
            escaping: false,
        }
    }
    fn siblings(&self) -> &[Node<T>] {
        let mut nodes = self.roots.as_slice();
        for index in &self.path {
            let (Node::Branch(children) | Node::Group { children, .. }) = &nodes[*index] else {
                unreachable!()
            };
            nodes = children;
        }
        nodes
    }
    pub fn path(&self) -> &[usize] {
        &self.path
    }
    /// Inside a group whose children are all leaves, on one of them or on
    /// the slot that leaves the group.
    pub fn among_leaves(&self) -> bool {
        !self.path.is_empty()
            && self
                .siblings()
                .iter()
                .all(|node| matches!(node, Node::Leaf(_)))
    }
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn escaping(&self) -> bool {
        self.escaping
    }
    /// The highlighted node, or `None` while offering to leave a group.
    pub fn current(&self) -> Option<&Node<T>> {
        if self.escaping {
            None
        } else {
            self.siblings().get(self.index)
        }
    }
    pub fn start_at_end(&mut self) {
        self.index = self.siblings().len().saturating_sub(1);
        self.escaping = false;
    }
    pub fn reset(&mut self) {
        self.path.clear();
        self.index = 0;
        self.escaping = false;
    }
    /// Returns true only when a full traversal wraps, after any escape slot.
    pub fn step(&mut self, forward: bool) -> bool {
        let count = self.siblings().len();
        if count == 0 {
            return false;
        }
        if self.escaping {
            self.escaping = false;
            self.index = if forward { 0 } else { count - 1 };
            return true;
        }
        let at_edge = if forward {
            self.index == count - 1
        } else {
            self.index == 0
        };
        if at_edge {
            if self.path.is_empty() {
                self.index = if forward { 0 } else { count - 1 };
                return true;
            }
            self.escaping = true;
        } else if forward {
            self.index += 1;
        } else {
            self.index -= 1;
        }
        false
    }
    pub fn select(&mut self) -> Selection<T> {
        if self.escaping {
            self.index = self.path.pop().expect("escape has a parent");
            self.escaping = false;
            return Selection::Escaped;
        }
        match self.siblings().get(self.index) {
            Some(Node::Leaf(value)) => Selection::Leaf(value.clone()),
            Some(Node::Branch(_) | Node::Group { .. }) => {
                self.path.push(self.index);
                self.index = 0;
                Selection::Entered
            }
            None => Selection::None,
        }
    }
}

impl<T: Clone + PartialEq> Navigator<T> {
    /// Puts the highlight on `leaf`, which is at `index` inside the groups
    /// `path` leads through, as stepping to it and entering them would.
    /// Returns false, leaving the highlight where it was, when that leaf is
    /// not there.
    pub fn go_to(&mut self, path: &[usize], index: usize, leaf: &T) -> bool {
        let mut nodes = self.roots.as_slice();
        for &step in path {
            let Some(Node::Branch(children) | Node::Group { children, .. }) = nodes.get(step)
            else {
                return false;
            };
            nodes = children;
        }
        if !matches!(nodes.get(index), Some(Node::Leaf(value)) if value == leaf) {
            return false;
        }
        self.path = path.to_vec();
        self.index = index;
        self.escaping = false;
        true
    }
    pub fn replace(&mut self, roots: Vec<Node<T>>) -> Option<bool> {
        let roots: Vec<_> = roots.into_iter().filter_map(Node::normalized).collect();
        if roots == self.roots {
            return None;
        }
        let mut old = self.roots.as_slice();
        let mut new = roots.as_slice();
        let mut path = Vec::new();
        let mut preserved = true;
        for &index in &self.path {
            let Some(next) = new.iter().position(|node| same_identity(&old[index], node)) else {
                preserved = false;
                break;
            };
            let (Node::Branch(old_children)
            | Node::Group {
                children: old_children,
                ..
            }) = &old[index]
            else {
                unreachable!()
            };
            let (Node::Branch(new_children)
            | Node::Group {
                children: new_children,
                ..
            }) = &new[next]
            else {
                unreachable!()
            };
            path.push(next);
            old = old_children;
            new = new_children;
        }
        let index = if preserved {
            old.get(self.index)
                .and_then(|selected| new.iter().position(|node| same_identity(selected, node)))
        } else {
            None
        };
        preserved &= index.is_some() || (self.escaping && !path.is_empty());
        self.index = index.unwrap_or(0);
        self.escaping &= preserved && !path.is_empty();
        self.path = path;
        self.roots = roots;
        Some(preserved)
    }
}
fn same_identity<T: PartialEq>(a: &Node<T>, b: &Node<T>) -> bool {
    match (a, b) {
        (Node::Group { id: a, .. }, Node::Group { id: b, .. }) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tree() -> Navigator<&'static str> {
        Navigator::new(vec![
            Node::Leaf("outside"),
            Node::Branch(vec![
                Node::Leaf("a"),
                Node::Branch(vec![Node::Leaf("b"), Node::Leaf("c")]),
            ]),
        ])
    }
    #[test]
    fn nested_escape_preserves_parent_and_never_selects_a_leaf() {
        let mut n = tree();
        n.step(true);
        assert_eq!(n.select(), Selection::Entered);
        n.step(true);
        assert_eq!(n.select(), Selection::Entered);
        assert_eq!(n.select(), Selection::Leaf("b"));
        assert!(!n.step(false));
        assert!(n.escaping());
        assert_eq!(n.select(), Selection::Escaped);
        assert_eq!(n.path(), &[1]);
        assert_eq!(n.index(), 1);
        assert!(!n.step(true));
        assert_eq!(n.select(), Selection::Escaped);
        assert!(n.path().is_empty());
        assert_eq!(n.index(), 1);
        assert!(n.step(true));
        assert!(!n.escaping());
        assert_eq!(n.select(), Selection::Leaf("outside"));
    }
    #[test]
    fn ignored_escape_wraps_in_either_direction_and_reset_clears_it() {
        for forward in [true, false] {
            let mut n = Navigator::new(vec![Node::Branch(vec![Node::Leaf(10), Node::Leaf(20)])]);
            n.select();
            if forward {
                n.step(true);
            }
            assert!(!n.step(forward));
            assert!(n.escaping());
            assert!(n.step(forward));
            assert_eq!(n.select(), Selection::Leaf(if forward { 10 } else { 20 }));
            n.step(forward);
            n.step(forward);
            n.reset();
            assert!(n.path().is_empty());
            assert!(!n.escaping());
            assert_eq!(n.index(), 0);
        }
    }
    #[test]
    fn empty_branches_are_removed_and_single_children_collapse() {
        let mut n = Navigator::new(vec![
            Node::Branch(vec![]),
            Node::Branch(vec![Node::Branch(vec![Node::Leaf(42)])]),
        ]);
        assert_eq!(n.select(), Selection::Leaf(42));
        assert!(n.step(false));
        let mut empty = Navigator::<i32>::new(vec![Node::Branch(vec![])]);
        assert_eq!(empty.select(), Selection::None);
        assert!(!empty.step(true));
    }
    #[test]
    fn going_to_a_leaf_lands_on_it_from_anywhere_and_refuses_anything_else() {
        let mut nav = tree();
        // From the escape slot of the inner branch, the furthest place from it.
        nav.step(true);
        nav.select();
        nav.step(true);
        nav.select();
        nav.step(true);
        nav.step(true);
        assert!(nav.escaping());
        assert!(nav.go_to(&[], 0, &"outside"));
        assert!(!nav.escaping());
        assert_eq!((nav.path(), nav.index()), (&[][..], 0));
        assert_eq!(nav.select(), Selection::Leaf("outside"));
        assert!(nav.go_to(&[1, 1], 1, &"c"));
        assert_eq!((nav.path(), nav.index()), (&[1, 1][..], 1));
        assert_eq!(nav.select(), Selection::Leaf("c"));
        // Each of these leaves the highlight on "c".
        for (path, index, leaf) in [
            (&[1, 1][..], 0, "c"), // another leaf is there
            (&[1][..], 1, "b"),    // a branch is there
            (&[1, 1][..], 2, "c"), // past the end
            (&[0][..], 0, "a"),    // the path runs through a leaf
            (&[5][..], 0, "a"),    // the path leaves the tree
            (&[1, 1, 0][..], 0, "b"),
        ] {
            assert!(!nav.go_to(path, index, &leaf), "{path:?} {index} {leaf}");
            assert_eq!((nav.path(), nav.index()), (&[1, 1][..], 1));
        }
        assert!(nav.go_to(&[1], 0, &"a"));
        assert_eq!(nav.select(), Selection::Leaf("a"));
    }
}
