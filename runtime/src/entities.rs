//! The entities of HTML, without the ones for mathematics and Greek.

/// From U+00A0 to U+00FF.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 \
    sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc \
    Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve \
    Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute \
    acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde \
    ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
const OTHERS: &[(&str, char)] = &[
    ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''),
    ("Dagger", '\u{2021}'), ("OElig", '\u{152}'), ("Prime", '\u{2033}'), ("Scaron", '\u{160}'),
    ("Yuml", '\u{178}'), ("bdquo", '\u{201e}'), ("bull", '\u{2022}'), ("circ", '\u{2c6}'),
    ("dagger", '\u{2020}'), ("darr", '\u{2193}'), ("euro", '\u{20ac}'), ("fnof", '\u{192}'),
    ("ge", '\u{2265}'), ("hellip", '\u{2026}'), ("larr", '\u{2190}'), ("ldquo", '\u{201c}'),
    ("le", '\u{2264}'), ("lsaquo", '\u{2039}'), ("lsquo", '\u{2018}'), ("mdash", '\u{2014}'),
    ("minus", '\u{2212}'), ("ndash", '\u{2013}'), ("ne", '\u{2260}'), ("oelig", '\u{153}'),
    ("permil", '\u{2030}'), ("prime", '\u{2032}'), ("rarr", '\u{2192}'), ("rdquo", '\u{201d}'),
    ("rsaquo", '\u{203a}'), ("rsquo", '\u{2019}'), ("sbquo", '\u{201a}'), ("scaron", '\u{161}'),
    ("tilde", '\u{2dc}'), ("trade", '\u{2122}'), ("uarr", '\u{2191}'),
];

fn value(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?).filter(|c| *c != '\0');
    }
    let latin = LATIN.split(' ').position(|n| n == name).and_then(|i| char::from_u32(160 + i as u32));
    latin.or_else(|| OTHERS.iter().find(|o| o.0 == name).map(|o| o.1))
}

/// Entities that are not known stay as they are.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        match end.and_then(|end| Some((value(&rest[..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out + rest
}
