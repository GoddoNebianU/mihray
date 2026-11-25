//! Exact rational musical time.
//!
//! ScoreScript never uses floating point for musical time.  A [`Fraction`] is
//! a normalized numerator/denominator pair of `i128` values with a strictly
//! positive denominator.  Construction and arithmetic are checked so that a
//! corrupt score reports a clear error instead of silently wrapping.

use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::str::FromStr;

/// Exact rational number used for every musical time value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Fraction {
    num: i128,
    den: i128,
}

/// Failure modes for checked fraction construction and arithmetic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FractionError {
    /// A denominator of zero was supplied to [`Fraction::new`].
    ZeroDenominator,
    /// Division by an exact zero fraction was attempted.
    DivisionByZero,
    /// The intermediate numerator or denominator left the `i128` range.
    Overflow,
    /// The text could not be read as an integer, decimal, or ratio.
    Invalid(String),
}

impl fmt::Display for FractionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FractionError::ZeroDenominator => {
                f.write_str("fraction denominator must not be zero")
            }
            FractionError::DivisionByZero => {
                f.write_str("cannot divide by a zero fraction")
            }
            FractionError::Overflow => f.write_str("fraction arithmetic overflow"),
            FractionError::Invalid(text) => {
                write!(f, "invalid fraction {text:?}")
            }
        }
    }
}

impl std::error::Error for FractionError {}

fn gcd(a: i128, b: i128) -> i128 {
    let mut left = a.unsigned_abs();
    let mut right = b.unsigned_abs();
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    // `right` starts at the absolute value of a denominator or another
    // positive factor, so the result always fits back into `i128`.
    left as i128
}

fn invalid(text: &str) -> FractionError {
    FractionError::Invalid(text.to_string())
}

fn checked(value: Option<i128>) -> Result<i128, FractionError> {
    value.ok_or(FractionError::Overflow)
}

fn integer_like(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let start = if bytes[0] == b'+' || bytes[0] == b'-' {
        1
    } else {
        0
    };
    start < bytes.len() && bytes[start..].iter().all(u8::is_ascii_digit)
}

fn digits_like(text: &str) -> bool {
    !text.is_empty() && text.as_bytes().iter().all(u8::is_ascii_digit)
}

impl Fraction {
    pub const ZERO: Fraction = Fraction { num: 0, den: 1 };
    pub const ONE: Fraction = Fraction { num: 1, den: 1 };
    pub const HALF: Fraction = Fraction { num: 1, den: 2 };
    pub const THREE_FIFTHS: Fraction = Fraction { num: 3, den: 5 };

    /// Build a normalized fraction.  The denominator must be non-zero.
    pub fn new(num: i128, den: i128) -> Result<Self, FractionError> {
        if den == 0 {
            return Err(FractionError::ZeroDenominator);
        }
        let mut num = num;
        let mut den = den;
        if den < 0 {
            den = den.checked_neg().ok_or(FractionError::Overflow)?;
            num = num.checked_neg().ok_or(FractionError::Overflow)?;
        }
        if num == 0 {
            return Ok(Fraction { num: 0, den: 1 });
        }
        let divisor = gcd(num, den);
        Ok(Fraction {
            num: num / divisor,
            den: den / divisor,
        })
    }

    /// Build an exact whole-number fraction.  This cannot fail.
    pub const fn integer(value: i128) -> Self {
        Fraction { num: value, den: 1 }
    }

    pub const fn zero() -> Self {
        Fraction::ZERO
    }

    pub const fn one() -> Self {
        Fraction::ONE
    }

    pub fn parse(text: &str) -> Result<Self, FractionError> {
        let token = text.trim();
        if token.is_empty() {
            return Err(invalid(text));
        }
        if token.contains('/') {
            let mut parts = token.split('/');
            let numerator = parts.next().unwrap_or_default();
            let denominator = parts.next().unwrap_or_default();
            if parts.next().is_some()
                || !integer_like(numerator)
                || !integer_like(denominator)
            {
                return Err(invalid(text));
            }
            let num = numerator.parse::<i128>().map_err(|_| invalid(text))?;
            let den = denominator.parse::<i128>().map_err(|_| invalid(text))?;
            return Fraction::new(num, den);
        }
        if token.contains('.') {
            return Fraction::parse_decimal(token).map_err(|error| match error {
                FractionError::Invalid(_) => invalid(text),
                other => other,
            });
        }
        if !integer_like(token) {
            return Err(invalid(text));
        }
        let num = token.parse::<i128>().map_err(|_| invalid(text))?;
        Ok(Fraction::integer(num))
    }

