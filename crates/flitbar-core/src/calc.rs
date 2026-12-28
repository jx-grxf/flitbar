//! A small calculator: `+ - * / % ^`, brackets, `sqrt`, `pi`, and `,` or `.` as decimal sign.

const MAX_DEPTH: usize = 64;

/// The result as text, or `None` if the input is not a calculation.
pub fn evaluate(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('=');
    let calculates =
        input.contains("sqrt") || input.trim_start_matches('-').contains(['+', '-', '*', '/', '%', '^', '×', '÷']);
    if !calculates || !input.contains(|c: char| c.is_ascii_digit() || c == 'π') && !input.contains("pi") {
        return None;
    }
    let mut parser = Parser { chars: input.chars().filter(|c| !c.is_whitespace()).collect(), at: 0, depth: 0 };
    let value = parser.sum()?;
    (parser.at == parser.chars.len() && value.is_finite()).then(|| format(value))
}

pub(crate) fn format(value: f64) -> String {
    if value != 0.0 && !(1e-6..1e15).contains(&value.abs()) {
        return format!("{value:e}");
    }
    // Ten decimals hide the binary rounding of sums like 0.1 + 0.2.
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn eat(&mut self, options: &[char]) -> Option<char> {
        let next = *self.chars.get(self.at)?;
        options.contains(&next).then(|| {
            self.at += 1;
            next
        })
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let found = self.chars[self.at..].iter().copied().take(word.len()).eq(word.chars());
        if found {
            self.at += word.len();
        }
        found
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(operator) = self.eat(&['+', '-']) {
            let right = self.product()?;
            value = if operator == '+' { value + right } else { value - right };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.sign()?;
        while let Some(operator) = self.eat(&['*', '×', '/', '÷', '%']) {
            let right = self.sign()?;
            value = match operator {
                '*' | '×' => value * right,
                '%' => value % right,
                _ => value / right,
            };
        }
        Some(value)
    }

    fn sign(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let value = if self.eat(&['-']).is_some() { -self.sign()? } else { self.power()? };
        self.depth -= 1;
        Some(value)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if self.eat(&['^']).is_some() { Some(base.powf(self.sign()?)) } else { Some(base) }
    }

    fn atom(&mut self) -> Option<f64> {
        if self.eat(&['(']).is_some() {
            let value = self.sum()?;
            self.eat(&[')'])?;
            return Some(value);
        }
        if self.eat_word("sqrt") {
            return Some(self.atom()?.sqrt());
        }
        if self.eat(&['π']).is_some() || self.eat_word("pi") {
            return Some(std::f64::consts::PI);
        }
        let start = self.at;
        while self.chars.get(self.at).is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) {
            self.at += 1;
        }
        self.chars[start..self.at].iter().map(|&c| if c == ',' { '.' } else { c }).collect::<String>().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn calculates() {
        for (input, expected) in [
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("0.1+0.2", "0.3"),
            ("3,5 * 2", "7"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("2^-1", "0.5"),
            ("10 % 4", "2"),
            ("sqrt(16) + 1", "5"),
            ("2*pi", "6.2831853072"),
            ("1+1=", "2"),
            ("10^20", "1e20"),
        ] {
            assert_eq!(evaluate(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn leaves_everything_else_alone() {
        for input in ["", "42", "-5", "visual studio", "c++", "7-zip", "1/0", "2+", "(2+3", "1.2.3+1", "pi", "-"] {
            assert_eq!(evaluate(input), None, "{input}");
        }
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        assert_eq!(evaluate(&format!("{}1+1", "(".repeat(100_000))), None);
        assert_eq!(evaluate(&format!("{}1+1", "-".repeat(100_000))), None);
    }
}
