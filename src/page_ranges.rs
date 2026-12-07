use std::collections::BTreeSet;

pub fn parse_ranges(input: &str, max_pages: usize) -> BTreeSet<usize> {
    let mut pages = BTreeSet::new();
    for part in input
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let range = if let Some((start, end)) = part.split_once('-') {
            match (start.trim().parse::<usize>(), end.trim().parse::<usize>()) {
                (Ok(start), Ok(end)) => start.min(end)..=start.max(end),
                _ => continue,
            }
        } else {
            match part.parse::<usize>() {
                Ok(page) => page..=page,
                Err(_) => continue,
            }
        };
        pages.extend(
            range
                .filter(|page| (1..=max_pages).contains(page))
                .map(|page| page - 1),
        );
    }
    pages
}

pub fn ranges_str(page_indices: impl IntoIterator<Item = usize>) -> String {
    let pages: Vec<usize> = page_indices
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|index| index + 1)
        .collect();
    let Some(&first) = pages.first() else {
        return "No pages".into();
    };

    let mut ranges = Vec::new();
    let (mut start, mut end) = (first, first);
    for page in pages.into_iter().skip(1) {
        if page == end + 1 {
            end = page;
        } else {
            ranges.push(format_range(start, end));
            start = page;
            end = page;
        }
    }
    ranges.push(format_range(start, end));
    ranges.join(", ")
}

fn format_range(start: usize, end: usize) -> String {
    if start == end {
        start.to_string()
    } else {
        format!("{start}-{end}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_pages_and_reversed_ranges_with_bounds() {
        assert_eq!(
            parse_ranges("1-3, 5, 9-7, 0, 20, bad", 10),
            [0, 1, 2, 4, 6, 7, 8].into_iter().collect()
        );
    }

    #[test]
    fn formats_sorted_unique_page_ranges() {
        assert_eq!(ranges_str([8, 2, 1, 2, 4]), "2-3, 5, 9");
        assert_eq!(ranges_str([]), "No pages");
    }
}
