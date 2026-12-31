use super::*;

pub(super) fn byte_range_to_char_range(source: &str, bytes: &Range<usize>) -> Range<usize> {
    let start = source
        .char_indices()
        .take_while(|(byte, _)| *byte < bytes.start)
        .count();
    let end = source
        .char_indices()
        .take_while(|(byte, _)| *byte < bytes.end)
        .count();
    start..end
}

pub(super) fn char_index_to_byte_offset(source: &str, char_idx: usize) -> usize {
    source
        .char_indices()
        .nth(char_idx)
        .map(|(byte, _)| byte)
        .unwrap_or(source.len())
}

#[cfg(test)]
mod tests {
    use super::{byte_range_to_char_range, char_index_to_byte_offset};

    #[test]
    fn converts_utf8_byte_spans_to_editor_character_indices() {
        let source = "A雪\nx";
        let range = source.find('x').unwrap()..source.len();

        assert_eq!(byte_range_to_char_range(source, &range), 3..4);
        assert_eq!(
            char_index_to_byte_offset(source, 3),
            source.find('x').unwrap()
        );
    }
}
