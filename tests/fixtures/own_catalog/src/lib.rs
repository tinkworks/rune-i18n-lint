use rune::{El, row, text};

/// The app's own catalog: keys are constants, text comes from a lookup.
pub mod k {
    pub struct Key(pub &'static str);
    pub const ADD_TODO: Key = Key("todo.add");
    pub const CLEAR_DONE: Key = Key("todo.clear_done");
}

pub struct Catalog;
impl Catalog {
    pub fn text(&self, _key: k::Key) -> String { String::new() }
}

pub fn toolbar(c: &Catalog) -> El {
    row()
        .child(text(c.text(k::ADD_TODO)))
        .child(text(c.text(k::CLEAR_DONE)).label(c.text(k::CLEAR_DONE)))
}
