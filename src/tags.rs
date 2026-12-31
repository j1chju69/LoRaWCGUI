use std::collections::{HashMap, HashSet};

use crate::config::{FilterOptions, DEFAULT_OUTPUT_FILENAME};

pub const MAX_TAG_WORDS: usize = 6;
pub const MAX_RAW_SCAN_TAGS: usize = 40;

// ================= 순수 Rust 문자열 정제 유틸 (regex 크레이트 제거) =================

pub fn strip_brackets(s: &str) -> String {
    s.chars()
        .filter(|&c| !matches!(c, '(' | ')' | '[' | ']'))
        .collect()
}

/// 문자열 끝의 `:1.2` 또는 `:0.8` 같은 가중치 접미사를 안전하게 제거합니다.
pub fn strip_trailing_weight(s: &str) -> &str {
    let trimmed = s.trim();
    let Some(colon_idx) = trimmed.rfind(':') else {
        return trimmed;
    };
    let tail = &trimmed[colon_idx + 1..];
    if tail.is_empty() {
        return trimmed;
    }
    let mut dot_count = 0usize;
    let mut has_digit_before_dot = false;
    let mut has_digit_after_dot = false;
    for ch in tail.chars() {
        if ch.is_ascii_digit() {
            if dot_count == 0 {
                has_digit_before_dot = true;
            } else {
                has_digit_after_dot = true;
            }
        } else if ch == '.' && dot_count == 0 {
            dot_count = 1;
        } else {
            return trimmed;
        }
    }
    let prefix = &trimmed[..colon_idx];
    // ratio:16:9 처럼 콜론이 여러 개인 값은 가중치 접미사로 오인하지 않음
    if prefix.contains(':') {
        return trimmed;
    }
    if has_digit_before_dot && (dot_count == 0 || has_digit_after_dot) {
        prefix
    } else {
        trimmed
    }
}

pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (idx, word) in s.split_whitespace().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

pub fn sanitize_unsafe_filename_chars(s: &str, replacement: char) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_rep = false;
    for ch in s.chars() {
        let forbidden = matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || ch.is_control();
        if forbidden {
            if !prev_rep {
                out.push(replacement);
            }
            prev_rep = true;
        } else {
            out.push(ch);
            prev_rep = false;
        }
    }
    out
}

/// UTF-8 안전하게 출력 파일명 stem을 정제합니다. (한글 등 멀티바이트 문자 패닉 방지)
pub fn sanitize_output_stem(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_ext = if trimmed.len() >= 4
        && trimmed.is_char_boundary(trimmed.len() - 4)
        && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".txt")
    {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };

    let sanitized = sanitize_unsafe_filename_chars(without_ext, '_');
    let clean = sanitized.trim().trim_end_matches(|c| c == '.' || c == ' ');
    if clean.is_empty() {
        DEFAULT_OUTPUT_FILENAME.to_string()
    } else {
        clean.to_string()
    }
}

// ================= 태그 사전 및 필터/그룹핑 =================

pub struct TagDicts {
    nationality_core: HashSet<&'static str>,
    nationality_color_ambiguous: HashSet<&'static str>,
    nationality_sorted: Vec<&'static str>,
    nationality_nouns: HashSet<&'static str>,
    hair_colors: HashSet<&'static str>,
    standalone_hair_colors: HashSet<&'static str>,
    hair_styles_standalone: HashSet<&'static str>,
    face_single_words: HashSet<&'static str>,
    face_multi_phrases: Vec<&'static str>,
    noise_tags: HashSet<String>,
    suffix_stopwords: HashSet<&'static str>,
}

impl TagDicts {
    pub fn new(extra_noise_tags: &[String]) -> Self {
        let nationality_core: HashSet<&'static str> = [
            "korean",
            "japanese",
            "chinese",
            "asian",
            "east asian",
            "southeast asian",
            "south asian",
            "american",
            "european",
            "british",
            "english",
            "scottish",
            "irish",
            "french",
            "german",
            "italian",
            "spanish",
            "portuguese",
            "dutch",
            "swiss",
            "belgian",
            "russian",
            "slavic",
            "ukrainian",
            "polish",
            "czech",
            "nordic",
            "scandinavian",
            "swedish",
            "norwegian",
            "danish",
            "finnish",
            "greek",
            "turkish",
            "indian",
            "pakistani",
            "latina",
            "latino",
            "hispanic",
            "african",
            "afro",
            "caucasian",
            "middle eastern",
            "arab",
            "persian",
            "iranian",
            "brazilian",
            "mexican",
            "colombian",
            "argentinian",
            "canadian",
            "australian",
            "thai",
            "vietnamese",
            "filipina",
            "filipino",
            "indonesian",
            "malaysian",
            "taiwanese",
            "mixed race",
            "biracial",
            "eurasian",
            "korea",
            "japan",
            "china",
            "russia",
            "france",
        ]
        .into_iter()
        .collect();

        // 'black', 'white'는 의상/색상 오탐이 매우 잦으므로 사람 명사와 결합될 때만 국적으로 인정
        let nationality_color_ambiguous: HashSet<&'static str> =
            ["black", "white"].into_iter().collect();

        let mut nationality_sorted: Vec<&'static str> = nationality_core
            .iter()
            .chain(nationality_color_ambiguous.iter())
            .copied()
            .collect();
        nationality_sorted.sort_by_key(|b| std::cmp::Reverse(b.len()));

