//! Ranking for the command palette: every typed word must appear in order in
//! the text, and tighter, earlier matches come first.

/// Higher is better; `None` when the word does not match at all.
fn word_score(word: &[char], text: &[char]) -> Option<i64> {
    // A contiguous run beats scattered letters, most of all at a word start.
    let whole = text
        .windows(word.len())
        .enumerate()
        .filter(|(_, window)| *window == word)
        .map(|(at, _)| {
            let starts = at == 0 || !text[at - 1].is_alphanumeric();
            1000 + if starts { 500 } else { 0 } - at.min(400) as i64
        })
        .max();
    if whole.is_some() {
        return whole;
    }
    // Scattered letters only help with longer words, or they match anything.
    if word.len() < 3 {
        return None;
    }
    let mut next = text.iter().enumerate();
    let mut first = None;
    let mut last = 0;
    for letter in word {
        let (at, _) = next.find(|(_, c)| *c == letter)?;
        first.get_or_insert(at);
        last = at;
    }
    let spread = last - first.unwrap_or(0) + 1 - word.len();
    (spread <= word.len() * 2).then(|| 400 - spread as i64 * 10)
}

pub fn score(query: &str, text: &str) -> Option<i64> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    query
        .to_lowercase()
        .split_whitespace()
        .map(|word| word_score(&word.chars().collect::<Vec<_>>(), &text))
        .sum()
}

/// Indexes of the matching texts, best first; equal scores keep their order.
pub fn rank<'a>(query: &str, texts: impl Iterator<Item = &'a str>, limit: usize) -> Vec<usize> {
    let mut found: Vec<(i64, usize)> = texts
        .enumerate()
        .filter_map(|(index, text)| score(query, text).map(|score| (score, index)))
        .collect();
    found.sort_by_key(|&(score, index)| (-score, index));
    found.truncate(limit);
    found.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXTS: [&str; 4] = [
        "Offline sync for subscription changes hb-b1",
        "Status: Done",
        "Gift a subscription hb-c1",
        "Conflict screen for edits made offline hb-b3",
    ];

    fn ranked(query: &str) -> Vec<usize> {
        rank(query, TEXTS.into_iter(), 10)
    }

    #[test]
    fn every_word_must_match() {
        assert_eq!(ranked("offline sync"), [0]);
        assert_eq!(ranked("b3"), [3]);
        assert!(ranked("offline zebra").is_empty());
    }

    #[test]
    fn word_starts_and_early_matches_come_first() {
        assert_eq!(ranked("offline"), [0, 3]);
        assert_eq!(ranked("done"), [1]);
    }

    #[test]
    fn skipped_letters_still_find_a_word() {
        assert_eq!(ranked("sbscrptn"), [2, 0]);
        assert_eq!(ranked(""), [0, 1, 2, 3]);
    }
}
