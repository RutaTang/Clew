//! What the parts of a formula are called, in each of the languages it is
//! put into words of: a row of this phrase book is one thing in English,
//! Chinese, Japanese, Korean and French ([`LANGS`]).
//!
//! `{a}` and `{b}` (and `{v}`, `{f}`) are where what it is said of stands.
//! In Korean a particle has two forms, `(은/는)`: which of them depends on
//! the sound before it. And what is so of something, `(일)`, `(인)`, `(의)`,
//! ends as a verb does if it is told by one. Both are settled once the words
//! are in place (`super::with_particles`).

/// One thing, in each of [`LANGS`].
pub(super) type Row = [&'static str; 5];

/// The languages of a [`Row`], in its order.
pub(super) const LANGS: [&str; 5] = ["en", "zh", "ja", "ko", "fr"];

/// The row of a table that has `name` among its names.
pub(super) fn named<'a, T>(
    table: &'a [T],
    names: impl Fn(&'a T) -> &'a [&'a str],
    name: &str,
) -> Option<&'a T> {
    table.iter().find(|row| names(row).contains(&name))
}

pub(super) fn relation(sign: &str) -> Option<&'static Row> {
    named(&RELATIONS, |(names, _)| names, sign).map(|(_, row)| row)
}

pub(super) fn operator(sign: &str) -> Option<&'static Row> {
    named(&OPERATORS, |(names, _)| names, sign).map(|(_, row)| row)
}

/// What a function is called, and whether by a noun ([`NOUN_OF`]).
pub(super) fn function(name: &str) -> Option<(&'static Row, bool)> {
    named(&FUNCTIONS, |(names, ..)| names, name).map(|(_, row, noun)| (row, *noun))
}

/// What a formula is called that is too long to be followed by ear, or that
/// has no words: where it can be read. In every language there is a voice
/// for.
pub(super) const ON_SCREEN: [(&str, &str); 32] = [
    ("en", "the formula on screen"),
    ("zh", "屏幕上的公式"),
    ("ja", "画面の数式"),
    ("ko", "화면의 수식"),
    ("fr", "la formule à l'écran"),
    ("ar", "الصيغة على الشاشة"),
    ("bg", "формулата на екрана"),
    ("cs", "vzorec na obrazovce"),
    ("da", "formlen på skærmen"),
    ("de", "die Formel auf dem Bildschirm"),
    ("el", "ο τύπος στην οθόνη"),
    ("es", "la fórmula en pantalla"),
    ("et", "valem ekraanil"),
    ("fi", "näytöllä oleva kaava"),
    ("hi", "स्क्रीन पर दिया सूत्र"),
    ("hr", "formula na zaslonu"),
    ("hu", "a képernyőn látható képlet"),
    ("id", "rumus di layar"),
    ("it", "la formula sullo schermo"),
    ("lt", "formulė ekrane"),
    ("lv", "formula ekrānā"),
    ("nl", "de formule op het scherm"),
    ("pl", "wzór na ekranie"),
    ("pt", "a fórmula na tela"),
    ("ro", "formula de pe ecran"),
    ("ru", "формула на экране"),
    ("sk", "vzorec na obrazovke"),
    ("sl", "formula na zaslonu"),
    ("sv", "formeln på skärmen"),
    ("tr", "ekrandaki formül"),
    ("uk", "формула на екрані"),
    ("vi", "công thức trên màn hình"),
];

/// The Greek letters, in the order of [`GREEK_NAMES`]. A capital is said as
/// its small letter is.
pub(super) const GREEK: [&[&str]; 24] = [
    &["\\alpha", "α"],
    &["\\beta", "β"],
    &["\\gamma", "\\Gamma", "\\varGamma", "γ", "Γ", "\\digamma"],
    &["\\delta", "\\Delta", "\\varDelta", "δ", "Δ"],
    &["\\epsilon", "\\varepsilon", "ϵ", "ε"],
    &["\\zeta", "ζ"],
    &["\\eta", "η"],
    &[
        "\\theta",
        "\\Theta",
        "\\vartheta",
        "\\varTheta",
        "θ",
        "Θ",
        "ϑ",
    ],
    &["\\iota", "ι"],
    &["\\kappa", "\\varkappa", "κ"],
    &["\\lambda", "\\Lambda", "\\varLambda", "λ", "Λ"],
    &["\\mu", "μ"],
    &["\\nu", "ν"],
    &["\\xi", "\\Xi", "\\varXi", "ξ", "Ξ"],
    &["\\omicron", "ο"],
    &["\\pi", "\\Pi", "\\varpi", "\\varPi", "π", "Π"],
    &["\\rho", "\\varrho", "ρ"],
    &["\\sigma", "\\Sigma", "\\varsigma", "\\varSigma", "σ", "Σ"],
    &["\\tau", "τ"],
    &["\\upsilon", "\\Upsilon", "\\varUpsilon", "υ"],
    &["\\phi", "\\Phi", "\\varphi", "\\varPhi", "ϕ", "φ", "Φ"],
    &["\\chi", "χ"],
    &["\\psi", "\\Psi", "\\varPsi", "ψ", "Ψ"],
    &["\\omega", "\\Omega", "\\varOmega", "ω", "Ω"],
];

