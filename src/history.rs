//! Desfazer e refazer por fotografias do projeto, como na versão em Python.
use crate::model::Project;

pub const LIMIT: usize = 200;

#[derive(Default)]
pub struct History {
    undo: Vec<(String, Project)>,
    redo: Vec<(String, Project)>,
}

impl History {
    /// Guarda o estado anterior a uma mudança com o nome da ação.
    pub fn record(&mut self, label: &str, before: Project) {
        self.undo.push((label.to_string(), before));
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &mut Project) -> Option<String> {
        let (label, before) = self.undo.pop()?;
        let now = std::mem::replace(current, before);
        self.redo.push((label.clone(), now));
        Some(label)
    }

    pub fn redo(&mut self, current: &mut Project) -> Option<String> {
        let (label, after) = self.redo.pop()?;
        let now = std::mem::replace(current, after);
        self.undo.push((label.clone(), now));
        Some(label)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo() {
        let mut h = History::default();
        let mut p = Project::default();
        h.record("Renomear", p.clone());
        p.title = "B".into();
        assert_eq!(h.undo(&mut p).as_deref(), Some("Renomear"));
        assert_eq!(p.title, "Novo projeto");
        assert_eq!(h.redo(&mut p).as_deref(), Some("Renomear"));
        assert_eq!(p.title, "B");
        assert!(!h.can_redo());
    }
}
