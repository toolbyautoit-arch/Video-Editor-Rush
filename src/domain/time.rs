use serde::{Deserialize, Deserializer, Serialize};

use super::DomainError;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub struct Rate {
    pub num: u32,
    pub den: u32,
}

impl Rate {
    pub fn new(num: u32, den: u32) -> Result<Self, DomainError> {
        if num == 0 || den == 0 {
            return Err(DomainError::InvalidRate { num, den });
        }
        let divisor = gcd(num, den);
        Ok(Self {
            num: num / divisor,
            den: den / divisor,
        })
    }

    pub fn validate(self) -> Result<(), DomainError> {
        if self.num == 0 || self.den == 0 || gcd(self.num, self.den) != 1 {
            return Err(DomainError::InvalidRate {
                num: self.num,
                den: self.den,
            });
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Rate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawRate {
            num: u32,
            den: u32,
        }
        let raw = RawRate::deserialize(deserializer)?;
        Rate::new(raw.num, raw.den).map_err(serde::de::Error::custom)
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a
}

#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Frame(pub i64);

impl Frame {
    pub fn checked_add(self, other: Frame) -> Result<Frame, DomainError> {
        self.0
            .checked_add(other.0)
            .map(Frame)
            .ok_or(DomainError::FrameOverflow)
    }

    pub fn checked_sub(self, other: Frame) -> Result<Frame, DomainError> {
        self.0
            .checked_sub(other.0)
            .map(Frame)
            .ok_or(DomainError::FrameOverflow)
    }

    /// Convert frame counts between rational rates, rounding toward positive infinity.
    pub fn rescale_ceil(self, source: Rate, target: Rate) -> Result<Frame, DomainError> {
        source.validate()?;
        target.validate()?;
        let numerator = i128::from(self.0)
            .checked_mul(i128::from(target.num))
            .and_then(|value| value.checked_mul(i128::from(source.den)))
            .ok_or(DomainError::FrameOverflow)?;
        let denominator = i128::from(source.num)
            .checked_mul(i128::from(target.den))
            .ok_or(DomainError::FrameOverflow)?;
        let quotient = numerator.div_euclid(denominator);
        let converted = if numerator.rem_euclid(denominator) == 0 {
            quotient
        } else {
            quotient.checked_add(1).ok_or(DomainError::FrameOverflow)?
        };
        i64::try_from(converted)
            .map(Frame)
            .map_err(|_| DomainError::FrameOverflow)
    }

    /// Convert frame counts between rational rates, rounding toward negative infinity.
    pub fn rescale_floor(self, source: Rate, target: Rate) -> Result<Frame, DomainError> {
        source.validate()?;
        target.validate()?;
        let numerator = i128::from(self.0)
            .checked_mul(i128::from(target.num))
            .and_then(|value| value.checked_mul(i128::from(source.den)))
            .ok_or(DomainError::FrameOverflow)?;
        let denominator = i128::from(source.num)
            .checked_mul(i128::from(target.den))
            .ok_or(DomainError::FrameOverflow)?;
        let converted = numerator.div_euclid(denominator);
        i64::try_from(converted)
            .map(Frame)
            .map_err(|_| DomainError::FrameOverflow)
    }
}