/// Their names: in each of [`LANGS`], then where another script than Latin
/// is read; everywhere else, as in English.
pub(super) const GREEK_NAMES: [(&str, &str); 11] = [
    (
        "en",
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega",
    ),
    (
        "zh",
        "阿尔法 贝塔 伽马 德尔塔 艾普西龙 泽塔 伊塔 西塔 约塔 卡帕 兰姆达 缪 纽 克西 奥密克戎 派 柔 西格玛 陶 宇普西龙 斐 希 普西 欧米伽",
    ),
    (
        "ja",
        "アルファ ベータ ガンマ デルタ イプシロン ゼータ イータ シータ イオタ カッパ ラムダ ミュー ニュー クサイ オミクロン パイ ロー シグマ タウ ウプシロン ファイ カイ プサイ オメガ",
    ),
    (
        "ko",
        "알파 베타 감마 델타 엡실론 제타 에타 세타 이오타 카파 람다 뮤 뉴 크사이 오미크론 파이 로 시그마 타우 입실론 파이 카이 프사이 오메가",
    ),
    (
        "fr",
        "alpha bêta gamma delta epsilon zêta êta thêta iota kappa lambda mu nu xi omicron pi rhô sigma tau upsilon phi chi psi oméga",
    ),
    (
        "ru",
        "альфа бета гамма дельта эпсилон дзета эта тета йота каппа лямбда мю ню кси омикрон пи ро сигма тау ипсилон фи хи пси омега",
    ),
    (
        "uk",
        "альфа бета гамма дельта епсилон дзета ета тета йота каппа лямбда мю ню ксі омікрон пі ро сигма тау іпсилон фі хі псі омега",
    ),
    (
        "bg",
        "алфа бета гама делта епсилон зета ета тета йота капа ламбда мю ню кси омикрон пи ро сигма тау ипсилон фи хи пси омега",
    ),
    (
        "el",
        "άλφα βήτα γάμμα δέλτα έψιλον ζήτα ήτα θήτα γιώτα κάππα λάμδα μι νι ξι όμικρον πι ρο σίγμα ταυ ύψιλον φι χι ψι ωμέγα",
    ),
    (
        "ar",
        "ألفا بيتا غاما دلتا إبسيلون زيتا إيتا ثيتا أيوتا كابا لامدا ميو نيو كساي أوميكرون باي رو سيغما تاو أوبسيلون فاي كاي بساي أوميغا",
    ),
    (
        "hi",
        "अल्फ़ा बीटा गामा डेल्टा एप्सिलॉन ज़ीटा ईटा थीटा आयोटा कप्पा लैम्ब्डा म्यू न्यू ज़ाई ओमिक्रॉन पाई रो सिग्मा टाऊ अप्सिलॉन फ़ाई काई साई ओमेगा",
    ),
];

/// The names of the Latin letters, where a voice reads them by these and not
/// by the letters.
pub(super) const LETTERS_JA: &str = "エー ビー シー ディー イー エフ ジー エイチ アイ ジェイ ケー エル エム エヌ オー ピー キュー アール エス ティー ユー ブイ ダブリュー エックス ワイ ゼット";
pub(super) const LETTERS_KO: &str = "에이 비 씨 디 이 에프 지 에이치 아이 제이 케이 엘 엠 엔 오 피 큐 알 에스 티 유 브이 더블유 엑스 와이 제트";

// Between things.

pub(super) const PAUSE: Row = [",", "，", "、", ",", ","];
pub(super) const AND: Row = ["and", "和", "と", "그리고", "et"];
pub(super) const GIVEN: Row = ["given", "给定", "ギブン", "기븐", "sachant"];
/// `a \mid b`, of two numbers and nothing else.
pub(super) const DIVIDES: Row = [
    "{a} divides {b}",
    "{a} 整除 {b}",
    "{a} は {b} を割り切る",
    "{a}(은/는) {b}(을/를) 나눈다",
    "{a} divise {b}",
];
/// What stands for the rest of a list, its end after it; one with no end; and
/// the rest of a sum.
pub(super) const UP_TO: Row = ["up to", "一直到", "てんてんてん", "점점점", "jusqu'à"];
pub(super) const AND_SO_ON: Row = ["and so on", "等等", "など", "등등", "et ainsi de suite"];
pub(super) const DOT_DOT_DOT: Row = [
    "dot dot dot",
    "点点点",
    "てんてんてん",
    "점점점",
    "et ainsi de suite",
];

// Brackets, and what is between them.

pub(super) const GROUP: Row = [
    "the quantity {a},",
    "左括号 {a} 右括号",
    "カッコ {a} カッコ閉じ",
    "괄호 열고 {a} 괄호 닫고",
    "la quantité {a},",
];
/// What a group is to what is written right before it.
pub(super) const TIMES: Row = ["times", "乘以", "かける", "곱하기", "fois"];
pub(super) const OF: Row = ["{f} of {a}", "{f} {a}", "{f} {a}", "{f} {a}", "{f} de {a}"];
/// The same, of a function with a noun for a name; and of one with what it
/// is taken over written under it.
pub(super) const NOUN_OF: Row = [
    "{f} of {a}",
    "{a} 的{f}",
    "{a} の{f}",
    "{a}(의) {f}",
    "{f} de {a}",
];
pub(super) const NOUN_OVER: Row = [
    "{f} over {b} of {a}",
    "对 {b}，{a} 的{f}",
    "{b} についての {a} の{f}",
    "{b}에 대한 {a}(의) {f}",
    "{f} sur {b} de {a}",
];
pub(super) const ABSOLUTE: Row = [
    "the absolute value of {a}",
    "{a} 的绝对值",
    "{a} の絶対値",
    "{a}의 절댓값",
    "la valeur absolue de {a}",
];
pub(super) const SIZE: Row = [
    "the size of {a}",
    "{a} 的大小",
    "{a} の大きさ",
    "{a}의 크기",
    "la taille de {a}",
];
pub(super) const NORM: Row = [
    "the norm of {a}",
    "{a} 的范数",
    "{a} のノルム",
    "{a}의 노름",
    "la norme de {a}",
];
pub(super) const NORM_OF: Row = [
    "the {b} norm of {a}",
    "{a} 的 {b} 范数",
    "{a} の {b} ノルム",
    "{a}의 {b} 노름",
    "la norme {b} de {a}",
];
pub(super) const FLOOR: Row = [
    "the floor of {a}",
    "{a} 向下取整",
    "{a} の切り捨て",
    "{a}의 내림",
    "la partie entière de {a}",
];
pub(super) const CEILING: Row = [
    "the ceiling of {a}",
    "{a} 向上取整",
    "{a} の切り上げ",
    "{a}의 올림",
    "la partie entière supérieure de {a}",
];
pub(super) const INNER: Row = [
    "the inner product of {a} and {b}",
    "{a} 和 {b} 的内积",
    "{a} と {b} の内積",
    "{a}(과/와) {b}의 내적",
    "le produit scalaire de {a} et {b}",
];
pub(super) const SET: Row = [
    "the set {a}",
    "集合 {a}",
    "集合 {a}",
    "집합 {a}",
    "l'ensemble {a}",
];
pub(super) const SET_OF: Row = [
    "the set of {a} such that {b}",
    "满足 {b} 的 {a} 的集合",
    "{b} を満たす {a} の集合",
    "{b}(인) {a}의 집합",
    "l'ensemble des {a} tels que {b}",
];
pub(super) const EMPTY_SET: Row = [
    "the empty set",
    "空集",
    "空集合",
    "공집합",
    "l'ensemble vide",
];
pub(super) const INTERVAL: Row = [
    "the interval from {a} to {b}",
    "区间 {a} 到 {b}",
    "区間 {a} から {b}",
    "{a}부터 {b}까지의 구간",
    "l'intervalle de {a} à {b}",
];
/// What is one of several, which are told under its bracket and over it:
/// `\{x_i\}_{i=1}^n`.
pub(super) const RUNNING: Row = [
    "{a} for {v} from {b} to {c}",
    "{v} 从 {b} 到 {c} 的 {a}",
    "{v} が {b} から {c} までの {a}",
    "{v}(이/가) {b}부터 {c}까지의 {a}",
    "{a} pour {v} allant de {b} à {c}",
];
/// The value something has where the bar after it says.
pub(super) const AT: Row = [
    "{a} at {b}",
    "{a} 在 {b} 处",
    "{a} の {b} での値",
    "{a}의 {b}(일) 때의 값",
    "{a} en {b}",
];

