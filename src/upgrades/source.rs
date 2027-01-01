fn matches(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    let limit = old.len() + new.len();
    let offset = limit + 1;
    let mut frontier = vec![0; 2 * limit + 3];
    let mut trace = Vec::new();
    for distance in 0..=limit {
        for diagonal in (offset - distance..=offset + distance).step_by(2) {
            let mut x = if diagonal == offset - distance
                || diagonal != offset + distance && frontier[diagonal - 1] < frontier[diagonal + 1]
            {
                frontier[diagonal + 1]
            } else {
                frontier[diagonal - 1] + 1
            };
            let mut y = x + offset - diagonal;
            while x < old.len() && y < new.len() && old[x] == new[y] {
                x += 1;
                y += 1;
            }
            frontier[diagonal] = x;
            if x == old.len() && y == new.len() {
                return backtrack(&trace, x, y);
            }
        }
        trace.push(frontier[offset - distance..=offset + distance].to_vec());
    }
    unreachable!("a finite edit path exists")
}

fn backtrack(trace: &[Vec<usize>], mut x: usize, mut y: usize) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for distance in (1..=trace.len()).rev() {
        let previous = &trace[distance - 1];
        let diagonal = distance + x - y;
        let down = diagonal == 0
            || diagonal != 2 * distance && previous[diagonal - 2] < previous[diagonal];
        let previous_diagonal = if down { diagonal } else { diagonal - 2 };
        let before_x = previous[previous_diagonal];
        let before_y = before_x + distance - 1 - previous_diagonal;
        while x > before_x && y > before_y {
            x -= 1;
            y -= 1;
            pairs.push((x, y));
        }
        x = before_x;
        y = before_y;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        pairs.push((x, y));
    }
    pairs.reverse();
    pairs
}

// Match unchanged lines so their original line endings stay intact.
pub(super) fn preserve(input: &str, edited: &str) -> Result<String, String> {
    let original: Vec<_> = input.split_inclusive('\n').collect();
    let normalized = input.replace("\r\n", "\n");
    let mut edited = edited.replace("\r\n", "\n");
    if !input.ends_with('\n') && edited.ends_with('\n') {
        edited.pop();
    }
    let old: Vec<_> = normalized.split_inclusive('\n').collect();
    let new: Vec<_> = edited.split_inclusive('\n').collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut pairs: Vec<_> = (0..prefix).map(|index| (index, index)).collect();
    pairs.extend(
        matches(
            &old[prefix..old.len() - suffix],
            &new[prefix..new.len() - suffix],
        )
        .into_iter()
        .map(|(a, b)| (a + prefix, b + prefix)),
    );
    pairs.extend((0..suffix).map(|index| (old.len() - suffix + index, new.len() - suffix + index)));
    let mut pairs = pairs.into_iter().peekable();
    let mut source = 0;
    let mut output = String::new();
    for (index, line) in new.iter().enumerate() {
        if let Some(&(old, _)) = pairs.peek().filter(|(_, new)| *new == index) {
            output.push_str(original[old]);
            source = old + 1;
            pairs.next();
        } else if original
            .get(source)
            .or_else(|| original.last())
            .is_some_and(|line| line.ends_with("\r\n"))
        {
            output.push_str(&line.replace('\n', "\r\n"));
        } else {
            output.push_str(line);
        }
    }
    if output.replace('\r', "") != edited {
        return Err("cannot preserve config source bytes; no files changed".into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_matches_form_a_longest_common_subsequence() {
        for a in 0_usize..64 {
            for b in 0_usize..64 {
                let old: Vec<_> = (0..6)
                    .map(|i| if a & (1 << i) == 0 { "a" } else { "b" })
                    .collect();
                let new: Vec<_> = (0..6)
                    .map(|i| if b & (1 << i) == 0 { "a" } else { "b" })
                    .collect();
                let old = &old[..a % 7];
                let new = &new[..b % 7];
                let pairs = matches(old, new);
                assert!(pairs.windows(2).all(|p| p[0].0 < p[1].0 && p[0].1 < p[1].1));
                assert!(pairs.iter().all(|&(i, j)| old[i] == new[j]));
                let mut lengths = vec![vec![0; new.len() + 1]; old.len() + 1];
                for (i, left) in old.iter().enumerate() {
                    for (j, right) in new.iter().enumerate() {
                        lengths[i + 1][j + 1] = if left == right {
                            lengths[i][j] + 1
                        } else {
                            lengths[i][j + 1].max(lengths[i + 1][j])
                        };
                    }
                }
                assert_eq!(pairs.len(), lengths[old.len()][new.len()]);
            }
        }
    }

    #[test]
    fn repeated_lines_and_new_eof_lines_keep_source_endings() {
        let input = "before\r\n\nsame\r\nremove\nsame\n\nend";
        assert_eq!(
            preserve(input, "before\n\nsame\nsame\n\nend\n").unwrap(),
            "before\r\n\nsame\r\nsame\n\nend"
        );
        assert_eq!(
            preserve("before\r\nend", "before\nend\nnew\n").unwrap(),
            "before\r\nend\nnew"
        );
    }
}
