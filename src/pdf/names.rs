//! Names of characters, and which character each code of the usual encodings is.
use crate::cff::standard_name;

/// The names every font knows, in the order of the compact font format.
const NAMES: &str = ".notdef space exclam quotedbl numbersign dollar percent ampersand quoteright \
parenleft parenright asterisk plus comma hyphen period slash zero one two three four five six \
seven eight nine colon semicolon less equal greater question at A B C D E F G H I J K L M N O P Q \
R S T U V W X Y Z bracketleft backslash bracketright asciicircum underscore quoteleft a b c d e f \
g h i j k l m n o p q r s t u v w x y z braceleft bar braceright asciitilde exclamdown cent \
sterling fraction yen florin section currency quotesingle quotedblleft guillemotleft \
guilsinglleft guilsinglright fi fl endash dagger daggerdbl periodcentered paragraph bullet \
quotesinglbase quotedblbase quotedblright guillemotright ellipsis perthousand questiondown grave \
acute circumflex tilde macron breve dotaccent dieresis ring cedilla hungarumlaut ogonek caron \
emdash AE ordfeminine Lslash Oslash OE ordmasculine ae dotlessi lslash oslash oe germandbls \
onesuperior logicalnot mu trademark Eth onehalf plusminus Thorn onequarter divide brokenbar \
degree thorn threequarters twosuperior registered minus eth multiply threesuperior copyright \
Aacute Acircumflex Adieresis Agrave Aring Atilde Ccedilla Eacute Ecircumflex Edieresis Egrave \
Iacute Icircumflex Idieresis Igrave Ntilde Oacute Ocircumflex Odieresis Ograve Otilde Scaron \
Uacute Ucircumflex Udieresis Ugrave Yacute Ydieresis Zcaron aacute acircumflex adieresis agrave \
aring atilde ccedilla eacute ecircumflex edieresis egrave iacute icircumflex idieresis igrave \
ntilde oacute ocircumflex odieresis ograve otilde scaron uacute ucircumflex udieresis ugrave \
yacute ydieresis zcaron exclamsmall Hungarumlautsmall dollaroldstyle dollarsuperior \
ampersandsmall Acutesmall parenleftsuperior parenrightsuperior twodotenleader onedotenleader \
zerooldstyle oneoldstyle twooldstyle threeoldstyle fouroldstyle fiveoldstyle sixoldstyle \
sevenoldstyle eightoldstyle nineoldstyle commasuperior threequartersemdash periodsuperior \
questionsmall asuperior bsuperior centsuperior dsuperior esuperior isuperior lsuperior msuperior \
nsuperior osuperior rsuperior ssuperior tsuperior ff ffi ffl parenleftinferior \
parenrightinferior Circumflexsmall hyphensuperior Gravesmall Asmall Bsmall Csmall Dsmall Esmall \
Fsmall Gsmall Hsmall Ismall Jsmall Ksmall Lsmall Msmall Nsmall Osmall Psmall Qsmall Rsmall \
Ssmall Tsmall Usmall Vsmall Wsmall Xsmall Ysmall Zsmall colonmonetary onefitted rupiah \
Tildesmall exclamdownsmall centoldstyle Lslashsmall Scaronsmall Zcaronsmall Dieresissmall \
Brevesmall Caronsmall Dotaccentsmall Macronsmall figuredash hypheninferior Ogoneksmall \
Ringsmall Cedillasmall questiondownsmall oneeighth threeeighths fiveeighths seveneighths \
onethird twothirds zerosuperior foursuperior fivesuperior sixsuperior sevensuperior \
eightsuperior ninesuperior zeroinferior oneinferior twoinferior threeinferior fourinferior \
fiveinferior sixinferior seveninferior eightinferior nineinferior centinferior dollarinferior \
periodinferior commainferior Agravesmall Aacutesmall Acircumflexsmall Atildesmall Adieresissmall \
Aringsmall AEsmall Ccedillasmall Egravesmall Eacutesmall Ecircumflexsmall Edieresissmall \
Igravesmall Iacutesmall Icircumflexsmall Idieresissmall Ethsmall Ntildesmall Ogravesmall \
Oacutesmall Ocircumflexsmall Otildesmall Odieresissmall OEsmall Oslashsmall Ugravesmall \
Uacutesmall Ucircumflexsmall Udieresissmall Yacutesmall Thornsmall Ydieresissmall 001.000 \
001.001 001.002 001.003 Black Bold Book Light Medium Regular Roman Semibold";

