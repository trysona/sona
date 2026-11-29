//! `random.Random(graine)` de Python, à l'identique : Mersenne Twister, graine texte (SHA-512), `random`, `getrandbits`,
//! `choice` et `shuffle`. Les mélanges « du jour » (blend, titre du jour, mixes) doivent donner la même chose que Python.

use sha2::{Digest, Sha512};

const N: usize = 624;
const M: usize = 397;

pub struct PyRandom {
    mt: [u32; N],
    index: usize,
}

impl PyRandom {
    fn init_genrand(s: u32) -> [u32; N] {
        let mut mt = [0u32; N];
        mt[0] = s;
        for i in 1..N {
            mt[i] = 1812433253u32.wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_add(i as u32);
        }
        mt
    }

    /// `init_by_array` du Mersenne Twister.
    fn from_key(key: &[u32]) -> Self {
        let mut mt = Self::init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..N.max(key.len()) {
            mt[i] = (mt[i] ^ (mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_mul(1664525)).wrapping_add(key[j]).wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..N - 1 {
            mt[i] = (mt[i] ^ (mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_mul(1566083941)).wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
        }
        mt[0] = 0x8000_0000;
        PyRandom { mt, index: N }
    }

    /// `Random(str)` : l'entier (grand-boutiste) de `texte + sha512(texte)`, découpé en mots de 32 bits (poids faible d'abord).
    pub fn seeded(seed: &str) -> Self {
        let mut bytes = seed.as_bytes().to_vec();
        bytes.extend_from_slice(&Sha512::digest(seed.as_bytes()));
        let mut key: Vec<u32> = Vec::new();
        for chunk in bytes.rchunks(4) {
            key.push(chunk.iter().fold(0u32, |acc, b| (acc << 8) | u32::from(*b)));
        }
        while key.len() > 1 && key.last() == Some(&0) {
            key.pop();
        }
        Self::from_key(&key)
    }

    fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            for k in 0..N {
                let y = (self.mt[k] & 0x8000_0000) | (self.mt[(k + 1) % N] & 0x7fff_ffff);
                let mut v = self.mt[(k + M) % N] ^ (y >> 1);
                if y & 1 == 1 {
                    v ^= 0x9908_b0df;
                }
                self.mt[k] = v;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// `random.random()` : flottant dans [0, 1) sur 53 bits.
    #[allow(dead_code)] // pour les mixes et le titre du jour
    pub fn random(&mut self) -> f64 {
        let (a, b) = (self.next_u32() >> 5, self.next_u32() >> 6);
        (f64::from(a) * 67108864.0 + f64::from(b)) * (1.0 / 9007199254740992.0)
    }

    /// `_randbelow(n)` : entier dans [0, n[ par tirage de bits avec rejet (n < 2^32).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let k = usize::BITS - n.leading_zeros();
        loop {
            let r = (self.next_u32() >> (32 - k)) as usize;
            if r < n {
                return r;
            }
        }
    }

    #[allow(dead_code)]
    pub fn choice<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identique_a_python() {
        // Valeurs lues dans `random.Random(graine)` de Python 3.12.
        let cases: [(&str, [f64; 3], [usize; 12], [usize; 5], [usize; 3]); 3] = [
            ("blend-1-2-2026-11-24", [0.7961848726681683, 0.9509745099026906, 0.08842875829258556], [8, 0, 9, 7, 11, 10, 1, 3, 6, 2, 5, 4], [2, 2, 5, 3, 0], [28, 970, 558]),
            ("2-2026-11-24-titre", [0.09353541943863364, 0.42304279889165464, 0.7542986805179651], [10, 8, 7, 3, 5, 9, 0, 4, 2, 11, 1, 6], [0, 5, 3, 3, 5], [507, 716, 123]),
            ("", [0.9602256525641875, 0.595411957851699, 0.3880117152955401], [6, 7, 1, 4, 10, 8, 2, 9, 0, 5, 3, 11], [6, 1, 4, 2, 3], [679, 26, 251]),
        ];
        for (seed, floats, shuffled, choices, big) in cases {
            let mut r = PyRandom::seeded(seed);
            assert_eq!([r.random(), r.random(), r.random()], floats, "{seed:?}");
            let mut l: Vec<usize> = (0..12).collect();
            r.shuffle(&mut l);
            assert_eq!(l, shuffled, "{seed:?}");
            let seven: Vec<usize> = (0..7).collect();
            assert_eq!([0; 5].map(|_| *r.choice(&seven).unwrap()), choices, "{seed:?}");
            let thousand: Vec<usize> = (0..1000).collect();
            assert_eq!([0; 3].map(|_| *r.choice(&thousand).unwrap()), big, "{seed:?}");
        }
    }
}
