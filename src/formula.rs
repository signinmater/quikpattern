//! Recursive-descent formula evaluator (syntax in README.md).

/// Evaluate a formula. `var` resolves names; `len` resolves len(P,Q) or len(curve).
pub fn eval(
    src: &str,
    var: &dyn Fn(&str) -> Option<f64>,
    len: &dyn Fn(&[&str]) -> Option<f64>,
) -> Result<f64, String> {
    let mut p = Parser {
        src,
        pos: 0,
        depth: 0,
        var,
        len,
    };
    let v = p.sum()?;
    if p.peek().is_some() {
        return Err(p.fail("unexpected input"));
    }
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("result is {v} in `{src}`"))
    }
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
    var: &'a dyn Fn(&str) -> Option<f64>,
    len: &'a dyn Fn(&[&str]) -> Option<f64>,
}

impl<'a> Parser<'a> {
    fn fail(&self, what: &str) -> String {
        format!("{what} at position {} in `{}`", self.pos, self.src)
    }

    fn peek(&mut self) -> Option<char> {
        let rest = &self.src[self.pos..];
        self.pos += rest.len() - rest.trim_start().len();
        self.src[self.pos..].chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(c);
        if hit {
            self.pos += c.len_utf8();
        }
        hit
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.fail(&format!("expected `{c}`")))
        }
    }

    fn sum(&mut self) -> Result<f64, String> {
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.product()?;
            } else if self.eat('-') {
                v -= self.product()?;
            } else {
                return Ok(v);
            }
        }
    }

    fn product(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?;
            } else if self.eat('/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return Err(self.fail("division by zero"));
                }
                v /= d;
            } else {
                return Ok(v);
            }
        }
    }

    // every recursion passes through here, so this bounds the stack
    fn unary(&mut self) -> Result<f64, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err(self.fail("formula nested too deeply"));
        }
        let v = if self.eat('-') {
            -self.unary()?
        } else if self.eat('(') {
            let v = self.sum()?;
            self.expect(')')?;
            v
        } else {
            match self.peek() {
                Some(c) if c.is_ascii_digit() || c == '.' => self.number()?,
                _ => {
                    let name = self.name()?;
                    if self.eat('(') {
                        self.call(name)?
                    } else {
                        (self.var)(name)
                            .ok_or_else(|| self.fail(&format!("unknown name `{name}`")))?
                    }
                }
            }
        };
        self.depth -= 1;
        Ok(v)
    }

    fn take(&mut self, ok: impl Fn(char) -> bool) -> &'a str {
        let src = self.src;
        let rest = &src[self.pos..];
        let n = rest.find(|c| !ok(c)).unwrap_or(rest.len());
        self.pos += n;
        &rest[..n]
    }

    fn number(&mut self) -> Result<f64, String> {
        let s = self.take(|c| c.is_ascii_digit() || c == '.');
        s.parse()
            .map_err(|_| self.fail(&format!("bad number `{s}`")))
    }

    /// An id, including generated ones such as `neck.start`.
    fn name(&mut self) -> Result<&'a str, String> {
        if !self
            .peek()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            return Err(self.fail("expected a value"));
        }
        Ok(self.take(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'))
    }

    fn call(&mut self, f: &str) -> Result<f64, String> {
        if f == "len" {
            let mut ids = vec![self.name()?];
            if self.eat(',') {
                ids.push(self.name()?);
            }
            self.expect(')')?;
            return (self.len)(&ids)
                .ok_or_else(|| self.fail(&format!("cannot measure len({})", ids.join(","))));
        }
        let mut args = vec![self.sum()?];
        while self.eat(',') {
            args.push(self.sum()?);
        }
        self.expect(')')?;
        match (f, args.as_slice()) {
            ("sqrt", [x]) => Ok(x.sqrt()),
            ("abs", [x]) => Ok(x.abs()),
            ("sin", [x]) => Ok(x.to_radians().sin()),
            ("cos", [x]) => Ok(x.to_radians().cos()),
            ("tan", [x]) => Ok(x.to_radians().tan()),
            // NaN arguments must not be silently dropped by f64::min/max
            ("min" | "max", a) if a.iter().any(|x| x.is_nan()) => Ok(f64::NAN),
            ("min", a) if a.len() >= 2 => Ok(a.iter().copied().fold(f64::INFINITY, f64::min)),
            ("max", a) if a.len() >= 2 => Ok(a.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            _ => Err(self.fail(&format!("unknown function or wrong argument count: `{f}`"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &str) -> Result<f64, String> {
        eval(s, &|n| (n == "waist").then_some(72.0), &|ids| match ids {
            ["A", "B"] => Some(20.0),
            ["neck.start", "B"] => Some(3.0),
            ["side"] => Some(31.5),
            _ => None,
        })
    }

    #[test]
    fn evaluates() {
        for (src, want) in [
            ("waist/4 + 1", 19.0),
            (" 2+3*4-1 ", 13.0),
            ("-(2+3)*-2", 10.0),
            ("8/4/2", 1.0),
            (".5*4", 2.0),
            ("sqrt(16)+abs(-1)", 5.0),
            ("min(3,1,2)+max(3,1)", 4.0),
            ("len(A, B)/2 + len(side)", 41.5),
            ("len(neck.start,B)", 3.0),
        ] {
            assert_eq!(run(src), Ok(want), "{src}");
        }
        assert!((run("sin(30)+cos(60)+tan(45)").unwrap() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn rejects() {
        let deep = "(".repeat(100_000);
        for src in [
            "",
            "1+",
            "(1",
            "1 2",
            "1..2",
            "hip",
            "len(A,C)",
            "len()",
            "foo(1)",
            "sqrt(1,2)",
            "min(1)",
            "1/0",
            "sqrt(-1)",
            "min(sqrt(-1),1)",
            "2é",
            deep.as_str(),
        ] {
            assert!(run(src).is_err(), "{src:.40}");
        }
        assert!(run("hip/4").unwrap_err().contains("hip/4"));
    }
}
