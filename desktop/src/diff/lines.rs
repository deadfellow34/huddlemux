//! Which lines two texts share, by Myers' greedy walk over the edit graph.
use super::patch::Kind;

/// Edits followed before the rest counts as one replacement.
const MOST: usize = 400;

type Steps<'a> = Vec<(Kind, &'a str)>;

pub fn compare<'a>(old: &[&'a str], new: &[&'a str]) -> Steps<'a> {
    let (head, tail) = ends(old, new);
    let (gone, come) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let steps = walk(gone, come, MOST).unwrap_or_else(|| {
        let mark = |kind: Kind| move |line: &&'a str| (kind, *line);
        let gone = gone.iter().map(mark(Kind::Removed));
        gone.chain(come.iter().map(mark(Kind::Added))).collect()
    });
    framed(old, head, steps, tail)
}
/// The same, or None when it takes more than `most` edits.
pub fn near<'a>(old: &[&'a str], new: &[&'a str], most: usize) -> Option<Steps<'a>> {
    let (head, tail) = ends(old, new);
    let (gone, come) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    Some(framed(old, head, walk(gone, come, most)?, tail))
}
/// How much both begin with and, behind that, how much both end with.
pub fn ends(old: &[&str], new: &[&str]) -> (usize, usize) {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - head;
    let ends = old.iter().rev().zip(new.iter().rev());
    let tail = ends.take(room).take_while(|(a, b)| a == b).count();
    (head, tail)
}
fn framed<'a>(old: &[&'a str], head: usize, steps: Steps<'a>, tail: usize) -> Steps<'a> {
    let same = |line: &&'a str| (Kind::Same, *line);
    let (head, tail) = (&old[..head], &old[old.len() - tail..]);
    let head = head.iter().map(same).chain(steps);
    head.chain(tail.iter().map(same)).collect()
}

/// For every number of edits the walk keeps how far it got on each diagonal,
/// then follows those marks back. None when the texts differ too much.
fn walk<'a>(old: &[&'a str], new: &[&'a str], most: usize) -> Option<Steps<'a>> {
    let (n, m) = (old.len(), new.len());
    let most = (n + m).min(most);
    let at = |k: isize| (k + most as isize + 1) as usize;
    let down = |v: &[usize], k: isize, d: isize| k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]);
    let mut v = vec![0usize; 2 * most + 3];
    let mut trail = Vec::new();
    'edits: for d in 0..=most as isize {
        trail.push(v.clone());
        for k in (-d..=d).step_by(2) {
            let mut x = if down(&v, k, d) {
                v[at(k + 1)]
            } else {
                v[at(k - 1)] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && old[x] == new[y] {
                (x, y) = (x + 1, y + 1)
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                break 'edits;
            }
        }
        if d == most as isize {
            return None;
        }
    }
    let mut steps = Vec::new();
    let (mut x, mut y) = (n, m);
    for (d, v) in trail.iter().enumerate().rev() {
        let (d, k) = (d as isize, x as isize - y as isize);
        let before = if down(v, k, d) { k + 1 } else { k - 1 };
        let start = v[at(before)];
        let start_y = start as isize - before;
        while x > start && y as isize > start_y {
            (x, y) = (x - 1, y - 1);
            steps.push((Kind::Same, old[x]))
        }
        if d > 0 {
            if x == start {
                y -= 1;
                steps.push((Kind::Added, new[y]))
            } else {
                x -= 1;
                steps.push((Kind::Removed, old[x]))
            }
        }
    }
    steps.reverse();
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps must give both texts back, whatever they say is shared.
    fn check(old: &str, new: &str) -> usize {
        let (a, b): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
        let steps = compare(&a, &b);
        let side = |not: Kind| -> Vec<&str> {
            let kept = steps.iter().filter(|(k, _)| *k != not);
            kept.map(|(_, l)| *l).collect()
        };
        assert_eq!(side(Kind::Added), a);
        assert_eq!(side(Kind::Removed), b);
        steps.iter().filter(|(k, _)| *k != Kind::Same).count()
    }

    #[test]
    fn both_texts_come_back_with_the_fewest_edits() {
        assert_eq!(check("", ""), 0);
        assert_eq!(check("a", ""), 1);
        assert_eq!(check("", "a\nb"), 2);
        assert_eq!(check("a\nb\nc", "a\nb\nc"), 0);
        assert_eq!(check("a\nb\nc\na\nb\nb\na", "c\nb\na\nb\na\nc"), 5);
        assert_eq!(check("a\nx\nb\ny\nc", "a\nb\nz\nc"), 3);
        assert_eq!(check("x\nx", "x"), 1);
    }

    #[test]
    fn many_small_texts_hold() {
        // Every pair of texts over two letters, up to five lines long.
        let texts: Vec<String> = (0..63u32)
            .map(|n| {
                let bits = n + 1;
                let len = 31 - bits.leading_zeros();
                (0..len)
                    .map(|i| if bits >> i & 1 == 1 { "a" } else { "b" })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect();
        for a in &texts {
            for b in &texts {
                let (long, short) = (a.lines().count(), b.lines().count());
                let edits = check(a, b);
                assert!(edits >= long.abs_diff(short) && edits <= long + short);
            }
        }
    }

    #[test]
    fn a_limit_is_kept() {
        let (a, b) = (["a", "b", "c", "d"], ["a", "x", "y", "d"]);
        assert_eq!(near(&a, &b, 3), None);
        assert_eq!(near(&a, &b, 4), Some(compare(&a, &b)));
        assert_eq!(near(&a, &a, 0).map(|steps| steps.len()), Some(4));
    }

    #[test]
    fn texts_that_share_too_little_are_one_replacement() {
        let old: Vec<_> = (0..900).map(|i| format!("eski {i}")).collect();
        let new: Vec<_> = (0..900).map(|i| format!("yeni {i}")).collect();
        assert_eq!(check(&old.join("\n"), &new.join("\n")), 1800);
    }
}