/// Names of single characters, each with it.
const SINGLE: &str = "space \u{20} exclam ! quotedbl \" numbersign # dollar $ percent % ampersand & \
quoteright ’ parenleft ( parenright ) asterisk * plus + comma , hyphen - period . slash / zero 0 \
one 1 two 2 three 3 four 4 five 5 six 6 seven 7 eight 8 nine 9 colon : semicolon ; less < equal = \
greater > question ? at @ bracketleft [ backslash \\ bracketright ] asciicircum ^ underscore _ \
quoteleft ‘ braceleft { bar | braceright } asciitilde ~ exclamdown ¡ cent ¢ sterling £ fraction ⁄ \
yen ¥ florin ƒ section § currency ¤ quotesingle ' quotedblleft “ guillemotleft « guilsinglleft ‹ \
guilsinglright › endash – dagger † daggerdbl ‡ periodcentered · middot · paragraph ¶ bullet • \
quotesinglbase ‚ quotedblbase „ quotedblright ” guillemotright » ellipsis … perthousand ‰ \
questiondown ¿ grave ` acute ´ circumflex ˆ tilde ˜ macron ¯ overscore ¯ breve ˘ dotaccent ˙ \
dieresis ¨ ring ˚ cedilla ¸ hungarumlaut ˝ ogonek ˛ caron ˇ emdash — AE Æ ordfeminine ª Lslash Ł \
Oslash Ø OE Œ ordmasculine º ae æ dotlessi ı lslash ł oslash ø oe œ germandbls ß onesuperior ¹ \
logicalnot ¬ mu µ trademark ™ Eth Ð onehalf ½ plusminus ± Thorn Þ onequarter ¼ divide ÷ brokenbar \
¦ degree ° thorn þ threequarters ¾ twosuperior ² registered ® minus − eth ð multiply × \
threesuperior ³ copyright © Euro € Dcroat Đ dcroat đ Hbar Ħ hbar ħ Tbar Ŧ tbar ŧ Eng Ŋ eng ŋ \
kgreenlandic ĸ longs ſ napostrophe ŉ IJ Ĳ ij ĳ Ldot Ŀ ldot ŀ nbspace \u{a0} sfthyphen \u{ad} \
ff ﬀ fi ﬁ fl ﬂ ffi ﬃ ffl ﬄ dotlessj ȷ oneeighth ⅛ threeeighths ⅜ fiveeighths ⅝ seveneighths ⅞ \
onethird ⅓ twothirds ⅔ zerosuperior ⁰ foursuperior ⁴ fivesuperior ⁵ sixsuperior ⁶ sevensuperior ⁷ \
eightsuperior ⁸ ninesuperior ⁹ nsuperior ⁿ zeroinferior ₀ oneinferior ₁ twoinferior ₂ \
threeinferior ₃ fourinferior ₄ fiveinferior ₅ sixinferior ₆ seveninferior ₇ eightinferior ₈ \
nineinferior ₉ colonmonetary ₡ franc ₣ lira ₤ peseta ₧ dong ₫ figuredash ‒ afii00208 ― \
minute ′ second ″ exclamdbl ‼ onedotenleader ․ twodotenleader ‥ afii61352 № estimated ℮ ohm Ω \
Alpha Α Beta Β Gamma Γ Delta Δ Epsilon Ε Zeta Ζ Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν \
Xi Ξ Omicron Ο Pi Π Rho Ρ Sigma Σ Tau Τ Upsilon Υ Phi Φ Chi Χ Psi Ψ Omega Ω alpha α beta β gamma γ \
delta δ epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ nu ν xi ξ omicron ο pi π rho ρ \
sigma σ sigma1 ς tau τ upsilon υ phi φ chi χ psi ψ omega ω theta1 ϑ Upsilon1 ϒ phi1 ϕ omega1 ϖ \
universal ∀ existential ∃ suchthat ∋ asteriskmath ∗ congruent ≅ therefore ∴ perpendicular ⊥ \
radicalex ‾ similar ∼ lessequal ≤ infinity ∞ club ♣ diamond ♦ heart ♥ spade ♠ arrowboth ↔ \
arrowleft ← arrowup ↑ arrowright → arrowdown ↓ greaterequal ≥ proportional ∝ partialdiff ∂ \
notequal ≠ equivalence ≡ approxequal ≈ arrowvertex ⏐ arrowhorizex ⎯ carriagereturn ↵ aleph ℵ \
Ifraktur ℑ Rfraktur ℜ weierstrass ℘ circlemultiply ⊗ circleplus ⊕ emptyset ∅ intersection ∩ \
union ∪ propersuperset ⊃ reflexsuperset ⊇ notsubset ⊄ propersubset ⊂ reflexsubset ⊆ element ∈ \
notelement ∉ angle ∠ gradient ∇ product ∏ radical √ dotmath ⋅ logicaland ∧ logicalor ∨ \
arrowdblboth ⇔ arrowdblleft ⇐ arrowdblup ⇑ arrowdblright ⇒ arrowdbldown ⇓ lozenge ◊ angleleft 〈 \
registersans ® copyrightsans © trademarksans ™ registerserif ® copyrightserif © trademarkserif ™ \
summation ∑ parenlefttp ⎛ parenleftex ⎜ parenleftbt ⎝ bracketlefttp ⎡ bracketleftex ⎢ \
bracketleftbt ⎣ bracelefttp ⎧ braceleftmid ⎨ braceleftbt ⎩ braceex ⎪ angleright 〉 integral ∫ \
integraltp ⌠ integralex ⎮ integralbt ⌡ parenrighttp ⎞ parenrightex ⎟ parenrightbt ⎠ \
bracketrighttp ⎤ bracketrightex ⎥ bracketrightbt ⎦ bracerighttp ⎫ bracerightmid ⎬ bracerightbt ⎭ \
filledbox ■ H18533 ■ H22073 □ H18543 ▪ H18551 ▫ H11911 ▴ triagup ▲ triagdn ▼ triagrt ► triaglf ◄ \
circle ○ H18533 ■ openbullet ◦ invbullet ◘ invcircle ◙ smileface ☺ invsmileface ☻ sun ☼ female ♀ \
male ♂ musicalnote ♪ musicalnotedbl ♫ house ⌂ checkmark ✓ block █ dnblock ▄ upblock ▀ lfblock ▌ \
rtblock ▐ ltshade ░ shade ▒ dkshade ▓ apple \u{f8ff}";

