use super::chapter::{parse_chapter_number, sanitize};
use super::lang::compare_to_case_insensitive_natural_order;

include!("../../tests/fixtures/util/gen/cases.rs");

#[test]
fn parses_generated_corpus_like_original() {
    for &(manga, chapter, expected) in CHAPTER_CASES {
        let actual = parse_chapter_number(manga, chapter, None);
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "parse_chapter_number({manga:?}, {chapter:?})"
        );
    }
}

#[test]
fn sanitizes_generated_corpus_like_original() {
    for &(chapter, title, expected) in SANITIZE_CASES {
        assert_eq!(sanitize(chapter, title), expected, "{chapter:?}|{title:?}");
    }
}

#[test]
fn compares_generated_corpus_like_original() {
    for &(left, right, expected) in COMPARE_CASES {
        let actual = compare_to_case_insensitive_natural_order(left, right).signum();
        assert_eq!(actual, expected, "{left:?} vs {right:?}");
    }
}