// Over and under, above and below.

pub(super) const FRACTION: Row = [
    "{a} over {b}",
    "{b} 分之 {a}",
    "{b} 分の {a}",
    "{b}분의 {a}",
    "{a} sur {b}",
];
/// One of sums, told where each of the two ends.
pub(super) const LONG_FRACTION: Row = [
    "the fraction {a}, over {b},",
    "分子 {a}，分母 {b}，",
    "分子 {a}、分母 {b}、",
    "분자 {a}, 분모 {b},",
    "la fraction {a}, sur {b},",
];
/// The fractions with names of their own: one of two numbers.
pub(super) const NAMED_FRACTIONS: [(&str, &str, &str, &str); 5] = [
    ("1", "2", "one half", "un demi"),
    ("1", "3", "one third", "un tiers"),
    ("2", "3", "two thirds", "deux tiers"),
    ("1", "4", "one quarter", "un quart"),
    ("3", "4", "three quarters", "trois quarts"),
];
pub(super) const CHOOSE: Row = [
    "{a} choose {b}",
    "{a} 选 {b} 的组合数",
    "{a} 個から {b} 個選ぶ組合せ",
    "{a} 개에서 {b} 개를 고르는 조합",
    "{b} parmi {a}",
];
pub(super) const DERIVATIVE: Row = [
    "the derivative of {a} with respect to {b}",
    "{a} 对 {b} 的导数",
    "{a} の {b} による微分",
    "{a}의 {b}에 대한 미분",
    "la dérivée de {a} par rapport à {b}",
];
pub(super) const PARTIAL: Row = [
    "the partial derivative of {a} with respect to {b}",
    "{a} 对 {b} 的偏导数",
    "{a} の {b} による偏微分",
    "{a}의 {b}에 대한 편미분",
    "la dérivée partielle de {a} par rapport à {b}",
];
pub(super) const SECOND_DERIVATIVE: Row = [
    "the second derivative of {a} with respect to {b}",
    "{a} 对 {b} 的二阶导数",
    "{a} の {b} による二階微分",
    "{a}의 {b}에 대한 이계 미분",
    "la dérivée seconde de {a} par rapport à {b}",
];
pub(super) const SECOND_PARTIAL: Row = [
    "the second partial derivative of {a} with respect to {b}",
    "{a} 对 {b} 的二阶偏导数",
    "{a} の {b} による二階偏微分",
    "{a}의 {b}에 대한 이계 편미분",
    "la dérivée partielle seconde de {a} par rapport à {b}",
];
/// One written before what it is of: `\frac{d}{dx} f(x)`.
pub(super) const DERIVATIVE_IN: Row = [
    "the derivative with respect to {b} of",
    "对 {b} 求导，",
    "{b} による微分、",
    "{b}에 대한 미분,",
    "la dérivée par rapport à {b} de",
];
pub(super) const PARTIAL_IN: Row = [
    "the partial derivative with respect to {b} of",
    "对 {b} 求偏导，",
    "{b} による偏微分、",
    "{b}에 대한 편미분,",
    "la dérivée partielle par rapport à {b} de",
];
pub(super) const ROOT: Row = [
    "the square root of {a}",
    "根号 {a}",
    "ルート {a}",
    "루트 {a}",
    "racine de {a}",
];
pub(super) const CUBE_ROOT: Row = [
    "the cube root of {a}",
    "{a} 的立方根",
    "{a} の 3 乗根",
    "{a}의 세제곱근",
    "racine cubique de {a}",
];
pub(super) const ROOT_OF: Row = [
    "the {b}-th root of {a}",
    "{a} 的 {b} 次方根",
    "{a} の {b} 乗根",
    "{a}의 {b} 제곱근",
    "racine {b}-ième de {a}",
];
pub(super) const SQUARED: Row = [
    "{a} squared",
    "{a} 的平方",
    "{a} の 2 乗",
    "{a} 제곱",
    "{a} au carré",
];
pub(super) const CUBED: Row = [
    "{a} cubed",
    "{a} 的立方",
    "{a} の 3 乗",
    "{a} 세제곱",
    "{a} au cube",
];
pub(super) const POWER: Row = [
    "{a} to the {b}",
    "{a} 的 {b} 次方",
    "{a} の {b} 乗",
    "{a}의 {b} 제곱",
    "{a} puissance {b}",
];
/// One of many words: told where it ends.
pub(super) const LONG_POWER: Row = [
    "{a} to the power of {b},",
    "{a} 的 {b}，次方",
    "{a} の肩に {b}、",
    "{a}의 지수 {b},",
    "{a} puissance {b},",
];
/// A square and a cube of a function, before what it is of: `\sin^2 x`.
pub(super) const FUNCTION_SQUARED: Row = [
    "{a} squared",
    "{a}平方",
    "{a} 2 乗",
    "{a} 제곱",
    "{a} carré",
];
pub(super) const FUNCTION_CUBED: Row =
    ["{a} cubed", "{a}立方", "{a} 3 乗", "{a} 세제곱", "{a} cube"];
