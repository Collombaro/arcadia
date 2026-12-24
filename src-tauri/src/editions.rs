//! O que o título de um jogo diz sobre a versão dele: o nome do jogo e se é uma
//! edição, um remaster, um teste ou um extra. Só saem finais de listas fechadas,
//! então "BioShock Infinite" nunca vira "BioShock".

use crate::library::normalize_title;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Main,
    Edition,
    Remaster,
    Test,
    Extra,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Main => "main",
            Kind::Edition => "edition",
            Kind::Remaster => "remaster",
            Kind::Test => "test",
            Kind::Extra => "extra",
        }
    }

    /// Testes e extras acompanham um jogo; sozinhos, não são o jogo.
    pub fn is_side(self) -> bool {
        matches!(self, Kind::Test | Kind::Extra)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// Nome do jogo, normalizado.
    pub base: String,
    pub kind: Kind,
    /// Nome da edição como a loja escreve. `None` na versão principal.
    pub edition: Option<String>,
    /// O final tirado também aparece em jogos diferentes: não junta sem perguntar.
    pub vague: bool,
}

const TEST: &[&str] = &[
    "public test server",
    "public test realm",
    "public testing",
    "public test",
    "public beta",
    "test server",
    "test realm",
    "technical test",
    "tech test",
    "tech beta",
    "test branch",
    "stress test",
    "playtest",
    "play test",
    "open beta",
    "closed beta",
    "beta test",
    "beta",
    "alpha",
    "ptr",
    "pts",
    "experimental server",
    "experimental",
    "staging branch",
    "demo",
];

const EXTRA: &[&str] = &[
    "original game soundtrack",
    "original soundtrack",
    "official soundtrack",
    "digital soundtrack",
    "soundtrack",
    "ost",
    "digital artbook",
    "digital art book",
    "artbook",
    "art book",
    "wallpapers",
    "digital goodies",
    "goodies",
    "bonus content",
    "content",
    "season pass",
    "dlc",
];

const REMASTER: &[&str] = &[
    "hd remaster",
    "remastered edition",
    "remastered",
    "remaster",
    "redux",
];

const EDITION: &[&str] = &[
    "game of the year edition",
    "game of the year",
    "goty edition",
    "goty",
    "definitive edition",
    "ultimate edition",
    "complete edition",
    "complete collection",
    "legacy edition",
    "enhanced edition",
    "enhanced",
    "special edition",
    "digital deluxe edition",
    "digital deluxe",
    "deluxe edition",
    "deluxe",
    "gold edition",
    "premium edition",
    "standard edition",
    "anniversary edition",
    "collectors edition",
    "directors cut",
    "final cut",
    "extended edition",
    "expanded edition",
    "royal edition",
    "celebration edition",
    "platinum edition",
    "legendary edition",
    "windows edition",
    "pc edition",
];

const VAGUE_EDITION: &[&str] = &["gold", "diamond", "classic", "complete", "hd", "vr"];
const VAGUE_EXTRA: &[&str] = &["bonus", "pack"];

const ENDINGS: &[(&[&str], Kind, bool)] = &[
    (TEST, Kind::Test, false),
    (EXTRA, Kind::Extra, false),
    (REMASTER, Kind::Remaster, false),
    (EDITION, Kind::Edition, false),
    (VAGUE_EDITION, Kind::Edition, true),
    (VAGUE_EXTRA, Kind::Extra, true),
];

fn strip_ending(title: &str) -> Option<(&str, Kind, bool)> {
    // "Tomb Raider: Anniversary" é outro jogo; "10th Anniversary", uma edição.
    if let Some(rest) = title.strip_suffix(" anniversary").and_then(strip_ordinal) {
        return Some((rest, Kind::Edition, false));
    }
    ENDINGS.iter().find_map(|(endings, kind, vague)| {
        endings.iter().find_map(|ending| {
            let rest = title.strip_suffix(ending)?.strip_suffix(' ')?;
            // "20th anniversary edition"
            let rest = if *ending == "anniversary edition" {
                strip_ordinal(rest).unwrap_or(rest)
            } else {
                rest
            };
            // "The Beta" ou "A Demo" não têm nome de jogo antes.
            let named = !matches!(rest, "" | "the" | "a" | "an");
            named.then_some((rest, *kind, *vague))
        })
    })
}

