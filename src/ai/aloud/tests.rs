use clew_voice::say::{Reader, known_language};

use super::*;
use crate::richmd::to_say;

/// What is said of each thing a formula is made of, in the languages there
/// are words for.
const SAID: &[(&str, Row)] = &[
    (r"x", ["X", "x", "エックス", "엑스", "X"]),
    (r"42", ["42", "42", "42", "42", "42"]),
    (r"0.5", ["0.5", "0.5", "0.5", "0.5", "0.5"]),
    (
        r"-1",
        ["minus 1", "负 1", "マイナス 1", "마이너스 1", "moins 1"],
    ),
    (r"100\%", ["100%", "100%", "100%", "100%", "100%"]),
    (r"1,000", ["1000", "1000", "1000", "1000", "1000"]),
    (r"\alpha", ["alpha", "阿尔法", "アルファ", "알파", "alpha"]),
    (
        r"x_i",
        ["X sub I", "x i", "エックスアイ", "엑스 아이", "X indice I"],
    ),
    (
        r"x_{i+1}",
        [
            "X sub I plus 1",
            "x 下标 i 加 1",
            "エックス下付きアイプラス 1",
            "엑스 아래첨자 아이 더하기 1",
            "X indice I plus 1",
        ],
    ),
    (
        r"x_{ij}",
        [
            "X sub I J",
            "x i j",
            "エックスアイジェイ",
            "엑스 아이 제이",
            "X indice I J",
        ],
    ),
    (
        r"x^2",
        [
            "X squared",
            "x 的平方",
            "エックスの 2 乗",
            "엑스 제곱",
            "X au carré",
        ],
    ),
    (
        r"x^3",
        [
            "X cubed",
            "x 的立方",
            "エックスの 3 乗",
            "엑스 세제곱",
            "X au cube",
        ],
    ),
    (
        r"x^n",
        [
            "X to the N",
            "x 的 n 次方",
            "エックスのエヌ乗",
            "엑스의 엔 제곱",
            "X puissance N",
        ],
    ),
    (
        r"x^{n+1}",
        [
            "X to the N plus 1",
            "x 的 n 加 1 次方",
            "エックスのエヌプラス 1 乗",
            "엑스의 엔 더하기 1 제곱",
            "X puissance N plus 1",
        ],
    ),
    (
        r"10^{-3}",
        [
            "10 to the minus 3",
            "10 的负 3 次方",
            "10 のマイナス 3 乗",
            "10의 마이너스 3 제곱",
            "10 puissance moins 3",
        ],
    ),
    (
        r"x_i^2",
        [
            "X sub I squared",
            "x i 的平方",
            "エックスアイの 2 乗",
            "엑스 아이 제곱",
            "X indice I au carré",
        ],
    ),
    (
        r"e^{-x^2/2}",
        [
            "E to the power of minus X squared over 2",
            "e 的负 x 的平方除以 2，次方",
            "イーの肩にマイナスエックスの 2 乗割る 2",
            "이의 지수 마이너스 엑스 제곱 나누기 2",
            "E puissance moins X au carré sur 2",
        ],
    ),
    (
        r"a+b-c",
        [
            "A plus B minus C",
            "a 加 b 减 c",
            "エープラスビーマイナスシー",
            "에이 더하기 비 빼기 씨",
            "A plus B moins C",
        ],
    ),
    (
        r"2ab",
        ["2 A B", "2 a b", "2 エービー", "2 에이 비", "2 A B"],
    ),
    (
        r"(a+b)^2",
        [
            "the quantity A plus B, squared",
            "左括号 a 加 b 右括号的平方",
            "カッコエープラスビーカッコ閉じの 2 乗",
            "괄호 열고 에이 더하기 비 괄호 닫고 제곱",
            "la quantité A plus B, au carré",
        ],
    ),
    (
        r"3 \times 4",
        [
            "3 times 4",
            "3 乘以 4",
            "3 かける 4",
            "3 곱하기 4",
            "3 fois 4",
        ],
    ),
    (
        r"\frac{1}{2}",
        ["one half", "2 分之 1", "2 分の 1", "2분의 1", "un demi"],
    ),
    (
        r"\frac{a}{b}",
        [
            "A over B",
            "b 分之 a",
            "ビー分のエー",
            "비분의 에이",
            "A sur B",
        ],
    ),
    (
        r"\frac{a+b}{c}",
        [
            "the fraction A plus B, over C",
            "分子 a 加 b，分母 c",
            "分子エープラスビー、分母シー",
            "분자 에이 더하기 비, 분모 씨",
            "la fraction A plus B, sur C",
        ],
    ),
    (
        r"\frac{\partial L}{\partial w}",
        [
            "the partial derivative of L with respect to W",
            "L 对 w 的偏导数",
            "エルのダブリューによる偏微分",
            "엘의 더블유에 대한 편미분",
            "la dérivée partielle de L par rapport à W",
        ],
    ),
    (
        r"\frac{dy}{dx}",
        [
            "the derivative of Y with respect to X",
            "y 对 x 的导数",
            "ワイのエックスによる微分",
            "와이의 엑스에 대한 미분",
            "la dérivée de i grec par rapport à X",
        ],
    ),
    (
        r"\sqrt{x}",
        [
            "the square root of X",
            "根号 x",
            "ルートエックス",
            "루트 엑스",
            "racine de X",
        ],
    ),
    (
        r"\sqrt[3]{x+1}",
        [
            "the cube root of X plus 1",
            "x 加 1 的立方根",
            "エックスプラス 1 の 3 乗根",
            "엑스 더하기 1의 세제곱근",
            "racine cubique de X plus 1",
        ],
    ),
    (
        r"\sum_{i=1}^{n} x_i",
        [
            "the sum from I equals 1 to N of X sub I",
            "对 i 从 1 到 n 求和，x i",
            "アイが 1 からエヌまでの総和、エックスアイ",
            "아이가 1부터 엔까지의 합, 엑스 아이",
            "la somme pour I allant de 1 à N de X indice I",
        ],
    ),
    (
        r"\prod_{i} p_i",
        [
            "the product over I of P sub I",
            "对 i 求积，p i",
            "アイについての総乗、ピーアイ",
            "아이에 대한 곱, 피 아이",
            "le produit sur I de P indice I",
        ],
    ),
    (
        r"\int_0^1 f(x)\,dx",
        [
            "the integral from 0 to 1 of F of X D X",
            "从 0 到 1 积分，f x d x",
            "0 から 1 までの積分、エフエックスディーエックス",
            "0부터 1까지의 적분, 에프 엑스 디 엑스",
            "l'intégrale de 0 à 1 de F de X D X",
        ],
    ),
    (
        r"\lim_{x \to 0} \frac{\sin x}{x}",
        [
            "the limit as X goes to 0 of sine X over X",
            "x 趋于 0 时的极限，x 分之正弦 x",
            "エックスを 0 に近づけたときの極限、エックス分のサインエックス",
            "엑스가 0으로 갈 때의 극한, 엑스분의 사인 엑스",
            "la limite quand X tend vers 0 de sinus X sur X",
        ],
    ),
    (
        r"\max_{a} Q(s, a)",
        [
            "the maximum over A of Q of S, A",
            "对 a 取最大值，Q s，a",
            "エーについての最大値、キューエス、エー",
            "에이에 대한 최댓값, 큐 에스, 에이",
            "le maximum sur A de Q de S, A",
        ],
    ),
    (
        r"\arg\max_\theta \log p(x)",
        [
            "the arg max over theta of log P of X",
            "对西塔取最大值点，log p x",
            "シータについてのアーグマックス、ログピーエックス",
            "세타에 대한 아그맥스, 로그 피 엑스",
            "l'arg max sur thêta de log P de X",
        ],
    ),
    (
        r"f(x) = y",
        [
            "F of X equals Y",
            "f x 等于 y",
            "エフエックスイコールワイ",
            "에프 엑스는 와이",
            "F de X égale i grec",
        ],
    ),
    (
        r"x \ne 0",
        [
            "X not equal to 0",
            "x 不等于 0",
            "エックスノットイコール 0",
            "엑스는 0과 같지 않다",
            "X différent de 0",
        ],
    ),
    (
        r"a \le b < c",
        [
            "A less than or equal to B less than C",
            "a 小于等于 b 小于 c",
            "エー小なりイコールビー小なりシー",
            "에이는 비보다 작거나 같다, 비는 씨보다 작다",
            "A inférieur ou égal à B inférieur à C",
        ],
    ),
    (
        r"x \in S",
        [
            "X in S",
            "x 属于 S",
            "エックスはエスに属する",
            "엑스는 에스에 속한다",
            "X appartient à S",
        ],
    ),
    (
        r"A \subseteq B",
        [
            "A a subset of B",
            "A 包含于 B",
            "エーはビーの部分集合",
            "에이는 비의 부분집합",
            "A inclus dans B",
        ],
    ),
    (
        r"\forall x \in \mathbb{R}",
        [
            "for all X in R",
            "对 R 中的所有 x",
            "アールに属するすべてのエックスについて",
            "알에 속하는 모든 엑스에 대해",
            "pour tout X dans R",
        ],
    ),
    (
        r"a \approx b",
        [
            "A approximately B",
            "a 约等于 b",
            "エーニアリーイコールビー",
            "에이는 약 비",
            "A environ égal à B",
        ],
    ),
    (
        r"f: X \to Y",
        [
            "F from X to Y",
            "f 从 X 到 Y",
            "エフ、エックスからワイ",
            "에프, 엑스에서 와이로",
            "F de X dans i grec",
        ],
    ),
    (
        r"x \mapsto x^2",
        [
            "X maps to X squared",
            "x 映射到 x 的平方",
            "エックスをエックスの 2 乗に写す",
            "엑스를 엑스 제곱으로 보낸다",
            "X donne X au carré",
        ],
    ),
    (
        r"p \Rightarrow q",
        [
            "P implies Q",
            "p 推出 q",
            "ピーならばキュー",
            "피면 큐",
            "P implique Q",
        ],
    ),
    (
        r"P(A \mid B)",
        [
            "P of A given B",
            "P A 给定 B",
            "ピーエーギブンビー",
            "피 에이 기븐 비",
            "P de A sachant B",
        ],
    ),
    (
        r"\hat y",
        ["Y hat", "y 帽", "ワイハット", "와이 햇", "i grec chapeau"],
    ),
    (
        r"\bar x",
        ["X bar", "x 拔", "エックスバー", "엑스 바", "X barre"],
    ),
    (
        r"\vec v",
        [
            "vector V",
            "向量 v",
            "ベクトルブイ",
            "벡터 브이",
            "vecteur V",
        ],
    ),
    (
        r"|x|",
        [
            "the absolute value of X",
            "x 的绝对值",
            "エックスの絶対値",
            "엑스의 절댓값",
            "la valeur absolue de X",
        ],
    ),
    (
        r"\|w\|_2",
        [
            "the 2 norm of W",
            "w 的 2 范数",
            "ダブリューの 2 ノルム",
            "더블유의 2 노름",
            "la norme 2 de W",
        ],
    ),
    (
        r"\lfloor x \rfloor",
        [
            "the floor of X",
            "x 向下取整",
            "エックスの切り捨て",
            "엑스의 내림",
            "la partie entière de X",
        ],
    ),
    (
        r"n!",
        [
            "N factorial",
            "n 的阶乘",
            "エヌの階乗",
            "엔 팩토리얼",
            "factorielle N",
        ],
    ),
    (
        r"\mathbb{E}[X]",
        [
            "the expectation of X",
            "X 的期望",
            "エックスの期待値",
            "엑스의 기댓값",
            "l'espérance de X",
        ],
    ),
    (
        r"\nabla_\theta L",
        [
            "the gradient with respect to theta of L",
            "L 对西塔的梯度",
            "エルのシータについての勾配",
            "엘의 세타에 대한 그래디언트",
            "le gradient par rapport à thêta de L",
        ],
    ),
    (
        r"O(n \log n)",
        [
            "O of N log N",
            "O n log n",
            "オーエヌログエヌ",
            "오 엔 로그 엔",
            "O de N log N",
        ],
    ),
    (
        r"\mathbf{W}^T x",
        [
            "W transpose X",
            "W 的转置 x",
            "ダブリューの転置エックス",
            "더블유의 전치 엑스",
            "W transposée X",
        ],
    ),
    (
        r"A^{-1}",
        ["A inverse", "A 的逆", "エーの逆", "에이의 역", "A inverse"],
    ),
    (
        r"f'(x)",
        [
            "F prime of X",
            "f 撇 x",
            "エフプライムエックス",
            "에프 프라임 엑스",
            "F prime de X",
        ],
    ),
    (
        r"\{1, 2, \ldots, n\}",
        [
            "the set 1, 2, up to N",
            "集合 1，2，一直到 n",
            "集合 1、2、てんてんてんエヌ",
            "집합 1, 2, 점점점 엔",
            "l'ensemble 1, 2, jusqu'à N",
        ],
    ),
    (
        r"\binom{n}{k}",
        [
            "N choose K",
            "n 选 k 的组合数",
            "エヌ個からケー個選ぶ組合せ",
            "엔 개에서 케이 개를 고르는 조합",
            "K parmi N",
        ],
    ),
    (
        r"\text{softmax}(z)",
        [
            "softmax of Z",
            "softmax z",
            "softmax ゼット",
            "softmax 제트",
            "softmax de Z",
        ],
    ),
    (
        r"\begin{cases} x & x > 0 \\ 0 & \text{otherwise} \end{cases}",
        [
            "X if X greater than 0, 0 otherwise",
            "x 大于 0 时为 x，否则为 0",
            "エックス大なり 0 のときエックス、それ以外は 0",
            "엑스는 0보다 클 때 엑스, 그 외에는 0",
            "X si X supérieur à 0, 0 sinon",
        ],
    ),
    (
        r"\begin{aligned} a &= b \\ c &= d \end{aligned}",
        [
            "A equals B, C equals D",
            "a 等于 b，c 等于 d",
            "エーイコールビー、シーイコールディー",
            "에이는 비, 씨는 디",
            "A égale B, C égale D",
        ],
    ),
    (
        r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}",
        [
            "the matrix 1 2, 3 4",
            "矩阵 1 2，3 4",
            "行列 1 2、3 4",
            "행렬 1 2, 3 4",
            "la matrice 1 2, 3 4",
        ],
    ),
    (
        r"\undefinedthing{x}",
        [
            "the formula on screen",
            "屏幕上的公式",
            "画面の数式",
            "화면의 수식",
            "la formule à l'écran",
        ],
    ),
];