/// A sign alone above something: `0^+`.
pub(super) const PLUS_ABOVE: Row = ["{a} plus", "{a} 正", "{a} プラス", "{a} 플러스", "{a} plus"];
pub(super) const MINUS_ABOVE: Row = [
    "{a} minus",
    "{a} 负",
    "{a} マイナス",
    "{a} 마이너스",
    "{a} moins",
];
pub(super) const INVERSE: Row = [
    "{a} inverse",
    "{a} 的逆",
    "{a} の逆",
    "{a}의 역",
    "{a} inverse",
];
pub(super) const TRANSPOSE: Row = [
    "{a} transpose",
    "{a} 的转置",
    "{a} の転置",
    "{a}의 전치",
    "{a} transposée",
];
pub(super) const STAR: Row = ["{a} star", "{a} 星", "{a} スター", "{a} 스타", "{a} étoile"];
pub(super) const DAGGER: Row = [
    "{a} dagger",
    "{a} 的共轭转置",
    "{a} ダガー",
    "{a} 대거",
    "{a} dague",
];
pub(super) const PRIMES: [Row; 3] = [
    [
        "{a} prime",
        "{a} 撇",
        "{a} プライム",
        "{a} 프라임",
        "{a} prime",
    ],
    [
        "{a} double prime",
        "{a} 两撇",
        "{a} ツープライム",
        "{a} 더블 프라임",
        "{a} seconde",
    ],
    [
        "{a} triple prime",
        "{a} 三撇",
        "{a} スリープライム",
        "{a} 트리플 프라임",
        "{a} tierce",
    ],
];
pub(super) const DEGREES: Row = ["{a} degrees", "{a} 度", "{a} 度", "{a}도", "{a} degrés"];
pub(super) const DOLLARS: Row = [
    "{a} dollars",
    "{a} 美元",
    "{a} ドル",
    "{a}달러",
    "{a} dollars",
];
pub(super) const FACTORIAL: Row = [
    "{a} factorial",
    "{a} 的阶乘",
    "{a} の階乗",
    "{a} 팩토리얼",
    "factorielle {a}",
];
/// What is above a letter and is no power of it, `x^{(i)}`.
pub(super) const ABOVE: Row = [
    "{a} superscript {b}",
    "{a} 上标 {b}",
    "{a} 上付き {b}",
    "{a} 위첨자 {b}",
    "{a} exposant {b}",
];
/// An index: one letter or number; a word; and any other.
pub(super) const SUB: Row = [
    "{a} sub {b}",
    "{a} {b}",
    "{a} {b}",
    "{a} {b}",
    "{a} indice {b}",
];
pub(super) const LONG_SUB: Row = [
    "{a} sub {b},",
    "{a} 下标 {b}，",
    "{a} 下付き {b}、",
    "{a} 아래첨자 {b},",
    "{a} indice {b},",
];
/// What is set over a letter or under it, by the command's name.
pub(super) const ACCENTS: [(&[&str], Row); 6] = [
    (
        &["\\hat", "\\widehat", "\\^"],
        ["{a} hat", "{a} 帽", "{a} ハット", "{a} 햇", "{a} chapeau"],
    ),
    (
        &["\\bar", "\\overline", "\\="],
        ["{a} bar", "{a} 拔", "{a} バー", "{a} 바", "{a} barre"],
    ),
    (
        &["\\tilde", "\\widetilde", "\\~"],
        [
            "{a} tilde",
            "{a} 波浪",
            "{a} チルダ",
            "{a} 틸다",
            "{a} tilde",
        ],
    ),
    (
        &["\\vec", "\\overrightarrow"],
        [
            "vector {a}",
            "向量 {a}",
            "ベクトル {a}",
            "벡터 {a}",
            "vecteur {a}",
        ],
    ),
    (
        &["\\dot"],
        ["{a} dot", "{a} 点", "{a} ドット", "{a} 닷", "{a} point"],
    ),
    (
        &["\\ddot"],
        [
            "{a} double dot",
            "{a} 两点",
            "{a} ツードット",
            "{a} 더블 닷",
            "{a} deux points",
        ],
    ),
];

// What stands before all it is of.

