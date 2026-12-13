//! Универсальный гибридный SIMD-битборд `Bits` произвольного размера для задач на сетках и масках.
//!
//! Автоматически выбирает каноническое внутреннее представление без участия пользователя:
//! - `Inline([u64; 8])` — все биты `< 512` (или пустое множество): 64 байта на стеке, 0 аллокаций,
//!   аппаратное ускорение ARM NEON (`aarch64`) / SSE2 (`x86_64`).
//! - `Sparse { len, bits: [u16; 31] }` — биты `512..=65535` и не более 31 установленного бита
//!   (например, позиции роботов на большой карте): inline на стеке, 0 аллокаций, O(k) маски и сдвиги.
//! - `Dense(Arc<[u64]>)` — произвольно большие плотные маски (`open`, `can_u`, карты > 512 клеток):
//!   SIMD-обработка блоков по 128 бит с O(1) клонированием по `Arc`.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{BitAnd, BitOr, BitXor};
use std::sync::Arc;

use crate::rt::fail as aoc_panic;
use aoclang_rt_std::Show;

const INLINE_WORDS: usize = 8;
const INLINE_BITS: usize = INLINE_WORDS * 64; // 512
const SPARSE_CAP: usize = 31;
const SPARSE_MAX_BIT: usize = u16::MAX as usize; // 65_535
const MAX_BIT_INDEX: usize = 1 << 28; // 268_435_456 бит (32 МиБ защита от OOM при сдвиге)

#[derive(Clone)]
enum BitsRepr {
    /// Каноническое представление для пустого множества и всех множеств с `max_bit < 512`.
    Inline([u64; INLINE_WORDS]),
    /// Каноническое представление для `512 <= max_bit <= 65_535` и `1 <= len <= 31`.
    /// `bits[..len]` строго возрастают; хвост `bits[len..]` всегда обнулён.
    Sparse { len: u8, bits: [u16; SPARSE_CAP] },
    /// Каноническое представление для `(max_bit >= 512 && count > 31)` или `max_bit > 65_535`.
    /// Хвостовые нули всегда обрезаны (`last() != Some(&0)`), `len() > 8`.
    Dense(Arc<[u64]>),
}

/// Гибридный SIMD-битборд произвольной ширины.
#[derive(Clone)]
pub struct Bits(BitsRepr);

impl Default for Bits {
    #[inline]
    fn default() -> Self {
        Self::ZERO
    }
}

// ---------- Внутренние SIMD-примитивы для 512-битных блоков ----------

#[inline]
fn inline_and(a: &[u64; INLINE_WORDS], b: &[u64; INLINE_WORDS]) -> [u64; INLINE_WORDS] {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vandq_u64, vld1q_u64, vst1q_u64};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr();
            let pb = b.as_ptr();
            let po = out.as_mut_ptr();
            for off in [0usize, 2, 4, 6] {
                let va = vld1q_u64(pa.add(off));
                let vb = vld1q_u64(pb.add(off));
                vst1q_u64(po.add(off), vandq_u64(va, vb));
            }
        }
        return out;
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{__m128i, _mm_and_si128, _mm_loadu_si128, _mm_storeu_si128};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr().cast::<__m128i>();
            let pb = b.as_ptr().cast::<__m128i>();
            let po = out.as_mut_ptr().cast::<__m128i>();
            for i in 0..4 {
                let va = _mm_loadu_si128(pa.add(i));
                let vb = _mm_loadu_si128(pb.add(i));
                _mm_storeu_si128(po.add(i), _mm_and_si128(va, vb));
            }
        }
        return out;
    }
    #[allow(unreachable_code)]
    [
        a[0] & b[0],
        a[1] & b[1],
        a[2] & b[2],
        a[3] & b[3],
        a[4] & b[4],
        a[5] & b[5],
        a[6] & b[6],
        a[7] & b[7],
    ]
}

#[inline]
fn inline_or(a: &[u64; INLINE_WORDS], b: &[u64; INLINE_WORDS]) -> [u64; INLINE_WORDS] {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vld1q_u64, vorrq_u64, vst1q_u64};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr();
            let pb = b.as_ptr();
            let po = out.as_mut_ptr();
            for off in [0usize, 2, 4, 6] {
                let va = vld1q_u64(pa.add(off));
                let vb = vld1q_u64(pb.add(off));
                vst1q_u64(po.add(off), vorrq_u64(va, vb));
            }
        }
        return out;
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{__m128i, _mm_loadu_si128, _mm_or_si128, _mm_storeu_si128};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr().cast::<__m128i>();
            let pb = b.as_ptr().cast::<__m128i>();
            let po = out.as_mut_ptr().cast::<__m128i>();
            for i in 0..4 {
                let va = _mm_loadu_si128(pa.add(i));
                let vb = _mm_loadu_si128(pb.add(i));
                _mm_storeu_si128(po.add(i), _mm_or_si128(va, vb));
            }
        }
        return out;
    }
    #[allow(unreachable_code)]
    [
        a[0] | b[0],
        a[1] | b[1],
        a[2] | b[2],
        a[3] | b[3],
        a[4] | b[4],
        a[5] | b[5],
        a[6] | b[6],
        a[7] | b[7],
    ]
}

#[inline]
fn inline_xor(a: &[u64; INLINE_WORDS], b: &[u64; INLINE_WORDS]) -> [u64; INLINE_WORDS] {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{veorq_u64, vld1q_u64, vst1q_u64};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr();
            let pb = b.as_ptr();
            let po = out.as_mut_ptr();
            for off in [0usize, 2, 4, 6] {
                let va = vld1q_u64(pa.add(off));
                let vb = vld1q_u64(pb.add(off));
                vst1q_u64(po.add(off), veorq_u64(va, vb));
            }
        }
        return out;
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{__m128i, _mm_loadu_si128, _mm_storeu_si128, _mm_xor_si128};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr().cast::<__m128i>();
            let pb = b.as_ptr().cast::<__m128i>();
            let po = out.as_mut_ptr().cast::<__m128i>();
            for i in 0..4 {
                let va = _mm_loadu_si128(pa.add(i));
                let vb = _mm_loadu_si128(pb.add(i));
                _mm_storeu_si128(po.add(i), _mm_xor_si128(va, vb));
            }
        }
        return out;
    }
    #[allow(unreachable_code)]
    [
        a[0] ^ b[0],
        a[1] ^ b[1],
        a[2] ^ b[2],
        a[3] ^ b[3],
        a[4] ^ b[4],
        a[5] ^ b[5],
        a[6] ^ b[6],
        a[7] ^ b[7],
    ]
}

#[inline]
fn inline_and_not(a: &[u64; INLINE_WORDS], b: &[u64; INLINE_WORDS]) -> [u64; INLINE_WORDS] {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vbicq_u64, vld1q_u64, vst1q_u64};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr();
            let pb = b.as_ptr();
            let po = out.as_mut_ptr();
            for off in [0usize, 2, 4, 6] {
                let va = vld1q_u64(pa.add(off));
                let vb = vld1q_u64(pb.add(off));
                vst1q_u64(po.add(off), vbicq_u64(va, vb));
            }
        }
        return out;
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{__m128i, _mm_andnot_si128, _mm_loadu_si128, _mm_storeu_si128};
        let mut out = [0u64; INLINE_WORDS];
        unsafe {
            let pa = a.as_ptr().cast::<__m128i>();
            let pb = b.as_ptr().cast::<__m128i>();
            let po = out.as_mut_ptr().cast::<__m128i>();
            for i in 0..4 {
                let va = _mm_loadu_si128(pa.add(i));
                let vb = _mm_loadu_si128(pb.add(i));
                // _mm_andnot_si128(b, a) вычисляет (!b) & a
                _mm_storeu_si128(po.add(i), _mm_andnot_si128(vb, va));
            }
        }
        return out;
    }
    #[allow(unreachable_code)]
    [
        a[0] & !b[0],
        a[1] & !b[1],
        a[2] & !b[2],
        a[3] & !b[3],
        a[4] & !b[4],
        a[5] & !b[5],
        a[6] & !b[6],
        a[7] & !b[7],
    ]
}

#[inline]
fn inline_any(a: &[u64; INLINE_WORDS]) -> bool {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vgetq_lane_u64, vld1q_u64, vorrq_u64};
        unsafe {
            let p = a.as_ptr();
            let v0 = vorrq_u64(vld1q_u64(p), vld1q_u64(p.add(2)));
            let v1 = vorrq_u64(vld1q_u64(p.add(4)), vld1q_u64(p.add(6)));
            let acc = vorrq_u64(v0, v1);
            return (vgetq_lane_u64::<0>(acc) | vgetq_lane_u64::<1>(acc)) != 0;
        }
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{
            __m128i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_or_si128,
            _mm_setzero_si128,
        };
        unsafe {
            let p = a.as_ptr().cast::<__m128i>();
            let v0 = _mm_or_si128(_mm_loadu_si128(p), _mm_loadu_si128(p.add(1)));
            let v1 = _mm_or_si128(_mm_loadu_si128(p.add(2)), _mm_loadu_si128(p.add(3)));
            let acc = _mm_or_si128(v0, v1);
            let eq = _mm_cmpeq_epi8(acc, _mm_setzero_si128());
            return _mm_movemask_epi8(eq) != 0xFFFF;
        }
    }
    #[allow(unreachable_code)]
    {
        (a[0] | a[1] | a[2] | a[3] | a[4] | a[5] | a[6] | a[7]) != 0
    }
}