/// Others, as answers write them.
const MORE: &[&str] = &[
    r"a_{i,j}",
    r"e^{-x}",
    r"a+b",
    r"a-b",
    r"-x",
    r"a \times b",
    r"a \cdot b",
    r"\mathbf{a} \cdot \mathbf{b}",
    r"\vec{a} \cdot \vec{b}",
    r"a/b",
    r"\frac{1}{n}\sum_{i=1}^{n} x_i",
    r"\sqrt{x+1}",
    r"\sqrt[3]{x}",
    r"\sqrt[n]{x}",
    r"(a+b)c",
    r"a(b+c)",
    r"f(x)",
    r"f(x, y)",
    r"f(x+1)",
    r"E = mc^2",
    r"a = b",
    r"a \neq b",
    r"a < b",
    r"a \le b",
    r"0 \le x \le 1",
    r"x \approx 3.14",
    r"x \sim p(x)",
    r"x \sim \mathcal{N}(0, 1)",
    r"x \in \mathbb{R}",
    r"W \in \mathbb{R}^{m \times n}",
    r"f: A \to B",
    r"x \to 0",
    r"x \to \infty",
    r"A \Rightarrow B",
    r"A \iff B",
    r"p(x \mid y)",
    r"P(A|B)",
    r"D_{KL}(p \| q)",
    r"\lim_{x \to 0} \frac{\sin x}{x} = 1",
    r"\int_0^1 x^2 \, dx",
    r"\prod_{i=1}^n a_i",
    r"\sum_{i \in S} w_i",
    r"\max_{x} f(x)",
    r"\arg\max_\theta L(\theta)",
    r"\operatorname{argmin}_w L(w)",
    r"\max(a, b)",
    r"|S|",
    r"\|x\|",
    r"\|x\|_2",
    r"\|x\|_2^2",
    r"\langle u, v \rangle",
    r"\{x \mid x > 0\}",
    r"[0, 1]",
    r"\frac{\partial f}{\partial x}",
    r"\frac{d}{dx} f(x)",
    r"\frac{\partial^2 f}{\partial x^2}",
    r"\nabla f(x)",
    r"\mathbb{E}_{x \sim p}[f(x)]",
    r"\hat{y}",
    r"\bar{x}",
    r"\tilde{x}",
    r"A^T",
    r"A^\top A",
    r"x^*",
    r"f''(x)",
    r"x^{(i)}",
    r"\log_2 n",
    r"\sin(x)",
    r"\sin^2 x + \cos^2 x = 1",
    r"\theta_{t+1} = \theta_t - \eta \nabla L(\theta_t)",
    r"\text{loss} = \frac{1}{N} \sum_{i=1}^{N} (y_i - \hat{y}_i)^2",
    r"\text{softmax}(z)_i = \frac{e^{z_i}}{\sum_j e^{z_j}}",
    r"90^\circ",
    r"10{,}000",
    r"1, 2, \dots, n",
    r"x_1, \ldots, x_n",
    r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
    r"\begin{pmatrix} 1 \\ 2 \end{pmatrix}",
    r"\begin{pmatrix} 1 & 2 & 3 \\ 4 & 5 & 6 \\ 7 & 8 & 9 \end{pmatrix}",
    r"f(x) = \begin{cases} x & x > 0 \\ 0 & \text{otherwise} \end{cases}",
    r"\$5",
    r"$loss$",
    r"loss",
    r"ijk",
    r"KL",
    r"\mathrm{ReLU}(x) = \max(0, x)",
    r"d_{model}",
    r"d_{\text{model}}",
    r"\forall x \in S",
    r"\exists x",
    r"A \cup B",
    r"a \equiv b \pmod{n}",
    r"\ce{H2O}",
    r"\frac{a}{b}^2",
    r"\sigma(x) = \frac{1}{1 + e^{-x}}",
    r"\text{Attention}(Q, K, V) = \text{softmax}\left(\frac{QK^T}{\sqrt{d_k}}\right)V",
    r"\mathbb{1}[x > 0]",
    r"\mathbf{W}\mathbf{x} + \mathbf{b}",
    r"y = Wx + b",
    r"\lambda \|w\|^2",
    r"p = 0.05",
    r"10^6",
    r"2^n",
    r"\frac{\partial L}{\partial w_{ij}} = \frac{\partial L}{\partial y} \cdot \frac{\partial y}{\partial w_{ij}}",
    r"\{(x_i, y_i)\}_{i=1}^N",
    r"\left. \frac{df}{dx} \right|_{x=0}",
    r"f(x)\Big|_{x=1}",
    r"|x| + |y|",
    r"|x||y|",
    r"P(A)P(B)",
    r"P(A \cap B) = P(A)P(B)",
    r"\sqrt{2}x",
    r"x^n y",
    r"\lim_{x \to 0^+} f(x)",
    r"\mathbb{R}^+",
    r"\nabla \cdot F",
    r"\nabla \times F",
    r"\nabla^2 f",
    r"n(n+1)/2",
    r"\frac{n(n+1)}{2}",
    r"p(1-p)",
    r"x_{\max}",
    r"x_{\text{max}}",
    r"L_{\text{total}}",
    r"a \bmod b",
    r"1:2",
    r"1/2",
    r"Q(s, a) \leftarrow Q(s, a) + \alpha [r + \gamma \max_{a'} Q(s', a') - Q(s, a)]",
    r"H(p, q) = -\sum_x p(x) \log q(x)",
    r"\text{Var}(X) = E[X^2] - (E[X])^2",
    r"\hat{\theta} = \arg\max_\theta \sum_{i=1}^n \log p(x_i \mid \theta)",
    r"f(x) = \frac{1}{\sigma\sqrt{2\pi}} e^{-\frac{1}{2}\left(\frac{x-\mu}{\sigma}\right)^2}",
    r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
    r"\sum_{i=1}^n i = \frac{n(n+1)}{2}",
    r"x_1 + x_2 + \cdots + x_n",
    r"\mathcal{O}(n^2)",
    r"h_t = \tanh(W_h h_{t-1} + W_x x_t + b)",
    r"\cos\theta = \frac{a \cdot b}{\|a\|\|b\|}",
    r"\sim 100",
    r"\approx 5",
    r"\ge 0.5",
    r"a \mid b",
    r"\{x \in \mathbb{R} : x > 0\}",
    r"f : \mathbb{R}^n \to \mathbb{R}",
    r"f\colon X \to Y",
    r"x \text{ if } x > 0",
    r"O(1)",
    r"m \times n",
    r"3 \times 3",
    r"k = 5",
    r"d_k",
    r"\beta_1",
    r"\epsilon",
    r"10^{-8}",
    r"\begin{vmatrix} a & b \\ c & d \end{vmatrix}",
    r"\begin{align} a &= b + c \\ &= d \end{align}",
    r"\underbrace{a+b}_{\text{sum}}",
    r"\overset{\text{def}}{=}",
    r"x \overset{\text{def}}{=} y",
    r"\Pr[X > 0] \le \frac{E[X]}{a}",
    r"W^{(l)}",
    r"a^{[l]}",
    r"x_{t-1}",
    r"\eta = 0.01",
    r"1e-5",
    r"\mathrm{MSE}",
    r"\mathrm{BatchNorm}(x)",
    r"\text{x_train}",
    r"\forall x \in S : P(x)",
    r"\forall \epsilon > 0, \exists \delta > 0",
    r"\exists x \in S",
    r"5\%",
    r"x \in A \cup B",
    r"3e-4",
    r"2 \times 10^{5}",
    r"10\,\text{ms}",
    r"1.5\times",
    r"\mathcal{L}_{\text{CE}}",
    r"\{0,1\}^n",
    r"\sum x_i",
    r"\int f(x)\,dx",
    r"y = f(x) + \epsilon",
    r"n^{-1/2}",
    r"x^{1/2}",
    r"e^{i\pi} + 1 = 0",
    r"a^2 + b^2 = c^2",
    r"t \in [0, T]",
    r"\alpha \in (0, 1)",
    r"P(X = x)",
    r"p_\theta(x)",
    r"\pi(a|s)",
    r"V^\pi(s)",
    r"\hat{y}_i",
    r"\sigma^2",
    r"\mu \pm \sigma",
    r"k \ll n",
    r"|V| + |E|",
    r"O(|V| + |E|)",
    r"\frac{TP}{TP + FP}",
    r"F_1 = \frac{2PR}{P+R}",
    r"\mathbf{q}^\top \mathbf{k}",
    r"\|\mathbf{x} - \mathbf{y}\|_2",
    r"i = 1, \dots, n",
    r"\text{if } x = 0",
    r"\lceil \log_2 n \rceil",
    r"x \leftarrow x + 1",
    r"A_{ij}",
    r"(x, y)",
    r"f \circ g",
    r"\Delta x",
    r"\Sigma",
];