        let nationality_nouns: HashSet<&'static str> = [
            "woman", "women", "girl", "girls", "man", "men", "boy", "boys", "person", "lady",
            "model", "female", "male",
        ]
        .into_iter()
        .collect();

        let hair_colors: HashSet<&'static str> = [
            "blonde",
            "blond",
            "platinum blonde",
            "platinum-blonde",
            "strawberry blonde",
            "strawberry-blonde",
            "dirty blonde",
            "dirty-blonde",
            "ash blonde",
            "ash-blonde",
            "golden blonde",
            "white-blonde",
            "brunette",
            "brown",
            "light brown",
            "light-brown",
            "dark brown",
            "dark-brown",
            "golden-brown",
            "chestnut",
            "chestnut-auburn",
            "auburn",
            "copper-auburn",
            "copper-red",
            "reddish-gold",
            "black",
            "jet black",
            "jet-black",
            "blue-black",
            "raven",
            "red",
            "ginger",
            "copper",
            "crimson",
            "burgundy",
            "maroon",
            "silver",
            "silver-grey",
            "silver-gray",
            "grey",
            "gray",
            "white",
            "ash",
            "platinum",
            "pink",
            "pastel pink",
            "hot pink",
            "pink-and-black",
            "rose",
            "blue",
            "light blue",
            "dark blue",
            "navy",
            "cyan",
            "teal",
            "turquoise",
            "purple",
            "violet",
            "lavender",
            "lilac",
            "magenta",
            "green",
            "light green",
            "dark green",
            "emerald",
            "mint",
            "orange",
            "yellow",
            "multicolored",
            "two-tone",
            "gradient",
            "ombre",
        ]
        .into_iter()
        .collect();

        let standalone_hair_colors: HashSet<&'static str> = [
            "blonde",
            "blond",
            "platinum blonde",
            "strawberry blonde",
            "dirty blonde",
            "ash blonde",
            "golden blonde",
            "brunette",
            "ginger",
            "auburn",
        ]
        .into_iter()
        .collect();

        let hair_styles_standalone: HashSet<&'static str> = [
            "ponytail",
            "high ponytail",
            "low ponytail",
            "side ponytail",
            "pony tail",
            "twin ponytails",
            "twintails",
            "twin tails",
            "pigtails",
            "pig tails",
            "low twintails",
            "short twintails",
            "braid",
            "braids",
            "braided hair",
            "twin braids",
            "side braid",
            "french braid",
            "crown braid",
            "bun",
            "buns",
            "hair bun",
            "double bun",
            "double buns",
            "side bun",
            "messy bun",
            "space buns",
            "top knot",
            "topknot",
            "odango",
            "bob",
            "bob cut",
            "short bob",
            "long bob",
            "lob",
            "hime cut",
            "pixie cut",
            "pixie",
            "wolf cut",
            "mullet",
            "shag",
            "undercut",
            "afro",
            "dreadlocks",
            "cornrows",
            "updo",
            "half up",
            "half-up",
            "half updo",
            "chignon",
            "perm",
            "ringlets",
            "drill hair",
            "twin drills",
            "ahoge",
            "antenna hair",
            "hair intakes",
            "sidelocks",
            "side locks",
            "side-locks",
            "curtain bangs",
            "wispy bangs",
            "asymmetrical bangs",
            "crossed bangs",
            "thick bangs",
            "thin bangs",
            "see-through bangs",
            "heavy bangs",
            "hair over one eye",
            "hair over eyes",
            "hair between eyes",
            "hair behind ear",
            "hair tucked behind ear",
            "straight hair",
            "wavy hair",
            "curly hair",
            "messy hair",
            "spiky hair",
            "fluffy hair",
            "long hair",
            "short hair",
            "medium hair",
            "very long hair",
            "shoulder-length hair",
            "shoulder length hair",
        ]
        .into_iter()
        .collect();

        let all_face_keywords = [
            "hair",
            "bangs",
            "fringe",
            "swept bangs",
            "blunt bangs",
            "parted bangs",
            "side bangs",
            "curtain bangs",
            "wispy bangs",
            "asymmetrical bangs",
            "crossed bangs",
            "thick bangs",
            "thin bangs",
            "see-through bangs",
            "heavy bangs",
            "sidelocks",
            "side locks",
            "side-locks",
            "pony tail",
            "pig tails",
            "top knot",
            "topknot",
            "hair intakes",
            "odango",
            "antenna hair",
            "hair over eyes",
            "hair behind ear",
            "hair tucked behind ear",
            "face",
            "eyes",
            "eye",
            "eyebrows",
            "eyelashes",
            "eyeshadow",
            "eyeliner",
            "pupils",
            "heterochromia",
            "iris",
            "gaze",
            "smile",
            "smiling",
            "grin",
            "frown",
            "blush",
            "freckles",
            "mole",
            "scar",
            "makeup",
            "lipstick",
            "lips",
            "mouth",
            "teeth",
            "fangs",
            "tongue",
            "tears",
            "crying",
            "pout",
            "expressionless",
            "smug",
            "glasses",
            "sunglasses",
            "eyepatch",
            "hairband",
            "headband",
            "hairpin",
            "hairclip",
            "ribbon",
            "hair ribbon",
            "bow",
            "hair bow",
            "tiara",
            "crown",
            "hat",
            "cap",
            "hood",
            "veil",
            "earrings",
            "ears",
            "cat ears",
            "fox ears",
            "wolf ears",
            "bunny ears",
            "rabbit ears",
            "elf ears",
            "horns",
            "halo",
            "beard",
            "mustache",
            "facial hair",
        ];

        let mut face_single_words: HashSet<&'static str> = HashSet::new();
        let mut face_multi_phrases: Vec<&'static str> = Vec::new();
        for kw in all_face_keywords {
            if kw.contains(' ') {
                face_multi_phrases.push(kw);
            } else {
                face_single_words.insert(kw);
            }
        }

        let mut noise_tags: HashSet<String> = [
            "1girl",
            "1boy",
            "solo",
            "female",
            "male",
            "woman",
            "man",
            "girl",
            "boy",
            "portrait",
            "upper body",
            "full body",
            "cowboy shot",
            "close-up",
            "closeup",
            "outdoors",
            "indoors",
            "simple background",
            "white background",
            "grey background",
            "blurry",
            "depth of field",
            "masterpiece",
            "best quality",
            "high quality",
            "absurdres",
            "highres",
            "detailed",
            "realistic",
            "photorealistic",
            "anime",
            "standing",
            "sitting",
            "lying",
            "walking",
            "looking at viewer",
            "from side",
            "from behind",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        for extra in extra_noise_tags {
            let clean = extra.trim().to_lowercase();
            if !clean.is_empty() {
                noise_tags.insert(clean);
            }
        }

        let suffix_stopwords: HashSet<&'static str> = [
            "of", "in", "on", "at", "to", "for", "with", "without", "by", "from", "into", "onto",
            "and", "or", "the", "a", "an", "is", "are", "be", "up", "down", "out", "off", "over",
            "under", "as", "it", "its", "this", "that",
        ]
        .into_iter()
        .collect();

        Self {
            nationality_core,
            nationality_color_ambiguous,
            nationality_sorted,
            nationality_nouns,
            hair_colors,
            standalone_hair_colors,
            hair_styles_standalone,
            face_single_words,
            face_multi_phrases,
            noise_tags,
            suffix_stopwords,
        }
    }
}

fn contains_phrase_word_boundary(haystack: &str, phrase: &str) -> bool {
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(phrase) {
        let abs = start + rel;
        let end = abs + phrase.len();
        let left_ok = abs == 0
            || !haystack[..abs]
                .chars()
                .next_back()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false);
        let right_ok = end == haystack.len()
            || !haystack[end..]
                .chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false);
        if left_ok && right_ok {
            return true;
        }
        if let Some(ch) = haystack[abs..].chars().next() {
            start = abs + ch.len_utf8();
        } else {
            break;
        }
    }
    false
}

const STYLE_SUBSTRINGS: &[&str] = &[
    "ponytail",
    "pony tail",
    "twintail",
    "pigtail",
    "pig tail",
    "braid",
    "bun",
    "topknot",
    "top knot",
    "odango",
    "bob cut",
    "hime cut",
    "pixie",
    "wolf cut",
    "mullet",
    "updo",
    "half up",
    "half-up",
    "ringlets",
    "ahoge",
    "antenna hair",
    "hair intakes",
    "sidelocks",
    "side locks",
    "side-locks",
];

