//! One catalogue for type checking, native Rust emission, WASM and editor help.
//! Functions taking a single number also map over Lists and Sets.
#[derive(Clone, Copy)]
pub struct Function {
    pub name: &'static str,
    pub signature: &'static str,
    pub description: &'static str,
    pub arity: usize,
    pub predicate: bool,
    pub eval: fn([f64; 3]) -> ResultValue,
    rust: &'static str,
}

pub enum ResultValue {
    Number(f64),
    Predicate(bool),
}
impl From<f64> for ResultValue {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}
impl From<bool> for ResultValue {
    fn from(v: bool) -> Self {
        Self::Predicate(v)
    }
}

impl Function {
    pub fn emit(&self, args: &[String]) -> String {
        let cast = args
            .iter()
            .map(|x| format!("({x}) as f64"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("({})({cast})", self.rust)
    }
}

// Capture the expression once, as both compiled machine code and generated
// Rust. A closure ensures each argument is evaluated exactly once, in order.
macro_rules! functions {
    ($($name:literal ($($arg:ident),*) -> $ret:ident = $expr:expr, $doc:literal;)+) => {
        pub const NAMES:&[&str]=&[$($name),*];
        pub fn lookup(name:&str)->Option<&'static Function>{
            match name {
                $($name=>{ const ENTRY: Function=Function{
                    name:$name,
                    signature:concat!($name,"(",stringify!($($arg),*),") -> ",stringify!($ret)),
                    description:$doc,
                    arity:[$(stringify!($arg),)* ""].len()-1,
                    predicate:matches!(ResultValueKind::$ret,ResultValueKind::Bool),
                    eval:|args| {
                        let [$($arg,)* ..]=args;
                        ResultValue::from($expr)
                    },
                    rust:stringify!(|$($arg:f64),*| $expr),
                };Some(&ENTRY)},)*
                _=>None,
            }
        }
    };
}
enum ResultValueKind {
    Float,
    Bool,
}
pub fn resolve(name: &str, arity: usize) -> Option<&'static Function> {
    lookup(if name == "log" && arity == 1 {
        "ln"
    } else {
        name
    })
}

functions! {
    "log2"(x) -> Float = x.log2(), "Двоичный логарифм. log2(1024) = 10.";
    "log10"(x) -> Float = x.log10(), "Десятичный логарифм.";
    "ln"(x) -> Float = x.ln(), "Натуральный логарифм.";
    "log"(x,base) -> Float = x.log(base), "Логарифм по заданному основанию. Без основания вычисляется ln(x).";
    "log1p"(x) -> Float = x.ln_1p(), "Точный ln(1 + x) для малых x.";
    "ln_1p"(x) -> Float = x.ln_1p(), "Натуральный логарифм единицы плюс x.";
    "exp"(x) -> Float = x.exp(), "Число e в степени x.";
    "exp2"(x) -> Float = x.exp2(), "Два в степени x.";
    "exp10"(x) -> Float = 10.0_f64.powf(x), "Десять в степени x.";
    "expm1"(x) -> Float = x.exp_m1(), "Точная разность exp(x) и единицы.";
    "exp_m1"(x) -> Float = x.exp_m1(), "Значение exp(x) минус один.";
    "pow"(x,y) -> Float = x.powf(y), "Возведение x в степень y.";
    "cbrt"(x) -> Float = x.cbrt(), "Кубический корень.";
    "hypot"(x,y) -> Float = x.hypot(y), "Длина гипотенузы с катетами x и y.";
    "sin"(x) -> Float = x.sin(), "Синус угла в радианах.";
    "cos"(x) -> Float = x.cos(), "Косинус угла в радианах.";
    "tan"(x) -> Float = x.tan(), "Тангенс угла в радианах.";
    "cot"(x) -> Float = x.tan().recip(), "Котангенс угла в радианах.";
    "sec"(x) -> Float = x.cos().recip(), "Секанс угла в радианах.";
    "csc"(x) -> Float = x.sin().recip(), "Косеканс угла в радианах.";
    "asin"(x) -> Float = x.asin(), "Арксинус в радианах.";
    "acos"(x) -> Float = x.acos(), "Арккосинус в радианах.";
    "atan"(x) -> Float = x.atan(), "Арктангенс в радианах.";
    "atan2"(y,x) -> Float = y.atan2(x), "Угол вектора (x, y) с учётом четверти.";
    "acot"(x) -> Float = 1.0_f64.atan2(x), "Арккотангенс в радианах.";
    "sinh"(x) -> Float = x.sinh(), "Гиперболический синус.";
    "cosh"(x) -> Float = x.cosh(), "Гиперболический косинус.";
    "tanh"(x) -> Float = x.tanh(), "Гиперболический тангенс.";
    "asinh"(x) -> Float = x.asinh(), "Обратный гиперболический синус.";
    "acosh"(x) -> Float = x.acosh(), "Обратный гиперболический косинус.";
    "atanh"(x) -> Float = x.atanh(), "Обратный гиперболический тангенс.";
    "degrees"(x) -> Float = x.to_degrees(), "Перевод радиан в градусы.";
    "radians"(x) -> Float = x.to_radians(), "Перевод градусов в радианы.";
    "trunc"(x) -> Float = x.trunc(), "Целая часть с округлением к нулю.";
    "fract"(x) -> Float = x.fract(), "Дробная часть со знаком числа.";
    "round_ties_even"(x) -> Float = x.round_ties_even(), "Округление к ближайшему, при равенстве к чётному.";
    "recip"(x) -> Float = x.recip(), "Обратное число 1 / x.";
    "fma"(x,y,z) -> Float = x.mul_add(y,z), "Произведение x и y плюс z с одним округлением.";
    "copysign"(x,y) -> Float = x.copysign(y), "Модуль x со знаком y.";
    "fmod"(x,y) -> Float = x % y, "Остаток со знаком делимого.";
    "rem_euclid"(x,y) -> Float = x.rem_euclid(y), "Евклидов остаток от деления.";
    "next_up"(x) -> Float = x.next_up(), "Следующее представимое число в сторону плюс бесконечности.";
    "next_down"(x) -> Float = x.next_down(), "Следующее представимое число в сторону минус бесконечности.";
    "isnan"(x) -> Bool = x.is_nan(), "Проверяет, является ли значение NaN.";
    "isinf"(x) -> Bool = x.is_infinite(), "Проверяет, бесконечно ли значение.";
    "isfinite"(x) -> Bool = x.is_finite(), "Проверяет, конечно ли значение.";
    "isnormal"(x) -> Bool = x.is_normal(), "Проверяет, нормализовано ли значение.";
    "pi"() -> Float = std::f64::consts::PI, "Число π.";
    "tau"() -> Float = std::f64::consts::TAU, "Полный оборот в радианах, 2π.";
    "euler"() -> Float = std::f64::consts::E, "Основание натурального логарифма e.";
    "epsilon"() -> Float = f64::EPSILON, "Разность между 1 и следующим числом Float.";
}
