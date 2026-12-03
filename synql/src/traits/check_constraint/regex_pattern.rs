//! Submodule translating a PostgreSQL advanced regular expression into the
//! syntax of the `regex` crate.

use regex_syntax::hir::{
    Class, ClassUnicode, ClassUnicodeRange, Dot, Hir, HirKind, Look, Repetition,
};

const MAXIMAL_BOUND: u32 = 255;

/// A PostgreSQL advanced regular expression written in the syntax of the
/// `regex` crate, matching the same texts.
///
/// PostgreSQL classifies characters by the locale of the database, and the
/// translation follows its builtin `C.UTF-8` locale, whose character classes
/// are the POSIX compatible ones of Unicode Technical Standard #18 and whose
/// case counterparts are the Unicode simple case mappings.
pub(super) struct RegexPattern(String);

impl RegexPattern {
    /// Translates the pattern of `~`, or of `~*` when `case_insensitive`.
    ///
    /// Returns `None` when PostgreSQL refuses the pattern, when it uses back
    /// references, lookaround, word constraints, collating elements or
    /// options changing the syntax or newline handling, or when the `regex`
    /// crate cannot compile the translation within its default limits.
    pub(super) fn parse(pattern: &str, case_insensitive: bool) -> Option<Self> {
        let hir = Parser { rest: pattern, case_insensitive, groups: 0 }.pattern()?;
        let syntax = hir.to_string();
        regex::Regex::new(&syntax).ok()?;
        Some(Self(syntax))
    }

    /// Returns the pattern in the syntax of the `regex` crate.
    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// An item of a bracket expression.
enum BracketItem {
    /// A character, which may start or end a range.
    Character(char),
    /// A character class.
    Class(ClassUnicode),
}

/// Parser of a PostgreSQL advanced regular expression into the high-level
/// intermediate representation of the `regex` crate.
struct Parser<'pattern> {
    /// The part of the pattern left to parse.
    rest: &'pattern str,
    /// Whether letters match their case counterparts.
    case_insensitive: bool,
    /// The number of capturing groups opened so far.
    groups: u32,
}