fn strip_ordinal(title: &str) -> Option<&str> {
    let (rest, word) = title.rsplit_once(' ')?;
    let digits = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end))?;
    digits.bytes().all(|b| b.is_ascii_digit()).then_some(rest)
}

pub fn parse(title: &str) -> Parsed {
    let normalized = normalize_title(title);
    let mut base = normalized.as_str();
    let (mut kind, mut vague) = (Kind::Main, false);
    while let Some((rest, found, unsure)) = strip_ending(base) {
        // "Jogo GOTY Soundtrack" é uma trilha, não uma edição.
        if kind == Kind::Main || found.is_side() || (found == Kind::Remaster && !kind.is_side()) {
            kind = found;
        }
        vague |= unsure;
        base = rest;
    }
    let edition = (kind != Kind::Main).then(|| {
        let name = split_display(title, base).1;
        if name.is_empty() { title } else { name }.to_owned()
    });
    Parsed {
        base: base.to_owned(),
        kind,
        edition,
        vague,
    }
}

/// O título sem o nome da edição, como a loja escreve.
pub fn clean_title(title: &str) -> &str {
    let name = split_display(title, &parse(title).base).0;
    if name.is_empty() { title } else { name }
}

fn split_display<'a>(title: &'a str, base: &str) -> (&'a str, &'a str) {
    let separator =
        |c: char| c.is_whitespace() || matches!(c, ':' | '-' | '–' | '—' | '(' | '[' | ',' | '|');
    let mut ends = title.char_indices().map(|(i, _)| i).chain([title.len()]);
    let Some(end) = ends.rfind(|end| normalize_title(&title[..*end]) == base) else {
        return (title, "");
    };
    let name = title[..end].trim_end_matches(separator);
    let edition = title[end..]
        .trim_start_matches(|c| separator(c) || matches!(c, '™' | '®'))
        .trim_end_matches([')', ']', ' ']);
    (name, edition)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(title: &str, base: &str, kind: Kind, edition: Option<&str>, vague: bool) {
        let parsed = parse(title);
        assert_eq!(
            (
                parsed.base.as_str(),
                parsed.kind,
                parsed.edition.as_deref(),
                parsed.vague
            ),
            (base, kind, edition, vague),
            "{title}"
        );
    }

    #[test]
    fn reads_the_version_from_the_title() {
        use Kind::*;
        check("BioShock™", "bioshock", Main, None, false);
        check("BioShock Infinite", "bioshock infinite", Main, None, false);
        check(
            "BioShock™ Remastered",
            "bioshock",
            Remaster,
            Some("Remastered"),
            false,
        );
        check(
            "BioShock: Legacy Edition",
            "bioshock",
            Edition,
            Some("Legacy Edition"),
            false,
        );
        check(
            "Fallout 76 Public Test Server",
            "fallout 76",
            Test,
            Some("Public Test Server"),
            false,
        );
        check(
            "Q.U.B.E. 2 Soundtrack",
            "q u b e 2",
            Extra,
            Some("Soundtrack"),
            false,
        );
        check("Thief Gold", "thief", Edition, Some("Gold"), true);
        check(
            "DEATH STRANDING CONTENT",
            "death stranding",
            Extra,
            Some("CONTENT"),
            false,
        );
        check(
            "Fable - 20th Anniversary Edition",
            "fable",
            Edition,
            Some("20th Anniversary Edition"),
            false,
        );
        check(
            "Jogo GOTY Edition Soundtrack",
            "jogo",
            Extra,
            Some("GOTY Edition Soundtrack"),
            false,
        );
        check(
            "Skyrim (Special Edition)",
            "skyrim",
            Edition,
            Some("Special Edition"),
            false,
        );
        for title in ["Beta", "The Demo", "Gold", "!!!", ""] {
            assert_eq!(parse(title).kind, Main, "{title}");
        }
    }

    #[test]
    fn cleans_the_title() {
        for (title, clean) in [
            ("THIEF: Definitive Edition", "THIEF"),
            ("Control Ultimate Edition", "Control"),
            ("Batman™: Arkham City – GOTY", "Batman™: Arkham City"),
            ("Hades", "Hades"),
            ("Beta", "Beta"),
        ] {
            assert_eq!(clean_title(title), clean);
        }
    }
}
