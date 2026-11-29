use anyhow::{Context, Result, bail, ensure};

/// Parse arithmetic with a fixed vocabulary. Only the compiler emits JS.
pub(super) fn compile(input: &str) -> Result<String> {
    let mut parser = Parser(input);
    let expression = parser.expression(0)?;
    ensure!(
        parser.peek().is_none(),
        "unexpected input near {:?}",
        parser.0
    );
    Ok(expression)
}

struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        self.0 = self.0.trim_start();
        self.0.bytes().next()
    }

    fn take(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.0 = &self.0[1..];
            true
        } else {
            false
        }
    }

    fn expression(&mut self, min_bp: u8) -> Result<String> {
        let mut left = match self.peek() {
            Some(b'+') => {
                self.take(b'+');
                self.expression(5)?
            }
            Some(b'-') => {
                self.take(b'-');
                format!("(-{})", self.expression(5)?)
            }
            Some(b'(') => self.parenthesized()?,
            Some(b'0'..=b'9' | b'.') => self.number()?,
            Some(b'a'..=b'z') => self.name()?,
            _ => bail!("expected a number, x, or a math function near {:?}", self.0),
        };
        loop {
            let (op, l, r) = match self.peek() {
                Some(op @ (b'+' | b'-')) => (op, 1, 2),
                Some(op @ (b'*' | b'/')) => (op, 3, 4),
                Some(b'^') => (b'^', 6, 5),
                _ => break,
            };
            if l < min_bp {
                break;
            }
            self.take(op);
            let right = self.expression(r)?;
            left = if op == b'^' {
                format!("Math.pow({left}, {right})")
            } else {
                format!("({left} {} {right})", char::from(op))
            };
        }
        Ok(left)
    }

    fn parenthesized(&mut self) -> Result<String> {
        ensure!(self.take(b'('), "expected (");
        let value = self.expression(0)?;
        ensure!(self.take(b')'), "expected )");
        Ok(value)
    }

    fn number(&mut self) -> Result<String> {
        let mut end = self
            .0
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        if self
            .0
            .as_bytes()
            .get(end)
            .is_some_and(|&b| matches!(b, b'e' | b'E'))
        {
            end += 1;
            if self
                .0
                .as_bytes()
                .get(end)
                .is_some_and(|&b| matches!(b, b'+' | b'-'))
            {
                end += 1;
            }
            end += self.0[end..].bytes().take_while(u8::is_ascii_digit).count();
        }
        let (literal, rest) = self.0.split_at(end);
        let value = literal
            .parse::<f64>()
            .with_context(|| format!("invalid number {literal:?}"))?;
        ensure!(value.is_finite(), "number {literal:?} is out of range");
        self.0 = rest;
        Ok(format!("{value:e}"))
    }

    fn name(&mut self) -> Result<String> {
        let end = self.0.bytes().take_while(u8::is_ascii_lowercase).count();
        let (name, rest) = self.0.split_at(end);
        self.0 = rest;
        match name {
            "x" => Ok("x".into()),
            "pi" => Ok("Math.PI".into()),
            "e" => Ok("Math.E".into()),
            "sin" | "cos" | "tan" | "sqrt" | "abs" | "log" | "exp" => {
                Ok(format!("Math.{name}({})", self.parenthesized()?))
            }
            _ => bail!("unknown math name {name:?}"),
        }
    }
}