#[test]
fn a_formula_is_put_into_words_in_five_languages() {
    for (tex, row) in SAID {
        for (lang, words) in LANGS.iter().zip(row) {
            assert_eq!(in_words(tex, lang), *words, "{tex} in {lang}");
        }
    }
}

/// Elsewhere a voice does not read a plus: letters and numbers are said, and
/// any other formula is mentioned, in that language.
#[test]
fn in_another_language_letters_are_said_and_a_formula_is_mentioned() {
    for (tex, said) in [
        ("x", "X"),
        ("x_i", "X I"),
        (r"\theta", "theta"),
        ("-1", "minus 1"),
        (r"100\%", "100%"),
        ("0.5", "0.5"),
        ("a+b", "die Formel auf dem Bildschirm"),
        ("x^2", "die Formel auf dem Bildschirm"),
    ] {
        assert_eq!(in_words(tex, "de"), said, "{tex}");
    }
    for (lang, mention) in ON_SCREEN {
        assert_eq!(known_language(lang), Some(lang));
        assert_eq!(in_words(r"\nothing{x}", lang), mention);
    }
}

/// One too long to follow by ear is mentioned, and so is one that is nested
/// past all sense, or that no parser reads.
#[test]
fn a_formula_past_following_is_mentioned() {
    let long = vec!["x"; 40].join("+");
    let deep = format!("{}x{}", "\\sqrt{".repeat(400), "}".repeat(400));
    for tex in [long.as_str(), &deep, "", "{", r"\frac{a}", "\u{0}"] {
        assert_eq!(in_words(tex, "en"), "the formula on screen", "{tex:.20}");
    }
}