fn check_face_hair_match(lower_tag: &str, words: &[&str], dicts: &TagDicts) -> bool {
    if dicts.standalone_hair_colors.contains(lower_tag)
        || dicts.hair_styles_standalone.contains(lower_tag)
        || STYLE_SUBSTRINGS.iter().any(|&st| lower_tag.contains(st))
    {
        return true;
    }
    // 일반 색상 단어(red, blue, black, white 등) 단독으로 얼굴/헤어 태그로 오인되지 않도록 제거
    if words.iter().any(|&w| dicts.face_single_words.contains(w)) {
        return true;
    }
    dicts
        .face_multi_phrases
        .iter()
        .any(|&ph| contains_phrase_word_boundary(lower_tag, ph))
}

/// 긴 문장형 트리거(4단어 이상이며 ". " 문장 구분자가 포함된 경우)를 문장 단위로 분리하고,
/// 복합 헤어/눈 표현("<A> hair with <bangs>", "<A> hair in [a] <style>", "<A> and <B>")을 분해합니다.
fn expand_compound_tag(tag: &str, dicts: &TagDicts) -> Vec<String> {
    let trimmed = tag.trim().trim_end_matches(['.', ',', ';', ':']).trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let lower = trimmed.to_lowercase();

    // 1) "<A> with <B>" (B가 bangs로 끝나는 경우)
    if let Some(pos) = lower.find(" with ") {
        let left = trimmed[..pos].trim();
        let right = trimmed[pos + 6..].trim();
        let left_low = left.to_lowercase();
        let right_low = right.to_lowercase();
        if right_low.ends_with("bangs")
            && (left_low.ends_with("hair")
                || dicts.standalone_hair_colors.contains(left_low.as_str()))
        {
            return vec![left.to_string(), right.to_string()];
        }
    }

    // 2) "<A> hair in [a|an|the] <style>" (style이 헤어 스타일인 경우)
    for sep in [" in a ", " in an ", " in the ", " in "] {
        if let Some(pos) = lower.find(sep) {
            let left = trimmed[..pos].trim();
            let right = trimmed[pos + sep.len()..].trim();
            let left_low = left.to_lowercase();
            let right_low = right.to_lowercase();
            if left_low.ends_with("hair")
                && (dicts.hair_styles_standalone.contains(right_low.as_str())
                    || STYLE_SUBSTRINGS.iter().any(|&st| right_low.contains(st)))
            {
                return vec![left.to_string(), right.to_string()];
            }
        }
    }

    // 3) "<A> and <B>" (A가 hair 또는 eyes로 끝나는 경우에만 분리 → "black and purple gradient hair"는 유지)
    if let Some(pos) = lower.find(" and ") {
        let left = trimmed[..pos].trim();
        let right = trimmed[pos + 5..].trim();
        let left_low = left.to_lowercase();
        if !right.is_empty() && (left_low.ends_with("hair") || left_low.ends_with("eyes")) {
            return vec![left.to_string(), right.to_string()];
        }
    }

    vec![trimmed.to_string()]
}

fn split_caption_candidates(raw_tags: &[String], dicts: &TagDicts) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw_tags {
        let trimmed = tag.trim();
        if trimmed.starts_with('@') || trimmed.starts_with('#') {
            out.push(tag.clone());
            continue;
        }
        let word_count = trimmed.split_whitespace().count();
        if word_count >= 4 && trimmed.contains(". ") {
            for part in trimmed.split(". ") {
                let p = part.trim().trim_end_matches('.');
                if !p.is_empty() {
                    out.extend(expand_compound_tag(p, dicts));
                }
            }
        } else {
            out.extend(expand_compound_tag(trimmed, dicts));
        }
    }
    out
}

fn strip_leading_conjunction(tag: &str) -> &str {
    let lower = tag.to_lowercase();
    for prefix in ["and ", "or "] {
        if lower.starts_with(prefix) && tag.len() > prefix.len() && tag.is_char_boundary(prefix.len())
        {
            return tag[prefix.len()..].trim();
        }
    }
    tag
}

fn is_dangling_sidecar_fragment(lower_tag: &str, dicts: &TagDicts) -> bool {
    const DANGLING_FRAGMENTS: &[&str] = &[
        "long",
        "short",
        "soft",
        "large",
        "small",
        "dark",
        "light",
        "bright",
        "tall",
        "slim",
        "intense",
        "well-groomed",
        "softly wavy",
        "shoulder-length",
        "mid twenties",
        "feet",
        "bare feet",
        "polish",
        "no",
        "red",
        "green",
        "blue",
        "white",
        "black",
        "brown",
        "gray",
        "grey",
        "silver",
        "pink",
        "orange",
        "purple",
        "yellow",
    ];
    if DANGLING_FRAGMENTS.contains(&lower_tag) {
        return true;
    }
    if lower_tag.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    dicts.hair_colors.contains(lower_tag) && !dicts.standalone_hair_colors.contains(lower_tag)
}

/// "wearing a red dress" → "red dress", "with long blonde hair" → "long blonde hair" 처럼
/// 안전한 선행 서술 접두사를 제거해 핵심 태그만 보존합니다.
fn strip_leading_prose_wrapper(tag: &str) -> &str {
    const WRAPPERS: &[&str] = &[
        "wearing an ",
        "wearing a ",
        "wearing the ",
        "wearing ",
        "with an ",
        "with a ",
        "with the ",
        "with ",
        "has an ",
        "has a ",
        "has ",
    ];
    let lower = tag.to_lowercase();
    for &w in WRAPPERS {
        if lower.starts_with(w) && tag.len() > w.len() && tag.is_char_boundary(w.len()) {
            return tag[w.len()..].trim();
        }
    }
    tag
}

/// 자연어 캡션 문장절(예: "there is a red", "kneeling on a red", "patterned rug in colors of red")을 판별합니다.
fn is_prose_clause(lower_tag: &str, words: &[&str]) -> bool {
    const ALLOWED_MULTIWORD_TAGS: &[&str] = &[
        "hair over one eye",
        "hair over eyes",
        "hair between eyes",
        "hair behind ear",
        "hair tucked behind ear",
    ];
    if ALLOWED_MULTIWORD_TAGS.contains(&lower_tag) {
        return false;
    }

    const CLAUSE_WORDS: &[&str] = &[
        "is", "are", "was", "were", "be", "been", "being", "has", "have", "had", "there", "here",
        "she", "he", "they", "her", "his", "their", "its", "this", "that", "these", "those", "who",
        "which", "where", "while", "when", "whose", "into", "onto", "through", "towards", "toward",
        "around", "against", "beneath", "underneath", "beside", "behind", "above", "below",
        "during", "about", "such", "also", "just", "some", "many", "several", "most", "each",
        "every", "both", "other", "another", "colors", "shades", "tones",
    ];

    if words.iter().any(|w| CLAUSE_WORDS.contains(w)) {
        return true;
    }

    const INTERNAL_ARTICLES: &[&str] = &["a", "an", "the", "of"];
    if words.iter().any(|w| INTERNAL_ARTICLES.contains(w)) {
        return true;
    }

    const LEADING_DANGLING: &[&str] = &[
        "a", "an", "the", "and", "or", "but", "with", "without", "in", "on", "at", "of", "to",
        "for", "from", "by", "as", "wearing", "holding", "standing", "sitting", "kneeling",
        "lying", "posing", "leaning", "resting", "featuring", "showing", "depicting", "captured",
    ];
    if let Some(first) = words.first() {
        if LEADING_DANGLING.contains(first) {
            return true;
        }
    }

    const TRAILING_DANGLING: &[&str] = &[
        "a", "an", "the", "of", "in", "on", "at", "to", "for", "with", "without", "by", "from",
        "and", "or",
    ];
    if let Some(last) = words.last() {
        if TRAILING_DANGLING.contains(last) {
            return true;
        }
    }

    false
}

