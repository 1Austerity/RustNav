/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: cómo se escribe el valor de un contador en cada estilo, tanto en los
//! que trae el navegador como en los que define la página con `@counter-style`.
//!
//! <https://drafts.csswg.org/css-counter-styles-3/>

use style::counter_style::{
    CounterBound, CounterStyle, CounterStyleRule, Symbol, Symbols, SymbolsType, System,
};
use style::shared_lock::SharedRwLockReadGuard;
use stylo_atoms::{Atom, atom};

use crate::context::LayoutContext;

/// Más símbolos que estos seguidos no ayudan a nadie y pueden bloquear la página.
const MAX_REPRESENTATION_LENGTH: usize = 120;

fn symbol_to_string(symbol: &Symbol) -> String {
    match symbol {
        Symbol::String(string) => string.to_string(),
        Symbol::Ident(ident) => ident.0.to_string(),
    }
}

fn symbols_to_strings(symbols: &Symbols) -> Vec<String> {
    symbols.0.iter().map(symbol_to_string).collect()
}

fn numeric(value: u32, digits: &[String]) -> Option<String> {
    let base = digits.len() as u32;
    if base < 2 {
        return None;
    }
    let mut rest = value;
    let mut result = Vec::new();
    loop {
        result.push(digits[(rest % base) as usize].as_str());
        rest /= base;
        if rest == 0 {
            break;
        }
    }
    result.reverse();
    Some(result.concat())
}

fn alphabetic(value: i32, symbols: &[String]) -> Option<String> {
    let base = symbols.len() as i32;
    if base < 2 || value < 1 {
        return None;
    }
    let mut rest = value;
    let mut result = Vec::new();
    while rest > 0 {
        rest -= 1;
        result.push(symbols[(rest % base) as usize].as_str());
        rest /= base;
    }
    result.reverse();
    Some(result.concat())
}

fn symbolic(value: i32, symbols: &[String]) -> Option<String> {
    if symbols.is_empty() || value < 1 {
        return None;
    }
    let count = symbols.len();
    let index = (value - 1) as usize;
    let repetitions = index / count + 1;
    (repetitions <= MAX_REPRESENTATION_LENGTH).then(|| symbols[index % count].repeat(repetitions))
}

fn cyclic(value: i32, symbols: &[String]) -> Option<String> {
    if symbols.is_empty() {
        return None;
    }
    let index = (i64::from(value) - 1).rem_euclid(symbols.len() as i64);
    Some(symbols[index as usize].clone())
}

fn fixed(value: i32, first: i32, symbols: &[String]) -> Option<String> {
    let index = i64::from(value) - i64::from(first);
    symbols.get(usize::try_from(index).ok()?).cloned()
}

fn additive<'a>(value: u32, tuples: impl Iterator<Item = (u32, &'a str)>) -> Option<String> {
    let mut rest = value;
    let mut result = String::new();
    for (weight, symbol) in tuples {
        if weight == 0 {
            if value == 0 {
                return Some(symbol.to_owned());
            }
            continue;
        }
        let repetitions = (rest / weight) as usize;
        if repetitions > MAX_REPRESENTATION_LENGTH {
            return None;
        }
        result.push_str(&symbol.repeat(repetitions));
        rest %= weight;
        if rest == 0 && value != 0 {
            return Some(result);
        }
    }
    None
}

fn strings(symbols: &str) -> Vec<String> {
    symbols.chars().map(String::from).collect()
}

fn digits_from(zero: char) -> Vec<String> {
    (0..10)
        .filter_map(|digit| char::from_u32(zero as u32 + digit))
        .map(String::from)
        .collect()
}

