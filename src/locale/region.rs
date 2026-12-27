//! What each region uses, for systems that only name one (Linux and browsers). macOS and Windows
//! answer for themselves.
use super::Formats;

const MONTH_FIRST: &str = " US CA PH PR GU VI AS MP UM JP CN KR TW ";
const HOUR12: &str = " US CA AU NZ IN PK BD PH PR GU VI AS MP UM MY SG HK TW MO KR EG SA AE BH KW \
     OM QA YE JO IQ LY SD SY LB PS TN DZ CO VE DO PA NI HN SV MX GR CY AL ET GH JM TT BS BB BZ \
     KE LK NP ";
const SUNDAY: &str = " US CA MX GT HN NI SV PA CO VE PE BR PY DO PR GU VI AS MP UM JP CN KR TW HK \
     MO SG PH TH ID IN PK BD NP LA KH MM IL SA YE ZA KE ET ZW MZ PT MT JM TT BS BZ BW ";
const SATURDAY: &str = " AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY ";
fn lists(list: &str, region: &str) -> bool {
    region.len() == 2 && list.split_whitespace().any(|r| r == region)
}

/// The two-letter region of a tag such as `en-GB`, `de_DE.UTF-8`, `zh-Hant-TW` or
/// `en_US@rg=gbzzzz`, or the likely one of a tag that only names a language.
pub(super) fn of(tag: &str) -> Option<String> {
    if tag.len() > 128 || !tag.is_ascii() {
        return None;
    }
    let (name, keywords) = tag.split_once('@').unwrap_or((tag, ""));
    let two = |v: &str| v.len() == 2 && v.bytes().all(|b| b.is_ascii_alphabetic());
    // The region chosen apart from the language.
    let chosen = keywords
        .split(';')
        .find_map(|k| k.strip_prefix("rg="))
        .or_else(|| name.split_once("-u-")?.1.split_once("rg-").map(|(_, v)| v))
        .and_then(|v| v.get(..2))
        .filter(|v| two(v));
    if let Some(region) = chosen {
        return Some(region.to_ascii_uppercase());
    }
    let name = name.split('.').next().unwrap_or(name);
    let mut parts = name.split(['-', '_']);
    let language = parts.next()?.to_ascii_lowercase();
    if let Some(region) = parts.take_while(|p| p.len() > 1).find(|p| two(p)) {
        return Some(region.to_ascii_uppercase());
    }
    let likely = match language.as_str() {
        "en" => "US",
        "ja" => "JP",
        "zh" => "CN",
        "ko" => "KR",
        "da" => "DK",
        "sv" => "SE",
        "nb" | "nn" | "no" => "NO",
        "cs" => "CZ",
        "uk" => "UA",
        "el" => "GR",
        "he" => "IL",
        "ar" => "EG",
        "hi" => "IN",
        "vi" => "VN",
        "pt" => "BR",
        "fa" => "IR",
        "sl" => "SI",
        "et" => "EE",
        l if two(l) => return Some(l.to_ascii_uppercase()),
        _ => return None,
    };
    Some(likely.into())
}

pub(super) fn formats(region: &str) -> Formats {
    let hour12 = lists(HOUR12, region);
    let numeric = match region {
        "US" | "PH" | "PR" | "GU" | "VI" | "AS" | "MP" | "UM" => "M/d/y",
        "DE" | "AT" | "CH" | "LI" | "CZ" | "SK" | "FI" | "BG" | "IS" => "d.M.y",
        "RU" | "UA" | "BY" | "KZ" | "PL" | "EE" | "LV" | "RO" | "TR" | "NO" | "DK" | "MK"
        | "AM" | "AZ" | "GE" | "SI" | "HR" | "RS" | "BA" => "dd.MM.y",
        "NL" | "CL" | "SR" => "dd-MM-y",
        "CA" | "SE" | "LT" => "y-MM-dd",
        "JP" | "ZA" => "y/MM/dd",
        "CN" | "TW" | "IR" => "y/M/d",
        "KR" => "y. M. d.",
        "HU" => "y. MM. dd.",
        "AU" | "IN" => "d/M/y",
        _ => "dd/MM/y",
    };
    let spelled = if lists(MONTH_FIRST, region) {
        super::MONTH_FIRST
    } else if matches!(region, "DE" | "AT" | "LI" | "FI" | "CZ") {
        super::DAY_POINT
    } else if matches!(region, "GB" | "FR") {
        [
            "d MMM",
            "d MMM y",
            "d MMMM",
            "d MMMM y",
            "EEE d MMM",
            "EEEE d MMMM",
            "EEEE, d MMMM y",
            "MMMM y",
        ]
    } else {
        super::DAY_FIRST
    };
    let time = match (region, hour12) {
        ("FI", _) => "H.mm",
        ("DK", _) => "HH.mm",
        ("JP" | "HU" | "IL", _) => "H:mm",
        (_, true) => "h:mm a",
        _ => "HH:mm",
    };
    let mut result = Formats::from_patterns(numeric, spelled, time);
    result.separators = match region {
        "CH" | "LI" => ['’', '.'],
        "FR" => ['\u{202f}', ','],
        r if lists("FI SE NO PL CZ SK RU UA EE LV LT HU BG BY KZ PT ZA", r) => ['\u{a0}', ','],
        r if lists(
            "DE AT ES IT DK NL BE GR BR AR CL CO UY VE IS TR RO SI HR RS BA ID VN",
            r,
        ) =>
        {
            ['.', ',']
        }
        _ => [',', '.'],
    };
    result.fahrenheit = matches!(
        region,
        "US" | "BS" | "BZ" | "KY" | "PW" | "GU" | "VI" | "AS" | "MP"
    );
    result.first_weekday = if lists(SUNDAY, region) {
        0
    } else if lists(SATURDAY, region) {
        6
    } else {
        1
    };
    if matches!(region, "GB" | "AU") {
        result.periods = ["am".into(), "pm".into()];
    }
    result
}