    fn parse_decimal(token: &str) -> Result<Self, FractionError> {
        let (negative, body) = match token.as_bytes().first() {
            Some(b'-') => (true, &token[1..]),
            Some(b'+') => (false, &token[1..]),
            _ => (false, token),
        };
        let mut parts = body.split('.');
        let whole = parts.next().unwrap_or_default();
        let fraction = parts.next().unwrap_or_default();
        if parts.next().is_some() {
            return Err(invalid(token));
        }
        if whole.is_empty() && fraction.is_empty() {
            return Err(invalid(token));
        }
        if !(whole.is_empty() || digits_like(whole))
            || !(fraction.is_empty() || digits_like(fraction))
        {
            return Err(invalid(token));
        }

        let mut num: i128 = 0;
        for ch in whole.bytes() {
            let digit = i128::from(ch - b'0');
            num = checked(num.checked_mul(10))?;
            num = checked(num.checked_add(digit))?;
        }
        let mut den: i128 = 1;
        for ch in fraction.bytes() {
            let digit = i128::from(ch - b'0');
            num = checked(num.checked_mul(10))?;
            num = checked(num.checked_add(digit))?;
            den = checked(den.checked_mul(10))?;
        }
        if negative {
            num = checked(num.checked_neg())?;
        }
        Fraction::new(num, den)
    }

    pub fn numerator(&self) -> i128 {
        self.num
    }

    pub fn denominator(&self) -> i128 {
        self.den
    }

    pub fn is_zero(&self) -> bool {
        self.num == 0
    }

    pub fn is_positive(&self) -> bool {
        self.num > 0
    }

    pub fn is_negative(&self) -> bool {
        self.num < 0
    }

    /// Largest integer less than or equal to `self`.
    pub fn floor(&self) -> i128 {
        self.num.div_euclid(self.den)
    }

    /// `floor(self + 1/2)`, matching the reference implementation.
    pub fn round_half_up(&self) -> i128 {
        let floor = self.floor();
        let remainder = self.num.rem_euclid(self.den);
        if remainder >= self.den - remainder {
            floor.saturating_add(1)
        } else {
            floor
        }
    }

    /// Diagnostic-only conversion; never use this for musical time.
    pub fn to_f64(&self) -> f64 {
        self.num as f64 / self.den as f64
    }

    pub fn checked_add(&self, other: &Fraction) -> Result<Fraction, FractionError> {
        let shared = gcd(self.den, other.den);
        let left_factor = other.den / shared;
        let right_factor = self.den / shared;
        let left = checked(self.num.checked_mul(left_factor))?;
        let right = checked(other.num.checked_mul(right_factor))?;
        let num = checked(left.checked_add(right))?;
        let den = checked(right_factor.checked_mul(other.den))?;
        Fraction::new(num, den)
    }

    pub fn checked_sub(&self, other: &Fraction) -> Result<Fraction, FractionError> {
        self.checked_add(&other.checked_neg()?)
    }

    pub fn checked_mul(&self, other: &Fraction) -> Result<Fraction, FractionError> {
        let left_shared = gcd(self.num, other.den);
        let right_shared = gcd(other.num, self.den);
        let num = checked((self.num / left_shared).checked_mul(other.num / right_shared))?;
        let den = checked((self.den / right_shared).checked_mul(other.den / left_shared))?;
        Fraction::new(num, den)
    }

    pub fn checked_div(&self, other: &Fraction) -> Result<Fraction, FractionError> {
        if other.is_zero() {
            return Err(FractionError::DivisionByZero);
        }
        let reciprocal = Fraction::new(other.den, other.num)?;
        self.checked_mul(&reciprocal)
    }

    pub fn checked_neg(&self) -> Result<Fraction, FractionError> {
        Fraction::new(checked(self.num.checked_neg())?, self.den)
    }