impl Parser<'_> {
    /// Returns the next character without consuming it.
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    /// Consumes the next character.
    fn next(&mut self) -> Option<char> {
        let mut characters = self.rest.chars();
        let next = characters.next()?;
        self.rest = characters.as_str();
        Some(next)
    }

    /// Consumes `prefix` when the rest of the pattern starts with it.
    fn eat(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(prefix) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    /// Parses the whole pattern, with its director and embedded options.
    fn pattern(mut self) -> Option<Hir> {
        if self.eat("***=") {
            return Some(self.literal_rest());
        }
        self.eat("***:");
        if self.rest.strip_prefix("(?").is_some_and(|rest| rest.starts_with(char::is_alphabetic)) {
            self.eat("(?");
            let mut quoted = false;
            loop {
                match self.next()? {
                    ')' => break,
                    'c' => self.case_insensitive = false,
                    'i' => self.case_insensitive = true,
                    'q' => quoted = true,
                    's' | 't' => {}
                    _ => return None,
                }
            }
            if quoted {
                return Some(self.literal_rest());
            }
        }
        let hir = self.alternation()?;
        self.rest.is_empty().then_some(hir)
    }

    /// Parses the rest of the pattern as a literal text.
    fn literal_rest(&mut self) -> Hir {
        let mut characters = Vec::new();
        while let Some(character) = self.next() {
            characters.push(self.character(character));
        }
        Hir::concat(characters)
    }

    /// Parses branches separated by `|`, up to a `)` or the end.
    fn alternation(&mut self) -> Option<Hir> {
        let mut branches = vec![self.branch()?];
        while self.eat("|") {
            branches.push(self.branch()?);
        }
        Some(Hir::alternation(branches))
    }

    /// Parses a sequence of quantified atoms, up to a `|`, a `)` or the end.
    fn branch(&mut self) -> Option<Hir> {
        let mut pieces = Vec::new();
        while self.peek().is_some_and(|next| next != '|' && next != ')') {
            let (atom, quantifiable) = self.atom()?;
            if !self.at_quantifier() {
                pieces.push(atom);
                continue;
            }
            if !quantifiable {
                return None;
            }
            let (min, max) = self.quantifier()?;
            let greedy = !self.eat("?");
            if self.at_quantifier() {
                return None;
            }
            pieces.push(Hir::repetition(Repetition { min, max, greedy, sub: Box::new(atom) }));
        }
        Some(Hir::concat(pieces))
    }

    /// Returns whether a quantifier follows.
    fn at_quantifier(&self) -> bool {
        let mut characters = self.rest.chars();
        match characters.next() {
            Some('*' | '+' | '?') => true,
            Some('{') => characters.next().is_some_and(|next| next.is_ascii_digit()),
            _ => false,
        }
    }

    /// Parses a quantifier into its least and greatest number of repetitions.
    fn quantifier(&mut self) -> Option<(u32, Option<u32>)> {
        match self.next()? {
            '*' => Some((0, None)),
            '+' => Some((1, None)),
            '?' => Some((0, Some(1))),
            _ => {
                let min = self.bound()?;
                let max = if self.eat(",") {
                    if self.peek().is_some_and(|next| next.is_ascii_digit()) {
                        Some(self.bound()?)
                    } else {
                        None
                    }
                } else {
                    Some(min)
                };
                (self.eat("}") && max.is_none_or(|max| min <= max)).then_some((min, max))
            }
        }
    }

    /// Parses the decimal number of a bound.
    fn bound(&mut self) -> Option<u32> {
        let length = self.rest.find(|next: char| !next.is_ascii_digit()).unwrap_or(self.rest.len());
        let (digits, rest) = self.rest.split_at(length);
        self.rest = rest;
        digits.parse().ok().filter(|bound| *bound <= MAXIMAL_BOUND)
    }

    /// Parses an atom, and whether a quantifier may follow it.
    fn atom(&mut self) -> Option<(Hir, bool)> {
        match self.next()? {
            '(' => {
                if !self.eat("?:") {
                    if self.peek() == Some('?') {
                        return None;
                    }
                    self.groups += 1;
                }
                let group = self.alternation()?;
                self.eat(")").then_some((group, true))
            }
            '.' => Some((Hir::dot(Dot::AnyChar), true)),
            '[' => Some((self.bracket()?, true)),
            '^' => Some((Hir::look(Look::Start), false)),
            '$' => Some((Hir::look(Look::End), false)),
            '\\' => {
                match self.peek()? {
                    'A' => {
                        self.next();
                        Some((Hir::look(Look::Start), false))
                    }
                    'Z' => {
                        self.next();
                        Some((Hir::look(Look::End), false))
                    }
                    'd' | 's' | 'w' | 'D' | 'S' | 'W' => {
                        let class = shorthand_class(self.next()?)?;
                        Some((Hir::class(Class::Unicode(class)), true))
                    }
                    _ => {
                        let character = self.escaped_character()?;
                        Some((self.character(character), true))
                    }
                }
            }
            '*' | '+' | '?' => None,
            '{' if self.peek().is_some_and(|next| next.is_ascii_digit()) => None,
            character => Some((self.character(character), true)),
        }
    }

    /// Returns the expression matching `character`, or its case forms when
    /// case insensitive.
    fn character(&self, character: char) -> Hir {
        if self.case_insensitive {
            Hir::class(Class::Unicode(self.case_forms(character)))
        } else {
            Hir::literal(character.to_string().into_bytes())
        }
    }

    /// Returns the class of `character`, or of its lowercase and uppercase
    /// forms when case insensitive, as PostgreSQL matches a single letter
    /// inside or outside a bracket expression, without a titlecase letter
    /// itself.
    fn case_forms(&self, character: char) -> ClassUnicode {
        let (lowercase, uppercase) = if self.case_insensitive {
            (lowercase(character), uppercase(character))
        } else {
            (character, character)
        };
        ClassUnicode::new([
            ClassUnicodeRange::new(lowercase, lowercase),
            ClassUnicodeRange::new(uppercase, uppercase),
        ])
    }

    /// Parses the character entry escape following a backslash, or the
    /// character a backslash makes ordinary, which is any but an ASCII letter
    /// or digit.
    fn escaped_character(&mut self) -> Option<char> {
        let escaped = self.next()?;
        if !escaped.is_ascii_alphanumeric() {
            return Some(escaped);
        }
        match escaped {
            'a' => Some('\u{7}'),
            'b' => Some('\u{8}'),
            'B' => Some('\\'),
            'e' => Some('\u{1b}'),
            'f' => Some('\u{c}'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\u{b}'),
            'c' => char::from_u32(u32::from(self.next()?) & 0x1f),
            'u' => self.code_point(16, 4, 4),
            'U' => self.code_point(16, 8, 8),
            'x' => self.code_point(16, 1, 255),
            '0'..='9' => self.numbered_character(escaped),
            _ => None,
        }
    }

    /// Parses between `min` and `max` digits in `radix` into the character
    /// they number.
    fn code_point(&mut self, radix: u32, min: usize, max: usize) -> Option<char> {
        let length = self
            .rest
            .char_indices()
            .take(max)
            .find(|(_, next)| !next.is_digit(radix))
            .map_or_else(|| self.rest.chars().take(max).count(), |(index, _)| index);
        if length < min {
            return None;
        }
        let (digits, rest) = self.rest.split_at(length);
        self.rest = rest;
        char::from_u32(u32::from_str_radix(digits, radix).ok()?)
    }

    /// Parses the escape of a number after its first `digit` into the
    /// character it numbers, or returns `None` for a back reference.
    ///
    /// PostgreSQL reads a single digit other than `0` as a back reference,
    /// and so a decimal number of up to 255 digits that numbers a group
    /// opened before it. It reads any other number as up to three octal
    /// digits, leaving the third when their value exceeds 255.
    fn numbered_character(&mut self, digit: char) -> Option<char> {
        if digit != '0' {
            let length = self
                .rest
                .find(|next: char| !next.is_ascii_digit())
                .unwrap_or(self.rest.len())
                .min(254);
            let number = self.rest.as_bytes()[..length]
                .iter()
                .fold(u32::from(digit) - u32::from('0'), |number, next| {
                    number.wrapping_mul(10).wrapping_add(u32::from(next - b'0'))
                });
            if length == 0 || (1..=self.groups).contains(&number) {
                return None;
            }
        }
        let mut value = digit.to_digit(8)?;
        let mut length = 0;
        for next in self.rest.chars().take(2).map_while(|next| next.to_digit(8)) {
            value = value * 8 + next;
            length += 1;
        }
        if value > 0xff {
            length -= 1;
            value >>= 3;
        }
        self.rest = &self.rest[length..];
        char::from_u32(value)
    }

    /// Parses a bracket expression after its `[`.
    fn bracket(&mut self) -> Option<Hir> {
        let negated = self.eat("^");
        let mut class = ClassUnicode::empty();
        let mut first = true;
        loop {
            let item = match self.next()? {
                ']' if !first => break,
                '[' if self.eat(":") => BracketItem::Class(self.named_class()?),
                '[' if matches!(self.peek(), Some('.' | '=')) => return None,
                '\\' => self.bracket_escape()?,
                character => BracketItem::Character(character),
            };
            first = false;
            match item {
                BracketItem::Class(named) if !self.at_range() => class.union(&named),
                BracketItem::Character(start) if self.at_range() => {
                    self.next();
                    let end = match self.next()? {
                        '[' if matches!(self.peek(), Some('.' | '=' | ':')) => return None,
                        '\\' => {
                            match self.bracket_escape()? {
                                BracketItem::Character(end) => end,
                                BracketItem::Class(_) => return None,
                            }
                        }
                        end => end,
                    };
                    if end < start || self.at_range() {
                        return None;
                    }
                    class.union(&self.range(start, end));
                }
                BracketItem::Character(character) if !self.at_range() => {
                    class.union(&self.case_forms(character));
                }
                _ => return None,
            }
        }
        if negated {
            class.negate();
        }
        Some(Hir::class(Class::Unicode(class)))
    }

    /// Returns whether a `-` follows that makes a range, being neither the
    /// last character of the bracket expression nor the last of the pattern.
    fn at_range(&self) -> bool {
        let mut characters = self.rest.chars();
        characters.next() == Some('-') && characters.next().is_some_and(|next| next != ']')
    }

    /// Parses an escape in a bracket expression after its backslash.
    fn bracket_escape(&mut self) -> Option<BracketItem> {
        if matches!(self.peek()?, 'd' | 's' | 'w' | 'D' | 'S' | 'W') {
            Some(BracketItem::Class(shorthand_class(self.next()?)?))
        } else {
            Some(BracketItem::Character(self.escaped_character()?))
        }
    }

    /// Parses the name of a character class after its `[:`, up to its `:]`.
    ///
    /// Case insensitive matching reads `lower` and `upper` as `alpha`, as
    /// PostgreSQL does.
    fn named_class(&mut self) -> Option<ClassUnicode> {
        let end = self.rest.find(":]")?;
        let name = &self.rest[..end];
        self.rest = &self.rest[end + 2..];
        if self.case_insensitive && matches!(name, "lower" | "upper") {
            posix_class("alpha")
        } else {
            posix_class(name)
        }
    }

    /// Returns the class of the characters from `start` to `end`, together
    /// with their case counterparts when case insensitive.
    fn range(&self, start: char, end: char) -> ClassUnicode {
        let mut class = ClassUnicode::new([ClassUnicodeRange::new(start, end)]);
        if self.case_insensitive {
            class.union(&ClassUnicode::new((start..=end).flat_map(|character| {
                let lowercase = lowercase(character);
                let uppercase = uppercase(character);
                [
                    ClassUnicodeRange::new(lowercase, lowercase),
                    ClassUnicodeRange::new(uppercase, uppercase),
                ]
            })));
        }
        class
    }
}

/// Returns the Unicode simple lowercase mapping of `character`, which the
/// builtin locale of PostgreSQL applies.
///
/// Every character but `İ` lowercases to a single character, and the simple
/// lowercase of `İ` is `i`.
fn lowercase(character: char) -> char {
    let mut lowercase = character.to_lowercase();
    match (lowercase.next(), lowercase.next()) {
        (Some(lowercase), None) => lowercase,
        _ => 'i',
    }
}

/// Returns the Unicode simple uppercase mapping of `character`, which the
/// builtin locale of PostgreSQL applies.
///
/// A character uppercasing to several characters has no simple uppercase,
/// except the Greek lowercase letters with a subscript iota, whose simple
/// uppercase is their titlecase form.
fn uppercase(character: char) -> char {
    let mut uppercase = character.to_uppercase();
    if let (Some(uppercase), None) = (uppercase.next(), uppercase.next()) {
        return uppercase;
    }
    let offset = match character {
        '\u{1f80}'..='\u{1f87}' | '\u{1f90}'..='\u{1f97}' | '\u{1fa0}'..='\u{1fa7}' => 8,
        '\u{1fb3}' | '\u{1fc3}' | '\u{1ff3}' => 9,
        _ => 0,
    };
    char::from_u32(u32::from(character) + offset).unwrap_or(character)
}

/// Returns the class of the shorthand escape `\d`, `\s` or `\w`, or the
/// complement of that class for `\D`, `\S` or `\W`.
fn shorthand_class(escape: char) -> Option<ClassUnicode> {
    let name = match escape.to_ascii_lowercase() {
        'd' => "digit",
        's' => "space",
        _ => "word",
    };
    posix_class(name).map(|mut class| {
        if escape.is_ascii_uppercase() {
            class.negate();
        }
        class
    })
}

/// Returns the characters of the PostgreSQL character class `name`.
fn posix_class(name: &str) -> Option<ClassUnicode> {
    let syntax = match name {
        "alnum" => r"[\p{Alphabetic}0-9]",
        "alpha" => r"\p{Alphabetic}",
        "ascii" => r"[\x00-\x7F]",
        "blank" => r"[\t ]",
        "cntrl" => r"[\x00-\x1F\x7F-\x9F]",
        "digit" => r"[0-9]",
        "graph" => r"[^\p{White_Space}\p{Cc}\p{Cn}]",
        "lower" => r"\p{Lowercase}",
        "print" => r"[\p{Zs}[^\p{White_Space}\p{Cc}\p{Cn}]]",
        "punct" => r"[\p{P}\p{S}--\p{Alphabetic}]",
        "space" => r"\p{White_Space}",
        "upper" => r"\p{Uppercase}",
        "word" => r"[\p{Alphabetic}0-9_]",
        "xdigit" => r"[0-9A-Fa-f]",
        _ => return None,
    };
    let hir = regex_syntax::parse(syntax).ok()?;
    let HirKind::Class(Class::Unicode(class)) = hir.into_kind() else { return None };
    Some(class)
}

#[cfg(test)]
mod tests {
    use super::RegexPattern;

    #[test]
    fn a_bracketed_titlecase_letter_matches_its_case_forms_alone() {
        let pattern = RegexPattern::parse("^[ǅ]$", true).expect("PostgreSQL accepts the pattern");
        let regex = regex::Regex::new(pattern.as_str()).expect("the translation compiles");
        assert!(regex.is_match("ǆ") && regex.is_match("Ǆ"));
        assert!(!regex.is_match("ǅ"));
    }
}