/// Nothing of how it is written is ever said: not a sign of TeX's, not the
/// name of a command.
#[test]
fn nothing_of_the_tex_is_said() {
    let commands = [
        "frac",
        "dfrac",
        "sqrt",
        "cdot",
        "mathbb",
        "mathcal",
        "mathbf",
        "mathrm",
        "operatorname",
        "left",
        "right",
        "begin",
        "text",
        "quad",
        "leq",
        "geq",
        "neq",
        "infty",
        "ldots",
        "cdots",
        "langle",
        "rangle",
        "lfloor",
        "lVert",
        "mapsto",
        "subseteq",
        "approx",
        "sim",
        "boldsymbol",
        "widehat",
        "overline",
        "displaystyle",
        "limits",
        "pmatrix",
        "aligned",
    ];
    for tex in SAID.iter().map(|(tex, _)| tex).chain(MORE) {
        for (lang, _) in ON_SCREEN {
            let said = in_words(tex, lang);
            assert!(!said.trim().is_empty(), "{tex} in {lang}");
            let signs = ['$', '\\', '{', '}', '^', '_', '&', '#', '~'];
            assert!(!said.contains(signs), "{tex}: {said}");
            let mut words = said.split(|c: char| !c.is_alphanumeric());
            assert!(!words.any(|word| commands.contains(&word)), "{tex}: {said}");
        }
    }
}