    pub fn abs(&self) -> Result<Fraction, FractionError> {
        if self.is_negative() {
            self.checked_neg()
        } else {
            Ok(*self)
        }
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

impl FromStr for Fraction {
    type Err = FractionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Fraction::parse(s)
    }
}

impl From<i128> for Fraction {
    fn from(value: i128) -> Self {
        Fraction::integer(value)
    }
}

impl From<i64> for Fraction {
    fn from(value: i64) -> Self {
        Fraction::integer(i128::from(value))
    }
}

impl From<i32> for Fraction {
    fn from(value: i32) -> Self {
        Fraction::integer(i128::from(value))
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Fraction {
    fn cmp(&self, other: &Self) -> Ordering {
        match (
            self.num.checked_mul(other.den),
            other.num.checked_mul(self.den),
        ) {
            (Some(left), Some(right)) => left.cmp(&right),
            _ => self
                .to_f64()
                .partial_cmp(&other.to_f64())
                .unwrap_or(Ordering::Equal),
        }
    }
}

impl Add for Fraction {
    type Output = Fraction;

    fn add(self, rhs: Self) -> Self::Output {
        self.checked_add(&rhs)
            .expect("fraction addition overflow")
    }
}

impl Sub for Fraction {
    type Output = Fraction;

    fn sub(self, rhs: Self) -> Self::Output {
        self.checked_sub(&rhs)
            .expect("fraction subtraction overflow")
    }
}

impl Mul for Fraction {
    type Output = Fraction;

    fn mul(self, rhs: Self) -> Self::Output {
        self.checked_mul(&rhs)
            .expect("fraction multiplication overflow")
    }
}

impl Div for Fraction {
    type Output = Fraction;

    fn div(self, rhs: Self) -> Self::Output {
        self.checked_div(&rhs)
            .expect("fraction division failed")
    }
}

impl Neg for Fraction {
    type Output = Fraction;

    fn neg(self) -> Self::Output {
        self.checked_neg().expect("fraction negation overflow")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(num: i128, den: i128) -> Fraction {
        Fraction::new(num, den).unwrap()
    }

    #[test]
    fn normalizes_sign_and_common_factors() {
        assert_eq!(f(2, 4), f(1, 2));
        assert_eq!(f(-2, -4), f(1, 2));
        assert_eq!(f(2, -4), f(-1, 2));
        assert_eq!(f(0, -7), Fraction::ZERO);
        assert_eq!(f(-4, 2), Fraction::integer(-2));
        assert_eq!(f(2, 4).to_string(), "1/2");
        assert_eq!(f(-2, 4).to_string(), "-1/2");
        assert_eq!(f(4, 2).to_string(), "2");
    }

    #[test]
    fn zero_denominator_is_rejected() {
        assert_eq!(
            Fraction::new(1, 0),
            Err(FractionError::ZeroDenominator)
        );
    }

    #[test]
    fn parses_integers_decimals_and_ratios() {
        assert_eq!(Fraction::parse("1").unwrap(), Fraction::ONE);
        assert_eq!(Fraction::parse("0.5").unwrap(), f(1, 2));
        assert_eq!(Fraction::parse("1.5").unwrap(), f(3, 2));
        assert_eq!(Fraction::parse("3/2").unwrap(), f(3, 2));
        assert_eq!(Fraction::parse("1/3").unwrap(), f(1, 3));
        assert_eq!(Fraction::parse("-0.25").unwrap(), f(-1, 4));
        assert_eq!(Fraction::parse("0").unwrap(), Fraction::ZERO);
        assert!(Fraction::parse("1/0").is_err());
        assert!(Fraction::parse("1/2/3").is_err());
        assert!(Fraction::parse("abc").is_err());
        assert!(Fraction::parse("").is_err());
    }

    #[test]
    fn adds_and_subtracts_exactly() {
        assert_eq!(f(1, 2).checked_add(&f(1, 3)).unwrap(), f(5, 6));
        assert_eq!(f(1, 2).checked_sub(&f(1, 3)).unwrap(), f(1, 6));
        assert_eq!(f(1, 3).checked_add(&f(2, 3)).unwrap(), Fraction::ONE);
        assert_eq!(f(-1, 2).checked_add(&f(1, 2)).unwrap(), Fraction::ZERO);
    }

    #[test]
    fn multiplies_and_divides_exactly() {
        assert_eq!(f(2, 3).checked_mul(&f(3, 4)).unwrap(), f(1, 2));
        assert_eq!(f(1, 2).checked_div(&f(3, 4)).unwrap(), f(2, 3));
        assert_eq!(f(-1, 2).checked_div(&f(1, 4)).unwrap(), f(-2, 1));
        assert_eq!(
            f(1, 2).checked_div(&Fraction::ZERO),
            Err(FractionError::DivisionByZero)
        );
    }

    #[test]
    fn compares_without_floats() {
        assert!(f(1, 3) < f(1, 2));
        assert!(f(-1, 2) < f(1, 3));
        assert_eq!(f(2, 4).cmp(&f(1, 2)), Ordering::Equal);
        assert!(f(3, 2) > f(1, 1));
    }

    #[test]
    fn floor_handles_negatives() {
        assert_eq!(f(3, 2).floor(), 1);
        assert_eq!(f(-3, 2).floor(), -2);
        assert_eq!(Fraction::integer(2).floor(), 2);
        assert_eq!(f(-1, 3).floor(), -1);
        assert_eq!(f(1, 3).floor(), 0);
    }

    #[test]
    fn round_half_up_matches_reference() {
        assert_eq!(f(1, 2).round_half_up(), 1);
        assert_eq!(f(3, 2).round_half_up(), 2);
        assert_eq!(f(5, 2).round_half_up(), 3);
        assert_eq!(f(-1, 2).round_half_up(), 0);
        assert_eq!(f(-3, 4).round_half_up(), -1);
        assert_eq!(f(1, 3).round_half_up(), 0);
        assert_eq!(f(2, 3).round_half_up(), 1);
        assert_eq!(Fraction::integer(7).round_half_up(), 7);
    }

    #[test]
    fn reports_overflow() {
        let max = Fraction::integer(i128::MAX);
        assert_eq!(
            max.checked_add(&Fraction::ONE),
            Err(FractionError::Overflow)
        );
        assert_eq!(
            max.checked_mul(&Fraction::integer(2)),
            Err(FractionError::Overflow)
        );
    }

    #[test]
    fn conversion_and_diagnostics() {
        assert_eq!(f(1, 2).to_f64(), 0.5);
        assert!(f(1, 2).is_positive());
        assert!(f(-1, 2).is_negative());
        assert!(Fraction::ZERO.is_zero());
    }
}