#[inline]
fn inline_overlaps(a: &[u64; INLINE_WORDS], b: &[u64; INLINE_WORDS]) -> bool {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::{vandq_u64, vgetq_lane_u64, vld1q_u64, vorrq_u64};
        unsafe {
            let pa = a.as_ptr();
            let pb = b.as_ptr();
            let m0 = vandq_u64(vld1q_u64(pa), vld1q_u64(pb));
            let m1 = vandq_u64(vld1q_u64(pa.add(2)), vld1q_u64(pb.add(2)));
            let m2 = vandq_u64(vld1q_u64(pa.add(4)), vld1q_u64(pb.add(4)));
            let m3 = vandq_u64(vld1q_u64(pa.add(6)), vld1q_u64(pb.add(6)));
            let acc = vorrq_u64(vorrq_u64(m0, m1), vorrq_u64(m2, m3));
            return (vgetq_lane_u64::<0>(acc) | vgetq_lane_u64::<1>(acc)) != 0;
        }
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use std::arch::x86_64::{
            __m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8,
            _mm_or_si128, _mm_setzero_si128,
        };
        unsafe {
            let pa = a.as_ptr().cast::<__m128i>();
            let pb = b.as_ptr().cast::<__m128i>();
            let m0 = _mm_and_si128(_mm_loadu_si128(pa), _mm_loadu_si128(pb));
            let m1 = _mm_and_si128(_mm_loadu_si128(pa.add(1)), _mm_loadu_si128(pb.add(1)));
            let m2 = _mm_and_si128(_mm_loadu_si128(pa.add(2)), _mm_loadu_si128(pb.add(2)));
            let m3 = _mm_and_si128(_mm_loadu_si128(pa.add(3)), _mm_loadu_si128(pb.add(3)));
            let acc = _mm_or_si128(_mm_or_si128(m0, m1), _mm_or_si128(m2, m3));
            let eq = _mm_cmpeq_epi8(acc, _mm_setzero_si128());
            return _mm_movemask_epi8(eq) != 0xFFFF;
        }
    }
    #[allow(unreachable_code)]
    {
        ((a[0] & b[0])
            | (a[1] & b[1])
            | (a[2] & b[2])
            | (a[3] & b[3])
            | (a[4] & b[4])
            | (a[5] & b[5])
            | (a[6] & b[6])
            | (a[7] & b[7]))
            != 0
    }
}

#[inline]
fn inline_count(a: &[u64; INLINE_WORDS]) -> usize {
    (a[0].count_ones()
        + a[1].count_ones()
        + a[2].count_ones()
        + a[3].count_ones()
        + a[4].count_ones()
        + a[5].count_ones()
        + a[6].count_ones()
        + a[7].count_ones()) as usize
}

#[inline]
fn inline_highest(a: &[u64; INLINE_WORDS]) -> Option<usize> {
    for i in (0..INLINE_WORDS).rev() {
        let w = a[i];
        if w != 0 {
            return Some((i << 6) + (63 - w.leading_zeros() as usize));
        }
    }
    None
}

#[inline]
fn inline_get(a: &[u64; INLINE_WORDS], bit: usize) -> bool {
    (a[bit >> 6] >> (bit & 63)) & 1 != 0
}

#[inline]
fn words_get(words: &[u64], bit: usize) -> bool {
    let wi = bit >> 6;
    wi < words.len() && ((words[wi] >> (bit & 63)) & 1) != 0
}

#[inline]
fn first_inline_words(words: &[u64]) -> &[u64; INLINE_WORDS] {
    debug_assert!(words.len() >= INLINE_WORDS);
    words[..INLINE_WORDS].try_into().expect("Dense.len > 8")
}

#[inline]
fn inline_shl_within_512(a: &[u64; INLINE_WORDS], shift: usize) -> [u64; INLINE_WORDS] {
    let word_shift = shift >> 6;
    let bit_shift = shift & 63;
    let mut out = [0u64; INLINE_WORDS];
    if bit_shift == 0 {
        out[word_shift..INLINE_WORDS].copy_from_slice(&a[..INLINE_WORDS - word_shift]);
    } else {
        let inv = 64 - bit_shift;
        for (i, dst) in out.iter_mut().enumerate().skip(word_shift) {
            let src = i - word_shift;
            let mut val = a[src] << bit_shift;
            if src > 0 {
                val |= a[src - 1] >> inv;
            }
            *dst = val;
        }
    }
    out
}

#[inline]
fn inline_shr_within_512(a: &[u64; INLINE_WORDS], shift: usize) -> [u64; INLINE_WORDS] {
    if shift >= INLINE_BITS {
        return [0u64; INLINE_WORDS];
    }
    let word_shift = shift >> 6;
    let bit_shift = shift & 63;
    let mut out = [0u64; INLINE_WORDS];
    if bit_shift == 0 {
        out[..INLINE_WORDS - word_shift].copy_from_slice(&a[word_shift..INLINE_WORDS]);
    } else {
        let inv = 64 - bit_shift;
        let limit = INLINE_WORDS - word_shift;
        for (i, dst) in out.iter_mut().take(limit).enumerate() {
            let src = i + word_shift;
            let mut val = a[src] >> bit_shift;
            if src + 1 < INLINE_WORDS {
                val |= a[src + 1] << inv;
            }
            *dst = val;
        }
    }
    out
}

/// Извлекает отсортированные биты из `Inline` (требует `inline_count(a) <= dst.len()`).
#[inline]
fn inline_extract_u16(a: &[u64; INLINE_WORDS], dst: &mut [u16]) -> usize {
    let mut n = 0usize;
    for (wi, &word_init) in a.iter().enumerate() {
        let mut word = word_init;
        let base = (wi << 6) as u16;
        while word != 0 {
            dst[n] = base + word.trailing_zeros() as u16;
            n += 1;
            word &= word - 1;
        }
    }
    n
}

// ---------- Канонизация ----------

impl Bits {
    /// Пустой битборд (все биты равны 0).
    pub const ZERO: Self = Self(BitsRepr::Inline([0u64; INLINE_WORDS]));

    /// Канонизирует строго отсортированный срез уникальных `u16`-битов.
    #[inline]
    fn from_sorted_unique_u16(sorted: &[u16]) -> Self {
        let Some(&max_b) = sorted.last() else {
            return Self::ZERO;
        };
        if (max_b as usize) < INLINE_BITS {
            let mut w = [0u64; INLINE_WORDS];
            for &b in sorted {
                let bi = b as usize;
                w[bi >> 6] |= 1u64 << (bi & 63);
            }
            return Self(BitsRepr::Inline(w));
        }
        if sorted.len() <= SPARSE_CAP {
            let mut bits = [0u16; SPARSE_CAP];
            bits[..sorted.len()].copy_from_slice(sorted);
            return Self(BitsRepr::Sparse {
                len: sorted.len() as u8,
                bits,
            });
        }
        let mut words = vec![0u64; (max_b as usize >> 6) + 1];
        for &b in sorted {
            let bi = b as usize;
            words[bi >> 6] |= 1u64 << (bi & 63);
        }
        Self(BitsRepr::Dense(Arc::from(words)))
    }

    /// Канонизирует произвольный вектор 64-битных слов.
    fn from_words(mut words: Vec<u64>) -> Self {
        while words.last() == Some(&0) {
            words.pop();
        }
        if words.len() <= INLINE_WORDS {
            let mut arr = [0u64; INLINE_WORDS];
            arr[..words.len()].copy_from_slice(&words);
            return Self(BitsRepr::Inline(arr));
        }
        // words.len() > 8 и последнее слово != 0 => max_bit >= 512.
        if words.len() <= (SPARSE_MAX_BIT >> 6) + 1 {
            let mut pop = 0usize;
            for &w in &words {
                pop += w.count_ones() as usize;
                if pop > SPARSE_CAP {
                    return Self(BitsRepr::Dense(Arc::from(words)));
                }
            }
            let mut bits = [0u16; SPARSE_CAP];
            let mut n = 0usize;
            for (wi, &word_init) in words.iter().enumerate() {
                let mut word = word_init;
                let base = (wi << 6) as u16;
                while word != 0 {
                    bits[n] = base + word.trailing_zeros() as u16;
                    n += 1;
                    word &= word - 1;
                }
            }
            return Self(BitsRepr::Sparse { len: n as u8, bits });
        }
        Self(BitsRepr::Dense(Arc::from(words)))
    }

    #[inline]
    fn try_check_bit_index(idx: i64) -> Result<usize, String> {
        match usize::try_from(idx) {
            Ok(u) if u <= MAX_BIT_INDEX => Ok(u),
            _ => Err(format!(
                "индекс бита Bits должен быть в 0..={MAX_BIT_INDEX}, получено {idx}"
            )),
        }
    }

    #[inline]
    fn check_bit_index(idx: i64, line: u32) -> usize {
        Self::try_check_bit_index(idx).unwrap_or_else(|msg| aoc_panic(line, msg))
    }

    #[inline]
    fn try_check_invert_width(width: i64) -> Result<usize, String> {
        match usize::try_from(width) {
            Ok(n) if n <= MAX_BIT_INDEX => Ok(n),
            _ => Err(format!(
                "ширина Bits.invert(n) должна быть в 0..={MAX_BIT_INDEX}, получено {width}"
            )),
        }
    }

    #[inline]
    fn try_shl_bounds(hi: usize, shift: i64) -> Result<(usize, usize), String> {
        debug_assert!(shift > 0);
        let sh = shift as u128;
        let new_hi = (hi as u128) + sh;
        if new_hi > MAX_BIT_INDEX as u128 {
            return Err(format!(
                "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({new_hi})"
            ));
        }
        // `0 < sh <= new_hi <= MAX_BIT_INDEX < u32::MAX`, поэтому оба значения помещаются в `usize`.
        Ok((
            usize::try_from(new_hi).expect("new_hi <= MAX_BIT_INDEX"),
            usize::try_from(sh).expect("shift <= MAX_BIT_INDEX"),
        ))
    }

