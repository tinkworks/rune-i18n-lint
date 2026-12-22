#[cfg(test)]
mod tests {
    use rune::{El, text};

    fn probe() -> El {
        text("Only in a test")
    }
}
