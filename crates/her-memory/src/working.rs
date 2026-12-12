//! Working memory: per-session `TodoManager` and `Scratchpad` (`R-P2-05`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: usize,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Default, Clone)]
pub struct TodoManager {
    items: Vec<TodoItem>,
    next_id: usize,
}

impl TodoManager {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }

    pub fn add(&mut self, text: impl Into<String>) -> TodoItem {
        let item = TodoItem {
            id: self.next_id,
            text: text.into(),
            done: false,
        };
        self.next_id += 1;
        self.items.push(item.clone());
        item
    }

    pub fn complete(&mut self, id: usize) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.done = true;
            return true;
        }
        false
    }

    pub fn list(&self) -> &[TodoItem] {
        &self.items
    }
}

#[derive(Debug, Default, Clone)]
pub struct Scratchpad {
    notes: BTreeMap<String, String>,
}

impl Scratchpad {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.notes.insert(key.into(), value.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.notes.get(key).map(String::as_str)
    }
}