    /// Собирает `Bits` из среза индексов бит.
    pub fn from_slice(indices: &[i64], line: u32) -> Self {
        if indices.is_empty() {
            return Self::ZERO;
        }
        let mut max_b = 0usize;
        for &idx in indices {
            let bi = Self::check_bit_index(idx, line);
            if bi > max_b {
                max_b = bi;
            }
        }
        if max_b < INLINE_BITS {
            let mut w = [0u64; INLINE_WORDS];
            for &idx in indices {
                let bi = idx as usize;
                w[bi >> 6] |= 1u64 << (bi & 63);
            }
            return Self(BitsRepr::Inline(w));
        }
        if max_b <= SPARSE_MAX_BIT && indices.len() <= SPARSE_CAP {
            let mut tmp = [0u16; SPARSE_CAP];
            for (dst, &idx) in tmp.iter_mut().zip(indices.iter()) {
                *dst = idx as u16;
            }
            let slice = &mut tmp[..indices.len()];
            slice.sort_unstable();
            let mut unique = 0usize;
            for i in 0..slice.len() {
                if unique == 0 || slice[i] != slice[unique - 1] {
                    slice[unique] = slice[i];
                    unique += 1;
                }
            }
            return Self::from_sorted_unique_u16(&slice[..unique]);
        }
        let mut words = vec![0u64; (max_b >> 6) + 1];
        for &idx in indices {
            let bi = idx as usize;
            words[bi >> 6] |= 1u64 << (bi & 63);
        }
        Self::from_words(words)
    }

    /// Собирает `Bits` из `BTreeSet<i64>`.
    pub fn from_set(indices: &BTreeSet<i64>, line: u32) -> Self {
        let Some(&last) = indices.iter().next_back() else {
            return Self::ZERO;
        };
        let Some(&first) = indices.iter().next() else {
            return Self::ZERO;
        };
        Self::check_bit_index(first, line);
        let max_b = Self::check_bit_index(last, line);
        if max_b < INLINE_BITS {
            let mut w = [0u64; INLINE_WORDS];
            for &idx in indices {
                let bi = idx as usize;
                w[bi >> 6] |= 1u64 << (bi & 63);
            }
            return Self(BitsRepr::Inline(w));
        }
        if max_b <= SPARSE_MAX_BIT && indices.len() <= SPARSE_CAP {
            let mut bits = [0u16; SPARSE_CAP];
            for (dst, &idx) in bits.iter_mut().zip(indices.iter()) {
                *dst = idx as u16;
            }
            return Self(BitsRepr::Sparse {
                len: indices.len() as u8,
                bits,
            });
        }
        let mut words = vec![0u64; (max_b >> 6) + 1];
        for &idx in indices {
            let bi = idx as usize;
            words[bi >> 6] |= 1u64 << (bi & 63);
        }
        Self::from_words(words)
    }

    /// Устанавливает бит `idx` (возвращает новое значение).
    #[inline]
    pub fn with_bit(&self, idx: i64, line: u32) -> Self {
        let bi = Self::check_bit_index(idx, line);
        match &self.0 {
            BitsRepr::Inline(a) if bi < INLINE_BITS => {
                let mut out = *a;
                out[bi >> 6] |= 1u64 << (bi & 63);
                Self(BitsRepr::Inline(out))
            }
            BitsRepr::Inline(a) => {
                if bi <= SPARSE_MAX_BIT {
                    let c = inline_count(a);
                    if c < SPARSE_CAP {
                        let mut bits = [0u16; SPARSE_CAP];
                        let n = inline_extract_u16(a, &mut bits);
                        bits[n] = bi as u16;
                        return Self(BitsRepr::Sparse {
                            len: (n + 1) as u8,
                            bits,
                        });
                    }
                }
                let mut words = vec![0u64; (bi >> 6) + 1];
                words[..INLINE_WORDS].copy_from_slice(a);
                words[bi >> 6] |= 1u64 << (bi & 63);
                Self(BitsRepr::Dense(Arc::from(words)))
            }
            BitsRepr::Sparse { len, bits } => {
                let n = *len as usize;
                let s = &bits[..n];
                if bi <= SPARSE_MAX_BIT {
                    let target = bi as u16;
                    match s.binary_search(&target) {
                        Ok(_) => self.clone(),
                        Err(pos) if n < SPARSE_CAP => {
                            let mut out = [0u16; SPARSE_CAP];
                            out[..pos].copy_from_slice(&s[..pos]);
                            out[pos] = target;
                            out[pos + 1..=n].copy_from_slice(&s[pos..n]);
                            Self(BitsRepr::Sparse {
                                len: (n + 1) as u8,
                                bits: out,
                            })
                        }
                        Err(_) => {
                            let max_b = (s[n - 1] as usize).max(bi);
                            let mut words = vec![0u64; (max_b >> 6) + 1];
                            for &b in s {
                                let k = b as usize;
                                words[k >> 6] |= 1u64 << (k & 63);
                            }
                            words[bi >> 6] |= 1u64 << (bi & 63);
                            Self(BitsRepr::Dense(Arc::from(words)))
                        }
                    }
                } else {
                    let mut words = vec![0u64; (bi >> 6) + 1];
                    for &b in s {
                        let k = b as usize;
                        words[k >> 6] |= 1u64 << (k & 63);
                    }
                    words[bi >> 6] |= 1u64 << (bi & 63);
                    Self(BitsRepr::Dense(Arc::from(words)))
                }
            }
            BitsRepr::Dense(words) => {
                if words_get(words, bi) {
                    return self.clone();
                }
                let wi = bi >> 6;
                let mut out = Vec::with_capacity(words.len().max(wi + 1));
                out.extend_from_slice(words);
                if wi >= out.len() {
                    out.resize(wi + 1, 0);
                }
                out[wi] |= 1u64 << (bi & 63);
                Self(BitsRepr::Dense(Arc::from(out)))
            }
        }
    }

    /// Сбрасывает бит `idx` (возвращает новое значение).
    #[inline]
    pub fn without_bit(&self, idx: i64, line: u32) -> Self {
        let bi = Self::check_bit_index(idx, line);
        match &self.0 {
            BitsRepr::Inline(a) => {
                if bi >= INLINE_BITS {
                    return self.clone();
                }
                let mut out = *a;
                out[bi >> 6] &= !(1u64 << (bi & 63));
                Self(BitsRepr::Inline(out))
            }
            BitsRepr::Sparse { len, bits } => {
                if bi > SPARSE_MAX_BIT {
                    return self.clone();
                }
                let n = *len as usize;
                let s = &bits[..n];
                let Ok(pos) = s.binary_search(&(bi as u16)) else {
                    return self.clone();
                };
                let mut out = [0u16; SPARSE_CAP];
                out[..pos].copy_from_slice(&s[..pos]);
                out[pos..n - 1].copy_from_slice(&s[pos + 1..n]);
                Self::from_sorted_unique_u16(&out[..n - 1])
            }
            BitsRepr::Dense(words) => {
                if !words_get(words, bi) {
                    return self.clone();
                }
                let mut out = words.to_vec();
                out[bi >> 6] &= !(1u64 << (bi & 63));
                Self::from_words(out)
            }
        }
    }

    /// Инвертирует бит `idx`.
    #[inline]
    pub fn flip_bit(&self, idx: i64, line: u32) -> Self {
        let bi = Self::check_bit_index(idx, line);
        if self.contains(bi as i64) {
            self.without_bit(bi as i64, line)
        } else {
            self.with_bit(bi as i64, line)
        }
    }

    /// Проверяет, установлен ли бит `idx` (для `idx < 0` возвращает `false`).
    #[inline]
    pub fn contains(&self, idx: i64) -> bool {
        let Ok(bi) = usize::try_from(idx) else {
            return false;
        };
        match &self.0 {
            BitsRepr::Inline(a) => bi < INLINE_BITS && inline_get(a, bi),
            BitsRepr::Sparse { len, bits } => {
                bi <= SPARSE_MAX_BIT && bits[..*len as usize].binary_search(&(bi as u16)).is_ok()
            }
            BitsRepr::Dense(words) => words_get(words, bi),
        }
    }

    /// Число установленных битов (`popcount`).
    #[inline]
    pub fn count(&self) -> i64 {
        match &self.0 {
            BitsRepr::Inline(a) => inline_count(a) as i64,
            BitsRepr::Sparse { len, .. } => i64::from(*len),
            BitsRepr::Dense(words) => words.iter().map(|w| i64::from(w.count_ones())).sum(),
        }
    }

    /// Возвращает `true`, если установлен хотя бы один бит.
    #[inline]
    pub fn any(&self) -> bool {
        match &self.0 {
            BitsRepr::Inline(a) => inline_any(a),
            // По инварианту Sparse и Dense всегда непусты.
            BitsRepr::Sparse { .. } | BitsRepr::Dense(_) => true,
        }
    }