fn check_nationality_match(lower_tag: &str, words: &[&str], dicts: &TagDicts) -> bool {
    if dicts.nationality_core.contains(lower_tag) {
        return true;
    }
    let has_person_noun = words.iter().any(|&w| dicts.nationality_nouns.contains(w));
    if has_person_noun
        && words
            .iter()
            .any(|&w| dicts.nationality_color_ambiguous.contains(w))
    {
        return true;
    }
    dicts
        .nationality_core
        .iter()
        .any(|&nat| contains_phrase_word_boundary(lower_tag, nat))
}

pub fn filter_raw_tags(
    raw_tags: &[String],
    is_official_sidecar: bool,
    dicts: &TagDicts,
    opts: &FilterOptions,
) -> Vec<String> {
    let mut selected: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let expanded_tags = split_caption_candidates(raw_tags, dicts);

    for tag in &expanded_tags {
        let no_brackets = strip_brackets(tag);
        let no_weight = strip_trailing_weight(&no_brackets);
        let raw_trimmed = no_weight.trim();
        let is_symbol_trigger = raw_trimmed.starts_with('@') || raw_trimmed.starts_with('#');
        let cleaned = if is_symbol_trigger {
            collapse_spaces(raw_trimmed)
        } else {
            let unpunct = raw_trimmed.trim_end_matches(['.', ',', ';', ':']).trim();
            let normalized = collapse_spaces(&unpunct.replace('_', " "))
                .replace("blondehair", "blonde hair")
                .replace("Blondehair", "Blonde hair");
            let no_conj = strip_leading_conjunction(&normalized);
            strip_leading_prose_wrapper(no_conj).to_string()
        };
        let lower_tag = cleaned.to_lowercase();

        if lower_tag.is_empty()
            || seen.contains(&lower_tag)
            || dicts.noise_tags.contains(&lower_tag)
        {
            continue;
        }

        let words: Vec<&str> = lower_tag.split_whitespace().collect();
        if words.len() > MAX_TAG_WORDS {
            continue;
        }

        if !is_symbol_trigger && is_prose_clause(&lower_tag, &words) {
            continue;
        }

        let is_hair_or_face =
            opts.keep_face_hair && check_face_hair_match(&lower_tag, &words, dicts);

        let is_dress =
            opts.keep_dress && (words.contains(&"dress") || lower_tag.ends_with("dress"));

        let is_nationality =
            opts.keep_nationality && check_nationality_match(&lower_tag, &words, dicts);

        let is_unique_trigger = opts.keep_unique_triggers
            && (is_symbol_trigger
                || (is_official_sidecar
                    && words.len() <= 2
                    && !lower_tag.contains('.')
                    && !lower_tag.contains('!')
                    && !lower_tag.contains('?')
                    && !is_dangling_sidecar_fragment(&lower_tag, dicts)));

        if is_hair_or_face || is_dress || is_nationality || is_unique_trigger {
            seen.insert(lower_tag);
            selected.push(cleaned);
        }

        if selected.len() >= MAX_RAW_SCAN_TAGS {
            break;
        }
    }

    selected
}

fn parse_nationality_tag(tag: &str, dicts: &TagDicts) -> Option<(String, String)> {
    let trimmed = tag.trim();
    let lower = trimmed.to_lowercase();
    let orig_words: Vec<&str> = trimmed.split_whitespace().collect();
    let lower_words: Vec<&str> = lower.split_whitespace().collect();

    if dicts.nationality_core.contains(lower.as_str()) {
        return Some((trimmed.to_string(), String::new()));
    }

    let suffix_noun = if lower_words.len() >= 2 {
        lower_words
            .last()
            .filter(|&&last| dicts.nationality_nouns.contains(last))
            .and_then(|_| orig_words.last().map(|s| (*s).to_string()))
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut matched_nat: Option<String> = None;
    for &nat in &dicts.nationality_sorted {
        let is_ambiguous = dicts.nationality_color_ambiguous.contains(nat);
        if is_ambiguous && suffix_noun.is_empty() {
            continue;
        }
        if contains_phrase_word_boundary(&lower, nat) {
            if let Some(byte_idx) = lower.find(nat) {
                let end_idx = byte_idx + nat.len();
                if end_idx <= trimmed.len()
                    && trimmed.is_char_boundary(byte_idx)
                    && trimmed.is_char_boundary(end_idx)
                {
                    matched_nat = Some(trimmed[byte_idx..end_idx].to_string());
                } else {
                    matched_nat = Some(nat.to_string());
                }
            } else {
                matched_nat = Some(nat.to_string());
            }
            break;
        }
    }

    let nat_core = matched_nat?;
    Some((nat_core, suffix_noun))
}

fn add_unique_ci(target: &mut Vec<String>, item: &str) {
    let clean = collapse_spaces(item);
    if clean.is_empty() {
        return;
    }
    let lower = clean.to_lowercase();
    if !target.iter().any(|existing| existing.to_lowercase() == lower) {
        target.push(clean);
    }
}

fn normalize_style_label(style_text: &str) -> String {
    let s = collapse_spaces(style_text);
    match s.to_lowercase().as_str() {
        "bob" => "bob cut".to_string(),
        "pixie" => "pixie cut".to_string(),
        "twin tails" => "twintails".to_string(),
        "side locks" | "side-locks" => "sidelocks".to_string(),
        "pony tail" => "ponytail".to_string(),
        "pig tails" => "pigtails".to_string(),
        "top knot" => "topknot".to_string(),
        "half up" | "half-up" => "half updo".to_string(),
        _ => s,
    }
}

fn is_valid_generic_prefix(prefix_words: &[&str]) -> bool {
    if prefix_words.is_empty() || prefix_words.len() > 2 {
        return false;
    }
    const FORBIDDEN_PREFIX_WORDS: &[&str] = &[
        "a", "an", "the", "of", "in", "on", "at", "to", "for", "with", "without", "by", "from",
        "is", "are", "was", "were", "there", "and", "or", "under", "over", "near", "along",
        "against", "toward", "towards", "across", "behind", "above", "below", "that", "reflects",
        "her", "his", "its", "no",
    ];
    !prefix_words
        .iter()
        .any(|w| FORBIDDEN_PREFIX_WORDS.contains(&w.to_lowercase().as_str()))
}

fn group_generic_suffixes(items: &[String], dicts: &TagDicts) -> Vec<String> {
    const NON_HEAD_ADJECTIVES: &[&str] = &[
        "dark", "light", "bright", "soft", "hard", "long", "short", "tall", "small", "large",
        "big", "tiny", "huge", "wide", "narrow", "open", "closed", "high", "low", "deep", "thin",
        "thick", "old", "new", "young", "warm", "cool", "cold", "hot", "wet", "dry", "clean",
        "dirty", "empty", "full", "left", "right", "front", "back", "top", "bottom", "wearing",
        "holding", "looking", "smiling", "standing", "sitting", "kneeling", "lying",
    ];

    let mut suffix_groups: HashMap<String, (String, Vec<String>)> = HashMap::new();

    for item in items {
        let orig_words: Vec<&str> = item.split_whitespace().collect();
        if orig_words.len() < 2 {
            continue;
        }
        let last_orig = *orig_words.last().unwrap();
        let last_lower = last_orig.to_lowercase();
        if last_lower.len() < 2
            || dicts.suffix_stopwords.contains(last_lower.as_str())
            || dicts.hair_colors.contains(last_lower.as_str())
            || NON_HEAD_ADJECTIVES.contains(&last_lower.as_str())
        {
            continue;
        }
        let prefix_words = &orig_words[..orig_words.len() - 1];
        if !is_valid_generic_prefix(prefix_words) {
            continue;
        }
        let prefix = prefix_words.join(" ");
        let entry = suffix_groups
            .entry(last_lower)
            .or_insert_with(|| (last_orig.to_string(), Vec::new()));
        add_unique_ci(&mut entry.1, &prefix);
    }

    let grouped_suffixes: HashSet<String> = suffix_groups
        .iter()
        .filter(|(_, (_, prefixes))| prefixes.len() >= 2)
        .map(|(k, _)| k.clone())
        .collect();

    if grouped_suffixes.is_empty() {
        return items.to_vec();
    }

    let mut result: Vec<String> = Vec::new();
    let mut emitted_suffixes: HashSet<String> = HashSet::new();

    for item in items {
        let orig_words: Vec<&str> = item.split_whitespace().collect();
        let lower_full = item.to_lowercase();

        if orig_words.len() == 1 && grouped_suffixes.contains(&lower_full) {
            continue;
        }

        if orig_words.len() >= 2 {
            let last_lower = orig_words.last().unwrap().to_lowercase();
            let prefix_words = &orig_words[..orig_words.len() - 1];
            if grouped_suffixes.contains(&last_lower) && is_valid_generic_prefix(prefix_words) {
                if emitted_suffixes.insert(last_lower.clone()) {
                    if let Some((label, prefixes)) = suffix_groups.get(&last_lower) {
                        result.push(format!("{{{}}} {}", prefixes.join("|"), label));
                    }
                }
                continue;
            }
        }

        result.push(item.clone());
    }

    result
}

/// 태그 앞쪽의 1~2단어 헤어 컬러 접두사를 분리해 반환합니다 (예: "dark brown twin braids" → (["dark brown"], "twin braids")).
fn split_leading_hair_color<'a>(
    orig_words: &'a [&'a str],
    lower_words: &[&str],
    dicts: &TagDicts,
) -> (Vec<String>, &'a [&'a str], String) {
    if lower_words.len() >= 3 {
        let two_w = format!("{} {}", lower_words[0], lower_words[1]);
        if dicts.hair_colors.contains(two_w.as_str()) {
            let color = format!("{} {}", orig_words[0], orig_words[1]);
            let rest_orig = &orig_words[2..];
            let rest_lower = lower_words[2..].join(" ");
            return (vec![color], rest_orig, rest_lower);
        }
    }
    if lower_words.len() >= 2 && dicts.hair_colors.contains(lower_words[0]) {
        let color = orig_words[0].to_string();
        let rest_orig = &orig_words[1..];
        let rest_lower = lower_words[1..].join(" ");
        return (vec![color], rest_orig, rest_lower);
    }
    (Vec::new(), orig_words, lower_words.join(" "))
}