const ROMAN: [(u32, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];

/// Letras que valen 9000…1000, 900…100, 90…10 y 9…1, en ese orden.
fn letter_numeral(value: u32, letters: &str) -> Option<String> {
    let letters: Vec<char> = letters.chars().collect();
    let mut result = String::new();
    for (position, unit) in [1000, 100, 10, 1].into_iter().enumerate() {
        let digit = (value / unit % 10) as usize;
        if digit > 0 {
            result.push(*letters.get(position * 9 + 9 - digit)?);
        }
    }
    Some(result)
}

fn hebrew(value: u32) -> String {
    let mut result = String::new();
    let mut rest = value;
    if rest >= 1000 {
        result.push_str(&hebrew(rest / 1000));
        result.push('\u{5F3}');
        rest %= 1000;
    }
    for (weight, letter) in [
        (400, 'ת'),
        (300, 'ש'),
        (200, 'ר'),
        (100, 'ק'),
    ] {
        while rest >= weight {
            result.push(letter);
            rest -= weight;
        }
    }
    // El 15 y el 16 no se escriben como los demás para no formar el nombre de Dios.
    if rest == 15 || rest == 16 {
        result.push('ט');
        result.push(if rest == 15 { 'ו' } else { 'ז' });
        return result;
    }
    let tens = ['י', 'כ', 'ל', 'מ', 'נ', 'ס', 'ע', 'פ', 'צ'];
    let units = ['א', 'ב', 'ג', 'ד', 'ה', 'ו', 'ז', 'ח', 'ט'];
    if rest >= 10 {
        result.push(tens[(rest / 10 - 1) as usize]);
        rest %= 10;
    }
    if rest > 0 {
        result.push(units[(rest - 1) as usize]);
    }
    result
}

/// Chino, japonés y coreano: cada cifra seguida del nombre de su posición.
fn cjk_numeral(value: u32, digits: &str, units: &str, informal: bool) -> Option<String> {
    let digits: Vec<char> = digits.chars().collect();
    let units: Vec<char> = units.chars().collect();
    if value == 0 {
        return digits.first().map(|zero| zero.to_string());
    }
    let is_chinese = digits[0] == '零';
    let mut result = String::new();
    let mut pending_zero = false;
    for (position, unit) in [1000, 100, 10, 1].into_iter().enumerate() {
        let digit = (value / unit % 10) as usize;
        if digit == 0 {
            pending_zero = !result.is_empty();
            continue;
        }
        if pending_zero && is_chinese {
            result.push(digits[0]);
        }
        pending_zero = false;
        let skips_one = digit == 1 &&
            unit != 1 &&
            informal &&
            (!is_chinese || (unit == 10 && value < 20));
        if !skips_one {
            result.push(digits[digit]);
        }
        if unit != 1 {
            result.push(*units.get(position)?);
        }
    }
    Some(result)
}

/// Un estilo de los que trae el navegador. `None` si el valor queda fuera de lo que admite.
fn predefined(name: &Atom, value: i32) -> Option<String> {
    let absolute = value.unsigned_abs();
    let signed = |text: String| {
        if value < 0 {
            format!("-{text}")
        } else {
            text
        }
    };
    let in_range = |max: i32| (1..=max).contains(&value).then_some(value as u32);
    let letters = |first: char, last: char| (first..=last).map(String::from).collect::<Vec<_>>();
    Some(match &**name {
        "disc" => "\u{2022}".into(),
        "circle" => "\u{25E6}".into(),
        "square" => "\u{25AA}".into(),
        "disclosure-open" => "\u{25BE}".into(),
        "disclosure-closed" => "\u{25B8}".into(),
        "decimal" => value.to_string(),
        "decimal-leading-zero" => signed(format!("{absolute:02}")),
        "lower-alpha" | "lower-latin" => alphabetic(value, &letters('a', 'z'))?,
        "upper-alpha" | "upper-latin" => alphabetic(value, &letters('A', 'Z'))?,
        "lower-greek" => alphabetic(value, &strings("αβγδεζηθικλμνξοπρστυφχψω"))?,
        "lower-roman" => additive(in_range(3999)?, ROMAN.into_iter())?.to_lowercase(),
        "upper-roman" => additive(in_range(3999)?, ROMAN.into_iter())?,
        "armenian" | "upper-armenian" | "lower-armenian" => {
            let text = letter_numeral(
                in_range(9999)?,
                "ՔՓՒՑՐՏՎՍՌՋՊՉՈՇՆՅՄՃՂՁՀԿԾԽԼԻԺԹԸԷԶԵԴԳԲԱ",
            )?;
            if &**name == "lower-armenian" {
                text.to_lowercase()
            } else {
                text
            }
        },
        "georgian" => {
            let value = in_range(19999)?;
            let prefix = if value >= 10000 { "ჵ" } else { "" };
            let rest = letter_numeral(
                value % 10000,
                "ჰჯჴხჭწძცჩშყღქფჳტსრჟპოჲნმლკითჱზვედგბა",
            )?;
            format!("{prefix}{rest}")
        },
        "hebrew" => hebrew(in_range(10999)?),
        "hiragana" => alphabetic(
            value,
            &strings("あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをん"),
        )?,
        "hiragana-iroha" => alphabetic(
            value,
            &strings("いろはにほへとちりぬるをわかよたれそつねならむうゐのおくやまけふこえてあさきゆめみしゑひもせす"),
        )?,
        "katakana" => alphabetic(
            value,
            &strings("アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヰヱヲン"),
        )?,
        "katakana-iroha" => alphabetic(
            value,
            &strings("イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス"),
        )?,
        "cjk-decimal" if value >= 0 => numeric(absolute, &strings("〇一二三四五六七八九"))?,
        "cjk-earthly-branch" => fixed(value, 1, &strings("子丑寅卯辰巳午未申酉戌亥"))?,
        "cjk-heavenly-stem" => fixed(value, 1, &strings("甲乙丙丁戊己庚辛壬癸"))?,
        "japanese-informal" | "japanese-formal" | "korean-hangul-formal" |
        "korean-hanja-informal" | "korean-hanja-formal" | "simp-chinese-informal" |
        "simp-chinese-formal" | "trad-chinese-informal" | "trad-chinese-formal" |
        "cjk-ideographic" => {
            if absolute > 9999 {
                return None;
            }
            let (digits, units, informal, minus) = match &**name {
                "japanese-informal" => ("〇一二三四五六七八九", "千百十", true, "マイナス"),
                "japanese-formal" => ("零壱弐参四伍六七八九", "阡百拾", false, "マイナス"),
                "korean-hangul-formal" => {
                    ("영일이삼사오육칠팔구", "천백십", false, "마이너스 ")
                },
                "korean-hanja-informal" => {
                    ("零一二三四五六七八九", "千百十", true, "마이너스 ")
                },
                "korean-hanja-formal" => {
                    ("零壹貳參四五六七八九", "仟百拾", false, "마이너스 ")
                },
                "simp-chinese-informal" => ("零一二三四五六七八九", "千百十", true, "负"),
                "simp-chinese-formal" => ("零壹贰叁肆伍陆柒捌玖", "仟佰拾", false, "负"),
                "trad-chinese-formal" => ("零壹貳參肆伍陸柒捌玖", "仟佰拾", false, "負"),
                _ => ("零一二三四五六七八九", "千百十", true, "負"),
            };
            let text = cjk_numeral(absolute, digits, units, informal)?;
            if value < 0 {
                format!("{minus}{text}")
            } else {
                text
            }
        },
        other => {
            let zero = match other {
                "arabic-indic" => '\u{660}',
                "bengali" => '\u{9E6}',
                "cambodian" | "khmer" => '\u{17E0}',
                "devanagari" => '\u{966}',
                "gujarati" => '\u{AE6}',
                "gurmukhi" => '\u{A66}',
                "kannada" => '\u{CE6}',
                "lao" => '\u{ED0}',
                "malayalam" => '\u{D66}',
                "mongolian" => '\u{1810}',
                "myanmar" => '\u{1040}',
                "oriya" => '\u{B66}',
                "persian" => '\u{6F0}',
                "tamil" => '\u{BE6}',
                "telugu" => '\u{C66}',
                "thai" => '\u{E50}',
                "tibetan" => '\u{F20}',
                _ => return None,
            };
            signed(numeric(absolute, &digits_from(zero))?)
        },
    })
}

/// Busca la regla `@counter-style` con ese nombre, de la hoja con más prioridad.
fn with_author_style<R>(
    context: &LayoutContext,
    name: &Atom,
    callback: impl FnOnce(&CounterStyleRule, &SharedRwLockReadGuard) -> R,
) -> Option<R> {
    // <https://drafts.csswg.org/css-counter-styles-3/#typedef-counter-style-name>: estos no se
    // pueden redefinir.
    if *name == atom!("decimal") || *name == atom!("disc") {
        return None;
    }
    let shared = &context.style_context;
    shared
        .stylist
        .iter_extra_data_origins()
        .find_map(|(data, origin)| {
            Some((data.counter_styles.get(name)?, shared.guards.for_origin(origin)))
        })
        .map(|(rule, guard)| callback(rule.read_with(guard), guard))
}

/// <https://drafts.csswg.org/css-counter-styles-3/#generate-a-counter>
pub(crate) fn represent(context: &LayoutContext, style: &CounterStyle, value: i32) -> String {
    match style {
        CounterStyle::None => String::new(),
        CounterStyle::String(string) => string.to_string(),
        CounterStyle::Name(name) => represent_named(context, &name.0, value, 0),
        CounterStyle::Symbols { ty, symbols } => {
            let symbols = symbols_to_strings(symbols);
            let sign = if value < 0 { "-" } else { "" };
            let text = match ty {
                SymbolsType::Cyclic => cyclic(value, &symbols),
                SymbolsType::Numeric => {
                    numeric(value.unsigned_abs(), &symbols).map(|text| format!("{sign}{text}"))
                },
                SymbolsType::Alphabetic => alphabetic(value, &symbols),
                SymbolsType::Symbolic => symbolic(value, &symbols),
                SymbolsType::Fixed => fixed(value, 1, &symbols),
            };
            text.unwrap_or_else(|| value.to_string())
        },
    }
}

fn represent_named(context: &LayoutContext, name: &Atom, value: i32, depth: usize) -> String {
    // Las reglas pueden remitirse unas a otras en círculo.
    if depth < 8 &&
        let Some(text) = with_author_style(context, name, |rule, _| {
            represent_with_rule(context, rule, value, depth)
        })
    {
        return text;
    }
    predefined(name, value).unwrap_or_else(|| value.to_string())
}

fn represent_with_rule(
    context: &LayoutContext,
    rule: &CounterStyleRule,
    value: i32,
    depth: usize,
) -> String {
    let descriptors = rule.descriptors();
    let fallback = || {
        let name = descriptors
            .fallback
            .as_ref()
            .map_or_else(|| atom!("decimal"), |fallback| fallback.0.0.clone());
        represent_named(context, &name, value, depth + 1)
    };

    let system = rule.resolved_system();
    let in_range = match descriptors.range.as_ref().filter(|range| !range.0.is_empty()) {
        Some(ranges) => ranges.0.iter().any(|range| {
            let after_start = match &range.start {
                CounterBound::Integer(start) => start.resolve().is_none_or(|start| value >= start),
                CounterBound::Infinite => true,
            };
            let before_end = match &range.end {
                CounterBound::Integer(end) => end.resolve().is_none_or(|end| value <= end),
                CounterBound::Infinite => true,
            };
            after_start && before_end
        }),
        None => match system {
            System::Alphabetic | System::Symbolic => value >= 1,
            System::Additive => value >= 0,
            _ => true,
        },
    };
    if !in_range {
        return fallback();
    }

    let uses_negative = value < 0 &&
        matches!(
            system,
            System::Numeric | System::Alphabetic | System::Symbolic | System::Additive
        );
    let absolute = value.unsigned_abs();
    let positive = if uses_negative {
        i32::try_from(absolute).unwrap_or(i32::MAX)
    } else {
        value
    };
    let symbols = descriptors
        .symbols
        .as_ref()
        .map(symbols_to_strings)
        .unwrap_or_default();
    let text = match system {
        System::Cyclic => cyclic(value, &symbols),
        System::Numeric => numeric(absolute, &symbols),
        System::Alphabetic => alphabetic(positive, &symbols),
        System::Symbolic => symbolic(positive, &symbols),
        System::Fixed { first_symbol_value } => {
            let first = first_symbol_value
                .as_ref()
                .and_then(|first| first.resolve())
                .unwrap_or(1);
            fixed(value, first, &symbols)
        },
        System::Additive => descriptors.additive_symbols.as_ref().and_then(|tuples| {
            let tuples: Vec<_> = tuples
                .0
                .iter()
                .map(|tuple| {
                    (
                        tuple.weight.resolve().unwrap_or(0).max(0) as u32,
                        symbol_to_string(&tuple.symbol),
                    )
                })
                .collect();
            additive(
                absolute,
                tuples.iter().map(|(weight, symbol)| (*weight, symbol.as_str())),
            )
        }),
        System::Extends(other) => Some(represent_named(context, &other.0, value, depth + 1)),
    };
    let Some(mut text) = text else {
        return fallback();
    };

    if let Some(pad) = &descriptors.pad {
        let length = usize::try_from(pad.0.resolve().unwrap_or(0))
            .unwrap_or(0)
            .min(MAX_REPRESENTATION_LENGTH);
        let missing = length.saturating_sub(text.chars().count() + usize::from(uses_negative));
        text = symbol_to_string(&pad.1).repeat(missing) + &text;
    }
    if uses_negative {
        let (before, after) = match &descriptors.negative {
            Some(negative) => (
                symbol_to_string(&negative.0),
                negative.1.as_ref().map(symbol_to_string).unwrap_or_default(),
            ),
            None => ("-".to_owned(), String::new()),
        };
        text = format!("{before}{text}{after}");
    }
    text
}

/// Lo que rodea al número en el marcador de una lista.
/// <https://drafts.csswg.org/css-counter-styles-3/#counter-style-prefix>
pub(crate) fn author_prefix_and_suffix(
    context: &LayoutContext,
    name: &Atom,
) -> Option<(String, String)> {
    with_author_style(context, name, |rule, _| {
        let descriptors = rule.descriptors();
        (
            descriptors
                .prefix
                .as_ref()
                .map(symbol_to_string)
                .unwrap_or_default(),
            descriptors
                .suffix
                .as_ref()
                .map_or_else(|| ". ".to_owned(), symbol_to_string),
        )
    })
}
