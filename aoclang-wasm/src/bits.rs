//! Семантический паритет `Bits` произвольной ширины для WASM-интерпретатора (`aoclang-wasm`).

use std::cmp::Ordering;
#[cfg(test)]
use std::fmt::Write as _;

use crate::value::{EvalError, Value};

pub const MAX_BIT_INDEX: usize = 1 << 24; // 16_777_216 бит (2 МиБ защита для браузерной песочницы)

/// Произвольно широкий битборд в каноническом виде: хвостовые нулевые слова всегда обрезаны.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bits {
    words: Vec<u64>,
}

impl Bits {
    pub fn empty() -> Self {
        Self { words: Vec::new() }
    }

    #[inline]
    pub fn words(&self) -> &[u64] {
        &self.words
    }

    pub fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.words.capacity() * std::mem::size_of::<u64>()
    }

    #[inline]
    pub fn estimated_bytes_for_words(words: usize) -> usize {
        std::mem::size_of::<Self>().saturating_add(words.saturating_mul(std::mem::size_of::<u64>()))
    }

    fn trim(mut words: Vec<u64>) -> Self {
        while words.last() == Some(&0) {
            words.pop();
        }
        if words.is_empty() {
            return Self { words: Vec::new() };
        }
        Self { words }
    }

    #[inline]
    pub fn check_idx(idx: i64, line: u32) -> Result<usize, EvalError> {
        let Ok(u) = usize::try_from(idx) else {
            return Err(EvalError::runtime(
                line,
                format!("индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено {idx}"),
            ));
        };
        if u > MAX_BIT_INDEX {
            return Err(EvalError::runtime(
                line,
                format!("индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено {idx}"),
            ));
        }
        Ok(u)
    }

    #[inline]
    pub fn check_invert_width(width: i64, line: u32) -> Result<usize, EvalError> {
        let Ok(n) = usize::try_from(width) else {
            return Err(EvalError::runtime(
                line,
                format!(
                    "ширина Bits.invert(n) должна быть в 0..={MAX_BIT_INDEX}, получено {width}"
                ),
            ));
        };
        if n > MAX_BIT_INDEX {
            return Err(EvalError::runtime(
                line,
                format!(
                    "ширина Bits.invert(n) должна быть в 0..={MAX_BIT_INDEX}, получено {width}"
                ),
            ));
        }
        Ok(n)
    }

    pub fn from_validated_indices(
        words_len: usize,
        indices: impl IntoIterator<Item = usize>,
    ) -> Self {
        if words_len == 0 {
            return Self::empty();
        }
        let mut words = vec![0u64; words_len];
        for bi in indices {
            words[bi >> 6] |= 1u64 << (bi & 63);
        }
        Self::trim(words)
    }

    #[cfg(test)]
    pub fn from_indices(
        indices: impl IntoIterator<Item = i64>,
        line: u32,
    ) -> Result<Self, EvalError> {
        let mut words: Vec<u64> = Vec::new();
        for idx in indices {
            let bi = Self::check_idx(idx, line)?;
            let wi = bi >> 6;
            if wi >= words.len() {
                words.resize(wi + 1, 0);
            }
            words[wi] |= 1u64 << (bi & 63);
        }
        Ok(Self::trim(words))
    }

    pub fn with_bit(&self, idx: i64, line: u32) -> Result<Self, EvalError> {
        let bi = Self::check_idx(idx, line)?;
        let wi = bi >> 6;
        let mut words = self.words.clone();
        if wi >= words.len() {
            words.resize(wi + 1, 0);
        }
        words[wi] |= 1u64 << (bi & 63);
        Ok(Self::trim(words))
    }

    pub fn without_bit(&self, idx: i64, line: u32) -> Result<Self, EvalError> {
        let bi = Self::check_idx(idx, line)?;
        let wi = bi >> 6;
        if wi >= self.words.len() {
            return Ok(self.clone());
        }
        let mut words = self.words.clone();
        words[wi] &= !(1u64 << (bi & 63));
        Ok(Self::trim(words))
    }

    pub fn flip_bit(&self, idx: i64, line: u32) -> Result<Self, EvalError> {
        let bi = Self::check_idx(idx, line)?;
        let wi = bi >> 6;
        let mut words = self.words.clone();
        if wi >= words.len() {
            words.resize(wi + 1, 0);
        }
        words[wi] ^= 1u64 << (bi & 63);
        Ok(Self::trim(words))
    }

    pub fn contains(&self, idx: i64) -> bool {
        let Ok(bi) = usize::try_from(idx) else {
            return false;
        };
        let wi = bi >> 6;
        wi < self.words.len() && ((self.words[wi] >> (bi & 63)) & 1) != 0
    }

    pub fn count_usize(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    pub fn count(&self) -> i64 {
        self.words.iter().map(|w| i64::from(w.count_ones())).sum()
    }

    pub fn any(&self) -> bool {
        !self.words.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        self.words
            .iter()
            .zip(other.words.iter())
            .any(|(&a, &b)| (a & b) != 0)
    }

    pub fn and(&self, other: &Self) -> Self {
        let n = self.words.len().min(other.words.len());
        let mut words = Vec::with_capacity(n);
        for i in 0..n {
            words.push(self.words[i] & other.words[i]);
        }
        Self::trim(words)
    }

    pub fn or(&self, other: &Self) -> Self {
        let n = self.words.len().max(other.words.len());
        let mut words = Vec::with_capacity(n);
        for i in 0..n {
            let a = self.words.get(i).copied().unwrap_or(0);
            let b = other.words.get(i).copied().unwrap_or(0);
            words.push(a | b);
        }
        Self::trim(words)
    }

    pub fn xor(&self, other: &Self) -> Self {
        let n = self.words.len().max(other.words.len());
        let mut words = Vec::with_capacity(n);
        for i in 0..n {
            let a = self.words.get(i).copied().unwrap_or(0);
            let b = other.words.get(i).copied().unwrap_or(0);
            words.push(a ^ b);
        }
        Self::trim(words)
    }

    pub fn and_not(&self, other: &Self) -> Self {
        let mut words = self.words.clone();
        let n = words.len().min(other.words.len());
        for i in 0..n {
            words[i] &= !other.words[i];
        }
        Self::trim(words)
    }

    pub fn invert(&self, width: i64, line: u32) -> Result<Self, EvalError> {
        let n = Self::check_invert_width(width, line)?;
        if n == 0 {
            return Ok(Self::empty());
        }
        let full_words = n >> 6;
        let rem = n & 63;
        let total = full_words + usize::from(rem != 0);
        let mut words = vec![u64::MAX; total];
        if rem != 0 {
            words[full_words] = (1u64 << rem) - 1;
        }
        let lim = total.min(self.words.len());
        for i in 0..lim {
            words[i] &= !self.words[i];
        }
        Ok(Self::trim(words))
    }

    pub fn estimate_shl_words(&self, shift: i64, line: u32) -> Result<usize, EvalError> {
        if shift < 0 {
            return Err(EvalError::runtime(
                line,
                format!("сдвиг Bits влево не может быть отрицательным: {shift}"),
            ));
        }
        if self.words.is_empty() {
            return Ok(0);
        }
        if shift == 0 {
            return Ok(self.words.len());
        }
        let last_idx = self.words.len() - 1;
        let hi = (last_idx << 6) + (63 - self.words[last_idx].leading_zeros() as usize);
        let new_hi = (hi as u128) + (shift as u128);
        if new_hi > MAX_BIT_INDEX as u128 {
            return Err(EvalError::runtime(
                line,
                format!(
                    "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({new_hi})"
                ),
            ));
        }
        let new_hi_usize = usize::try_from(new_hi).expect("validated new_hi fits in usize");
        Ok((new_hi_usize >> 6) + 1)
    }

    pub fn shl(&self, shift: i64, line: u32) -> Result<Self, EvalError> {
        let out_len = self.estimate_shl_words(shift, line)?;
        if out_len == 0 {
            return Ok(Self::empty());
        }
        if shift == 0 {
            return Ok(self.clone());
        }
        // Safe on 32-bit and 64-bit: `estimate_shl_words` guarantees `0 < shift <= MAX_BIT_INDEX`.
        let s = usize::try_from(shift).expect("validated shift fits in usize");
        let word_shift = s >> 6;
        let bit_shift = s & 63;
        let mut out = vec![0u64; out_len];
        if bit_shift == 0 {
            for (i, &w) in self.words.iter().enumerate() {
                if w != 0 {
                    out[i + word_shift] = w;
                }
            }
        } else {
            let inv = 64 - bit_shift;
            for (i, &w) in self.words.iter().enumerate() {
                if w == 0 {
                    continue;
                }
                let dst = i + word_shift;
                out[dst] |= w << bit_shift;
                let carry = w >> inv;
                if carry != 0 {
                    out[dst + 1] |= carry;
                }
            }
        }
        Ok(Self::trim(out))
    }

    pub fn estimate_shr_words(&self, shift: i64, line: u32) -> Result<usize, EvalError> {
        if shift < 0 {
            return Err(EvalError::runtime(
                line,
                format!("сдвиг Bits вправо не может быть отрицательным: {shift}"),
            ));
        }
        if self.words.is_empty() {
            return Ok(0);
        }
        let Ok(s) = usize::try_from(shift) else {
            return Ok(0);
        };
        if s == 0 {
            return Ok(self.words.len());
        }
        let word_shift = s >> 6;
        if word_shift >= self.words.len() {
            return Ok(0);
        }
        Ok(self.words.len() - word_shift)
    }

    pub fn shr(&self, shift: i64, line: u32) -> Result<Self, EvalError> {
        let out_len = self.estimate_shr_words(shift, line)?;
        if out_len == 0 {
            return Ok(Self::empty());
        }
        if shift == 0 {
            return Ok(self.clone());
        }
        // Safe on 32-bit and 64-bit: `estimate_shr_words` guarantees `s` fits in `usize`.
        let s = usize::try_from(shift).expect("validated shift fits in usize");
        let word_shift = s >> 6;
        let bit_shift = s & 63;
        let mut out = vec![0u64; out_len];
        if bit_shift == 0 {
            out.copy_from_slice(&self.words[word_shift..]);
        } else {
            let inv = 64 - bit_shift;
            for (i, dst) in out.iter_mut().enumerate() {
                let src = i + word_shift;
                let mut val = self.words[src] >> bit_shift;
                if src + 1 < self.words.len() {
                    val |= self.words[src + 1] << inv;
                }
                *dst = val;
            }
        }
        Ok(Self::trim(out))
    }

    pub fn first(&self) -> Option<i64> {
        for (i, &w) in self.words.iter().enumerate() {
            if w != 0 {
                return Some(((i << 6) + w.trailing_zeros() as usize) as i64);
            }
        }
        None
    }

    pub fn last(&self) -> Option<i64> {
        let last_idx = self.words.len().checked_sub(1)?;
        let w = self.words[last_idx];
        Some(((last_idx << 6) + (63 - w.leading_zeros() as usize)) as i64)
    }

    #[cfg(test)]
    pub fn bits(&self) -> Vec<i64> {
        let mut out = Vec::with_capacity(self.count_usize());
        for (wi, &word_init) in self.words.iter().enumerate() {
            let mut word = word_init;
            let base = (wi << 6) as i64;
            while word != 0 {
                out.push(base + i64::from(word.trailing_zeros()));
                word &= word - 1;
            }
        }
        out
    }

    pub fn max_at(&self, weights: &[Value], line: u32) -> Result<i64, EvalError> {
        let len = weights.len();
        let mut best = i64::MIN;
        let mut any = false;
        for (wi, &word_init) in self.words.iter().enumerate() {
            let mut word = word_init;
            let base = wi << 6;
            while word != 0 {
                let idx = base + word.trailing_zeros() as usize;
                if idx >= len {
                    return Err(EvalError::runtime(
                        line,
                        format!("Bits.max_at: индекс бита {idx} вне списка длины {len}"),
                    ));
                }
                let v = weights[idx].as_int(line)?;
                if !any || v > best {
                    best = v;
                    any = true;
                }
                word &= word - 1;
            }
        }
        Ok(if any { best } else { 0 })
    }

    pub fn min_at(&self, weights: &[Value], line: u32) -> Result<i64, EvalError> {
        let len = weights.len();
        let mut best = i64::MAX;
        let mut any = false;
        for (wi, &word_init) in self.words.iter().enumerate() {
            let mut word = word_init;
            let base = wi << 6;
            while word != 0 {
                let idx = base + word.trailing_zeros() as usize;
                if idx >= len {
                    return Err(EvalError::runtime(
                        line,
                        format!("Bits.min_at: индекс бита {idx} вне списка длины {len}"),
                    ));
                }
                let v = weights[idx].as_int(line)?;
                if !any || v < best {
                    best = v;
                    any = true;
                }
                word &= word - 1;
            }
        }
        Ok(if any { best } else { 0 })
    }

    pub fn sum_at(&self, weights: &[Value], line: u32) -> Result<i64, EvalError> {
        let len = weights.len();
        let mut total = 0i64;
        for (wi, &word_init) in self.words.iter().enumerate() {
            let mut word = word_init;
            let base = wi << 6;
            while word != 0 {
                let idx = base + word.trailing_zeros() as usize;
                if idx >= len {
                    return Err(EvalError::runtime(
                        line,
                        format!("Bits.sum_at: индекс бита {idx} вне списка длины {len}"),
                    ));
                }
                total = total.wrapping_add(weights[idx].as_int(line)?);
                word &= word - 1;
            }
        }
        Ok(total)
    }

    #[cfg(test)]
    pub fn show_string(&self) -> String {
        let mut out = String::from("Bits([");
        let mut first = true;
        for (wi, &word_init) in self.words.iter().enumerate() {
            let mut word = word_init;
            let base = (wi << 6) as u64;
            while word != 0 {
                if !first {
                    out.push_str(", ");
                }
                first = false;
                let bit = base + u64::from(word.trailing_zeros());
                let _ = write!(out, "{bit}");
                word &= word - 1;
            }
        }
        out.push_str("])");
        out
    }
}