    /// Возвращает `true`, если все биты равны 0.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !self.any()
    }

    /// Возвращает `true`, если у двух битбордов есть хотя бы один общий бит.
    #[inline]
    pub fn overlaps(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => inline_overlaps(a, b),
            (BitsRepr::Inline(a), BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Inline(a)) => {
                inline_overlaps(a, first_inline_words(w))
            }
            (BitsRepr::Inline(a), BitsRepr::Sparse { len, bits })
            | (BitsRepr::Sparse { len, bits }, BitsRepr::Inline(a)) => {
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi >= INLINE_BITS {
                        break;
                    }
                    if inline_get(a, bi) {
                        return true;
                    }
                }
                false
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Sparse { len, bits }) => bits[..*len as usize]
                .iter()
                .any(|&b| words_get(w, b as usize)),
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                let sa = &ba[..*la as usize];
                let sb = &bb[..*lb as usize];
                let (mut i, mut j) = (0, 0);
                while i < sa.len() && j < sb.len() {
                    match sa[i].cmp(&sb[j]) {
                        Ordering::Equal => return true,
                        Ordering::Less => i += 1,
                        Ordering::Greater => j += 1,
                    }
                }
                false
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => {
                let n = a.len().min(b.len());
                let mut i = 0;
                while i + INLINE_WORDS <= n {
                    let ca: &[u64; INLINE_WORDS] = a[i..i + INLINE_WORDS].try_into().unwrap();
                    let cb: &[u64; INLINE_WORDS] = b[i..i + INLINE_WORDS].try_into().unwrap();
                    if inline_overlaps(ca, cb) {
                        return true;
                    }
                    i += INLINE_WORDS;
                }
                for k in i..n {
                    if (a[k] & b[k]) != 0 {
                        return true;
                    }
                }
                false
            }
        }
    }

    /// Побитовое И (`a & b`).
    #[inline]
    pub fn and(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => Self(BitsRepr::Inline(inline_and(a, b))),
            (BitsRepr::Inline(a), BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Inline(a)) => {
                Self(BitsRepr::Inline(inline_and(a, first_inline_words(w))))
            }
            (BitsRepr::Inline(a), BitsRepr::Sparse { len, bits })
            | (BitsRepr::Sparse { len, bits }, BitsRepr::Inline(a)) => {
                let mut out = [0u64; INLINE_WORDS];
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi >= INLINE_BITS {
                        break;
                    }
                    if inline_get(a, bi) {
                        out[bi >> 6] |= 1u64 << (bi & 63);
                    }
                }
                Self(BitsRepr::Inline(out))
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Sparse { len, bits }) => {
                let mut out = [0u16; SPARSE_CAP];
                let mut n = 0usize;
                for &b in &bits[..*len as usize] {
                    if words_get(w, b as usize) {
                        out[n] = b;
                        n += 1;
                    }
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                let sa = &ba[..*la as usize];
                let sb = &bb[..*lb as usize];
                let mut out = [0u16; SPARSE_CAP];
                let (mut i, mut j, mut n) = (0, 0, 0);
                while i < sa.len() && j < sb.len() {
                    match sa[i].cmp(&sb[j]) {
                        Ordering::Equal => {
                            out[n] = sa[i];
                            n += 1;
                            i += 1;
                            j += 1;
                        }
                        Ordering::Less => i += 1,
                        Ordering::Greater => j += 1,
                    }
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => {
                let n = a.len().min(b.len());
                let mut out = vec![0u64; n];
                let mut i = 0;
                while i + INLINE_WORDS <= n {
                    let ca: &[u64; INLINE_WORDS] = a[i..i + INLINE_WORDS].try_into().unwrap();
                    let cb: &[u64; INLINE_WORDS] = b[i..i + INLINE_WORDS].try_into().unwrap();
                    out[i..i + INLINE_WORDS].copy_from_slice(&inline_and(ca, cb));
                    i += INLINE_WORDS;
                }
                for k in i..n {
                    out[k] = a[k] & b[k];
                }
                Self::from_words(out)
            }
        }
    }

    /// Побитовое ИЛИ (`a | b`).
    #[inline]
    pub fn or(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => Self(BitsRepr::Inline(inline_or(a, b))),
            (BitsRepr::Inline(a), BitsRepr::Sparse { len, bits })
            | (BitsRepr::Sparse { len, bits }, BitsRepr::Inline(a)) => {
                let s = &bits[..*len as usize];
                if !inline_any(a) {
                    return Self(BitsRepr::Sparse {
                        len: *len,
                        bits: *bits,
                    });
                }
                let ic = inline_count(a);
                if ic + s.len() <= SPARSE_CAP {
                    let mut ia = [0u16; SPARSE_CAP];
                    let na = inline_extract_u16(a, &mut ia);
                    let mut out = [0u16; SPARSE_CAP];
                    let n = merge_or_u16(&ia[..na], s, &mut out);
                    return Self::from_sorted_unique_u16(&out[..n]);
                }
                let max_b = s[s.len() - 1] as usize;
                let mut words = vec![0u64; (max_b >> 6) + 1];
                words[..INLINE_WORDS].copy_from_slice(a);
                for &b in s {
                    let bi = b as usize;
                    words[bi >> 6] |= 1u64 << (bi & 63);
                }
                Self::from_words(words)
            }
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                let sa = &ba[..*la as usize];
                let sb = &bb[..*lb as usize];
                let mut out = [0u16; SPARSE_CAP * 2];
                let n = merge_or_u16(sa, sb, &mut out);
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Inline(a), BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Inline(a)) => {
                let mut out = w.to_vec();
                out[..INLINE_WORDS].copy_from_slice(&inline_or(a, first_inline_words(w)));
                Self(BitsRepr::Dense(Arc::from(out)))
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Sparse { len, bits }) => {
                let s = &bits[..*len as usize];
                let max_w = ((s[s.len() - 1] as usize) >> 6) + 1;
                let mut out = Vec::with_capacity(w.len().max(max_w));
                out.extend_from_slice(w);
                if max_w > out.len() {
                    out.resize(max_w, 0);
                }
                for &b in s {
                    let bi = b as usize;
                    out[bi >> 6] |= 1u64 << (bi & 63);
                }
                Self(BitsRepr::Dense(Arc::from(out)))
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => {
                let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
                let mut out = long.to_vec();
                let n = short.len();
                let mut i = 0;
                while i + INLINE_WORDS <= n {
                    let ca: &[u64; INLINE_WORDS] = long[i..i + INLINE_WORDS].try_into().unwrap();
                    let cb: &[u64; INLINE_WORDS] = short[i..i + INLINE_WORDS].try_into().unwrap();
                    out[i..i + INLINE_WORDS].copy_from_slice(&inline_or(ca, cb));
                    i += INLINE_WORDS;
                }
                for k in i..n {
                    out[k] = long[k] | short[k];
                }
                Self(BitsRepr::Dense(Arc::from(out)))
            }
        }
    }

    /// Побитовое исключающее ИЛИ (`a ^ b`).
    #[inline]
    pub fn xor(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => Self(BitsRepr::Inline(inline_xor(a, b))),
            (BitsRepr::Inline(a), BitsRepr::Sparse { len, bits })
            | (BitsRepr::Sparse { len, bits }, BitsRepr::Inline(a)) => {
                let s = &bits[..*len as usize];
                let ic = inline_count(a);
                if ic + s.len() <= SPARSE_CAP {
                    let mut ia = [0u16; SPARSE_CAP];
                    let na = inline_extract_u16(a, &mut ia);
                    let mut out = [0u16; SPARSE_CAP];
                    let n = merge_xor_u16(&ia[..na], s, &mut out);
                    return Self::from_sorted_unique_u16(&out[..n]);
                }
                let max_b = s[s.len() - 1] as usize;
                let mut words = vec![0u64; (max_b >> 6) + 1];
                words[..INLINE_WORDS].copy_from_slice(a);
                for &b in s {
                    let bi = b as usize;
                    words[bi >> 6] ^= 1u64 << (bi & 63);
                }
                Self::from_words(words)
            }
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                let sa = &ba[..*la as usize];
                let sb = &bb[..*lb as usize];
                let mut out = [0u16; SPARSE_CAP * 2];
                let n = merge_xor_u16(sa, sb, &mut out);
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Inline(a), BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Inline(a)) => {
                let mut out = w.to_vec();
                out[..INLINE_WORDS].copy_from_slice(&inline_xor(a, first_inline_words(w)));
                Self::from_words(out)
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w))
            | (BitsRepr::Dense(w), BitsRepr::Sparse { len, bits }) => {
                let s = &bits[..*len as usize];
                let max_w = ((s[s.len() - 1] as usize) >> 6) + 1;
                let mut out = Vec::with_capacity(w.len().max(max_w));
                out.extend_from_slice(w);
                if max_w > out.len() {
                    out.resize(max_w, 0);
                }
                for &b in s {
                    let bi = b as usize;
                    out[bi >> 6] ^= 1u64 << (bi & 63);
                }
                Self::from_words(out)
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => {
                let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
                let mut out = long.to_vec();
                let n = short.len();
                let mut i = 0;
                while i + INLINE_WORDS <= n {
                    let ca: &[u64; INLINE_WORDS] = long[i..i + INLINE_WORDS].try_into().unwrap();
                    let cb: &[u64; INLINE_WORDS] = short[i..i + INLINE_WORDS].try_into().unwrap();
                    out[i..i + INLINE_WORDS].copy_from_slice(&inline_xor(ca, cb));
                    i += INLINE_WORDS;
                }
                for k in i..n {
                    out[k] = long[k] ^ short[k];
                }
                Self::from_words(out)
            }
        }
    }

    /// Разность множеств `a & !b` (в `aoclang` — оператор `a -- b`).
    #[inline]
    pub fn and_not(&self, other: &Self) -> Self {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => {
                Self(BitsRepr::Inline(inline_and_not(a, b)))
            }
            (BitsRepr::Inline(a), BitsRepr::Dense(w)) => {
                Self(BitsRepr::Inline(inline_and_not(a, first_inline_words(w))))
            }
            (BitsRepr::Inline(a), BitsRepr::Sparse { len, bits }) => {
                let mut out = *a;
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi >= INLINE_BITS {
                        break;
                    }
                    out[bi >> 6] &= !(1u64 << (bi & 63));
                }
                Self(BitsRepr::Inline(out))
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Inline(b)) => {
                let mut out = [0u16; SPARSE_CAP];
                let mut n = 0usize;
                for &x in &bits[..*len as usize] {
                    let xi = x as usize;
                    if xi >= INLINE_BITS || !inline_get(b, xi) {
                        out[n] = x;
                        n += 1;
                    }
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w)) => {
                let mut out = [0u16; SPARSE_CAP];
                let mut n = 0usize;
                for &x in &bits[..*len as usize] {
                    if !words_get(w, x as usize) {
                        out[n] = x;
                        n += 1;
                    }
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                let sa = &ba[..*la as usize];
                let sb = &bb[..*lb as usize];
                let mut out = [0u16; SPARSE_CAP];
                let (mut i, mut j, mut n) = (0, 0, 0);
                while i < sa.len() && j < sb.len() {
                    match sa[i].cmp(&sb[j]) {
                        Ordering::Less => {
                            out[n] = sa[i];
                            n += 1;
                            i += 1;
                        }
                        Ordering::Equal => {
                            i += 1;
                            j += 1;
                        }
                        Ordering::Greater => j += 1,
                    }
                }
                while i < sa.len() {
                    out[n] = sa[i];
                    n += 1;
                    i += 1;
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            (BitsRepr::Dense(w), BitsRepr::Inline(b)) => {
                let mut out = w.to_vec();
                out[..INLINE_WORDS].copy_from_slice(&inline_and_not(first_inline_words(w), b));
                Self::from_words(out)
            }
            (BitsRepr::Dense(w), BitsRepr::Sparse { len, bits }) => {
                let mut out = w.to_vec();
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    let wi = bi >> 6;
                    if wi < out.len() {
                        out[wi] &= !(1u64 << (bi & 63));
                    }
                }
                Self::from_words(out)
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => {
                let mut out = a.to_vec();
                let n = a.len().min(b.len());
                let mut i = 0;
                while i + INLINE_WORDS <= n {
                    let ca: &[u64; INLINE_WORDS] = a[i..i + INLINE_WORDS].try_into().unwrap();
                    let cb: &[u64; INLINE_WORDS] = b[i..i + INLINE_WORDS].try_into().unwrap();
                    out[i..i + INLINE_WORDS].copy_from_slice(&inline_and_not(ca, cb));
                    i += INLINE_WORDS;
                }
                for k in i..n {
                    out[k] = a[k] & !b[k];
                }
                Self::from_words(out)
            }
        }
    }

    /// Дополнение битборда внутри диапазона `0..width` (`{0..width} \ self`).
    pub fn invert(&self, width: i64, line: u32) -> Self {
        let n = Self::try_check_invert_width(width).unwrap_or_else(|msg| aoc_panic(line, msg));
        if n == 0 {
            return Self::ZERO;
        }
        let full_words = n >> 6;
        let rem_bits = n & 63;
        let total_words = full_words + usize::from(rem_bits != 0);
        let tail_mask = if rem_bits == 0 {
            u64::MAX
        } else {
            (1u64 << rem_bits) - 1
        };

        if total_words <= INLINE_WORDS {
            let mut mask = [0u64; INLINE_WORDS];
            for slot in mask.iter_mut().take(full_words) {
                *slot = u64::MAX;
            }
            if rem_bits != 0 {
                mask[full_words] = tail_mask;
            }
            return Self(BitsRepr::Inline(mask)).and_not(self);
        }

        let cap = crate::rt::try_check_alloc::<u64>(total_words as u128, 0, "Bits.invert")
            .unwrap_or_else(|msg| aoc_panic(line, msg));
        let mut out = crate::rt::try_vec_with_capacity::<u64>(cap, "Bits.invert")
            .unwrap_or_else(|msg| aoc_panic(line, msg));
        out.resize(total_words, u64::MAX);
        if rem_bits != 0 {
            out[full_words] = tail_mask;
        }
        match &self.0 {
            BitsRepr::Inline(a) => {
                out[..INLINE_WORDS].copy_from_slice(&inline_and_not(&[u64::MAX; INLINE_WORDS], a));
            }
            BitsRepr::Sparse { len, bits } => {
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi < n {
                        out[bi >> 6] &= !(1u64 << (bi & 63));
                    }
                }
            }
            BitsRepr::Dense(w) => {
                let lim = total_words.min(w.len());
                for k in 0..lim {
                    out[k] &= !w[k];
                }
            }
        }
        Self::from_words(out)
    }

    /// Сдвиг всех битов влево (`i -> i + shift`, без обрезки по ширине).
    #[inline]
    pub fn shl(&self, shift: i64, line: u32) -> Self {
        if shift < 0 {
            aoc_panic(
                line,
                format!("сдвиг Bits влево не может быть отрицательным: {shift}"),
            );
        }
        if shift == 0 {
            return self.clone();
        }
        match &self.0 {
            BitsRepr::Inline(a) => {
                let Some(hi) = inline_highest(a) else {
                    return Self::ZERO;
                };
                let (new_hi, s) =
                    Self::try_shl_bounds(hi, shift).unwrap_or_else(|msg| aoc_panic(line, msg));
                if new_hi < INLINE_BITS {
                    return Self(BitsRepr::Inline(inline_shl_within_512(a, s)));
                }
                if new_hi <= SPARSE_MAX_BIT {
                    let c = inline_count(a);
                    if c <= SPARSE_CAP {
                        let mut bits = [0u16; SPARSE_CAP];
                        let n = inline_extract_u16(a, &mut bits);
                        let su = s as u16;
                        for b in &mut bits[..n] {
                            *b += su;
                        }
                        return Self(BitsRepr::Sparse { len: n as u8, bits });
                    }
                }
                shift_words_left(a, new_hi, s)
            }
            BitsRepr::Sparse { len, bits } => {
                let n = *len as usize;
                let max_b = bits[n - 1] as usize;
                let (new_hi, s) =
                    Self::try_shl_bounds(max_b, shift).unwrap_or_else(|msg| aoc_panic(line, msg));
                if new_hi <= SPARSE_MAX_BIT {
                    let mut out = [0u16; SPARSE_CAP];
                    let su = s as u16;
                    for i in 0..n {
                        out[i] = bits[i] + su;
                    }
                    return Self(BitsRepr::Sparse {
                        len: *len,
                        bits: out,
                    });
                }
                let mut words = vec![0u64; (new_hi >> 6) + 1];
                for &b in &bits[..n] {
                    let bi = b as usize + s;
                    words[bi >> 6] |= 1u64 << (bi & 63);
                }
                Self(BitsRepr::Dense(Arc::from(words)))
            }
            BitsRepr::Dense(words) => {
                let last_idx = words.len() - 1;
                let hi = (last_idx << 6) + (63 - words[last_idx].leading_zeros() as usize);
                let (new_hi, s) =
                    Self::try_shl_bounds(hi, shift).unwrap_or_else(|msg| aoc_panic(line, msg));
                shift_words_left(words, new_hi, s)
            }
        }
    }

    /// Логический сдвиг всех битов вправо (`i -> i - shift`; биты `< shift` отбрасываются).
    #[inline]
    pub fn shr(&self, shift: i64, line: u32) -> Self {
        if shift < 0 {
            aoc_panic(
                line,
                format!("сдвиг Bits вправо не может быть отрицательным: {shift}"),
            );
        }
        let Ok(s) = usize::try_from(shift) else {
            return Self::ZERO;
        };
        if s == 0 {
            return self.clone();
        }
        match &self.0 {
            BitsRepr::Inline(a) => Self(BitsRepr::Inline(inline_shr_within_512(a, s))),
            BitsRepr::Sparse { len, bits } => {
                let mut out = [0u16; SPARSE_CAP];
                let mut n = 0usize;
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi >= s {
                        out[n] = (bi - s) as u16;
                        n += 1;
                    }
                }
                Self::from_sorted_unique_u16(&out[..n])
            }
            BitsRepr::Dense(words) => {
                let word_shift = s >> 6;
                if word_shift >= words.len() {
                    return Self::ZERO;
                }
                let bit_shift = s & 63;
                let out_len = words.len() - word_shift;
                let mut out = vec![0u64; out_len];
                if bit_shift == 0 {
                    out.copy_from_slice(&words[word_shift..]);
                } else {
                    let inv = 64 - bit_shift;
                    for (i, dst) in out.iter_mut().enumerate() {
                        let src = i + word_shift;
                        let mut val = words[src] >> bit_shift;
                        if src + 1 < words.len() {
                            val |= words[src + 1] << inv;
                        }
                        *dst = val;
                    }
                }
                Self::from_words(out)
            }
        }
    }

    /// Слитый условный сдвиг влево: эквивалент `((self & mask) << shift) | (self -- mask)`
    /// за один проход без промежуточных битбордов.
    #[inline]
    pub fn shift_masked_left(&self, mask: &Self, shift: i64, line: u32) -> Self {
        if shift < 0 {
            aoc_panic(
                line,
                format!("сдвиг Bits влево не может быть отрицательным: {shift}"),
            );
        }
        if shift == 0 {
            return self.clone();
        }
        if shift > MAX_BIT_INDEX as i64 {
            return self.shift_masked_left_slow(mask, shift, line);
        }
        let s = usize::try_from(shift).expect("0 < shift <= MAX_BIT_INDEX");
        match (&self.0, &mask.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(m)) => {
                let moving = inline_and(a, m);
                let Some(hi) = inline_highest(&moving) else {
                    return self.clone();
                };
                if hi.saturating_add(s) < INLINE_BITS {
                    let stay = inline_and_not(a, m);
                    let shifted = inline_shl_within_512(&moving, s);
                    return Self(BitsRepr::Inline(inline_or(&shifted, &stay)));
                }
                self.shift_masked_left_slow(mask, shift, line)
            }
            (BitsRepr::Inline(a), BitsRepr::Dense(w)) => {
                let m = first_inline_words(w);
                let moving = inline_and(a, m);
                let Some(hi) = inline_highest(&moving) else {
                    return self.clone();
                };
                if hi.saturating_add(s) < INLINE_BITS {
                    let stay = inline_and_not(a, m);
                    let shifted = inline_shl_within_512(&moving, s);
                    return Self(BitsRepr::Inline(inline_or(&shifted, &stay)));
                }
                self.shift_masked_left_slow(mask, shift, line)
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w)) => {
                let n = *len as usize;
                let mut out = [0u16; SPARSE_CAP];
                let mut sorted = true;
                let mut prev = 0u16;
                for (idx, &raw) in bits[..n].iter().enumerate() {
                    let bi = raw as usize;
                    let next_bi = if words_get(w, bi) {
                        let Some(v) = bi.checked_add(s) else {
                            return self.shift_masked_left_slow(mask, shift, line);
                        };
                        if v > SPARSE_MAX_BIT {
                            return self.shift_masked_left_slow(mask, shift, line);
                        }
                        v
                    } else {
                        bi
                    };
                    let v = next_bi as u16;
                    if idx > 0 && v <= prev {
                        sorted = false;
                    }
                    prev = v;
                    out[idx] = v;
                }
                let out_len = if sorted {
                    n
                } else {
                    let deduped = sort_dedup_small_u16(&mut out[..n]);
                    out[deduped..].fill(0);
                    deduped
                };
                if out_len == 0 {
                    return Self::ZERO;
                }
                if (out[out_len - 1] as usize) < INLINE_BITS {
                    return Self::from_sorted_unique_u16(&out[..out_len]);
                }
                debug_assert!(out[out_len..].iter().all(|&x| x == 0));
                Self(BitsRepr::Sparse {
                    len: out_len as u8,
                    bits: out,
                })
            }
            _ => self.shift_masked_left_slow(mask, shift, line),
        }
    }

    #[cold]
    #[inline(never)]
    fn shift_masked_left_slow(&self, mask: &Self, shift: i64, line: u32) -> Self {
        self.and(mask).shl(shift, line).or(&self.and_not(mask))
    }

    /// Слитый условный сдвиг вправо: эквивалент `((self & mask) >> shift) | (self -- mask)`
    /// за один проход без промежуточных битбордов.
    #[inline]
    pub fn shift_masked_right(&self, mask: &Self, shift: i64, line: u32) -> Self {
        if shift < 0 {
            aoc_panic(
                line,
                format!("сдвиг Bits вправо не может быть отрицательным: {shift}"),
            );
        }
        let Ok(s) = usize::try_from(shift) else {
            return self.and_not(mask);
        };
        if s == 0 {
            return self.clone();
        }
        match (&self.0, &mask.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(m)) => {
                let moving = inline_and(a, m);
                let stay = inline_and_not(a, m);
                let shifted = inline_shr_within_512(&moving, s);
                Self(BitsRepr::Inline(inline_or(&shifted, &stay)))
            }
            (BitsRepr::Inline(a), BitsRepr::Dense(w)) => {
                let m = first_inline_words(w);
                let moving = inline_and(a, m);
                let stay = inline_and_not(a, m);
                let shifted = inline_shr_within_512(&moving, s);
                Self(BitsRepr::Inline(inline_or(&shifted, &stay)))
            }
            (BitsRepr::Sparse { len, bits }, BitsRepr::Dense(w)) => {
                let n = *len as usize;
                let mut out = [0u16; SPARSE_CAP];
                let mut out_len = 0usize;
                let mut sorted = true;
                let mut prev = 0u16;
                for &raw in &bits[..n] {
                    let bi = raw as usize;
                    let next_bi = if words_get(w, bi) {
                        if bi < s {
                            continue;
                        }
                        bi - s
                    } else {
                        bi
                    };
                    let v = next_bi as u16;
                    if out_len > 0 && v <= prev {
                        sorted = false;
                    }
                    prev = v;
                    out[out_len] = v;
                    out_len += 1;
                }
                if !sorted {
                    out_len = sort_dedup_small_u16(&mut out[..out_len]);
                    out[out_len..].fill(0);
                }
                if out_len == 0 {
                    return Self::ZERO;
                }
                if (out[out_len - 1] as usize) < INLINE_BITS {
                    return Self::from_sorted_unique_u16(&out[..out_len]);
                }
                debug_assert!(out[out_len..].iter().all(|&x| x == 0));
                Self(BitsRepr::Sparse {
                    len: out_len as u8,
                    bits: out,
                })
            }
            _ => self.shift_masked_right_slow(mask, shift, line),
        }
    }

    #[cold]
    #[inline(never)]
    fn shift_masked_right_slow(&self, mask: &Self, shift: i64, line: u32) -> Self {
        self.and(mask).shr(shift, line).or(&self.and_not(mask))
    }

    /// Индекс минимального установленного бита (`None`, если пусто).
    #[inline]
    pub fn first(&self) -> Option<i64> {
        match &self.0 {
            BitsRepr::Inline(a) => {
                for (i, &w) in a.iter().enumerate() {
                    if w != 0 {
                        return Some(((i << 6) + w.trailing_zeros() as usize) as i64);
                    }
                }
                None
            }
            BitsRepr::Sparse { bits, .. } => Some(i64::from(bits[0])),
            BitsRepr::Dense(words) => {
                for (i, &w) in words.iter().enumerate() {
                    if w != 0 {
                        return Some(((i << 6) + w.trailing_zeros() as usize) as i64);
                    }
                }
                None
            }
        }
    }

    /// Индекс максимального установленного бита (`None`, если пусто).
    #[inline]
    pub fn last(&self) -> Option<i64> {
        match &self.0 {
            BitsRepr::Inline(a) => inline_highest(a).map(|b| b as i64),
            BitsRepr::Sparse { len, bits } => Some(i64::from(bits[*len as usize - 1])),
            BitsRepr::Dense(words) => {
                let last_idx = words.len() - 1;
                Some(((last_idx << 6) + (63 - words[last_idx].leading_zeros() as usize)) as i64)
            }
        }
    }

    /// Список всех установленных битов по возрастанию с проверкой лимита памяти.
    pub fn bits_at(&self, line: u32) -> Vec<i64> {
        let cnt = self.count() as u128;
        let cap = crate::rt::try_check_alloc::<i64>(cnt, 0, "Bits.bits")
            .unwrap_or_else(|msg| aoc_panic(line, msg));
        let mut out = crate::rt::try_vec_with_capacity::<i64>(cap, "Bits.bits")
            .unwrap_or_else(|msg| aoc_panic(line, msg));
        match &self.0 {
            BitsRepr::Inline(a) => {
                for (wi, &word_init) in a.iter().enumerate() {
                    let mut word = word_init;
                    let base = (wi << 6) as i64;
                    while word != 0 {
                        out.push(base + i64::from(word.trailing_zeros()));
                        word &= word - 1;
                    }
                }
            }
            BitsRepr::Sparse { len, bits } => {
                for &b in &bits[..*len as usize] {
                    out.push(i64::from(b));
                }
            }
            BitsRepr::Dense(words) => {
                for (wi, &word_init) in words.iter().enumerate() {
                    let mut word = word_init;
                    let base = (wi << 6) as i64;
                    while word != 0 {
                        out.push(base + i64::from(word.trailing_zeros()));
                        word &= word - 1;
                    }
                }
            }
        }
        out
    }

    /// Список всех установленных битов по возрастанию.
    pub fn bits(&self) -> Vec<i64> {
        self.bits_at(0)
    }

    /// Максимум `weights[i]` по всем установленным битам `i` (`0`, если пусто).
    #[inline]
    pub fn max_at(&self, weights: &[i64], line: u32) -> i64 {
        let len = weights.len();
        let mut best = i64::MIN;
        let mut any = false;
        match &self.0 {
            BitsRepr::Inline(a) => {
                for (wi, &word_init) in a.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.max_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        let v = weights[idx];
                        if !any || v > best {
                            best = v;
                            any = true;
                        }
                        word &= word - 1;
                    }
                }
            }
            BitsRepr::Sparse { len: slen, bits } => {
                for &b in &bits[..*slen as usize] {
                    let idx = b as usize;
                    if idx >= len {
                        aoc_panic(
                            line,
                            format!("Bits.max_at: индекс бита {idx} вне списка длины {len}"),
                        );
                    }
                    let v = weights[idx];
                    if !any || v > best {
                        best = v;
                        any = true;
                    }
                }
            }
            BitsRepr::Dense(words) => {
                for (wi, &word_init) in words.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.max_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        let v = weights[idx];
                        if !any || v > best {
                            best = v;
                            any = true;
                        }
                        word &= word - 1;
                    }
                }
            }
        }
        if any { best } else { 0 }
    }

    /// Минимум `weights[i]` по всем установленным битам `i` (`0`, если пусто).
    #[inline]
    pub fn min_at(&self, weights: &[i64], line: u32) -> i64 {
        let len = weights.len();
        let mut best = i64::MAX;
        let mut any = false;
        match &self.0 {
            BitsRepr::Inline(a) => {
                for (wi, &word_init) in a.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.min_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        let v = weights[idx];
                        if !any || v < best {
                            best = v;
                            any = true;
                        }
                        word &= word - 1;
                    }
                }
            }
            BitsRepr::Sparse { len: slen, bits } => {
                for &b in &bits[..*slen as usize] {
                    let idx = b as usize;
                    if idx >= len {
                        aoc_panic(
                            line,
                            format!("Bits.min_at: индекс бита {idx} вне списка длины {len}"),
                        );
                    }
                    let v = weights[idx];
                    if !any || v < best {
                        best = v;
                        any = true;
                    }
                }
            }
            BitsRepr::Dense(words) => {
                for (wi, &word_init) in words.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.min_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        let v = weights[idx];
                        if !any || v < best {
                            best = v;
                            any = true;
                        }
                        word &= word - 1;
                    }
                }
            }
        }
        if any { best } else { 0 }
    }

    /// Сумма `weights[i]` по всем установленным битам `i`.
    #[inline]
    pub fn sum_at(&self, weights: &[i64], line: u32) -> i64 {
        let len = weights.len();
        let mut total = 0i64;
        match &self.0 {
            BitsRepr::Inline(a) => {
                for (wi, &word_init) in a.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.sum_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        total = total.wrapping_add(weights[idx]);
                        word &= word - 1;
                    }
                }
            }
            BitsRepr::Sparse { len: slen, bits } => {
                for &b in &bits[..*slen as usize] {
                    let idx = b as usize;
                    if idx >= len {
                        aoc_panic(
                            line,
                            format!("Bits.sum_at: индекс бита {idx} вне списка длины {len}"),
                        );
                    }
                    total = total.wrapping_add(weights[idx]);
                }
            }
            BitsRepr::Dense(words) => {
                for (wi, &word_init) in words.iter().enumerate() {
                    let mut word = word_init;
                    let base = wi << 6;
                    while word != 0 {
                        let idx = base + word.trailing_zeros() as usize;
                        if idx >= len {
                            aoc_panic(
                                line,
                                format!("Bits.sum_at: индекс бита {idx} вне списка длины {len}"),
                            );
                        }
                        total = total.wrapping_add(weights[idx]);
                        word &= word - 1;
                    }
                }
            }
        }
        total
    }
}