/// What is said of an answer, and in what language.
fn said(answer: &str, usual: &str) -> Vec<(&'static str, String)> {
    let mut reader = Reader::new(Some(usual), in_words);
    let sentences = reader.next(&to_say(answer, true), true);
    sentences.into_iter().map(|s| (s.lang, s.text)).collect()
}

#[test]
fn the_formulas_of_an_answer_are_said_where_they_stand() {
    let answer = "## Loss of $x_i$\n\
                  With $p = 0.5$, the loss is $-\\log p$. It costs $5 and $10.\n\n\
                  $$\\frac{1}{N}\\sum_i x_i$$\n\n\
                  - a **$\\theta$** that is learned\n\
                  - $|w|$, the size of `w`\n\n\
                  | Name | Value |\n|---|---|\n| $|x|$ | the size |\n\n\
                  ```math\na + b\n```\n\
                  ```python\ncost = \"$x$\"\n```\n\
                  Set \\(n = 3\\) in `$HOME`, or $HOME/$USER.";
    let said: Vec<String> = said(answer, "en")
        .into_iter()
        .map(|(lang, text)| {
            assert_eq!(lang, "en", "{text}");
            text
        })
        .collect();
    assert_eq!(
        said,
        [
            "Loss of X sub I.",
            "With P equals 0.5, the loss is minus log P.",
            "It costs $5 and $10.",
            "1 over N times the sum over I of X sub I",
            "a theta that is learned.",
            "the absolute value of W, the size of w.",
            "Name, Value.",
            "the absolute value of X, the size.",
            "A plus B",
            "Set N equals 3 in $HOME, or $HOME/$USER.",
        ]
    );
}