/// Accents with the letters they stand on and what comes out.
const ACCENTS: &[(&str, &str, &str)] = &[
    ("grave", "AEIOUaeiouNnWwYy", "ÀÈÌÒÙàèìòùǸǹẀẁỲỳ"),
    (
        "acute",
        "AEIOUYaeiouyCcLlNnRrSsZzGgWw",
        "ÁÉÍÓÚÝáéíóúýĆćĹĺŃńŔŕŚśŹźǴǵẂẃ",
    ),
    (
        "circumflex",
        "AEIOUaeiouCcGgHhJjSsWwYyZz",
        "ÂÊÎÔÛâêîôûĈĉĜĝĤĥĴĵŜŝŴŵŶŷẐẑ",
    ),
    ("dieresis", "AEIOUYaeiouyWw", "ÄËÏÖÜŸäëïöüÿẄẅ"),
    ("tilde", "ANOanoIiUuEeYy", "ÃÑÕãñõĨĩŨũẼẽỸỹ"),
    ("ring", "AaUu", "ÅåŮů"),
    ("cedilla", "CcSsTtGgKkLlNnRr", "ÇçŞşŢţĢģĶķĻļŅņŖŗ"),
    ("commaaccent", "GgKkLlNnRrSsTt", "ĢģĶķĻļŅņŖŗȘșȚț"),
    (
        "caron",
        "CcDdEeLlNnRrSsTtZzAaGgIiOoUuKk",
        "ČčĎďĚěĽľŇňŘřŠšŤťŽžǍǎǦǧǏǐǑǒǓǔǨǩ",
    ),
    ("macron", "AaEeIiOoUu", "ĀāĒēĪīŌōŪū"),
    ("breve", "AaEeGgIiOoUu", "ĂăĔĕĞğĬĭŎŏŬŭ"),
    ("ogonek", "AaEeIiUuOo", "ĄąĘęĮįŲųǪǫ"),
    ("dotaccent", "CcEeGgIZzAaBbDd", "ĊċĖėĠġİŻżȦȧḂḃḊḋ"),
    ("hungarumlaut", "OoUu", "ŐőŰű"),
    ("dotbelow", "AaEeIiOoUuDdHhSsTt", "ẠạẸẹỊịỌọỤụḌḍḤḥṢṣṬṭ"),
    ("croat", "Dd", "Đđ"),
    ("bar", "HhTt", "ĦħŦŧ"),
    ("dot", "IZzEeGgCc", "İŻżĖėĠġĊċ"),
];