/// One told by where it runs: from `{a}` to `{b}`, with the letter that
/// does, and without.
pub(super) const LETTER_FROM_TO: Row = [
    "the {f} from {v} equals {a} to {b} of",
    "对 {v} 从 {a} 到 {b} {f}，",
    "{v} が {a} から {b} までの{f}、",
    "{v}(이/가) {a}부터 {b}까지의 {f},",
    "{f} pour {v} allant de {a} à {b} de",
];
pub(super) const FROM_TO: Row = [
    "the {f} from {a} to {b} of",
    "从 {a} 到 {b} {f}，",
    "{a} から {b} までの{f}、",
    "{a}부터 {b}까지의 {f},",
    "{f} de {a} à {b} de",
];
pub(super) const OVER: Row = [
    "the {f} over {a} of",
    "对 {a} {f}，",
    "{a} についての{f}、",
    "{a}에 대한 {f},",
    "{f} sur {a} de",
];
pub(super) const BARE: Row = ["the {f} of", "{f}，", "{f}、", "{f},", "{f} de"];
/// One with nothing after it that it could be of.
pub(super) const ALONE: Row = ["the {f}", "{f}", "{f}", "{f}", "{f}"];
/// What one runs over, `i \in S` and `x \sim p`: named, where elsewhere it is
/// told.
pub(super) const OVER_IN: Row = [
    "{a} in {b}",
    "{b} 中的 {a}",
    "{b} に属する {a}",
    "{b}에 속하는 {a}",
    "{a} dans {b}",
];
pub(super) const OVER_FOLLOWING: Row = [
    "{a} following {b}",
    "服从 {b} 的 {a}",
    "{b} に従う {a}",
    "{b}(을/를) 따르는 {a}",
    "{a} suivant {b}",
];
/// Sums and what is written as they are, by the command's name.
pub(super) const BIGS: [(&[&str], Row); 16] = [
    (&["\\sum"], ["sum", "求和", "総和", "합", "la somme"]),
    (&["\\prod"], ["product", "求积", "総乗", "곱", "le produit"]),
    (
        &["\\int", "\\smallint", "\\intop"],
        ["integral", "积分", "積分", "적분", "l'intégrale"],
    ),
    (
        &["\\iint"],
        [
            "double integral",
            "二重积分",
            "二重積分",
            "이중 적분",
            "l'intégrale double",
        ],
    ),
    (
        &["\\iiint"],
        [
            "triple integral",
            "三重积分",
            "三重積分",
            "삼중 적분",
            "l'intégrale triple",
        ],
    ),
    (
        &["\\oint"],
        [
            "contour integral",
            "环路积分",
            "周回積分",
            "폐곡선 적분",
            "l'intégrale de contour",
        ],
    ),
    (
        &["\\bigcup"],
        ["union", "求并集", "和集合", "합집합", "l'union"],
    ),
    (
        &["\\bigcap"],
        [
            "intersection",
            "求交集",
            "共通部分",
            "교집합",
            "l'intersection",
        ],
    ),
    (
        &["\\max"],
        ["maximum", "取最大值", "最大値", "최댓값", "le maximum"],
    ),
    (
        &["\\min"],
        ["minimum", "取最小值", "最小値", "최솟값", "le minimum"],
    ),
    (
        &["\\sup"],
        [
            "supremum",
            "取上确界",
            "上限",
            "상한",
            "la borne supérieure",
        ],
    ),
    (
        &["\\inf"],
        ["infimum", "取下确界", "下限", "하한", "la borne inférieure"],
    ),
    (
        &["argmax"],
        [
            "arg max",
            "取最大值点",
            "アーグマックス",
            "아그맥스",
            "l'arg max",
        ],
    ),
    (
        &["argmin"],
        ["arg min", "取最小值点", "アーグミン", "아그민", "l'arg min"],
    ),
    (
        &["\\limsup"],
        [
            "upper limit",
            "取上极限",
            "上極限",
            "상극한",
            "la limite supérieure",
        ],
    ),
    (
        &["\\liminf"],
        [
            "lower limit",
            "取下极限",
            "下極限",
            "하극한",
            "la limite inférieure",
        ],
    ),
];
/// The largest of a few, `\max(a, b)`.
pub(super) const LARGEST: Row = [
    "the maximum of {a}",
    "{a} 的最大值",
    "{a} の最大値",
    "{a}의 최댓값",
    "le maximum de {a}",
];
pub(super) const SMALLEST: Row = [
    "the minimum of {a}",
    "{a} 的最小值",
    "{a} の最小値",
    "{a}의 최솟값",
    "le minimum de {a}",
];
pub(super) const LIMIT: Row = [
    "the limit as {a} goes to {b} of",
    "{a} 趋于 {b} 时的极限，",
    "{a} を {b} に近づけたときの極限、",
    "{a}(이/가) {b}(으로/로) 갈 때의 극한,",
    "la limite quand {a} tend vers {b} de",
];
pub(super) const PLAIN_LIMIT: Row = ["the limit of", "极限，", "極限、", "극한,", "la limite de"];
pub(super) const GRADIENT: Row = [
    "the gradient of {a}",
    "{a} 的梯度",
    "{a} の勾配",
    "{a}의 그래디언트",
    "le gradient de {a}",
];
pub(super) const GRADIENT_OVER: Row = [
    "the gradient with respect to {b} of {a}",
    "{a} 对 {b} 的梯度",
    "{a} の {b} についての勾配",
    "{a}의 {b}에 대한 그래디언트",
    "le gradient par rapport à {b} de {a}",
];
pub(super) const NABLA: Row = ["nabla", "纳布拉", "ナブラ", "나블라", "nabla"];

// Rows and columns.

pub(super) const MATRIX: Row = [
    "the matrix {a}",
    "矩阵 {a}",
    "行列 {a}",
    "행렬 {a}",
    "la matrice {a}",
];
pub(super) const COLUMN: Row = [
    "the vector {a}",
    "向量 {a}",
    "ベクトル {a}",
    "벡터 {a}",
    "le vecteur {a}",
];
pub(super) const LARGE_MATRIX: Row = [
    "a {a} by {b} matrix",
    "{a} 乘 {b} 的矩阵",
    "{a} 行 {b} 列の行列",
    "{a}행 {b}열 행렬",
    "une matrice {a} par {b}",
];
pub(super) const CASE: Row = [
    "{a} if {b}",
    "{b} 时为 {a}",
    "{b} のとき {a}",
    "{b}(일) 때 {a}",
    "{a} si {b}",
];
pub(super) const OTHERWISE: Row = [
    "{a} otherwise",
    "否则为 {a}",
    "それ以外は {a}",
    "그 외에는 {a}",
    "{a} sinon",
];

// Relations.