#[test]
fn a_formula_is_said_in_the_language_of_its_sentence() {
    for (answer, usual, expected) in [
        (
            "其中 $x_i$ 是第 $i$ 个样本。",
            "en",
            ("zh", "其中 x i 是第 i 个样本。"),
        ),
        (
            "ここで $x^2$ は正です。",
            "en",
            ("ja", "ここで エックスの 2 乗 は正です。"),
        ),
        (
            "여기서 $n$ 은 개수입니다.",
            "en",
            ("ko", "여기서 엔 은 개수입니다."),
        ),
        (
            "Le terme $x^2$ est positif dans la somme.",
            "en",
            ("fr", "Le terme X au carré est positif dans la somme."),
        ),
        (
            "Der Wert $x_i$ ist nicht die Summe.",
            "en",
            ("de", "Der Wert X I ist nicht die Summe."),
        ),
        ("$$x^2$$", "zh", ("zh", "x 的平方")),
    ] {
        let said = said(answer, usual);
        assert_eq!(said, [(expected.0, expected.1.to_string())], "{answer}");
    }
}

/// However an answer comes in, what is said of it is the same: half a
/// formula waits, and one that what follows undoes was never said.
#[test]
fn an_answer_with_formulas_is_said_the_same_however_it_comes() {
    let answers = [
        "The loss is $-\\log p$. It is summed over $i$, and $0.5$ is kept. Then it stops.",
        "It costs $5 and $10 today. Then $x$ is said. Set $HOME/$USER to it. It is done.",
        "First $$\\frac{a}{b}$$. Then the rest of it.\n\n$$\nx^2 + 1\n$$\n\nIt is so. The end.",
        "- the weight $w_1$\n- the bias $b$\n\n| $|x|$ | size |\n|---|---|\n| $a$ | one |\n\nThat is all.",
        "Take \\(x. y\\) here. Then:\n\n\\[\nE = mc^2\n\\]\n\nIt is known. So be it.",
        "```math\na. b\n```\nIs it so? It is.\n```python\nprint('$x$. No.')\n```\nThat was it.",
        "\\begin{align}\na &= b. \\\\\nc &= d\n\\end{align}\nBoth hold. Then it ends.",
        "其中 $x_i$ 是样本。然后 $$\\sum_i x_i$$ 是总和。然后返回。",
        "$x^2$\n\nCette fonction est la somme des termes. Elle est dans le module.",
        "ここで **$x$** は入力です。次に `$y` を読みます。終わりです。",
        "Use `$x$` as it is. Not $ x $ though. The price is $5$0 or so. It ends.",
    ];
    for answer in answers {
        for usual in ["en", "zh", "fr"] {
            let mut reader = Reader::new(Some(usual), in_words);
            let mut came = Vec::new();
            for (at, c) in answer.char_indices() {
                let so_far = &answer[..at + c.len_utf8()];
                came.extend(reader.next(&to_say(so_far, false), false));
            }
            came.extend(reader.next(&to_say(answer, true), true));
            let came: Vec<_> = came.into_iter().map(|s| (s.lang, s.text)).collect();
            assert_eq!(came, said(answer, usual), "{answer}");
        }
    }
}