/// The name of a character code in the standard encoding, or of any of the standard names.
pub(super) fn standard(number: u16) -> Option<&'static str> {
    NAMES.split_ascii_whitespace().nth(number.into())
}

/// The standard encodings of text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Encoding {
    Standard,
    Win,
    Mac,
    Symbol,
    Dingbats,
}

const WIN: &str = "€•‚ƒ„…†‡ˆ‰Š‹Œ•Ž••‘’“”•–—˜™š›œ•žŸ";
const MAC: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’\
÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";
/// From 33 to 126 and from 161 to 254.
const SYMBOL: [&str; 2] = [
    "!∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼",
    "ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊〈®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\u{f8ff}〉∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭",
];

impl Encoding {
    /// The character of a code.
    pub fn character(self, code: u8) -> Option<char> {
        let at = |text: &str, first: u8| text.chars().nth(usize::from(code.checked_sub(first)?));
        match self {
            Self::Standard => unicode(standard(standard_name(code))?)?.chars().next(),
            Self::Win => match code {
                0..=31 => None,
                127 => Some('•'),
                128..=159 => at(WIN, 128),
                _ => Some(code.into()),
            },
            Self::Mac => match code {
                0..=31 | 127 => None,
                128.. => at(MAC, 128),
                _ => Some(code.into()),
            },
            Self::Symbol => match code {
                32 => Some(' '),
                160 => Some('€'),
                33..=126 => at(SYMBOL[0], 33),
                161.. => at(SYMBOL[1], 161),
                _ => None,
            },
            Self::Dingbats => dingbat(code),
        }
    }
    /// The name of a code, as fonts list their glyphs.
    pub fn name(self, code: u8) -> Option<String> {
        if self == Self::Standard {
            let number = standard_name(code);
            return (number > 0).then(|| standard(number).map(str::to_owned))?;
        }
        name_of(self.character(code)?)
    }
}

fn dingbat(code: u8) -> Option<char> {
    let own = match code {
        32 => ' ',
        // The few that other blocks had already.
        37 => '☎',
        42 => '☛',
        43 => '☞',
        72 => '★',
        108 => '●',
        110 => '■',
        115 => '▲',
        116 => '▼',
        117 => '◆',
        119 => '◗',
        168 => '♣',
        169 => '♦',
        170 => '♥',
        171 => '♠',
        172..=181 => char::from_u32(0x2460 + u32::from(code) - 172)?,
        213 => '→',
        214 => '↔',
        215 => '↕',
        33..=126 => char::from_u32(0x2700 + u32::from(code) - 32)?,
        128..=141 => char::from_u32(0x2768 + u32::from(code) - 128)?,
        161..=239 | 241..=254 => char::from_u32(0x2760 + u32::from(code) - 160)?,
        _ => return None,
    };
    Some(own)
}

/// The names with the character of each.
fn singles() -> impl Iterator<Item = (&'static str, char)> {
    let mut parts = SINGLE.split(' ');
    std::iter::from_fn(move || {
        let name = parts.next()?;
        let mut value = parts.next()?;
        // The space itself falls apart into two empty parts.
        if value.is_empty() {
            parts.next()?;
            value = " ";
        }
        Some((name, value.chars().next()?))
    })
}

fn name_of(c: char) -> Option<String> {
    if c.is_ascii_alphabetic() {
        return Some(c.to_string());
    }
    if let Some((name, _)) = singles().find(|(_, own)| *own == c) {
        return Some(name.to_owned());
    }
    ACCENTS.iter().find_map(|(accent, letters, out)| {
        let at = out.chars().position(|o| o == c)?;
        Some(format!("{}{accent}", letters.chars().nth(at)?))
    })
}