pub(super) const MAP: Row = [
    "{f} from {a} to {b}",
    "{f} 从 {a} 到 {b}",
    "{f}、{a} から {b}",
    "{f}, {a}에서 {b}(으로/로)",
    "{f} de {a} dans {b}",
];
pub(super) const TO: Row = ["to", "到", "{a} から {b}", "{a}에서 {b}(으로/로)", "vers"];
pub(super) const GOES_TO: Row = [
    "goes to",
    "趋于",
    "{a} が {b} に近づく",
    "{a}(이/가) {b}(으로/로) 간다",
    "tend vers",
];
pub(super) const ABOUT: Row = ["about", "约", "約", "약", "environ"];
pub(super) const RATIO: Row = ["to", "比", "対", "대", "pour"];
/// What begins with an equals sign, as a formula's next line does.
pub(super) const IS: Row = ["equals", "等于", "イコール", "이는", "égale"];
pub(super) const CONGRUENT: Row = [
    "congruent to",
    "同余于",
    "{a} は {b} に合同",
    "{a}(은/는) {b}(과/와) 합동",
    "congru à",
];
/// `\forall x \in S`, `\exists x \in S`.
pub(super) const ALL_IN: Row = [
    "for all {a} in {b}",
    "对 {b} 中的所有 {a}",
    "{b} に属するすべての {a} について",
    "{b}에 속하는 모든 {a}에 대해",
    "pour tout {a} dans {b}",
];
pub(super) const ONE_IN: Row = [
    "there exists {a} in {b}",
    "{b} 中存在 {a}",
    "{b} に属する {a} が存在する",
    "{b}에 속하는 {a}(이/가) 존재한다",
    "il existe {a} dans {b}",
];
/// What each says is so of `{a}` and `{b}` — or stands between them, where
/// it has no place for them.
pub(super) const RELATIONS: [(&[&str], Row); 28] = [
    (&["="], ["equals", "等于", "イコール", "(은/는)", "égale"]),
    (
        &["≠", "\\neq", "\\ne"],
        [
            "not equal to",
            "不等于",
            "ノットイコール",
            "{a}(은/는) {b}(과/와) 같지 않다",
            "différent de",
        ],
    ),
    (
        &["<", "\\lt"],
        [
            "less than",
            "小于",
            "小なり",
            "{a}(은/는) {b}보다 작다",
            "inférieur à",
        ],
    ),
    (
        &[">", "\\gt"],
        [
            "greater than",
            "大于",
            "大なり",
            "{a}(은/는) {b}보다 크다",
            "supérieur à",
        ],
    ),
    (
        &["\\le", "\\leq", "\\leqslant", "\\leqq", "\\lesssim", "≤"],
        [
            "less than or equal to",
            "小于等于",
            "小なりイコール",
            "{a}(은/는) {b}보다 작거나 같다",
            "inférieur ou égal à",
        ],
    ),
    (
        &["\\ge", "\\geq", "\\geqslant", "\\geqq", "\\gtrsim", "≥"],
        [
            "greater than or equal to",
            "大于等于",
            "大なりイコール",
            "{a}(은/는) {b}보다 크거나 같다",
            "supérieur ou égal à",
        ],
    ),
    (
        &["\\ll", "≪"],
        [
            "much less than",
            "远小于",
            "{a} は {b} よりはるかに小さい",
            "{a}(은/는) {b}보다 훨씬 작다",
            "très inférieur à",
        ],
    ),
    (
        &["\\gg", "≫"],
        [
            "much greater than",
            "远大于",
            "{a} は {b} よりはるかに大きい",
            "{a}(은/는) {b}보다 훨씬 크다",
            "très supérieur à",
        ],
    ),
    (
        &["\\approx", "\\thickapprox", "\\simeq", "\\approxeq", "≈"],
        [
            "approximately",
            "约等于",
            "ニアリーイコール",
            "{a}(은/는) 약 {b}",
            "environ égal à",
        ],
    ),
    (
        &["\\equiv", "≡"],
        [
            "identical to",
            "恒等于",
            "{a} は {b} に恒等",
            "{a}(은/는) {b}(과/와) 항등",
            "identique à",
        ],
    ),
    (
        &["\\cong", "≅"],
        [
            "isomorphic to",
            "同构于",
            "{a} は {b} に同型",
            "{a}(은/는) {b}(과/와) 동형",
            "isomorphe à",
        ],
    ),
    (
        &["\\propto", "\\varpropto", "∝"],
        [
            "proportional to",
            "正比于",
            "{a} は {b} に比例",
            "{a}(은/는) {b}에 비례",
            "proportionnel à",
        ],
    ),
    (
        &["\\sim", "\\thicksim", "∼"],
        [
            "follows",
            "服从",
            "{a} は {b} に従う",
            "{a}(은/는) {b}(을/를) 따른다",
            "suit",
        ],
    ),
    (
        &["\\in", "\\isin", "∈"],
        [
            "in",
            "属于",
            "{a} は {b} に属する",
            "{a}(은/는) {b}에 속한다",
            "appartient à",
        ],
    ),
    (
        &["∉", "\\notin"],
        [
            "not in",
            "不属于",
            "{a} は {b} に属さない",
            "{a}(은/는) {b}에 속하지 않는다",
            "n'appartient pas à",
        ],
    ),
    (
        &["\\subset", "\\subseteq", "\\subseteqq", "⊂", "⊆"],
        [
            "a subset of",
            "包含于",
            "{a} は {b} の部分集合",
            "{a}(은/는) {b}의 부분집합",
            "inclus dans",
        ],
    ),
    (
        &[
            "\\supset",
            "\\supseteq",
            "\\supseteqq",
            "\\ni",
            "\\owns",
            "⊃",
            "⊇",
        ],
        [
            "containing",
            "包含",
            "{a} は {b} を含む",
            "{a}(은/는) {b}(을/를) 포함한다",
            "contient",
        ],
    ),
    (
        &["\\Rightarrow", "\\Longrightarrow", "⇒"],
        ["implies", "推出", "ならば", "(이면/면)", "implique"],
    ),
    (
        &["\\Leftrightarrow", "\\Longleftrightarrow", "⇔"],
        [
            "if and only if",
            "当且仅当",
            "{a} と {b} は同値",
            "{a}(과/와) {b}(은/는) 동치",
            "si et seulement si",
        ],
    ),
    (
        &["\\mapsto", "\\longmapsto", "↦"],
        [
            "maps to",
            "映射到",
            "{a} を {b} に写す",
            "{a}(을/를) {b}(으로/로) 보낸다",
            "donne",
        ],
    ),
    (
        &["\\gets", "\\leftarrow", "\\longleftarrow", "←"],
        [
            "becomes",
            "变为",
            "{a} に {b} を代入",
            "{a}에 {b}(을/를) 대입",
            "devient",
        ],
    ),
    (
        &["≔", ":=", "\\triangleq", "\\doteq"],
        [
            "defined as",
            "定义为",
            "{a} を {b} と定義",
            "{a}(을/를) {b}(으로/로) 정의",
            "défini par",
        ],
    ),
    (
        &["\\perp", "⊥"],
        [
            "perpendicular to",
            "垂直于",
            "{a} は {b} に垂直",
            "{a}(은/는) {b}에 수직",
            "perpendiculaire à",
        ],
    ),
    (
        &["\\vdash", "⊢"],
        [
            "proves",
            "推出",
            "{a} から {b} が導かれる",
            "{a}에서 {b}(이/가) 도출된다",
            "prouve",
        ],
    ),
    (
        &["\\models", "\\vDash", "⊨"],
        [
            "satisfies",
            "满足",
            "{a} は {b} を満たす",
            "{a}(은/는) {b}(을/를) 만족한다",
            "satisfait",
        ],
    ),
    (
        &["\\prec", "\\preceq", "\\preccurlyeq"],
        [
            "precedes",
            "先于",
            "{a} は {b} に先行する",
            "{a}(은/는) {b}에 선행한다",
            "précède",
        ],
    ),
    (
        &["\\therefore", "∴"],
        ["therefore", "所以", "ゆえに", "따라서", "donc"],
    ),
    (
        &["\\because", "∵"],
        ["because", "因为", "なぜなら", "왜냐하면", "car"],
    ),
];