pub fn group_into_wildcards(tags: &[String], dicts: &TagDicts) -> Vec<String> {
    let mut hair_color_modifiers: Vec<String> = Vec::new();
    let mut hair_desc_modifiers: Vec<String> = Vec::new();
    let mut hair_style_items: Vec<String> = Vec::new();
    let mut has_bare_bangs: Option<String> = None;
    let mut eyes_prefixes: Vec<String> = Vec::new();
    let mut dress_prefixes: Vec<String> = Vec::new();
    let mut bangs_prefixes: Vec<String> = Vec::new();
    let mut ears_prefixes: Vec<String> = Vec::new();
    let mut nat_standalone: Vec<String> = Vec::new();
    let mut nat_noun_order: Vec<String> = Vec::new();
    let mut nat_with_noun: HashMap<String, (String, Vec<String>)> = HashMap::new();
    let mut others: Vec<String> = Vec::new();

    for tag in tags {
        let trimmed = tag.trim();
        let lower = trimmed.to_lowercase();
        let lower_words: Vec<&str> = lower.split_whitespace().collect();
        let orig_words: Vec<&str> = trimmed.split_whitespace().collect();

        if lower == "hair" {
            continue;
        }

        // 단독 "bangs" / "fringe" 처리
        if lower == "bangs" || lower == "fringe" {
            if has_bare_bangs.is_none() {
                has_bare_bangs = Some(trimmed.to_string());
            }
            continue;
        }

        if dicts.standalone_hair_colors.contains(lower.as_str()) {
            add_unique_ci(&mut hair_color_modifiers, trimmed);
            continue;
        }

        if lower_words.len() >= 2 && *lower_words.last().unwrap() == "hair" {
            // 체모/수염 등은 두발(head hair) 그룹에서 제외
            const BODY_HAIR_TERMS: &[&str] =
                &["pubic", "armpit", "body", "chest", "leg", "nose", "ear"];
            if lower_words
                .iter()
                .any(|w| BODY_HAIR_TERMS.contains(w))
            {
                continue;
            }
            if lower == "facial hair" {
                add_unique_ci(&mut others, trimmed);
                continue;
            }

            // "Ashl3y woman with long hair" / "A WOMAN WITH SILVER HAIR" → "with" 뒷부분만 사용
            let mut slice_start = 0usize;
            if let Some(with_idx) = lower_words[..lower_words.len() - 1]
                .iter()
                .position(|&w| w == "with")
            {
                slice_start = with_idx + 1;
            }
            let head_lower = &lower_words[slice_start..lower_words.len() - 1];
            let head_orig = &orig_words[slice_start..orig_words.len() - 1];
            if head_orig.is_empty() {
                continue;
            }

            let prefix_lower = head_lower.join(" ");
            let prefix_orig = head_orig.join(" ");

            if dicts.hair_colors.contains(prefix_lower.as_str()) {
                add_unique_ci(&mut hair_color_modifiers, &prefix_orig);
                continue;
            }

            let mut found_colors: Vec<String> = Vec::new();
            let mut remaining_words: Vec<&str> = Vec::new();
            let prefix_len = head_lower.len();
            let mut i = 0;

            while i < prefix_len {
                if i + 1 < prefix_len {
                    let two_w = format!("{} {}", head_lower[i], head_lower[i + 1]);
                    if dicts.hair_colors.contains(two_w.as_str()) {
                        found_colors.push(format!("{} {}", head_orig[i], head_orig[i + 1]));
                        i += 2;
                        continue;
                    }
                }
                if dicts.hair_colors.contains(head_lower[i]) {
                    found_colors.push(head_orig[i].to_string());
                } else {
                    remaining_words.push(head_orig[i]);
                }
                i += 1;
            }

            // 연결어/관사/대명사 및 주어·동작 잡음 단어 제거
            const HAIR_CONNECTORS: &[&str] = &[
                "and", "or", "to", "with", "in", "of", "the", "a", "an", "her", "his", "my",
                "your",
            ];
            const HAIR_REJECT_DESC_WORDS: &[&str] = &[
                "woman", "girl", "man", "person", "touching", "hand", "hands", "who", "has",
                "have", "wearing", "standing", "sitting", "frames", "highlights",
            ];
            remaining_words.retain(|w| !HAIR_CONNECTORS.contains(&w.to_lowercase().as_str()));
            let bad_desc = remaining_words
                .iter()
                .any(|w| HAIR_REJECT_DESC_WORDS.contains(&w.to_lowercase().as_str()));

            if !found_colors.is_empty() {
                for fc in &found_colors {
                    add_unique_ci(&mut hair_color_modifiers, fc);
                }
                if !remaining_words.is_empty() && !bad_desc {
                    let rem_joined = remaining_words.join(" ");
                    let rem_lower = rem_joined.to_lowercase();
                    if dicts.hair_styles_standalone.contains(rem_lower.as_str())
                        && !rem_lower.ends_with("hair")
                    {
                        let norm = normalize_style_label(&rem_joined);
                        add_unique_ci(&mut hair_style_items, &norm);
                    } else {
                        add_unique_ci(&mut hair_desc_modifiers, &rem_joined);
                    }
                }
                continue;
            }

            if !bad_desc && !remaining_words.is_empty() {
                let rem_joined = remaining_words.join(" ");
                let rem_lower = rem_joined.to_lowercase();
                if dicts.hair_styles_standalone.contains(rem_lower.as_str())
                    && !rem_lower.ends_with("hair")
                {
                    let norm = normalize_style_label(&rem_joined);
                    add_unique_ci(&mut hair_style_items, &norm);
                } else {
                    add_unique_ci(&mut hair_desc_modifiers, &rem_joined);
                }
            }
            continue;
        }

        // 색상 접두사가 붙은 bangs/fringe 또는 헤어 스타일 처리 (예: "blonde bangs", "blonde ponytail", "brown bob cut")
        let (lead_colors, rest_orig, rest_lower) =
            split_leading_hair_color(&orig_words, &lower_words, dicts);

        if !lead_colors.is_empty() && (rest_lower == "bangs" || rest_lower == "fringe") {
            for lc in &lead_colors {
                add_unique_ci(&mut hair_color_modifiers, lc);
            }
            if has_bare_bangs.is_none() {
                has_bare_bangs = Some(rest_orig.join(" "));
            }
            continue;
        }

        let is_style_full = dicts.hair_styles_standalone.contains(lower.as_str())
            || STYLE_SUBSTRINGS.iter().any(|&st| lower.contains(st));
        let is_style_rest = !lead_colors.is_empty()
            && (dicts.hair_styles_standalone.contains(rest_lower.as_str())
                || STYLE_SUBSTRINGS.iter().any(|&st| rest_lower.contains(st)));

        if is_style_rest {
            // 단, "blonde bangs" 외에 "blunt bangs" 등 bangs 접미사 수식어는 아래 bangs 분기로 보냄
            if !rest_lower.ends_with("bangs") {
                for lc in &lead_colors {
                    add_unique_ci(&mut hair_color_modifiers, lc);
                }
                let norm = normalize_style_label(&rest_orig.join(" "));
                add_unique_ci(&mut hair_style_items, &norm);
                continue;
            }
        }

        if is_style_full && !lower.ends_with("bangs") {
            let norm = normalize_style_label(trimmed);
            add_unique_ci(&mut hair_style_items, &norm);
            continue;
        }

        if lower_words.len() >= 2 {
            let last_w = *lower_words.last().unwrap();
            let prefix = orig_words[..orig_words.len() - 1].join(" ");
            match last_w {
                "eyes" => {
                    let prefix_low = prefix.to_lowercase();
                    const EYE_STATES: &[&str] = &[
                        "closed",
                        "half-closed",
                        "wide",
                        "narrowed",
                        "squinting",
                        "open",
                        "wide-open",
                        "partially closed",
                    ];
                    if EYE_STATES.contains(&prefix_low.as_str()) {
                        add_unique_ci(&mut others, trimmed);
                        continue;
                    }
                    let prefix_words: Vec<&str> = prefix_low.split_whitespace().collect();
                    const BAD_EYE_WORDS: &[&str] =
                        &["she", "he", "has", "with", "woman", "hair", "and"];
                    let bogus = prefix_words.len() > 3
                        || prefix_low.contains('.')
                        || prefix_words.iter().any(|w| BAD_EYE_WORDS.contains(w));
                    if !bogus {
                        add_unique_ci(&mut eyes_prefixes, &prefix);
                    }
                    continue;
                }
                "dress" => {
                    add_unique_ci(&mut dress_prefixes, &prefix);
                    continue;
                }
                "bangs" => {
                    add_unique_ci(&mut bangs_prefixes, &prefix);
                    continue;
                }
                "ears" => {
                    add_unique_ci(&mut ears_prefixes, &prefix);
                    continue;
                }
                _ => {}
            }
        }

        if let Some((nat_core, nat_noun)) = parse_nationality_tag(trimmed, dicts) {
            if !nat_noun.is_empty() {
                let noun_key = nat_noun.to_lowercase();
                if !nat_with_noun.contains_key(&noun_key) {
                    nat_noun_order.push(noun_key.clone());
                    nat_with_noun.insert(noun_key.clone(), (nat_noun, Vec::new()));
                }
                if let Some((_, items)) = nat_with_noun.get_mut(&noun_key) {
                    add_unique_ci(items, &nat_core);
                }
            } else {
                add_unique_ci(&mut nat_standalone, &nat_core);
            }
            continue;
        }

        add_unique_ci(&mut others, trimmed);
    }

    // bangs가 style 항목과 함께 있으면 자연스럽게 그룹화/통합
    let mut deferred_bangs_token: Option<String> = None;
    if bangs_prefixes.len() >= 2 {
        // 구체적인 bangs 변형이 2개 이상이면 단독 "bangs" 중복 제거 후 별도 그룹 출력
        deferred_bangs_token = Some(format!("{{{}}} bangs", bangs_prefixes.join("|")));
    } else if bangs_prefixes.len() == 1 {
        let single_bangs = format!("{} bangs", bangs_prefixes[0]);
        if !hair_style_items.is_empty() {
            add_unique_ci(&mut hair_style_items, &single_bangs);
        } else {
            deferred_bangs_token = Some(single_bangs);
        }
    } else if let Some(bare) = has_bare_bangs {
        // 원래 입력 순서를 최대한 유지하기 위해 bangs가 style 앞쪽에 오도록 삽입
        let exists = hair_style_items
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&bare));
        if !exists {
            hair_style_items.insert(0, bare);
        }
    }

    let mut final_tokens: Vec<String> = Vec::new();
    let mut at_triggers: Vec<String> = Vec::new();
    let mut hash_triggers: Vec<String> = Vec::new();
    let mut plain_others: Vec<String> = Vec::new();

    for item in &others {
        if item.starts_with('@') {
            add_unique_ci(&mut at_triggers, item);
        } else if item.starts_with('#') {
            add_unique_ci(&mut hash_triggers, item);
        } else {
            plain_others.push(item.clone());
        }
    }

    if at_triggers.len() > 1 {
        final_tokens.push(format!("{{{}}}", at_triggers.join("|")));
    } else if at_triggers.len() == 1 {
        final_tokens.push(at_triggers[0].clone());
    }

    if hash_triggers.len() > 1 {
        final_tokens.push(format!("{{{}}}", hash_triggers.join("|")));
    } else if hash_triggers.len() == 1 {
        final_tokens.push(hash_triggers[0].clone());
    }

    let grouped_others = group_generic_suffixes(&plain_others, dicts);
    final_tokens.extend(grouped_others);

    if nat_standalone.len() > 1 {
        final_tokens.push(format!("{{{}}}", nat_standalone.join("|")));
    } else if nat_standalone.len() == 1 {
        final_tokens.push(nat_standalone[0].clone());
    }

    for noun_key in &nat_noun_order {
        if let Some((label, items)) = nat_with_noun.get(noun_key) {
            if items.len() > 1 {
                final_tokens.push(format!("{{{}}} {}", items.join("|"), label));
            } else if items.len() == 1 {
                final_tokens.push(format!("{} {}", items[0], label));
            }
        }
    }

    // 헤어 길이/질감 수식어와 색상을 자연스럽게 결합해 "hair" 중복 방지
    let desc_part = if hair_desc_modifiers.len() > 1 {
        Some(format!("{{{}}}", hair_desc_modifiers.join("|")))
    } else if hair_desc_modifiers.len() == 1 {
        Some(hair_desc_modifiers[0].clone())
    } else {
        None
    };

    let color_part = if hair_color_modifiers.len() > 1 {
        Some(format!("{{{}}}", hair_color_modifiers.join("|")))
    } else if hair_color_modifiers.len() == 1 {
        Some(hair_color_modifiers[0].clone())
    } else {
        None
    };

    match (desc_part, color_part) {
        (Some(d), Some(c)) => final_tokens.push(format!("{} {} hair", d, c)),
        (Some(d), None) => final_tokens.push(format!("{} hair", d)),
        (None, Some(c)) => final_tokens.push(format!("{} hair", c)),
        (None, None) => {}
    }

    if hair_style_items.len() > 1 {
        final_tokens.push(format!("{{{}}}", hair_style_items.join("|")));
    } else if hair_style_items.len() == 1 {
        final_tokens.push(hair_style_items[0].clone());
    }

    if let Some(bt) = deferred_bangs_token {
        final_tokens.push(bt);
    }

    let suffix_outputs = [
        ("eyes", &eyes_prefixes),
        ("dress", &dress_prefixes),
        ("ears", &ears_prefixes),
    ];

    for (suffix, prefixes) in suffix_outputs {
        if prefixes.len() > 1 {
            final_tokens.push(format!("{{{}}} {}", prefixes.join("|"), suffix));
        } else if prefixes.len() == 1 {
            final_tokens.push(format!("{} {}", prefixes[0], suffix));
        }
    }

    final_tokens
}

