//! Which sentences a check searches (docs/modules/09-plagiarism-check.md, Scope 4): all of them
//! up to eight; of more, eight spread evenly across the text.

use super::MAX_SEARCHES;

/// The positions searched among `n` searchable sentences, in order: every one when `n` is at
/// most 8; otherwise `round(i × (n − 1) / 7)` for `i` from 0 to 7, rounded to the nearest whole
/// number with halves up. Integer arithmetic: `(2·i·(n−1) + 7) / 14`.
pub fn spread(n: usize) -> Vec<usize> {
    if n <= MAX_SEARCHES {
        return (0..n).collect();
    }
    let steps = MAX_SEARCHES - 1;
    (0..MAX_SEARCHES)
        .map(|i| (2 * i * (n - 1) + steps) / (2 * steps))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_to_eight_are_all_searched() {
        assert!(spread(0).is_empty());
        assert_eq!(spread(3), [0, 1, 2]);
        assert_eq!(spread(8), [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn more_than_eight_are_spread_across_the_text() {
        // The spec's example: 22 × i / 7 = 0, 3.14, 6.29, 9.43, 12.57, 15.71, 18.86, 22.
        assert_eq!(spread(23), [0, 3, 6, 9, 13, 16, 19, 22]);
        // 8 × i / 7 = 0, 1.14, 2.29, 3.43, 4.57, 5.71, 6.86, 8.
        assert_eq!(spread(9), [0, 1, 2, 3, 5, 6, 7, 8]);
        // 49 × i / 7 = 7i: whole numbers stay as they are.
        assert_eq!(spread(50), [0, 7, 14, 21, 28, 35, 42, 49]);
        for n in 9..200 {
            let picked = spread(n);
            assert_eq!(picked.len(), 8);
            assert_eq!((picked[0], picked[7]), (0, n - 1));
            assert!(picked.windows(2).all(|w| w[0] < w[1]), "{n}: {picked:?}");
        }
    }
}