/// The characters a glyph with this name stands for.
pub(super) fn unicode(name: &str) -> Option<String> {
    // What follows a point says how it looks: `a.small`.
    let name = match name.find('.') {
        Some(0) | None => name,
        Some(at) => &name[..at],
    };
    if name.contains('_') && name != "_" {
        return name.split('_').map(unicode).collect();
    }
    let mut letters = name.chars();
    if let (Some(c), None) = (letters.next(), letters.next()) {
        return Some(c.to_string());
    }
    if let Some((_, c)) = singles().find(|(own, _)| *own == name) {
        return Some(c.to_string());
    }
    let hex = |digits: &str| {
        let whole = digits.len() >= 4 && digits.bytes().all(|b| b.is_ascii_hexdigit());
        whole.then(|| u32::from_str_radix(digits, 16).ok())?
    };
    if let Some(digits) = name.strip_prefix("uni") {
        let parts = digits.as_bytes().chunks(4);
        let out: Option<String> = parts
            .map(|c| char::from_u32(hex(std::str::from_utf8(c).ok()?)?))
            .collect();
        if out.as_ref().is_some_and(|s| !s.is_empty()) {
            return out;
        }
    }
    if let Some(c) = name
        .strip_prefix('u')
        .and_then(hex)
        .and_then(char::from_u32)
    {
        return Some(c.to_string());
    }
    // Russian and other letters have numbers in old fonts.
    if let Some(n) = name
        .strip_prefix("afii")
        .and_then(|n| n.parse::<u32>().ok())
    {
        let c = match n {
            10017..=10022 => 0x410 + n - 10017,
            10023 => 0x401,
            10024..=10049 => 0x416 + n - 10024,
            10065..=10070 => 0x430 + n - 10065,
            10071 => 0x451,
            10072..=10097 => 0x436 + n - 10072,
            _ => return None,
        };
        return char::from_u32(c).map(String::from);
    }
    if let Some(small) = name.strip_suffix("small") {
        return unicode(small).map(|s| s.to_lowercase());
    }
    if let Some(digit) = name.strip_suffix("oldstyle") {
        return unicode(digit);
    }
    // The other names of dingbats are numbers without a meaning of their own.
    let mut letters = name.chars();
    let letter = letters.next()?;
    let (_, from, to) = ACCENTS
        .iter()
        .find(|(accent, ..)| *accent == letters.as_str())?;
    let at = from.chars().position(|c| c == letter)?;
    to.chars().nth(at).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes_say_the_right_characters() {
        assert_eq!(NAMES.split_ascii_whitespace().count(), 391);
        assert_eq!(MAC.chars().count(), 128);
        assert_eq!(WIN.chars().count(), 32);
        assert_eq!(SYMBOL.map(|s| s.chars().count()), [94, 94]);
        for (_, from, to) in ACCENTS {
            assert_eq!(from.chars().count(), to.chars().count(), "{to}");
        }
        for (name, text) in [
            ("space", " "),
            ("Aacute", "Á"),
            ("fi", "ﬁ"),
            ("uni20AC", "€"),
            ("u1F600", "😀"),
            ("f_f_i", "ffi"),
            ("a.alt", "a"),
            ("afii10017", "А"),
            ("nineoldstyle", "9"),
        ] {
            assert_eq!(unicode(name).as_deref(), Some(text), "{name}");
        }
        assert_eq!(unicode("g123"), None);
        assert_eq!(Encoding::Win.character(0x80), Some('€'));
        assert_eq!(Encoding::Win.name(0xe9).as_deref(), Some("eacute"));
        assert_eq!(Encoding::Mac.name(0x8e).as_deref(), Some("eacute"));
        assert_eq!(Encoding::Standard.name(0xae).as_deref(), Some("fi"));
        assert_eq!(Encoding::Symbol.character(b'a'), Some('α'));
        assert_eq!(Encoding::Symbol.character(0xe5), Some('∑'));
        assert_eq!(Encoding::Dingbats.character(52), Some('✔'));
    }
}
