const ROMAJI: &[(&str, &str)] = &[
    ("a", "あ"),
    ("i", "い"),
    ("u", "う"),
    ("e", "え"),
    ("o", "お"),
    ("ka", "か"),
    ("ki", "き"),
    ("ku", "く"),
    ("ke", "け"),
    ("ko", "こ"),
    ("sa", "さ"),
    ("si", "し"),
    ("shi", "し"),
    ("su", "す"),
    ("se", "せ"),
    ("so", "そ"),
    ("ta", "た"),
    ("ti", "ち"),
    ("chi", "ち"),
    ("tu", "つ"),
    ("tsu", "つ"),
    ("te", "て"),
    ("to", "と"),
    ("na", "な"),
    ("ni", "に"),
    ("nu", "ぬ"),
    ("ne", "ね"),
    ("no", "の"),
    ("ha", "は"),
    ("hi", "ひ"),
    ("hu", "ふ"),
    ("fu", "ふ"),
    ("he", "へ"),
    ("ho", "ほ"),
    ("ma", "ま"),
    ("mi", "み"),
    ("mu", "む"),
    ("me", "め"),
    ("mo", "も"),
    ("ya", "や"),
    ("yu", "ゆ"),
    ("yo", "よ"),
    ("ra", "ら"),
    ("ri", "り"),
    ("ru", "る"),
    ("re", "れ"),
    ("ro", "ろ"),
    ("wa", "わ"),
    ("wo", "を"),
    ("n", "ん"),
    ("nn", "ん"),
    ("ga", "が"),
    ("gi", "ぎ"),
    ("gu", "ぐ"),
    ("ge", "げ"),
    ("go", "ご"),
    ("za", "ざ"),
    ("zi", "じ"),
    ("ji", "じ"),
    ("zu", "ず"),
    ("ze", "ぜ"),
    ("zo", "ぞ"),
    ("da", "だ"),
    ("di", "ぢ"),
    ("du", "づ"),
    ("de", "で"),
    ("do", "ど"),
    ("ba", "ば"),
    ("bi", "び"),
    ("bu", "ぶ"),
    ("be", "べ"),
    ("bo", "ぼ"),
    ("pa", "ぱ"),
    ("pi", "ぴ"),
    ("pu", "ぷ"),
    ("pe", "ぺ"),
    ("po", "ぽ"),
    ("kya", "きゃ"),
    ("kyu", "きゅ"),
    ("kyo", "きょ"),
    ("sha", "しゃ"),
    ("sya", "しゃ"),
    ("shu", "しゅ"),
    ("syu", "しゅ"),
    ("sho", "しょ"),
    ("syo", "しょ"),
    ("cha", "ちゃ"),
    ("tya", "ちゃ"),
    ("chu", "ちゅ"),
    ("tyu", "ちゅ"),
    ("cho", "ちょ"),
    ("tyo", "ちょ"),
    ("nya", "にゃ"),
    ("nyu", "にゅ"),
    ("nyo", "にょ"),
    ("hya", "ひゃ"),
    ("hyu", "ひゅ"),
    ("hyo", "ひょ"),
    ("mya", "みゃ"),
    ("myu", "みゅ"),
    ("myo", "みょ"),
    ("rya", "りゃ"),
    ("ryu", "りゅ"),
    ("ryo", "りょ"),
    ("gya", "ぎゃ"),
    ("gyu", "ぎゅ"),
    ("gyo", "ぎょ"),
    ("ja", "じゃ"),
    ("zya", "じゃ"),
    ("ju", "じゅ"),
    ("zyu", "じゅ"),
    ("jo", "じょ"),
    ("zyo", "じょ"),
    ("bya", "びゃ"),
    ("byu", "びゅ"),
    ("byo", "びょ"),
    ("pya", "ぴゃ"),
    ("pyu", "ぴゅ"),
    ("pyo", "ぴょ"),
    ("xtu", "っ"),
    ("ltu", "っ"),
    ("xtsu", "っ"),
    ("ltsu", "っ"),
];

fn normalize_kana(value: &str) -> String {
    value
        .chars()
        .map(|character| match character as u32 {
            0x30a1..=0x30f6 => char::from_u32(character as u32 - 0x60).unwrap(),
            _ => character,
        })
        .collect()
}

fn is_single_mora(value: &str) -> bool {
    let chars = value.chars().collect::<Vec<_>>();
    let is_hiragana = |character: char| ('\u{3041}'..='\u{3096}').contains(&character);
    match chars.as_slice() {
        [one] => is_hiragana(*one),
        [one, small] => {
            is_hiragana(*one)
                && matches!(small, 'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ')
        }
        _ => false,
    }
}

pub(super) fn convert(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    ROMAJI
        .iter()
        .find(|(romaji, _)| *romaji == lower)
        .map(|(_, kana)| (*kana).to_owned())
        .or_else(|| {
            let kana = normalize_kana(value);
            is_single_mora(&kana).then_some(kana)
        })
}

pub(super) fn validate(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("Enter one pronunciation unit, or clear the field to remove it.".into());
    }
    if convert(value).is_none() {
        return Err("Enter one mora in romaji or kana, such as ka, kya, n, or か.".into());
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_single_romaji_and_kana_morae() {
        assert_eq!(convert("kya").as_deref(), Some("きゃ"));
        assert_eq!(convert("N").as_deref(), Some("ん"));
        assert_eq!(convert("カ").as_deref(), Some("か"));
        assert!(convert("kana").is_none());
        assert!(convert("abc").is_none());
        assert!(validate("  ka ").is_ok());
    }
}
