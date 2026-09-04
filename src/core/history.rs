//! Undo/redo.
//!
//! Deliberately built in Milestone 1 rather than retrofitted: once several
//! codecs and a rich document model exist, threading an edit journal back
//! through all of them is a rewrite. The cost now is one small file.
//!
//! Every edit is recorded as its *inverse-able* form — an insertion knows the
//! text it added, a deletion knows the text it removed — so undo never needs to
//! consult the buffer's prior state.

/// A single reversible change. Offsets are UTF-16 code units, as everywhere
/// else on the boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Insert {
        at: usize,
        text: String,
    },
    Delete {
        at: usize,
        text: String,
    },
    /// Several edits that must undo as a single step. A replace-selection is a
    /// delete followed by an insert; undoing it half-way would be a bug the user
    /// would notice immediately.
    Compound(Vec<Edit>),
}

impl Edit {
    /// The change that undoes this one.
    pub fn inverse(&self) -> Edit {
        match self {
            Edit::Insert { at, text } => Edit::Delete {
                at: *at,
                text: text.clone(),
            },
            Edit::Delete { at, text } => Edit::Insert {
                at: *at,
                text: text.clone(),
            },
            // Reverse the order as well as each step: the last change applied
            // must be the first one undone.
            Edit::Compound(edits) => {
                Edit::Compound(edits.iter().rev().map(Edit::inverse).collect())
            }
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a change the user just made. This invalidates the redo stack —
    /// standard editor semantics: editing after undoing forks the timeline.
    pub fn record(&mut self, edit: Edit) {
        self.undo.push(edit);
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Pop the last edit and move it to the redo stack.
    pub fn take_undo(&mut self) -> Option<Edit> {
        let edit = self.undo.pop()?;
        self.redo.push(edit.clone());
        Some(edit)
    }

    /// Pop the last undone edit and move it back to the undo stack.
    pub fn take_redo(&mut self) -> Option<Edit> {
        let edit = self.redo.pop()?;
        self.undo.push(edit.clone());
        Some(edit)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