// Operators, between two things; and the few that may stand before one.

pub(super) const MINUS_SIGN: Row = ["minus", "负", "マイナス", "마이너스", "moins"];
/// One before all a sum comes to.
pub(super) const MINUS_ALL: Row = ["minus", "负的，", "マイナス、", "마이너스,", "moins"];
pub(super) const EITHER_SIGN: Row = [
    "plus or minus",
    "正负",
    "プラスマイナス",
    "플러스 마이너스",
    "plus ou moins",
];
/// Of two vectors.
pub(super) const DOT: Row = ["dot", "点乘", "ドット", "내적", "scalaire"];
pub(super) const CROSS: Row = ["cross", "叉乘", "クロス", "외적", "vectoriel"];
pub(super) const MOD: Row = ["mod", "模", "モッド", "모드", "modulo"];
/// Of the rows and the columns of what a letter is, `\mathbb{R}^{m \times n}`.
pub(super) const BY: Row = ["by", "乘", "かける", "곱하기", "par"];
pub(super) const OPERATORS: [(&[&str], Row); 17] = [
    (&["+"], ["plus", "加", "プラス", "더하기", "plus"]),
    (&["-", "−"], ["minus", "减", "マイナス", "빼기", "moins"]),
    (
        &["\\pm", "±"],
        [
            "plus or minus",
            "加减",
            "プラスマイナス",
            "플러스 마이너스",
            "plus ou moins",
        ],
    ),
    (
        &["\\mp", "∓"],
        [
            "minus or plus",
            "减加",
            "マイナスプラス",
            "마이너스 플러스",
            "moins ou plus",
        ],
    ),
    (
        &[
            "\\times", "×", "\\cdot", "\\cdotp", "⋅", "·", "*", "\\bullet",
        ],
        TIMES,
    ),
    (
        &["\\div", "÷"],
        ["divided by", "除以", "割る", "나누기", "divisé par"],
    ),
    (&["/"], ["over", "除以", "割る", "나누기", "sur"]),
    (
        &["\\ast", "\\star", "∗", "⋆"],
        ["star", "星", "スター", "스타", "étoile"],
    ),
    (
        &["\\circ", "∘"],
        ["composed with", "复合", "合成", "합성", "rond"],
    ),
    (
        &["\\cup", "∪", "\\sqcup", "\\uplus"],
        ["union", "并", "カップ", "합집합", "union"],
    ),
    (
        &["\\cap", "∩", "\\sqcap"],
        ["intersection", "交", "キャップ", "교집합", "inter"],
    ),
    (
        &["\\setminus", "\\smallsetminus", "\\backslash", "∖"],
        ["without", "去掉", "引く", "빼기", "privé de"],
    ),
    (
        &["\\wedge", "\\land", "∧"],
        ["and", "且", "かつ", "그리고", "et"],
    ),
    (
        &["\\vee", "\\lor", "∨"],
        ["or", "或", "または", "또는", "ou"],
    ),
    (
        &["\\oplus", "⊕"],
        [
            "circle plus",
            "圈加",
            "丸プラス",
            "동그라미 더하기",
            "plus cerclé",
        ],
    ),
    (
        &["\\otimes", "⊗"],
        ["tensor", "张量积", "テンソル", "텐서", "tenseur"],
    ),
    (
        &["\\odot", "⊙"],
        [
            "elementwise times",
            "逐元素乘",
            "要素ごとにかける",
            "원소별로 곱하기",
            "fois terme à terme",
        ],
    ),
];

/// The signs that are things themselves.
pub(super) const SYMBOLS: [(&[&str], Row); 11] = [
    (
        &["\\infty", "∞"],
        ["infinity", "无穷", "無限大", "무한대", "l'infini"],
    ),
    (
        &["\\partial", "∂"],
        ["partial", "偏", "ラウンド", "라운드", "d rond"],
    ),
    (&["\\emptyset", "\\varnothing", "∅"], EMPTY_SET),
    (
        &["\\forall", "∀"],
        ["for all", "对所有", "すべての", "모든", "pour tout"],
    ),
    (
        &["\\exists", "∃"],
        ["there exists", "存在", "ある", "어떤", "il existe"],
    ),
    (
        &["\\neg", "\\lnot", "¬"],
        ["not", "非", "ノット", "낫", "non"],
    ),
    (
        &["\\hbar", "\\hslash", "ℏ"],
        ["H bar", "h 拔", "エイチバー", "에이치 바", "H barre"],
    ),
    (
        &["\\Re", "ℜ"],
        [
            "the real part of",
            "实部",
            "実部",
            "실수부",
            "la partie réelle de",
        ],
    ),
    (
        &["\\Im", "ℑ"],
        [
            "the imaginary part of",
            "虚部",
            "虚部",
            "허수부",
            "la partie imaginaire de",
        ],
    ),
    (&["\\angle", "∠"], ["angle", "角", "角", "각", "l'angle"]),
    (
        &["\\triangle", "△"],
        ["triangle", "三角形", "三角形", "삼각형", "le triangle"],
    ),
];