#[inline]
fn sort_dedup_small_u16(slice: &mut [u16]) -> usize {
    let n = slice.len();
    if n <= 1 {
        return n;
    }
    // Insertion sort оптимален для n <= 31 (типично 2..4 элемента)
    for i in 1..n {
        let key = slice[i];
        let mut j = i;
        while j > 0 && slice[j - 1] > key {
            slice[j] = slice[j - 1];
            j -= 1;
        }
        slice[j] = key;
    }
    let mut out = 1usize;
    for i in 1..n {
        if slice[i] != slice[out - 1] {
            slice[out] = slice[i];
            out += 1;
        }
    }
    out
}

#[inline]
fn merge_or_u16(a: &[u16], b: &[u16], out: &mut [u16]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => {
                out[n] = a[i];
                n += 1;
                i += 1;
            }
            Ordering::Greater => {
                out[n] = b[j];
                n += 1;
                j += 1;
            }
            Ordering::Equal => {
                out[n] = a[i];
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    while i < a.len() {
        out[n] = a[i];
        n += 1;
        i += 1;
    }
    while j < b.len() {
        out[n] = b[j];
        n += 1;
        j += 1;
    }
    n
}

#[inline]
fn merge_xor_u16(a: &[u16], b: &[u16], out: &mut [u16]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => {
                out[n] = a[i];
                n += 1;
                i += 1;
            }
            Ordering::Greater => {
                out[n] = b[j];
                n += 1;
                j += 1;
            }
            Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    while i < a.len() {
        out[n] = a[i];
        n += 1;
        i += 1;
    }
    while j < b.len() {
        out[n] = b[j];
        n += 1;
        j += 1;
    }
    n
}

fn shift_words_left(words: &[u64], new_hi: usize, shift: usize) -> Bits {
    let out_len = (new_hi >> 6) + 1;
    let word_shift = shift >> 6;
    let bit_shift = shift & 63;
    let mut out = vec![0u64; out_len];
    if bit_shift == 0 {
        for (i, &w) in words.iter().enumerate() {
            if w != 0 {
                out[i + word_shift] = w;
            }
        }
    } else {
        let inv = 64 - bit_shift;
        for (i, &w) in words.iter().enumerate() {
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
    Bits::from_words(out)
}

// ---------- Канонические Eq / Hash / Ord / Debug / Show / Ops ----------

impl PartialEq for Bits {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (BitsRepr::Inline(a), BitsRepr::Inline(b)) => a == b,
            (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) => {
                la == lb && ba[..*la as usize] == bb[..*lb as usize]
            }
            (BitsRepr::Dense(a), BitsRepr::Dense(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        }
    }
}

impl Eq for Bits {}

impl Hash for Bits {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &self.0 {
            BitsRepr::Inline(a) => {
                for &w in a {
                    state.write_u64(w);
                }
            }
            BitsRepr::Sparse { len, bits } => {
                let n = *len as usize;
                let s = &bits[..n];
                let mut i = 0;
                while i + 4 <= n {
                    let word = u64::from(s[i])
                        | (u64::from(s[i + 1]) << 16)
                        | (u64::from(s[i + 2]) << 32)
                        | (u64::from(s[i + 3]) << 48);
                    state.write_u64(word);
                    i += 4;
                }
                if i < n {
                    let mut tail = 0u64;
                    let mut shift = 0u32;
                    while i < n {
                        tail |= u64::from(s[i]) << shift;
                        shift += 16;
                        i += 1;
                    }
                    state.write_u64(tail);
                }
                state.write_u64(u64::from(*len) | (1u64 << 56));
            }
            BitsRepr::Dense(words) => {
                state.write_u64((words.len() as u64) | (2u64 << 56));
                for &w in words.iter() {
                    state.write_u64(w);
                }
            }
        }
    }
}

impl Bits {
    /// Возвращает `wi`-е 64-битное слово (используется для точного численного `Ord`).
    #[inline]
    fn word_len(&self) -> usize {
        match &self.0 {
            BitsRepr::Inline(a) => {
                for i in (0..INLINE_WORDS).rev() {
                    if a[i] != 0 {
                        return i + 1;
                    }
                }
                0
            }
            BitsRepr::Sparse { len, bits } => ((bits[*len as usize - 1] as usize) >> 6) + 1,
            BitsRepr::Dense(words) => words.len(),
        }
    }

    #[inline]
    fn word_at(&self, wi: usize) -> u64 {
        match &self.0 {
            BitsRepr::Inline(a) => *a.get(wi).unwrap_or(&0),
            BitsRepr::Sparse { len, bits } => {
                let lo = wi << 6;
                let hi = lo + 64;
                let mut acc = 0u64;
                for &b in &bits[..*len as usize] {
                    let bi = b as usize;
                    if bi >= hi {
                        break;
                    }
                    if bi >= lo {
                        acc |= 1u64 << (bi - lo);
                    }
                }
                acc
            }
            BitsRepr::Dense(words) => *words.get(wi).unwrap_or(&0),
        }
    }
}

impl Ord for Bits {
    fn cmp(&self, other: &Self) -> Ordering {
        if let (BitsRepr::Inline(a), BitsRepr::Inline(b)) = (&self.0, &other.0) {
            for i in (0..INLINE_WORDS).rev() {
                match a[i].cmp(&b[i]) {
                    Ordering::Equal => {}
                    ord => return ord,
                }
            }
            return Ordering::Equal;
        }
        if let (BitsRepr::Sparse { len: la, bits: ba }, BitsRepr::Sparse { len: lb, bits: bb }) =
            (&self.0, &other.0)
        {
            let sa = &ba[..*la as usize];
            let sb = &bb[..*lb as usize];
            for (&x, &y) in sa.iter().rev().zip(sb.iter().rev()) {
                match x.cmp(&y) {
                    Ordering::Equal => {}
                    ord => return ord,
                }
            }
            return sa.len().cmp(&sb.len());
        }
        let na = self.word_len();
        let nb = other.word_len();
        match na.cmp(&nb) {
            Ordering::Equal => {
                for wi in (0..na).rev() {
                    match self.word_at(wi).cmp(&other.word_at(wi)) {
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
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl BitAnd for Bits {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        self.and(&rhs)
    }
}

impl BitAnd for &Bits {
    type Output = Bits;
    #[inline]
    fn bitand(self, rhs: Self) -> Bits {
        self.and(rhs)
    }
}

impl BitOr for Bits {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        self.or(&rhs)
    }
}

impl BitOr for &Bits {
    type Output = Bits;
    #[inline]
    fn bitor(self, rhs: Self) -> Bits {
        self.or(rhs)
    }
}

impl BitXor for Bits {
    type Output = Self;
    #[inline]
    fn bitxor(self, rhs: Self) -> Self {
        self.xor(&rhs)
    }
}

impl BitXor for &Bits {
    type Output = Bits;
    #[inline]
    fn bitxor(self, rhs: Self) -> Bits {
        self.xor(rhs)
    }
}

impl fmt::Debug for Bits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Bits(")?;
        f.debug_list().entries(self.bits()).finish()?;
        f.write_str(")")
    }
}

impl Show for Bits {
    fn show(&self, out: &mut String) {
        use std::fmt::Write as _;
        let _ = write!(out, "{self:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;

    fn hash_of(b: &Bits) -> u64 {
        let mut h = DefaultHasher::new();
        b.hash(&mut h);
        h.finish()
    }

    #[test]
    fn inline_sparse_dense_canonical_parity_and_shifts() {
        // Inline (< 512)
        let a = Bits::from_slice(&[0, 63, 64, 127, 511], 1);
        assert!(matches!(a.0, BitsRepr::Inline(_)));
        assert_eq!(a.count(), 5);
        assert_eq!(a.first(), Some(0));
        assert_eq!(a.last(), Some(511));
        assert_eq!(a.bits(), vec![0, 63, 64, 127, 511]);

        // Сдвиг влево из Inline в Sparse (без обрезки!)
        let moved = a.shl(100, 1);
        assert!(matches!(moved.0, BitsRepr::Sparse { .. }));
        assert_eq!(moved.bits(), vec![100, 163, 164, 227, 611]);
        // Обратный сдвиг вправо возвращает канонический Inline с тем же Eq и Hash
        let back = moved.shr(100, 1);
        assert!(matches!(back.0, BitsRepr::Inline(_)));
        assert_eq!(back, a);
        assert_eq!(hash_of(&back), hash_of(&a));

        // Большая плотная маска (4753 бита, как Day 10 Region 5)
        let open_indices: Vec<i64> = (0..4753).filter(|i| i % 2 == 0).collect();
        let open = Bits::from_slice(&open_indices, 1);
        assert!(matches!(open.0, BitsRepr::Dense(_)));

        let w = 97i64;
        let can_u = open.and(&open.shl(w, 1));
        let robots = Bits::from_slice(&[194, 4500], 1);
        assert!(matches!(robots.0, BitsRepr::Sparse { .. }));
        let next = robots.and(&can_u).shr(w, 1).or(&robots.and_not(&can_u));
        // 194 - 97 = 97 (нечётно => не в open => робот 194 остаётся на 194; 4500 - 97 = 4403 нечётно => остаётся)
        assert_eq!(next, robots);

        // Сдвиг с w=98 (чётно): оба робота двигаются вверх на 98
        let can_u2 = open.and(&open.shl(98, 1));
        let next2 = robots.and(&can_u2).shr(98, 1).or(&robots.and_not(&can_u2));
        assert_eq!(next2.bits(), vec![96, 4402]);

        // Эквивалентность Dense -> Sparse после фильтрации и invert(width)
        let inv = Bits::from_slice(&[1, 3, 5], 1).invert(6, 1);
        assert_eq!(inv.bits(), vec![0, 2, 4]);

        // max_at / min_at / sum_at на Sparse и Inline
        let weights: Vec<i64> = (0..5000).map(|i| i * 3).collect();
        assert_eq!(robots.max_at(&weights, 1), 4500 * 3);
        assert_eq!(robots.min_at(&weights, 1), 194 * 3);
        assert_eq!(robots.sum_at(&weights, 1), (194 + 4500) * 3);

        // Порядок Ord совпадает между Sparse и Dense
        let big_sparse = Bits::from_slice(&[1000], 1);
        let big_dense = Bits::from_slice(&(0..40).map(|i| i * 20).collect::<Vec<_>>(), 1); // max 780
        assert!(matches!(big_sparse.0, BitsRepr::Sparse { .. }));
        assert!(matches!(big_dense.0, BitsRepr::Dense(_)));
        assert!(big_sparse > big_dense);

        // Эквивалентность shift_masked_left / shift_masked_right со стандартным выражением
        // на Inline, Sparse, Dense, включая слияние одинаковых целей и отбрасывание при >>
        let masks = [
            Bits::from_slice(&[0, 5, 10, 50, 200, 500], 1),
            Bits::from_slice(&[10, 600, 601, 1000], 1),
            open.clone(),
        ];
        let states = [
            Bits::from_slice(&[0, 5, 10, 500], 1),
            Bits::from_slice(&[2, 510, 600, 1000], 1),
            Bits::from_slice(&[500, 502, 598, 600], 1),
            Bits::from_slice(&(0..40).map(|i| i * 17).collect::<Vec<_>>(), 1),
        ];
        for st in &states {
            for m in &masks {
                for &sh in &[0i64, 1, 2, 10, 97, 500] {
                    let expected_l = st.and(m).shl(sh, 1).or(&st.and_not(m));
                    let expected_r = st.and(m).shr(sh, 1).or(&st.and_not(m));
                    let got_l = st.shift_masked_left(m, sh, 1);
                    let got_r = st.shift_masked_right(m, sh, 1);
                    assert_eq!(got_l, expected_l, "shift_masked_left sh={sh}");
                    assert_eq!(hash_of(&got_l), hash_of(&expected_l));
                    assert_eq!(got_r, expected_r, "shift_masked_right sh={sh}");
                    assert_eq!(hash_of(&got_r), hash_of(&expected_r));
                }
            }
        }
    }

    #[test]
    fn sparse_tail_zeroed_after_masked_shift_dedup() {
        let assert_sparse_tail_zero = |b: &Bits, expected_bits: &[u16]| match &b.0 {
            BitsRepr::Sparse { len, bits } => {
                let n = *len as usize;
                assert_eq!(&bits[..n], expected_bits);
                assert!(
                    bits[n..].iter().all(|&x| x == 0),
                    "хвост Sparse bits[{n}..] содержит мусор: {:?}",
                    &bits[n..]
                );
            }
            _ => panic!("ожидалось представление BitsRepr::Sparse, получено {b:?}"),
        };

        // Быстрый путь (Sparse, Dense) при слиянии двух битов влево: 512 + 600 == 1112.
        let state = Bits::from_slice(&[512, 1112], 1);
        assert!(matches!(state.0, BitsRepr::Sparse { .. }));
        let mut mask_l_idx: Vec<i64> = (0..40).collect();
        mask_l_idx.push(512);
        let mask_l_dense = Bits::from_slice(&mask_l_idx, 1);
        assert!(matches!(mask_l_dense.0, BitsRepr::Dense(_)));
        let res_l = state.shift_masked_left(&mask_l_dense, 600, 1);
        assert_sparse_tail_zero(&res_l, &[1112]);
        assert_eq!(res_l, Bits::from_slice(&[1112], 1));

        // Зеркальный быстрый путь (Sparse, Dense) при слиянии вправо: 1112 - 600 == 512.
        let mut mask_r_idx: Vec<i64> = (0..40).collect();
        mask_r_idx.push(1112);
        let mask_r_dense = Bits::from_slice(&mask_r_idx, 1);
        assert!(matches!(mask_r_dense.0, BitsRepr::Dense(_)));
        let res_r = state.shift_masked_right(&mask_r_dense, 600, 1);
        assert_sparse_tail_zero(&res_r, &[512]);
        assert_eq!(res_r, Bits::from_slice(&[512], 1));

        // Несколько коллизий сразу (4 бита -> 2 бита): хвост bits[2..] полностью обнулён.
        let multi = Bits::from_slice(&[512, 600, 1112, 1200], 1);
        assert!(matches!(multi.0, BitsRepr::Sparse { .. }));
        let mut multi_mask_l: Vec<i64> = (0..40).collect();
        multi_mask_l.extend([512, 600]);
        let multi_mask_l = Bits::from_slice(&multi_mask_l, 1);
        assert!(matches!(multi_mask_l.0, BitsRepr::Dense(_)));
        let multi_res_l = multi.shift_masked_left(&multi_mask_l, 600, 1);
        assert_sparse_tail_zero(&multi_res_l, &[1112, 1200]);

        let mut multi_mask_r: Vec<i64> = (0..40).collect();
        multi_mask_r.extend([1112, 1200]);
        let multi_mask_r = Bits::from_slice(&multi_mask_r, 1);
        assert!(matches!(multi_mask_r.0, BitsRepr::Dense(_)));
        let multi_res_r = multi.shift_masked_right(&multi_mask_r, 600, 1);
        assert_sparse_tail_zero(&multi_res_r, &[512, 600]);

        // Также проверяем (Sparse, Sparse) slow-path.
        let mask_l_sparse = Bits::from_slice(&[512], 1);
        let mask_r_sparse = Bits::from_slice(&[1112], 1);
        assert_sparse_tail_zero(&state.shift_masked_left(&mask_l_sparse, 600, 1), &[1112]);
        assert_sparse_tail_zero(&state.shift_masked_right(&mask_r_sparse, 600, 1), &[512]);
    }

    #[test]
    fn boundary_shifts_and_32bit_index_safety() {
        assert_eq!(Bits::ZERO.shl(i64::MAX, 1), Bits::ZERO);
        assert_eq!(Bits::ZERO.shl(1i64 << 32, 1), Bits::ZERO);
        assert_eq!(Bits::ZERO.shr(i64::MAX, 1), Bits::ZERO);
        assert_eq!(Bits::ZERO.shr(1i64 << 32, 1), Bits::ZERO);

        let inline = Bits::from_slice(&[5], 1);
        let sparse = Bits::from_slice(&[600], 1);
        let dense = Bits::from_slice(&(0..40).map(|i| i * 20).collect::<Vec<_>>(), 1);

        assert_eq!(inline.shr(1i64 << 32, 1), Bits::ZERO);
        assert_eq!(inline.shr(i64::MAX, 1), Bits::ZERO);
        assert_eq!(sparse.shr(1i64 << 32, 1), Bits::ZERO);
        assert_eq!(dense.shr(1i64 << 32, 1), Bits::ZERO);

        assert!(!inline.contains((1i64 << 32) + 5));
        assert!(!sparse.contains((1i64 << 32) + 600));
        assert!(!dense.contains((1i64 << 32) + 20));
        assert!(!inline.contains(i64::MAX));
        assert!(!inline.contains(i64::MIN));

        // shift_masked_left с огромным сдвигом и непересекающейся маской не падает и сохраняет self.
        let disjoint = Bits::from_slice(&[9], 1);
        assert_eq!(inline.shift_masked_left(&disjoint, i64::MAX, 1), inline);
        assert_eq!(inline.shift_masked_left(&disjoint, 1i64 << 32, 1), inline);

        // shift_masked_right с огромным сдвигом отбрасывает сдвигаемые биты и сохраняет self -- mask.
        let both = Bits::from_slice(&[5, 9], 1);
        assert_eq!(both.shift_masked_right(&inline, 1i64 << 32, 1), disjoint);
        assert_eq!(both.shift_masked_right(&inline, i64::MAX, 1), disjoint);

        // Проверки границ try_* не оборачиваются на 2^32 и i64::MAX.
        assert!(Bits::try_check_bit_index(-1).is_err());
        assert!(Bits::try_check_bit_index((1i64 << 32) + 5).is_err());
        assert!(Bits::try_check_bit_index(MAX_BIT_INDEX as i64 + 1).is_err());
        assert_eq!(
            Bits::try_check_bit_index(MAX_BIT_INDEX as i64),
            Ok(MAX_BIT_INDEX)
        );

        assert!(Bits::try_check_invert_width(-1).is_err());
        assert!(Bits::try_check_invert_width(1i64 << 32).is_err());
        assert!(Bits::try_check_invert_width(MAX_BIT_INDEX as i64 + 1).is_err());
        assert_eq!(
            Bits::try_check_invert_width(MAX_BIT_INDEX as i64),
            Ok(MAX_BIT_INDEX)
        );

        let err_32 = Bits::try_shl_bounds(5, 1i64 << 32).unwrap_err();
        assert_eq!(
            err_32,
            format!(
                "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({})",
                5u128 + (1u128 << 32)
            )
        );
        let err_max = Bits::try_shl_bounds(5, i64::MAX).unwrap_err();
        assert_eq!(
            err_max,
            format!(
                "результат сдвига Bits влево выходит за предел {MAX_BIT_INDEX} бит ({})",
                5u128 + i64::MAX as u128
            )
        );
        assert_eq!(
            Bits::try_shl_bounds(0, MAX_BIT_INDEX as i64),
            Ok((MAX_BIT_INDEX, MAX_BIT_INDEX))
        );
        assert!(Bits::try_shl_bounds(1, MAX_BIT_INDEX as i64).is_err());
    }
}