pub fn format_wildcard_line(
    template: &str,
    lora_name: &str,
    weight: &str,
    clip_weight: &str,
    grouped_triggers: &[String],
) -> String {
    let tpl = if template.trim().is_empty() {
        "<lora:{name}:{weight}>"
    } else {
        template.trim()
    };
    let tags_joined = grouped_triggers.join(", ");

    let has_tags_placeholder = tpl.contains("{tags}");
    let mut line = tpl
        .replace("{name}", lora_name)
        .replace("{weight}", weight)
        .replace("{clip_weight}", clip_weight);

    if has_tags_placeholder {
        line = line.replace("{tags}", &tags_joined);
        // 트리거가 비었을 때 남은 후행/선행 쉼표 정리
        line = line
            .trim()
            .trim_end_matches(',')
            .trim_start_matches(',')
            .trim()
            .to_string();
    } else if !tags_joined.is_empty() {
        line = format!("{}, {}", line, tags_joined);
    }

    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_output_stem_handles_korean_without_panic() {
        assert_eq!(sanitize_output_stem("로라"), "로라");
        assert_eq!(sanitize_output_stem("가"), "가");
        assert_eq!(sanitize_output_stem("한글와일드카드.TXT"), "한글와일드카드");
        assert_eq!(sanitize_output_stem("  my:bad*name?.txt "), "my_bad_name_");
        assert_eq!(sanitize_output_stem(".txt"), DEFAULT_OUTPUT_FILENAME);
    }

    #[test]
    fn strip_trailing_weight_works_cleanly() {
        assert_eq!(strip_trailing_weight("blue eyes:1.2"), "blue eyes");
        assert_eq!(strip_trailing_weight("red dress:0.85"), "red dress");
        assert_eq!(strip_trailing_weight("ratio:16:9"), "ratio:16:9");
        assert_eq!(strip_trailing_weight("no weight"), "no weight");
    }

    #[test]
    fn face_keywords_do_not_false_match_substrings() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "rainbow".to_string(),
            "leather".to_string(),
            "escape".to_string(),
            "blue eyes".to_string(),
            "cat ears".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        assert!(!filtered.iter().any(|t| t == "rainbow"));
        assert!(!filtered.iter().any(|t| t == "leather"));
        assert!(!filtered.iter().any(|t| t == "escape"));
        assert!(filtered.iter().any(|t| t == "blue eyes"));
        assert!(filtered.iter().any(|t| t == "cat ears"));
    }

    #[test]
    fn black_and_white_only_match_nationality_with_person_noun() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions {
            keep_face_hair: false,
            keep_dress: true,
            keep_nationality: true,
            keep_unique_triggers: false,
        };
        let raw = vec![
            "black dress".to_string(),
            "white gloves".to_string(),
            "korean woman".to_string(),
            "black woman".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert!(grouped.iter().any(|g| g == "black dress"));
        assert!(!grouped.iter().any(|g| g == "white gloves"));
        assert!(grouped.iter().any(|g| g == "{korean|black} woman"));
    }

    #[test]
    fn utf8_nationality_tag_does_not_panic() {
        let dicts = TagDicts::new(&[]);
        let parsed = parse_nationality_tag("한글korean woman", &dicts);
        assert_eq!(parsed, Some(("korean".to_string(), "woman".to_string())));
        let parsed2 = parse_nationality_tag("Ékorean", &dicts);
        assert_eq!(parsed2, Some(("korean".to_string(), String::new())));
    }

    #[test]
    fn at_triggers_and_templates_group_properly() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "@aidoll".to_string(),
            "@alicia".to_string(),
            "@eliza".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, true, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(grouped, vec!["{@aidoll|@alicia|@eliza}"]);

        let line = format_wildcard_line(
            "<lora:{name}:{weight}:{clip_weight}>, {tags}",
            "my_lora",
            "0.8",
            "0.6",
            &grouped,
        );
        assert_eq!(line, "<lora:my_lora:0.8:0.6>, {@aidoll|@alicia|@eliza}");
    }

    #[test]
    fn prose_clauses_do_not_group_on_colors() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "there is a red".to_string(),
            "kneeling on a red".to_string(),
            "patterned rug in colors of red".to_string(),
            "wearing a blue dress".to_string(),
            "@alice".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(grouped, vec!["@alice", "blue dress"]);
    }

    #[test]
    fn generic_suffix_grouping_preserves_nouns_and_blocks_colors_and_clauses() {
        let dicts = TagDicts::new(&[]);
        let items = vec![
            "cinematic lighting".to_string(),
            "rim lighting".to_string(),
            "softbox lighting".to_string(),
            "red lipstick".to_string(),
            "pink lipstick".to_string(),
            "dark red".to_string(),
            "bright red".to_string(),
            "there is a hat".to_string(),
            "kneeling on a hat".to_string(),
        ];
        let grouped = group_generic_suffixes(&items, &dicts);
        assert!(grouped
            .iter()
            .any(|g| g == "{cinematic|rim|softbox} lighting"));
        assert!(grouped.iter().any(|g| g == "{red|pink} lipstick"));
        assert!(grouped.iter().any(|g| g == "dark red"));
        assert!(grouped.iter().any(|g| g == "bright red"));
        assert!(!grouped.iter().any(|g| g.contains("there is a|")));
    }

    #[test]
    fn mixed_hair_shapes_and_color_group_properly() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "bangs".to_string(),
            "side locks".to_string(),
            "blonde hair".to_string(),
            "ponytail".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(grouped, vec!["blonde hair", "{bangs|sidelocks|ponytail}"]);
    }

    #[test]
    fn hair_color_length_and_styles_combine_cleanly() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "long hair".to_string(),
            "wavy hair".to_string(),
            "blonde hair".to_string(),
            "brown hair".to_string(),
            "bangs".to_string(),
            "side locks".to_string(),
            "ponytail".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(
            grouped,
            vec!["{long|wavy} {blonde|brown} hair", "{bangs|sidelocks|ponytail}"]
        );
    }

    #[test]
    fn colored_hair_style_splits_color_and_style() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "blonde ponytail".to_string(),
            "brown bob cut".to_string(),
            "side locks".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(
            grouped,
            vec!["{blonde|brown} hair", "{ponytail|bob cut|sidelocks}"]
        );
    }

    #[test]
    fn multiple_bangs_variants_group_separately_and_drop_bare_bangs() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "bangs".to_string(),
            "blunt bangs".to_string(),
            "swept bangs".to_string(),
            "blonde hair".to_string(),
            "ponytail".to_string(),
            "side locks".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(
            grouped,
            vec!["blonde hair", "{ponytail|sidelocks}", "{blunt|swept} bangs"]
        );
    }

    #[test]
    fn long_caption_trigger_extracts_clean_tags() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw: Vec<String> = "there is a red, white patterned rug. a woman kneeling on a red carpet, wearing a red dress, with long blonde hair, bangs, side locks, ponytail"
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(
            grouped,
            vec!["long blonde hair", "{bangs|sidelocks|ponytail}", "red dress"]
        );
    }

    #[test]
    fn real_ddamsel_aphrodite_hair_with_bangs() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "and dark brown eyes.".to_string(),
            "straight black hair with bangs".to_string(),
            "straight pink hair with bangs".to_string(),
            "straight light-brown hair with bangs".to_string(),
        ];
        let filtered = filter_raw_tags(&raw, false, &dicts, &opts);
        let grouped = group_into_wildcards(&filtered, &dicts);
        assert_eq!(
            grouped,
            vec![
                "straight {black|pink|light-brown} hair",
                "bangs",
                "dark brown eyes"
            ]
        );
    }

    #[test]
    fn real_broken_hair_connectors_and_woman_with_cleaned() {
        let dicts = TagDicts::new(&[]);
        assert_eq!(
            group_into_wildcards(&["A WOMAN WITH SILVER HAIR".to_string()], &dicts),
            vec!["SILVER hair"]
        );
        assert_eq!(
            group_into_wildcards(&["black and purple gradient hair".to_string()], &dicts),
            vec!["{black|purple|gradient} hair"]
        );
        assert_eq!(
            group_into_wildcards(&["wavy black and white hair".to_string()], &dicts),
            vec!["wavy {black|white} hair"]
        );
        assert_eq!(
            group_into_wildcards(&["wavy brown to blonde hair".to_string()], &dicts),
            vec!["wavy {brown|blonde} hair"]
        );
        assert_eq!(
            group_into_wildcards(&["a woman with green hair".to_string()], &dicts),
            vec!["green hair"]
        );
    }

    #[test]
    fn real_pubic_hair_and_closed_eyes_and_mole_mouth_separated() {
        let dicts = TagDicts::new(&[]);
        let input: Vec<String> = [
            "long hair",
            "short hair",
            "pubic hair",
            "female pubic hair",
            "blonde hair",
            "blue eyes",
            "brown eyes",
            "closed eyes",
            "open mouth",
            "closed mouth",
            "mole under mouth",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let grouped = group_into_wildcards(&input, &dicts);
        assert!(grouped.iter().any(|g| g == "{long|short} blonde hair"));
        assert!(!grouped.iter().any(|g| g.contains("pubic")));
        assert!(grouped.iter().any(|g| g == "{blue|brown} eyes"));
        assert!(grouped.iter().any(|g| g == "closed eyes"));
        assert!(grouped.iter().any(|g| g == "{open|closed} mouth"));
        assert!(grouped.iter().any(|g| g == "mole under mouth"));
    }

    #[test]
    fn real_compound_hair_and_eyes_and_in_ponytail() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw1 = vec![
            "straight brown hair and blue eyes".to_string(),
            "straight brown hair and green eyes".to_string(),
        ];
        assert_eq!(
            group_into_wildcards(&filter_raw_tags(&raw1, false, &dicts, &opts), &dicts),
            vec!["straight brown hair", "{blue|green} eyes"]
        );

        let raw2 = vec![
            "blonde hair in a low ponytail".to_string(),
            "blonde hair in a high ponytail".to_string(),
        ];
        assert_eq!(
            group_into_wildcards(&filter_raw_tags(&raw2, false, &dicts, &opts), &dicts),
            vec!["blonde hair", "{low ponytail|high ponytail}"]
        );
    }

    #[test]
    fn real_trailing_dot_and_leading_and_deduplication() {
        let dicts = TagDicts::new(&[]);
        let opts = FilterOptions::default();
        let raw = vec![
            "blue eyes".to_string(),
            "and blue eyes".to_string(),
            "green eyes".to_string(),
            "and dark eyebrows".to_string(),
        ];
        assert_eq!(
            group_into_wildcards(&filter_raw_tags(&raw, false, &dicts, &opts), &dicts),
            vec!["dark eyebrows", "{blue|green} eyes"]
        );
    }
}