/// The functions with a name of their own: as a command or a word writes it,
/// what it is called, and whether that is a noun ([`NOUN_OF`]).
pub(super) const FUNCTIONS: [(&[&str], Row, bool); 28] = [
    (
        &["expectation"],
        ["the expectation", "期望", "期待値", "기댓값", "l'espérance"],
        true,
    ),
    (&["sin"], ["sine", "正弦", "サイン", "사인", "sinus"], false),
    (
        &["cos"],
        ["cosine", "余弦", "コサイン", "코사인", "cosinus"],
        false,
    ),
    (
        &["tan"],
        ["tangent", "正切", "タンジェント", "탄젠트", "tangente"],
        false,
    ),
    (
        &["cot"],
        [
            "cotangent",
            "余切",
            "コタンジェント",
            "코탄젠트",
            "cotangente",
        ],
        false,
    ),
    (
        &["sec"],
        ["secant", "正割", "セカント", "시컨트", "sécante"],
        false,
    ),
    (
        &["csc"],
        ["cosecant", "余割", "コセカント", "코시컨트", "cosécante"],
        false,
    ),
    (
        &["arcsin"],
        [
            "arc sine",
            "反正弦",
            "アークサイン",
            "아크사인",
            "arc sinus",
        ],
        false,
    ),
    (
        &["arccos"],
        [
            "arc cosine",
            "反余弦",
            "アークコサイン",
            "아크코사인",
            "arc cosinus",
        ],
        false,
    ),
    (
        &["arctan"],
        [
            "arc tangent",
            "反正切",
            "アークタンジェント",
            "아크탄젠트",
            "arc tangente",
        ],
        false,
    ),
    (
        &["sinh"],
        [
            "hyperbolic sine",
            "双曲正弦",
            "ハイパボリックサイン",
            "하이퍼볼릭 사인",
            "sinus hyperbolique",
        ],
        false,
    ),
    (
        &["cosh"],
        [
            "hyperbolic cosine",
            "双曲余弦",
            "ハイパボリックコサイン",
            "하이퍼볼릭 코사인",
            "cosinus hyperbolique",
        ],
        false,
    ),
    (
        &["tanh"],
        [
            "hyperbolic tangent",
            "双曲正切",
            "ハイパボリックタンジェント",
            "하이퍼볼릭 탄젠트",
            "tangente hyperbolique",
        ],
        false,
    ),
    (&["log", "lg"], ["log", "log", "ログ", "로그", "log"], false),
    (
        &["ln"],
        [
            "natural log",
            "自然对数",
            "自然対数",
            "자연로그",
            "logarithme naturel",
        ],
        false,
    ),
    (
        &["exp"],
        [
            "the exponential",
            "指数函数值",
            "指数関数",
            "지수함수",
            "l'exponentielle",
        ],
        true,
    ),
    (
        &["det"],
        [
            "the determinant",
            "行列式",
            "行列式",
            "행렬식",
            "le déterminant",
        ],
        true,
    ),
    (
        &["dim"],
        ["the dimension", "维数", "次元", "차원", "la dimension"],
        true,
    ),
    (&["ker"], ["the kernel", "核", "核", "핵", "le noyau"], true),
    (
        &["gcd"],
        [
            "the greatest common divisor",
            "最大公约数",
            "最大公約数",
            "최대공약수",
            "le plus grand commun diviseur",
        ],
        true,
    ),
    (
        &["deg"],
        ["the degree", "次数", "次数", "차수", "le degré"],
        true,
    ),
    (
        &["Pr"],
        ["the probability", "概率", "確率", "확률", "la probabilité"],
        true,
    ),
    (
        &["rank", "rk"],
        ["the rank", "秩", "ランク", "랭크", "le rang"],
        true,
    ),
    (
        &["tr", "Tr", "trace"],
        ["the trace", "迹", "トレース", "대각합", "la trace"],
        true,
    ),
    (
        &["sgn", "sign"],
        ["the sign", "符号", "符号", "부호", "le signe"],
        true,
    ),
    (
        &["Var", "var"],
        ["the variance", "方差", "分散", "분산", "la variance"],
        true,
    ),
    (
        &["Cov", "cov"],
        [
            "the covariance",
            "协方差",
            "共分散",
            "공분산",
            "la covariance",
        ],
        true,
    ),
    (
        &["indicator"],
        [
            "the indicator",
            "指示函数值",
            "指示関数",
            "지시함수",
            "l'indicatrice",
        ],
        true,
    ),
];
/// A logarithm's base.
pub(super) const LOG_BASE: Row = [
    "log base {b} of",
    "以 {b} 为底的 log",
    "底 {b} のログ",
    "밑 {b}의 로그",
    "log en base {b} de",
];

/// What is written in words in a formula, between its parts or under a
/// letter, most often in English whatever is around it.
pub(super) const WORDS: [(&[&str], Row); 12] = [
    (&["if"], ["if", "如果", "もし", "만약", "si"]),
    (&["when"], ["when", "当", "とき", "때", "quand"]),
    (
        &["otherwise", "else"],
        ["otherwise", "否则", "それ以外", "그 외", "sinon"],
    ),
    (&["and"], AND),
    (&["or"], ["or", "或", "または", "또는", "ou"]),
    (&["for"], ["for", "对", "に対し", "에 대해", "pour"]),
    (
        &["for all", "for every", "for each"],
        ["for all", "对所有", "すべての", "모든", "pour tout"],
    ),
    (&["where"], ["where", "其中", "ただし", "여기서", "où"]),
    (&["with"], ["with", "其中", "ただし", "단", "avec"]),
    (
        &["such that", "s.t.", "subject to"],
        ["such that", "满足", "条件", "조건", "tel que"],
    ),
    (&["max", "\\max"], ["max", "最大", "最大", "최대", "max"]),
    (&["min", "\\min"], ["min", "最小", "最小", "최소", "min"]),
];

/// The verbs the Korean of [`RELATIONS`] ends with; and each before `때`, and
/// before what it is so of.
pub(super) const VERBS_KO: [(&str, &str, &str); 11] = [
    ("크다", "클", "큰"),
    ("작다", "작을", "작은"),
    ("같다", "같을", "같은"),
    ("않는다", "않을", "않는"),
    ("않다", "않을", "않은"),
    ("따른다", "따를", "따르는"),
    ("간다", "갈", "가는"),
    ("나눈다", "나눌", "나누는"),
    ("보낸다", "보낼", "보내는"),
    ("한다", "할", "하는"),
    ("된다", "될", "되는"),
];