impl Ord for Bits {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.words.len().cmp(&other.words.len()) {
            Ordering::Equal => {
                for i in (0..self.words.len()).rev() {
                    match self.words[i].cmp(&other.words[i]) {
                        Ordering::Equal => {}
                        ord => return ord,
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }
}

impl PartialOrd for Bits {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_msg(res: Result<impl std::fmt::Debug, EvalError>) -> String {
        match res.expect_err("expected runtime error") {
            EvalError::Runtime(inner) => inner.1,
            other => panic!("expected EvalError::Runtime, got {other:?}"),
        }
    }

    #[test]
    fn bits_32bit_boundary_and_truncation_safety() {
        const TWO_POW_32: i64 = 1i64 << 32;
        assert!(MAX_BIT_INDEX <= u32::MAX as usize);

        let b = Bits::from_indices([5], 1).unwrap();
        assert!(b.contains(5));
        assert!(!b.contains(-1));
        assert!(!b.contains(i64::MIN));
        assert!(!b.contains(TWO_POW_32));
        assert!(!b.contains(TWO_POW_32 + 5));
        assert!(!b.contains(i64::MAX));

        // 32-bit wrap values must fail instead of truncating to 0 or 5
        assert!(Bits::from_indices([TWO_POW_32], 1).is_err());
        assert!(Bits::from_indices([TWO_POW_32 + 5], 1).is_err());
        assert!(b.with_bit(TWO_POW_32 + 5, 1).is_err());
        assert!(b.without_bit(TWO_POW_32 + 5, 1).is_err());
        assert!(b.flip_bit(TWO_POW_32 + 5, 1).is_err());
        assert!(b.invert(TWO_POW_32, 1).is_err());
        assert!(b.invert(TWO_POW_32 + 8, 1).is_err());

        // Shifts: empty << huge stays empty; non-empty << huge errors; shr huge becomes empty
        assert_eq!(Bits::empty().shl(TWO_POW_32, 1).unwrap(), Bits::empty());
        assert_eq!(Bits::empty().shl(i64::MAX, 1).unwrap(), Bits::empty());
        assert!(b.shl(TWO_POW_32, 1).is_err());
        assert!(b.shl(TWO_POW_32 + 1, 1).is_err());
        assert!(b.shl(i64::MAX, 1).is_err());

        assert_eq!(b.shr(TWO_POW_32, 1).unwrap(), Bits::empty());
        assert_eq!(b.shr(TWO_POW_32 + 1, 1).unwrap(), Bits::empty());
        assert_eq!(b.shr(i64::MAX, 1).unwrap(), Bits::empty());
        assert_eq!(Bits::empty().shr(TWO_POW_32, 1).unwrap(), Bits::empty());
    }

    #[test]
    fn bits_verbatim_native_error_messages() {
        const TWO_POW_32: i64 = 1i64 << 32;
        let max_i = MAX_BIT_INDEX as i64;
        let b5 = Bits::from_indices([5], 1).unwrap();
        let bmax = Bits::from_indices([max_i], 1).unwrap();

        assert_eq!(
            err_msg(Bits::from_indices([-1], 1)),
            format!("индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено -1")
        );
        assert_eq!(
            err_msg(b5.with_bit(max_i + 1, 1)),
            format!(
                "индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено {}",
                max_i + 1
            )
        );
        assert_eq!(
            err_msg(b5.without_bit(-3, 1)),
            format!("индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено -3")
        );
        assert_eq!(
            err_msg(b5.flip_bit(TWO_POW_32 + 5, 1)),
            format!(
                "индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено {}",
                TWO_POW_32 + 5
            )
        );
        assert_eq!(
            err_msg(b5.invert(-2, 1)),
            format!("ширина Bits.invert(n) должна быть в 0..={MAX_BIT_INDEX}, получено -2")
        );
        assert_eq!(
            err_msg(b5.invert(TWO_POW_32, 1)),
            format!(
                "ширина Bits.invert(n) должна быть в 0..={MAX_BIT_INDEX}, получено {TWO_POW_32}"
            )
        );
        assert_eq!(
            err_msg(b5.shl(-5, 1)),
            "сдвиг Bits влево не может быть отрицательным: -5"
        );
        assert_eq!(
            err_msg(Bits::empty().shl(-1, 1)),
            "сдвиг Bits влево не может быть отрицательным: -1"
        );
        assert_eq!(
            err_msg(bmax.shl(1, 1)),
            format!(
                "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({})",
                MAX_BIT_INDEX + 1
            )
        );
        assert_eq!(
            err_msg(b5.shl(TWO_POW_32, 1)),
            format!(
                "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({})",
                5u128 + (TWO_POW_32 as u128)
            )
        );
        assert_eq!(
            err_msg(b5.shr(-7, 1)),
            "сдвиг Bits вправо не может быть отрицательным: -7"
        );
        assert_eq!(
            err_msg(Bits::empty().shr(-1, 1)),
            "сдвиг Bits вправо не может быть отрицательным: -1"
        );

        let weights = vec![Value::Int(10), Value::Int(20), Value::Int(30)];
        assert_eq!(
            err_msg(b5.max_at(&weights, 1)),
            "Bits.max_at: индекс бита 5 вне списка длины 3"
        );
        assert_eq!(
            err_msg(b5.min_at(&weights, 1)),
            "Bits.min_at: индекс бита 5 вне списка длины 3"
        );
        assert_eq!(
            err_msg(b5.sum_at(&weights, 1)),
            "Bits.sum_at: индекс бита 5 вне списка длины 3"
        );
    }

    #[test]
    fn bits_trim_releases_empty_capacity_and_show_matches_bits() {
        let cleared = Bits::from_indices([10_000], 1)
            .unwrap()
            .without_bit(10_000, 1)
            .unwrap();
        assert!(cleared.is_empty());
        assert_eq!(cleared.estimated_bytes(), std::mem::size_of::<Bits>());
        assert_eq!(cleared.bits(), Vec::<i64>::new());
        assert_eq!(cleared.show_string(), "Bits([])");

        let b = Bits::from_indices([0, 63, 64, 130], 1).unwrap();
        assert_eq!(b.bits(), vec![0, 63, 64, 130]);
        assert_eq!(b.show_string(), "Bits([0, 63, 64, 130])");
    }
}
