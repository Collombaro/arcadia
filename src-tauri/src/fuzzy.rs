//! Busca que perdoa erros de digitação.

/// Cada palavra digitada precisa parecer com o começo de alguma palavra do título.
/// Também vale o texto sem espaços: `darksouls` acha "Dark Souls". Os dois já vêm
/// normalizados.
pub fn matches(search: &str, title: &str) -> bool {
    let joined = |text: &str| text.replace(' ', "");
    let (compact, title_compact) = (joined(search), joined(title));
    if compact.chars().count() >= 4 && title_compact.contains(&compact) {
        return true;
    }
    let words: Vec<Vec<char>> = title.split(' ').map(|w| w.chars().collect()).collect();
    let mut searched = search.split(' ').filter(|word| !word.is_empty()).peekable();
    searched.peek().is_some()
        && searched.all(|word| {
            let word: Vec<char> = word.chars().collect();
            words.iter().any(|title| close(&word, title))
        })
}

/// Erros aceitos: nenhum em palavras curtas e números, 1 a partir de 4 letras, 2 a
/// partir de 8.
fn close(word: &[char], title: &[char]) -> bool {
    if title.starts_with(word) {
        return true;
    }
    let allowed = match word.len() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    };
    if allowed == 0 || word.iter().any(char::is_ascii_digit) {
        return false;
    }
    // A pessoa pode ainda não ter terminado a palavra.
    let shortest = word.len().saturating_sub(allowed);
    let longest = (word.len() + allowed).min(title.len());
    (shortest..=longest).any(|end| distance(word, &title[..end]) <= allowed)
}

/// Letras trocadas, a mais, a menos ou invertidas (Damerau-Levenshtein restrita).
fn distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    rows[0] = (0..=b.len()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let changed = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + changed);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn forgives_typos() {
        for (search, title) in [
            ("hollw knigth", "hollow knight"),
            ("cyberpnuk", "cyberpunk 2077"),
            ("bioshok infinit", "bioshock infinite"),
            ("darksouls", "dark souls iii"),
            ("wicther 3", "the witcher 3 wild hunt"),
            ("assasins", "assassins creed syndicate"),
        ] {
            assert!(matches(search, title), "{search}");
        }
        for (search, title) in [
            ("", "hades"),
            ("hadez 3", "hades"),
            ("doom", "dune"),
            ("fallout 5", "fallout 4"),
            ("abc", "abd"),
        ] {
            assert!(!matches(search, title), "{search}");
        }
    }
}
