//! What never leaves the machine on the page “What I changed” (the spec
//! 6.3): secret keys and seed words, which stop it, and paths and e-mail
//! addresses in typed words, which are replaced (T-67).

use std::collections::HashSet;
use std::ops::Range;
use std::sync::OnceLock;

use crate::project::{Result, err};

/// T-65, second text: said where a secret is typed.
pub const NOT_KEPT: &str =
    "Not kept: this looks like a secret key or seed words. Nothing was changed.";
/// T-83.
pub const LEFT_OUT: &str = "[words left out: they look like a secret key or seed words]";
/// T-67.
const PATH: &str = "[a path]";
const ADDRESS: &str = "[an e-mail address]";

/// The BIP-39 English list, byte for byte the one the recovery check uses.
const BIP39: &str = include_str!("bip39-english.txt");

/// The beginnings of an extended private key.
const KEYS: [&str; 10] = [
    "xprv", "tprv", "yprv", "zprv", "uprv", "vprv", "Yprv", "Zprv", "Uprv", "Vprv",
];

/// The marks that stand beside a word, or beside a part of a key, in a list, a
/// table, a diff, a quote or code. No digit is one: it can be part of a key.
const MARKS: &str = "-*+|>•`_";
/// The marks of a numbered list, which the number beside them explains.
const NUMBERING: &str = ".)(:#";
/// What a list in code, in JSON or on one line puts around and between words.
const QUOTING: &str = ";/\\\"'“”‘’«»()[]{}<>";
/// The marks of a sentence, a quote or a bracket that may stand straight after a
/// key's last character.
const STOPS: &str = ".,;:!?\"'“”‘’«»)]}";

/// The lengths a codex32 card has: BIP-93's for seeds of 16, 20, 24, 28, 32 and
/// 64 bytes, then those the pinned ms-codec writes (`VALID_STR_LENGTHS`,
/// `VALID_MNEM_STR_LENGTHS`).
const CARD_LENGTHS: [usize; 16] = [
    48, 54, 61, 67, 74, 127, 50, 56, 62, 69, 75, 51, 58, 64, 70, 77,
];

fn words() -> &'static HashSet<&'static str> {
    static WORDS: OnceLock<HashSet<&str>> = OnceLock::new();
    // A word is fixed by its first four letters, and people write and engrave
    // a phrase that way, so those count as the word.
    WORDS.get_or_init(|| {
        (BIP39.split_whitespace())
            .flat_map(|w| [w, w.get(..4).unwrap_or(w)])
            .collect()
    })
}

/// Whether what stands between two words leaves them in one row: blanks,
/// commas, numbers and [`MARKS`], a number with more.
fn between(gap: &str) -> bool {
    let numbered = gap.contains(|c: char| c.is_ascii_digit());
    gap.chars().all(|c| {
        c.is_whitespace()
            || c.is_ascii_digit()
            || c == ','
            || MARKS.contains(c)
            || numbered && NUMBERING.contains(c)
    })
}

/// The same with [`QUOTING`] passed over.
fn between_quoted(gap: &str) -> bool {
    between(&gap.replace(|c| QUOTING.contains(c), ""))
}

/// Twelve or more words of the list in a row, whole or cut to four letters.
fn seed_words(s: &str, between: fn(&str) -> bool, out: &mut Vec<Range<usize>>) {
    let mut run: Vec<Range<usize>> = vec![];
    let mut start = None;
    let mut close = |run: &mut Vec<Range<usize>>| {
        if let (true, Some(a), Some(b)) = (run.len() >= 12, run.first(), run.last()) {
            out.push(a.start..b.end);
        }
        run.clear();
    };
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        if c.is_alphabetic() {
            start.get_or_insert(i);
            continue;
        }
        let Some(a) = start.take() else { continue };
        if run
            .last()
            .is_some_and(|w: &Range<usize>| !between(&s[w.end..a]))
        {
            close(&mut run);
        }
        if words().contains(s[a..i].to_lowercase().as_str()) {
            run.push(a..i);
        } else {
            close(&mut run);
        }
    }
    close(&mut run);
}

/// How many letters and digits `s` starts with.
fn alnum(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_alphanumeric).count()
}

