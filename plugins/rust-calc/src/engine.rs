//! Pure calculator state machine: arithmetic, scientific ops, memory, history, and formatting.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Standard,
    Scientific,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "−",
            Op::Mul => "×",
            Op::Div => "÷",
            Op::Pow => "^",
        }
    }

    fn eval(self, a: f64, b: f64) -> Result<f64, ErrKind> {
        let r = match self {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => {
                if b == 0.0 {
                    return Err(ErrKind::DivZero);
                }
                a / b
            }
            Op::Pow => a.powf(b),
        };
        if r.is_nan() {
            Err(ErrKind::Domain)
        } else if !r.is_finite() {
            Err(ErrKind::Overflow)
        } else {
            Ok(r)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unary {
    Neg,
    Inv,
    Sq,
    Sqrt,
    Pct,
    Sin,
    Cos,
    Tan,
    Log10,
    Ln,
    Fact,
    Pi,
    Euler,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrKind {
    DivZero,
    Domain,
    Overflow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryItem {
    pub expr: String,
    pub result: String,
    pub value: f64,
}

pub struct Calc {
    pub mode: Mode,
    pub deg: bool,
    pub memory: Option<f64>,
    pub history: Vec<HistoryItem>,
    pub error: Option<ErrKind>,
    input: String,
    typing: bool,
    acc: Option<f64>,
    pending: Option<Op>,
    last_op: Option<(Op, f64)>,
    expr: String,
    value: f64,
}

impl Default for Calc {
    fn default() -> Self {
        Self::new()
    }
}

impl Calc {
    pub fn new() -> Self {
        Self {
            mode: Mode::Standard,
            deg: true,
            memory: None,
            history: Vec::new(),
            error: None,
            input: "0".into(),
            typing: false,
            acc: None,
            pending: None,
            last_op: None,
            expr: String::new(),
            value: 0.0,
        }
    }

    pub fn display(&self) -> &str {
        &self.input
    }

    pub fn expr(&self) -> &str {
        &self.expr
    }

    pub fn copy_text(&self) -> String {
        self.input.clone()
    }

    pub fn digit(&mut self, d: char) {
        if !d.is_ascii_digit() {
            return;
        }
        if self.error.is_some() {
            self.clear_all();
        }
        if !self.typing {
            if self.pending.is_none() && !self.expr.is_empty() {
                self.expr.clear();
            }
            self.input = d.to_string();
            self.typing = true;
        } else if self.input == "0" {
            self.input = d.to_string();
        } else if self.input == "-0" {
            self.input = format!("-{d}");
        } else if self.input.chars().filter(|c| c.is_ascii_digit()).count() < 16 {
            self.input.push(d);
        }
        self.value = self.input.parse().unwrap_or(0.0);
    }

    pub fn dot(&mut self) {
        if self.error.is_some() {
            self.clear_all();
        }
        if !self.typing {
            if self.pending.is_none() && !self.expr.is_empty() {
                self.expr.clear();
            }
            self.input = "0.".into();
            self.typing = true;
            self.value = 0.0;
        } else if !self.input.contains('.') {
            self.input.push('.');
        }
    }

    pub fn backspace(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        if !self.typing {
            return;
        }
        self.input.pop();
        if self.input.is_empty() || self.input == "-" {
            self.input = "0".into();
        }
        self.value = self.input.parse().unwrap_or(0.0);
    }

    pub fn clear_entry(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        self.input = "0".into();
        self.value = 0.0;
        self.typing = true;
    }

    pub fn clear_all(&mut self) {
        self.error = None;
        self.input = "0".into();
        self.typing = false;
        self.acc = None;
        self.pending = None;
        self.last_op = None;
        self.expr.clear();
        self.value = 0.0;
    }

    pub fn op(&mut self, next: Op) {
        if self.error.is_some() {
            return;
        }
        if self.typing {
            if let (Some(a), Some(prev)) = (self.acc, self.pending) {
                match prev.eval(a, self.value) {
                    Ok(res) => self.set_value(res),
                    Err(e) => return self.fail(e),
                }
            }
            self.acc = Some(self.value);
            self.typing = false;
        } else if self.acc.is_none() {
            self.acc = Some(self.value);
        }
        self.pending = Some(next);
        self.last_op = None;
        self.expr = format!("{} {}", format_num(self.acc.unwrap_or(0.0)), next.symbol());
    }

    pub fn equals(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        if let (Some(a), Some(op)) = (self.acc, self.pending) {
            let rhs = self.value;
            match op.eval(a, rhs) {
                Ok(res) => {
                    let expr = format!("{} {} {} =", format_num(a), op.symbol(), format_num(rhs));
                    self.expr = expr.clone();
                    self.set_value(res);
                    self.push_history(expr, res);
                    self.acc = None;
                    self.pending = None;
                    self.last_op = Some((op, rhs));
                    self.typing = false;
                }
                Err(e) => self.fail(e),
            }
        } else if let Some((op, rhs)) = self.last_op {
            let a = self.value;
            match op.eval(a, rhs) {
                Ok(res) => {
                    let expr = format!("{} {} {} =", format_num(a), op.symbol(), format_num(rhs));
                    self.expr = expr.clone();
                    self.set_value(res);
                    self.push_history(expr, res);
                    self.typing = false;
                }
                Err(e) => self.fail(e),
            }
        }
    }

    pub fn unary(&mut self, u: Unary) {
        if self.error.is_some() {
            return;
        }
        if u == Unary::Neg && self.typing && self.value != 0.0 {
            if self.input.starts_with('-') {
                self.input.remove(0);
            } else {
                self.input.insert(0, '-');
            }
            self.value = -self.value;
            return;
        }
        let x = self.value;
        let res = match u {
            Unary::Neg => Ok(-x),
            Unary::Inv => {
                if x == 0.0 {
                    Err(ErrKind::DivZero)
                } else {
                    Ok(1.0 / x)
                }
            }
            Unary::Sq => Ok(x * x),
            Unary::Sqrt => {
                if x < 0.0 {
                    Err(ErrKind::Domain)
                } else {
                    Ok(x.sqrt())
                }
            }
            Unary::Pct => match (self.acc, self.pending) {
                (Some(a), Some(Op::Add | Op::Sub | Op::Mul | Op::Div)) => Ok(a * x / 100.0),
                _ => Ok(x / 100.0),
            },
            Unary::Sin => Ok(self.to_rad(x).sin()),
            Unary::Cos => Ok(self.to_rad(x).cos()),
            Unary::Tan => {
                let rad = self.to_rad(x);
                let c = rad.cos();
                if c.abs() < 1e-15 { Err(ErrKind::Domain) } else { Ok(rad.sin() / c) }
            }
            Unary::Log10 => {
                if x <= 0.0 { Err(ErrKind::Domain) } else { Ok(x.log10()) }
            }
            Unary::Ln => {
                if x <= 0.0 { Err(ErrKind::Domain) } else { Ok(x.ln()) }
            }
            Unary::Fact => factorial(x),
            Unary::Pi => Ok(std::f64::consts::PI),
            Unary::Euler => Ok(std::f64::consts::E),
        };
        match res {
            Ok(v) if !v.is_finite() => self.fail(ErrKind::Overflow),
            Ok(v) => {
                let tag = match u {
                    Unary::Neg | Unary::Pct | Unary::Pi | Unary::Euler => None,
                    Unary::Inv => Some(format!("1/({})", format_num(x))),
                    Unary::Sq => Some(format!("sqr({})", format_num(x))),
                    Unary::Sqrt => Some(format!("√({})", format_num(x))),
                    Unary::Sin => Some(format!("sin({})", format_num(x))),
                    Unary::Cos => Some(format!("cos({})", format_num(x))),
                    Unary::Tan => Some(format!("tan({})", format_num(x))),
                    Unary::Log10 => Some(format!("log({})", format_num(x))),
                    Unary::Ln => Some(format!("ln({})", format_num(x))),
                    Unary::Fact => Some(format!("fact({})", format_num(x))),
                };
                self.set_value(v);
                self.typing = false;
                if let Some(t) = tag {
                    if let (Some(a), Some(op)) = (self.acc, self.pending) {
                        self.expr = format!("{} {} {}", format_num(a), op.symbol(), t);
                    } else {
                        self.expr = format!("{t} =");
                        self.push_history(self.expr.clone(), v);
                    }
                }
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn mem_clear(&mut self) {
        self.memory = None;
    }

    pub fn mem_recall(&mut self) {
        if let Some(m) = self.memory {
            self.error = None;
            self.set_value(m);
            self.typing = false;
        }
    }

    pub fn mem_store(&mut self) {
        if self.error.is_none() {
            self.memory = Some(self.value);
            self.typing = false;
        }
    }

    pub fn mem_add(&mut self) {
        if self.error.is_none() {
            self.memory = Some(self.memory.unwrap_or(0.0) + self.value);
            self.typing = false;
        }
    }

    pub fn mem_sub(&mut self) {
        if self.error.is_none() {
            self.memory = Some(self.memory.unwrap_or(0.0) - self.value);
            self.typing = false;
        }
    }

    pub fn recall_history(&mut self, idx: usize) {
        if let Some(item) = self.history.get(idx).cloned() {
            self.error = None;
            self.expr = item.expr;
            self.set_value(item.value);
            self.acc = None;
            self.pending = None;
            self.typing = false;
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn paste(&mut self, s: &str) -> bool {
        let cleaned: String = s
            .trim()
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == ',' { '.' } else { c })
            .collect();
        if let Ok(v) = cleaned.parse::<f64>()
            && v.is_finite()
        {
            self.error = None;
            self.set_value(v);
            self.typing = true;
            return true;
        }
        false
    }

    fn to_rad(&self, x: f64) -> f64 {
        if self.deg { x.to_radians() } else { x }
    }

    fn set_value(&mut self, v: f64) {
        let clean = clean_float(v);
        self.value = clean;
        self.input = format_num(clean);
    }

    fn fail(&mut self, e: ErrKind) {
        self.error = Some(e);
        self.acc = None;
        self.pending = None;
        self.last_op = None;
        self.typing = false;
    }

    fn push_history(&mut self, expr: String, value: f64) {
        let clean = clean_float(value);
        self.history.insert(0, HistoryItem { expr, result: format_num(clean), value: clean });
        if self.history.len() > 50 {
            self.history.truncate(50);
        }
    }
}

fn factorial(x: f64) -> Result<f64, ErrKind> {
    if x < 0.0 || x.fract().abs() > 1e-12 {
        return Err(ErrKind::Domain);
    }
    let n = x.round() as u64;
    if n > 170 {
        return Err(ErrKind::Overflow);
    }
    let mut acc = 1.0f64;
    for i in 2..=n {
        acc *= i as f64;
    }
    Ok(acc)
}

fn clean_float(v: f64) -> f64 {
    if v == 0.0 || v.abs() < 1e-15 {
        return 0.0;
    }
    // Trim IEEE-754 representation noise (e.g. 0.1 + 0.2 = 0.30000000000000004)
    let rounded: f64 = format!("{v:.12e}").parse().unwrap_or(v);
    if rounded == 0.0 { 0.0 } else { rounded }
}

pub fn format_num(v: f64) -> String {
    let v = clean_float(v);
    if v == 0.0 {
        return "0".into();
    }
    let abs = v.abs();
    if !(1e-6..1e12).contains(&abs) {
        let s = format!("{v:.8e}");
        if let Some((mant, exp)) = s.split_once('e') {
            let mant = mant.trim_end_matches('0').trim_end_matches('.');
            return format!("{mant}e{exp}");
        }
        return s;
    }
    let s = format!("{v:.12}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_num(c: &mut Calc, s: &str) {
        for ch in s.chars() {
            match ch {
                '.' => c.dot(),
                '-' => c.unary(Unary::Neg),
                _ => c.digit(ch),
            }
        }
    }

    #[test]
    fn basic_chaining_and_repeated_equals() {
        let mut c = Calc::new();
        type_num(&mut c, "2");
        c.op(Op::Add);
        type_num(&mut c, "3");
        c.op(Op::Mul);
        assert_eq!(c.display(), "5");
        type_num(&mut c, "4");
        c.equals();
        assert_eq!(c.display(), "20");
        c.equals();
        assert_eq!(c.display(), "80");
    }

    #[test]
    fn cleans_float_noise() {
        let mut c = Calc::new();
        type_num(&mut c, "0.1");
        c.op(Op::Add);
        type_num(&mut c, "0.2");
        c.equals();
        assert_eq!(c.display(), "0.3");
    }

    #[test]
    fn percentage_and_unary_ops() {
        let mut c = Calc::new();
        type_num(&mut c, "200");
        c.op(Op::Add);
        type_num(&mut c, "10");
        c.unary(Unary::Pct);
        assert_eq!(c.display(), "20");
        c.equals();
        assert_eq!(c.display(), "220");

        c.clear_all();
        type_num(&mut c, "9");
        c.unary(Unary::Sqrt);
        assert_eq!(c.display(), "3");
        c.unary(Unary::Sq);
        assert_eq!(c.display(), "9");
        c.unary(Unary::Inv);
        assert!(c.display().starts_with("0.111111"));
    }

    #[test]
    fn scientific_ops_and_power() {
        let mut c = Calc::new();
        type_num(&mut c, "30");
        c.unary(Unary::Sin);
        assert_eq!(c.display(), "0.5");

        c.clear_all();
        type_num(&mut c, "0");
        c.unary(Unary::Cos);
        assert_eq!(c.display(), "1");

        c.clear_all();
        type_num(&mut c, "1000");
        c.unary(Unary::Log10);
        assert_eq!(c.display(), "3");

        c.clear_all();
        c.unary(Unary::Euler);
        c.unary(Unary::Ln);
        assert_eq!(c.display(), "1");

        c.clear_all();
        type_num(&mut c, "5");
        c.unary(Unary::Fact);
        assert_eq!(c.display(), "120");

        c.clear_all();
        type_num(&mut c, "2");
        c.op(Op::Pow);
        type_num(&mut c, "10");
        c.equals();
        assert_eq!(c.display(), "1024");
    }

    #[test]
    fn error_and_recovery() {
        let mut c = Calc::new();
        type_num(&mut c, "8");
        c.op(Op::Div);
        type_num(&mut c, "0");
        c.equals();
        assert_eq!(c.error, Some(ErrKind::DivZero));

        c.digit('7');
        assert_eq!(c.error, None);
        assert_eq!(c.display(), "7");

        c.unary(Unary::Neg);
        c.unary(Unary::Sqrt);
        assert_eq!(c.error, Some(ErrKind::Domain));
        c.clear_entry();
        assert_eq!(c.error, None);
        assert_eq!(c.display(), "0");
    }

    #[test]
    fn memory_history_backspace_and_paste() {
        let mut c = Calc::new();
        type_num(&mut c, "123");
        c.backspace();
        assert_eq!(c.display(), "12");
        c.mem_store();
        c.clear_all();
        type_num(&mut c, "8");
        c.mem_add();
        c.mem_sub();
        c.mem_add();
        c.mem_recall();
        assert_eq!(c.display(), "20");
        c.mem_clear();
        assert_eq!(c.memory, None);

        c.clear_all();
        assert!(c.paste(" 42,5 "));
        c.op(Op::Mul);
        type_num(&mut c, "2");
        c.equals();
        assert_eq!(c.display(), "85");
        assert_eq!(c.history.len(), 1);
        c.clear_all();
        c.recall_history(0);
        assert_eq!(c.display(), "85");
    }
}
