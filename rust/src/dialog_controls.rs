//! Shared ASCII footer buttons: only fully visible labels are clickable.
pub fn hit(width: usize, column: u16, footer: &str, label: &str) -> bool {
    let Some(start) = footer.find(label) else {
        return false;
    };
    let end = start + label.len();
    end <= width && (start..end).contains(&usize::from(column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_reject_clipped_and_adjacent_clicks() {
        let footer = "[Back] [Up] [Down]";
        assert!(hit(18, 0, footer, "[Back]"));
        assert!(!hit(18, 6, footer, "[Back]"));
        assert!(hit(18, 7, footer, "[Up]"));
        assert!(!hit(15, 13, footer, "[Down]"));
        assert!(!hit(18, u16::MAX, footer, "[Down]"));
    }
}
