use rune::{El, col, text};

pub struct Key(pub u32);
pub const DARK_MODE: Key = Key(1);

/// A settings form of the app's own, not a Rune element.
pub struct Form { rows: Vec<El> }

impl Form {
    /// `id` is a stable row id, `title` a catalog key.
    fn label(&mut self, id: &str, title: Key) -> &mut Self {
        let _ = (id, title);
        self
    }
    fn view(self) -> El { col().children(self.rows) }
}

pub fn settings() -> El {
    let mut f = Form { rows: Vec::new() };
    f.label("dark-mode", DARK_MODE);
    f.view()
}

pub fn title() -> El { text("Settings") }