/// Codex32 cards written in groups of four, parted by blanks, commas or
/// dashes: from `ms1` on, every group has four characters but the last. `ms1`
/// stands wherever the unbroken form is found, a label before it or not.
/// Only where a letter or a digit is glued before it (`rooms1a`) does the next
/// character have to be the threshold digit of BIP-93 or one mistyped for it:
/// in doubt the person is stopped (ruled 2026-12-25).
fn grouped_cards(s: &str, out: &mut Vec<Range<usize>>) {
    let parts = |c: char| c.is_whitespace() || c == ',' || c == '-';
    for (i, _) in s.to_ascii_lowercase().match_indices("ms1") {
        let after = alnum(&s[i + 3..]);
        if after > 1 {
            continue;
        }
        let (mut len, mut end) = (3 + after, i + 3 + after);
        let mut rest = &s[end..];
        let glued = s[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let next = s[i + 3..].trim_start_matches(parts);
        if glued && !next.starts_with(|c: char| c.is_ascii_digit() || "oOlLiI".contains(c)) {
            continue;
        }
        while rest.starts_with(parts) {
            rest = rest.trim_start_matches(parts);
            let token = &rest[..rest.find(parts).unwrap_or(rest.len())];
            let n = alnum(token);
            if n == 0 || n > 4 {
                break;
            }
            len += n;
            end = s.len() - rest.len() + n;
            // A shorter group, or one with something after it, is the last.
            if n < 4 || n < token.len() {
                break;
            }
            rest = &rest[n..];
        }
        if len >= 23 {
            out.push(i..end);
        }
    }
}

/// An extended private key or a key in wallet import format written in groups
/// of one length, parted by blanks, commas or dashes. Only the last group may
/// be shorter. Groups have three characters or more.
fn grouped_keys(s: &str, out: &mut Vec<Range<usize>>) {
    let parts = |c: char| c.is_whitespace() || c == ',' || c == '-';
    for (i, c) in s.char_indices() {
        let wif = "5KL9c".contains(c);
        let glued = s[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if glued || !wif && !KEYS.iter().any(|k| s[i..].starts_with(k)) {
            continue;
        }
        let width = alnum(&s[i..]);
        if width < 3 {
            continue;
        }
        let (mut len, mut end, mut digit) = (0, i, false);
        let mut rest = &s[i..];
        loop {
            let n = alnum(rest);
            if n == 0 || n > width || rest[..n].contains(['0', 'O', 'I', 'l']) {
                break;
            }
            digit |= rest[..n].contains(|c: char| c.is_ascii_digit());
            len += n;
            end = s.len() - rest.len() + n;
            let next = rest[n..].trim_start_matches(parts);
            if n < width || next.len() == rest.len() - n {
                break;
            }
            rest = next;
        }
        if digit && (wif && matches!(len, 51 | 52) || !wif && len >= 24 && end > i + width) {
            out.push(i..end);
        }
    }
}

/// How far a key goes on, over line ends too. `s` is what follows its prefix of
/// `prefix` bytes; the answer is the bytes of `s` it takes, and how many of
/// them are characters of the key, line ends and marks not counted.
///
/// A further line is taken while the key is shorter than its kind can be (111
/// for an extended key, 127 for a card), if the run it starts with has a digit
/// or is long, or if it is one run of the key's alphabet that is as long as the
/// line before or brings the key to a length it can have. The first line after
/// the prefix's may be longer than that one: a label or the prefix alone makes
/// the first line short.
///
/// One of [`STOPS`] may follow a line. With words after it on that line, a line
/// without a digit that is not long is taken only if it closes the key, and a
/// line of digits alone is the number of a list. After a line with such a mark
/// the next is taken only if it is of the key's alphabet and closes the key, or
/// is another substantial line of the same alphabet. Wrapped lines can differ
/// in width even when they all end in punctuation.
fn over_lines(s: &str, prefix: usize, card: bool) -> (usize, usize) {
    let mark = |c: char| c.is_whitespace() || MARKS.contains(c);
    let end_of_run = |c: char| mark(c) || STOPS.contains(c);
    let fits = |b: u8| {
        if card {
            b"qpzry9x8gf2tvdw0s3jn54khce6mua7l".contains(&b.to_ascii_lowercase())
        } else {
            b.is_ascii_alphanumeric() && !b"0OIl".contains(&b)
        }
    };
    let mut end = alnum(s);
    let mut chars = end;
    // The length of the line before, the prefix with it where it stands there.
    let mut width = prefix + chars;
    let mut first = true;
    while prefix + chars < if card { 127 } else { 111 } {
        let rest = &s[end..];
        let line = rest.trim_start_matches(end_of_run);
        let gap = rest.len() - line.len();
        let run = alnum(line);
        let after = &line[run..];
        if !rest[..gap].contains('\n') || run == 0 || !after.chars().next().is_none_or(end_of_run) {
            break;
        }
        let total = prefix + chars + run;
        // A card that already has a length of its kind may be whole: a shorter
        // line then closes nothing.
        let closes = if card {
            CARD_LENGTHS.contains(&total)
                && (!CARD_LENGTHS.contains(&(prefix + chars)) && (run >= 8 || run < width)
                    || run >= 16
                    || run >= 8 && line[..run].contains(|c: char| c.is_ascii_digit()))
        } else {
            total == 111
        };
        // A code or slant mark may stand between the key and that mark.
        let stopped = after
            .trim_start_matches(|c| MARKS.contains(c))
            .starts_with(|c| STOPS.contains(c));
        let alone = after.chars().take_while(|&c| c != '\n').all(end_of_run);
        if stopped && !alone && line[..run].bytes().all(|b| b.is_ascii_digit()) {
            break;
        }
        // A bare prefix in a list of the kinds is followed by a line of its own length.
        let as_long = if first {
            run >= width && run > prefix
        } else {
            run == width
        };
        // A heading naming the kind and a sentence beginning with that kind
        // are separate. The second prefix is scanned in its own right.
        // A real key has a digit near its beginning; a sentence has none.
        let digit = line[..run].contains(|c: char| c.is_ascii_digit());
        if first && chars == 0 && !card && !digit && KEYS.iter().any(|k| line.starts_with(k)) {
            break;
        }
        let alphabet = line[..run].bytes().all(fits);
        let goes_on = alphabet && (alone && (as_long || run >= 8 || closes) || stopped && closes);
        let marked = rest[..gap].contains(|c| STOPS.contains(c));
        if marked && !(goes_on && (closes || run >= 8)) {
            break;
        }
        let long = run >= 16 || line[..run].contains(|c: char| c.is_ascii_digit());
        if !long && !goes_on {
            break;
        }
        end += gap + run;
        chars += run;
        width = run;
        first = false;
    }
    (end, chars)
}

/// Where `s` holds what looks like a secret key or seed words.
pub(crate) fn spans(s: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    seed_words(s, between, &mut out);
    // A row that stands unquoted is judged as it stands: what is quoted beside
    // it does not make it longer.
    let mut quoted = vec![];
    seed_words(s, between_quoted, &mut quoted);
    quoted.retain(|q| !out.iter().any(|r| r.start < q.end && q.start < r.end));
    out.append(&mut quoted);
    grouped_cards(s, &mut out);
    grouped_keys(s, &mut out);
    // A codex32 card in any mix of small and capital letters: a mixed one is no
    // valid card (BIP-93), but its secret can be got back from it.
    let small = s.to_ascii_lowercase();
    let cards = small.match_indices("ms1").map(|(i, m)| (i, m.len()));
    let keys = KEYS
        .iter()
        .flat_map(|k| s.match_indices(k).map(|(i, m)| (i, m.len())));
    let keys = keys.map(|at| (at, false));
    for ((i, len), card) in keys.chain(cards.map(|at| (at, true))) {
        let (end, chars) = over_lines(&s[i + len..], len, card);
        if chars >= 20 {
            out.push(i..i + len + end);
        }
    }
    // A private key in wallet import format.
    let mut at = 0;
    for run in s.split(|c: char| !c.is_ascii_alphanumeric()) {
        if matches!(run.len(), 51 | 52)
            && run.starts_with(['5', 'K', 'L', '9', 'c'])
            && !run.contains(['0', 'O', 'I', 'l'])
        {
            out.push(at..at + run.len());
        }
        // Past the run and the one character that ended it.
        at += run.len();
        at += s[at..].chars().next().map_or(0, char::len_utf8);
    }
    out
}

/// The forms a text is judged in, so that nothing that parts its words or a
/// key's beginning hides a secret: as it stands, with every run of white space,
/// control and zero-width characters as one blank, and as a reason or a name
/// is kept.
fn forms(s: &str) -> [String; 3] {
    let parts = |c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
    };
    let blanked: Vec<&str> = s.split(parts).filter(|w| !w.is_empty()).collect();
    [s.to_owned(), blanked.join(" "), crate::overrides::said(s)]
}

pub fn holds_secret(s: &str) -> bool {
    forms(s).iter().any(|f| !spans(f).is_empty())
}

/// What in `s` looks like a secret, each as it stands.
pub(crate) fn found(s: &str) -> Vec<&str> {
    spans(s).into_iter().map(|r| &s[r]).collect()
}

/// Whether a text Studio itself cut short (`…`) may hold the beginning of a
/// secret. Only for a text of which nothing whole is left: what stands before
/// each `…` is judged by how it begins.
pub(crate) fn cut_secret(s: &str) -> bool {
    s.match_indices('…')
        .any(|(end, _)| cut_key(&s[..end]) || cut_phrase(&s[..end]))
}

/// A key or a card: 8 or more characters that begin like one.
fn cut_key(s: &str) -> bool {
    let n = (s.bytes().rev())
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let run = &s[s.len() - n..];
    let wif = run.starts_with(['5', 'K', 'L', '9', 'c']) && !run.contains(['0', 'O', 'I', 'l']);
    n >= 8
        && (wif
            || KEYS.iter().any(|k| run.starts_with(k))
            || run.to_ascii_lowercase().starts_with("ms1"))
}

/// A run of the list: the first words of a phrase.
fn cut_phrase(s: &str) -> bool {
    let from = s.rfind('“').map_or(0, |n| n + '“'.len_utf8());
    // Commas, numbers and marks between the words are passed over, as above.
    let parts = |c: char| c.is_whitespace() || c == ',' || MARKS.contains(c) || QUOTING.contains(c);
    let mut said: Vec<&str> = (s[from..].split(parts))
        .map(|w| w.trim_matches(|c: char| c.is_ascii_digit() || NUMBERING.contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    // The last word may be cut too.
    if s.ends_with(char::is_alphabetic) {
        said.pop();
    }
    let run = (said.iter().rev())
        .take_while(|w| words().contains(w.to_lowercase().as_str()))
        .count();
    run >= 5
}

/// The same, but for what `wallet` says the wallet's own source holds.
pub(crate) fn holds_typed_secret(s: &str, wallet: &dyn Fn(&str) -> bool) -> bool {
    (forms(s).iter()).any(|f| spans(f).into_iter().any(|r| !wallet(&f[r])))
}

/// Only an occurrence already in this field can stay. Each one counts once,
/// in each of the same forms as the check for a new field.
pub(crate) fn keep_edit(old: &str, new: &str) -> Result<()> {
    for (before, after) in forms(old).iter().zip(forms(new)) {
        let mut left = found(before);
        for part in found(&after) {
            let Some(i) = left.iter().position(|w| *w == part) else {
                return err(NOT_KEPT);
            };
            left.swap_remove(i);
        }
    }
    Ok(())
}

/// Refuse words as they are typed, so that no record ever holds them.
pub(crate) fn keep(typed: &str) -> Result<()> {
    if holds_secret(typed) {
        return err(NOT_KEPT);
    }
    Ok(())
}

/// Whether a path or an address may start after `before`.
fn opens(before: Option<char>) -> bool {
    before.is_none_or(|c| c.is_whitespace() || "\"'“‘(<[{=:,;`—–→|>".contains(c))
}

fn ends(c: char) -> bool {
    c.is_whitespace() || "\"'”’<>`|".contains(c)
}

/// How long the path that starts `s` is, or 0.
fn path(s: &str) -> usize {
    let b = s.as_bytes();
    let slashes = |from: usize| s[from..].len() - s[from..].trim_start_matches('/').len();
    let head = if s.starts_with("~/") {
        2
    } else if s.starts_with('/') {
        slashes(0)
    } else if b.len() > 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'/' | b'\\')
    {
        2 + slashes(2).max(1)
    } else {
        return 0;
    };
    // Slashes with nothing after them are no path.
    if s[head..]
        .chars()
        .next()
        .is_none_or(|c| ends(c) || ".,;:!?)".contains(c))
    {
        return 0;
    }
    let n = s.find(ends).unwrap_or(s.len());
    s[..n]
        .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}'])
        .len()
}

/// The e-mail addresses in `s`.
fn addresses(s: &str) -> Vec<Range<usize>> {
    let local = |c: char| c.is_alphanumeric() || "._%+-".contains(c);
    let host = |c: char| c.is_alphanumeric() || ".-".contains(c);
    s.match_indices('@')
        .filter_map(|(i, _)| {
            let from = s[..i]
                .rfind(|c| !local(c))
                .map_or(0, |n| n + s[n..].chars().next().map_or(1, char::len_utf8));
            let rest = &s[i + 1..];
            let name =
                rest[..rest.find(|c| !host(c)).unwrap_or(rest.len())].trim_end_matches(['.', '-']);
            (from < i && name.contains('.')).then(|| from..i + 1 + name.len())
        })
        .collect()
}

/// Whether `s` ends in the scheme of an address on the net.
fn web(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    ["http:", "https:"].iter().any(|scheme| {
        s.strip_suffix(scheme)
            .is_some_and(|before| !before.ends_with(char::is_alphanumeric))
    })
}

/// `s` with its paths and e-mail addresses replaced, but for those `wallet`
/// says the wallet's own source holds.
pub(crate) fn scrub(s: &str, wallet: &dyn Fn(&str) -> bool) -> String {
    let mut s = s.to_owned();
    for r in addresses(&s).into_iter().rev() {
        if !wallet(&s[r.clone()]) {
            s.replace_range(r, ADDRESS);
        }
    }
    let mut out = String::new();
    let mut before = None;
    let mut at = 0;
    while let Some(c) = s[at..].chars().next() {
        // `http://host` and `https://host` are addresses on the net; what
        // follows any other `name://` is looked at as a path.
        let url = s[at..].starts_with("//") && !s[at..].starts_with("///") && web(&out);
        let n = if opens(before) && !url {
            path(&s[at..])
        } else {
            0
        };
        if n > 0 {
            let found = &s[at..at + n];
            out.push_str(if wallet(found) { found } else { PATH });
            before = found.chars().next_back();
            at += n;
        } else {
            out.push(c);
            before = Some(c);
            at += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_addresses_are_replaced_and_slashes_are_not() {
        let none = |_: &str| false;
        for (typed, kept) in [
            ("in /a/b.", "in [a path]."),
            ("“~/x y”", "“[a path] y”"),
            ("at D:/w, now", "at [a path], now"),
            ("24/7 and / or //", "24/7 and / or //"),
            ("see file:///home/a/b.", "see file:[a path]."),
            ("at //home/a/b now", "at [a path] now"),
            ("C://Users/a", "[a path]"),
            ("file://host/home/a", "file:[a path]"),
            ("http://x.example/a // as is", "http://x.example/a // as is"),
            ("HTTPS://example.org/a", "HTTPS://example.org/a"),
            ("at File://host/home/a", "at File:[a path]"),
            ("vscode://file/home/a", "vscode:[a path]"),
            ("xhttp://host/home/a", "xhttp:[a path]"),
            ("ask a.b@c-d.example.", "ask [an e-mail address]."),
            ("@image-url and a@b", "@image-url and a@b"),
            ("my notes—/home/a/b", "my notes—[a path]"),
            ("notes→~/a, or|/home/a", "notes→[a path], or|[a path]"),
            (
                "Ein-/Ausgabe, +/-5 and 5%/year",
                "Ein-/Ausgabe, +/-5 and 5%/year",
            ),
        ] {
            assert_eq!(scrub(typed, &none), kept);
        }
    }

    #[test]
    fn twelve_words_are_seen_through_commas_and_numbers() {
        let eleven = "abandon ".repeat(11);
        assert!(holds_secret(&format!("{eleven}about.")));
        assert!(holds_secret(&format!("{eleven}, about")));
        assert!(holds_secret(&format!("{}about", "abandon,".repeat(11))));
        for (before, after) in [
            ("", " "),
            ("", ". "),
            ("", ") "),
            ("(", ") "),
            ("#", ": "),
            ("", " - "),
        ] {
            let listed: String = (1..=12)
                .map(|n| format!("{before}{n}{after}abandon "))
                .collect();
            assert!(holds_secret(&listed), "{listed}");
        }
        // Without a number, other marks still end a run.
        assert!(!holds_secret(&format!("{eleven}. about")));
        assert!(!holds_secret(&eleven));
    }

    #[test]
    fn twelve_shortened_words_are_seen() {
        // BIP-39's first test phrase, each word cut to its first four letters.
        let eleven = "aban ".repeat(11);
        let numbered: String = (1..=12).map(|n| format!("{n}. aban ")).collect();
        for text in [
            format!("{eleven}abou"),
            format!("{eleven}abou").to_uppercase(),
            format!("{}abou", "aban,".repeat(11)),
            numbered,
            // Whole and shortened words mixed.
            format!("{}about", "aban abandon ".repeat(6)),
            "aban abil able abou abov abse abso abst absu abus acce acci".to_owned(),
        ] {
            assert!(holds_secret(&text), "{text}");
        }
        for text in [
            eleven.clone(),
            // Three letters of a longer word, and five, are no word.
            "aba ".repeat(12),
            "aband ".repeat(12),
            "so if you want to add one more key to the set you can do it now and \
             then go on as you did the last time, step by step, all the way to the end"
                .to_owned(),
        ] {
            assert!(!holds_secret(&text), "{text}");
        }
        // The beginning of a phrase that Studio cut short.
        assert!(cut_secret(&format!("{}…", "aban ".repeat(5))));
    }

    #[test]
    fn a_card_in_groups_of_four_is_seen() {
        // The BIP-93 test card.
        let card = "ms10testsxxxxxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw";
        let grouped = |by: &str, s: &str| {
            let c: Vec<char> = s.chars().collect();
            (c.chunks(4).map(|g| g.iter().collect::<String>()))
                .collect::<Vec<_>>()
                .join(by)
        };
        // Each text, and whether it stops.
        let mut table: Vec<(String, bool)> = vec![];
        // Plain, and grouped however the groups are parted.
        table.push((card.to_owned(), true));
        for by in [" ", "-", "\n", ", "] {
            table.push((grouped(by, card), true));
        }
        table.push((format!("ms1 {}", grouped(" ", &card[3..])), true));
        // A label glued to the card.
        for label in ["card:", "seed=", "(share/"] {
            table.push((format!("{label}{}", grouped(" ", card)), true));
        }
        // Mistyped where the threshold stands: by itself, and glued to a word.
        for c in ["o", "O", "l", "I"] {
            let typed = format!("ms1{c}{}", &card[4..]);
            table.push((grouped(" ", &typed), true));
            table.push((format!("card{}", grouped(" ", &typed)), true));
            table.push((format!("cardms1 {}", grouped(" ", &typed[3..])), true));
        }
        // Capitals: the look-alikes count in either case (`CARDMS1L…`).
        for i in 0..table.len() {
            table.push((table[i].0.to_uppercase(), true));
        }
        // By itself `ms1` asks for no digit: ordinary words in fours stop too.
        table.push((
            "an ms1 card that will hold this seed when they make it".into(),
            true,
        ));
        // Ordinary words that pass: `ms1` inside a word with no digit or
        // look-alike after it, or a longer word before the groups reach a card.
        for text in [
            "the alarms1 that will hold this seed when they make it",
            "rooms1a that will hold this seed when they make it then",
            "an ms1 card holds the seed",
            "the ms1 backup, written down and kept apart",
        ] {
            table.push((text.into(), false));
        }
        let wrong: Vec<&(String, bool)> = (table.iter())
            .filter(|(text, stops)| holds_secret(text) != *stops)
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn words_in_a_list_and_keys_over_lines_are_seen() {
        let words = [
            "legal", "winner", "thank", "year", "wave", "sausage", "worth", "useful", "legal",
            "winner", "thank", "yellow",
        ];
        for mark in ["- ", "* ", "• ", "> ", "+ "] {
            let list = words.map(|w| format!("{mark}{w}")).join("\n");
            let all = mark.len()..list.len();
            assert_eq!(spans(&list), std::slice::from_ref(&all), "{list}");
        }
        for list in [
            words.join(" - "),
            words.join(" | "),
            words.map(|w| format!("1. **{w}**")).join("\n"),
            words.map(|w| format!("| 1 | {w} |")).join("\n"),
        ] {
            assert_eq!(spans(&list).len(), 1, "{list}");
        }
        let xprv = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
        let card = "ms10testsxxxxxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw";
        for (key, at) in [(xprv, 64), (xprv, 20), (card, 24), (card, 16)] {
            for by in ["\n", "\r\n", "\n  "] {
                let cut: Vec<&str> = (0..key.len())
                    .step_by(at)
                    .map(|i| &key[i..key.len().min(i + at)])
                    .collect();
                let cut = cut.join(by);
                let text = format!("Above.\n{cut}\nRemains below.\n");
                assert!(spans(&text).contains(&(7..7 + cut.len())), "{text}");
            }
        }
        // Wrong rows are gathered, so that a failing run names all of them.
        let mut wrong: Vec<String> = vec![];
        let chunks = |key: &str, at: usize| -> Vec<String> {
            (0..key.len())
                .step_by(at)
                .map(|i| key[i..key.len().min(i + at)].to_owned())
                .collect()
        };
        // The key from its prefix to its last character is one span, and
        // what follows it is no part of that.
        let mut whole = |row: String, lead: &str, cut: &str, rest: &str| {
            let text = format!("Above.\n{lead}{cut}{rest}");
            let start = 7 + lead.len();
            if !spans(&text).contains(&(start..start + cut.len())) {
                wrong.push(format!("{row}: {text:?}"));
            }
        };
        let marks = ["-", "*", "+", "|", ">", "•", "`", "_"];
        // Each way a line is parted from the next one, and what stands around.
        let mut ways = vec![
            (
                "indent".to_owned(),
                String::new(),
                "\n            ".to_owned(),
                "",
            ),
            (
                "table".to_owned(),
                "| ".to_owned(),
                " |\n| ".to_owned(),
                " |",
            ),
            (
                "table closed up".to_owned(),
                "|".to_owned(),
                "|\n|".to_owned(),
                "|",
            ),
            ("code".to_owned(), "`".to_owned(), "`\n`".to_owned(), "`"),
        ];
        for m in marks {
            ways.push((format!("mark {m}"), format!("{m} "), format!("\n{m} "), ""));
        }
        for (key, at) in [(xprv, 16), (xprv, 20), (card, 16), (card, 20)] {
            for (way, lead, by, trail) in &ways {
                let cut = chunks(key, at).join(by);
                let rest = format!("{trail}\nRemains below.\n");
                whole(format!("{} {at} {way}", &key[..4]), lead, &cut, &rest);
            }
        }
        // A short last line without a digit, and lines without one.
        for (key, at) in [
            (xprv, 8),
            (xprv, 15),
            (xprv, 21),
            (card, 12),
            (card, 15),
            (card, 45),
        ] {
            let cut = chunks(key, at).join("\n");
            whole(format!("tail {} {at}", &key[..4]), "", &cut, "\nRemains\n");
        }
        // A card as long as the pinned codec writes them, two letters over.
        let long = format!("ms10entrs{}zz", "q".repeat(39));
        assert_eq!(long.len(), 50);
        let cut = chunks(&long, 23).join("\n");
        whole("tail 50".into(), "", &cut, "\nRemains\n");
        // A line end straight after the prefix.
        for (prefix, key, at) in [("xprv", xprv, 8), ("xprv", xprv, 64), ("ms1", card, 12)] {
            let cut = format!("{prefix}\n{}", chunks(&key[prefix.len()..], at).join("\n"));
            whole(format!("cut after {prefix} {at}"), "", &cut, "\nRemains\n");
        }
        // Ordinary words after a whole key stay: one alone, a list, a table.
        for (key, at) in [(xprv, 16), (xprv, 20), (card, 16), (card, 20)] {
            let cut = chunks(key, at).join("\n");
            for rest in [
                "\nRemains\n",
                "\n- spare\n- keys\n- apple\n",
                " |\n| spare |\n| keys |\n",
                "\n2 spares\n",
                // Words that would bring 48 characters to another card's length.
                "\nthe\n",
                "\n- net\n",
                "\ndrawer\n",
            ] {
                // After a card only its length says that it is whole.
                if key == card && rest == "\n2 spares\n" {
                    continue;
                }
                whole(format!("after {} {at} {rest:?}", &key[..4]), "", &cut, rest);
            }
        }
        // A mark of a sentence, a quote or a bracket straight after the last
        // character: the key still goes to that character, and no further.
        let stops = [
            ".", ",", ";", ":", "\"", "'", "”", "’", "“", "»", ")", "]", "}", "`.", ").",
        ];
        let layouts = [
            ("plain", "", "\n", ""),
            ("listed", "- ", "\n- ", ""),
            ("quoted", "> ", "\n> ", ""),
            ("table", "| ", " |\n| ", " |"),
        ];
        for (key, at) in [
            (xprv, 64),
            (xprv, 20),
            (xprv, 21),
            (xprv, 8),
            (card, 16),
            (card, 20),
            (card, 45),
            (long.as_str(), 23),
        ] {
            for (way, lead, by, trail) in layouts {
                let cut = chunks(key, at).join(by);
                for stop in stops {
                    for more in ["", " Keep it."] {
                        let rest = format!("{stop}{more}{trail}\nRemains below.\n");
                        let row = format!("stop {} {at} {way}", &key[..4]);
                        whole(row, lead, &cut, &rest);
                    }
                }
            }
        }
        // Words and list numbers with such a mark after a whole key stay.
        for (key, at) in [(xprv, 16), (xprv, 20), (card, 16), (card, 20)] {
            let cut = chunks(key, at).join("\n");
            for rest in [
                "\nRemains.\n",
                "\nthe.\n",
                "\n- net,\n",
                "\ndrawer)\n",
                "\n| spare. |\n",
                "\ntreasure. Then the rest.\n",
                "\n2. spares\n",
                "\n2) spares\n",
                "\na) spare\n",
                ".\nRemains.\n",
            ] {
                whole(format!("after {} {at} {rest:?}", &key[..4]), "", &cut, rest);
            }
        }
        // A prefix by itself, in a list of the kinds, is no key.
        for list in [
            "xprv\ntprv\nyprv\nzprv\nuprv\nvprv\n",
            "- xprv\n- tprv\n- yprv\n- zprv\n- uprv\n- vprv\n",
        ] {
            if !spans(list).is_empty() {
                wrong.push(format!("kinds: {list:?}"));
            }
        }
        // Words marked as code or slanted, without numbers.
        for m in ["`", "_"] {
            let list = words.map(|w| format!("{m}{w}{m}")).join("\n");
            if spans(&list).len() != 1 {
                wrong.push(format!("words in {m}"));
            }
        }
        // The beginning of a phrase that Studio cut short, parted by each mark.
        for m in marks {
            for said in [
                words[..6]
                    .iter()
                    .map(|w| format!("{m} {w}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                words[..6].join(m),
                words[..6]
                    .iter()
                    .map(|w| format!("{m}{w}{m}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            ] {
                if !cut_secret(&format!("{said}…")) {
                    wrong.push(format!("cut_secret {m}: {said:?}"));
                }
            }
            // Four words and the cut one are no phrase yet.
            let few = words[..5]
                .iter()
                .map(|w| format!("{m} {w}"))
                .collect::<Vec<_>>()
                .join("\n");
            if cut_secret(&format!("{few}…")) {
                wrong.push(format!("cut_secret few {m}: {few:?}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} rows:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// A key of which every line ends in a mark, as in a list of a program, is
    /// seen whole.
    fn marked(widths: &[usize], mark: &str, card: bool) {
        // Synthetic runs of the two alphabets, not key material.
        let key = if card {
            "ms1".to_owned() + &"q".repeat(61)
        } else {
            "tprv".to_owned() + &"a".repeat(107)
        };
        let mut off = 0;
        let lines: Vec<_> = widths
            .iter()
            .map(|n| {
                let line = &key[off..off + n];
                off += n;
                line
            })
            .collect();
        assert_eq!(off, key.len());
        let text = lines.join(&format!("{mark}\n"));
        let sentence = format!("{text}{mark} Next.");
        assert!(
            found(&sentence).contains(&text.as_str()),
            "{mark} {widths:?}"
        );
    }

    #[test]
    fn bang_and_question_end_lines() {
        for mark in ["!", "?"] {
            marked(&[37, 37, 37], mark, false);
            marked(&[16, 16, 16, 16], mark, true);
        }
    }

    #[test]
    fn uneven_lines() {
        marked(&[24, 20, 20], ".", true);
        marked(&[40, 30, 41], ",", false);
    }

    #[test]
    fn key_then_punctuation() {
        for mark in [".", ",", ":", ";", "”", "]"] {
            marked(&[24, 20, 20], mark, true);
            marked(&[40, 30, 41], mark, false);
        }
    }

    #[test]
    fn kinds_list_is_prose() {
        assert!(!holds_secret("The kinds: tprv\ntprvKeysAreForSignet."));
        // The public first key of BIP-32, cut unevenly below its kind.
        let xprv = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
        for at in 20..24 {
            let (a, b) = xprv.split_at(at);
            let text = format!("The kinds: xprv\n“{a}\n“{}\n“{}", &b[..5], &b[5..]);
            assert!(holds_secret(&text), "{at}");
        }
    }

    #[test]
    fn a_key_with_a_mark_after_every_line_is_seen_whole() {
        let xprv = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
        let card = "ms10testsxxxxxxxxxxxxxxxxxxxxxxxxxx4nzvca9cmczlw";
        for key in [xprv, card] {
            for at in [8, 16, 20, 24, 37] {
                for (a, b) in [("", ","), ("\"", "\","), ("", "."), ("“", "”")] {
                    let lines: Vec<String> = (key.as_bytes().chunks(at))
                        .map(|c| format!("{a}{}{b}", str::from_utf8(c).unwrap()))
                        .collect();
                    let text = lines.join("\n");
                    let end = text.len() - b.len();
                    assert!(spans(&text).iter().any(|r| r.end == end), "{text}");
                }
            }
        }
        for plain in [
            "tprv:\nBIP32,\nBIP39,\nBIP84,\nBIP86,\nBIP93",
            "xprv,\nyprv,\nzprv,\nuprv,\nvprv,\nVprv",
        ] {
            assert!(!holds_secret(plain), "{plain}");
        }
    }
}
