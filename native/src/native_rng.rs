//! Source-bound experimental seeded arithmetic. C22/C23 references, v30 build 1320.
//! Does not model UnityEngine.Random or claim runtime replay parity.
const MOD: i32 = i32::MAX;
/// Legacy seeded System.Random arithmetic, independently expressed.
/// Based on published .NET reference and pinned v30 mscorlib constants.
pub(crate) struct Seeded {
    state: [i32; 56],
    a: usize,
    b: usize,
}
impl Seeded {
    pub(crate) fn new(seed: i32) -> Self {
        let mut state = [0; 56];
        let mut previous = 161803398i32.wrapping_sub(seed.checked_abs().unwrap_or(MOD));
        state[55] = previous;
        let mut value = 1i32;
        for j in 1..55 {
            let k = (21 * j) % 55;
            state[k] = value;
            value = previous.wrapping_sub(value);
            if value < 0 {
                value = value.wrapping_add(MOD);
            }
            previous = state[k];
        }
        for _ in 0..4 {
            for k in 1..56 {
                let d = state[k].wrapping_sub(state[1 + (k + 30) % 55]);
                state[k] = if d < 0 { d.wrapping_add(MOD) } else { d };
            }
        }
        Self { state, a: 0, b: 21 }
    }
    fn sample(&mut self) -> i32 {
        self.a = self.a % 55 + 1;
        self.b = self.b % 55 + 1;
        let mut v = self.state[self.a].wrapping_sub(self.state[self.b]);
        if v == MOD {
            v -= 1;
        }
        if v < 0 {
            v = v.wrapping_add(MOD);
        }
        self.state[self.a] = v;
        v
    }
    pub(crate) fn unit(&mut self) -> f64 {
        f64::from(self.sample()) * (1.0 / f64::from(MOD))
    }
}
pub(crate) fn base_seed(round_seed: i32, tournament: Option<i32>, tier: i32, wave: i32) -> i32 {
    tournament
        .map_or(round_seed, |n| n.wrapping_mul(637))
        .wrapping_add(tier)
        .wrapping_add(wave)
}
pub(crate) fn wave_stream(
    round_seed: i32,
    tournament: Option<i32>,
    tier: i32,
    wave: i32,
    offset: i32,
) -> Seeded {
    Seeded::new(base_seed(round_seed, tournament, tier, wave).wrapping_add(offset))
}
pub(crate) fn els_carries(tournament: Option<i32>, tier: i32) -> [f32; 2] {
    let base = base_seed(0, tournament, tier, 0);
    [254893, 761257].map(|offset| Seeded::new(base.wrapping_add(offset)).unit() as f32)
}

/// C23 normal mastered Wave Skip branch, seeded once per candidate wave.
/// The first IsWaveSkip(true) result is ignored. Stop at the requested horizon;
/// no further draws can affect another independently seeded wave.
pub(crate) fn skip_landing(
    tier: i32,
    round_seed: i32,
    wave: usize,
    limit: usize,
    prob: f32,
    double_prob: f32,
) -> usize {
    let mut rng = wave_stream(round_seed, None, tier, wave as i32, 5_854_109);
    let _ = rng.unit();
    let mut candidate = wave;
    while candidate <= limit && (rng.unit() as f32) <= prob {
        candidate += 1;
        if (rng.unit() as f32) <= double_prob {
            candidate += 1;
        }
    }
    candidate
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_native_vectors() {
        let vectors: [(i32, [i32; 8]); 8] = [
            (
                0,
                [
                    1559595546, 1755192844, 1649316166, 1198642031, 442452829, 1200195957,
                    1945678308, 949569752,
                ],
            ),
            (
                1,
                [
                    534011718, 237820880, 1002897798, 1657007234, 1412011072, 929393559, 760389092,
                    2026928803,
                ],
            ),
            (
                -1,
                [
                    534011718, 237820880, 1002897798, 1657007234, 1412011072, 929393559, 760389092,
                    2026928803,
                ],
            ),
            (
                254909,
                [
                    1375802380, 1854817326, 209781964, 176423935, 2114135427, 2093556990,
                    1268631629, 669188163,
                ],
            ),
            (
                761273,
                [
                    26740410, 1049247619, 971731046, 1928991714, 235367680, 781408009, 799659153,
                    499423082,
                ],
            ),
            (
                398487,
                [
                    907136939, 691474637, 849080953, 1699177954, 867615753, 1018285881, 1450150590,
                    332435584,
                ],
            ),
            (
                2147483647,
                [
                    1559595546, 1755192844, 1649316172, 1198642031, 442452829, 1200195955,
                    1945678308, 949569752,
                ],
            ),
            (
                -2147483648,
                [
                    1559595546, 1755192844, 1649316172, 1198642031, 442452829, 1200195955,
                    1945678308, 949569752,
                ],
            ),
        ];
        for (seed, expected) in vectors {
            let mut rng = Seeded::new(seed);
            assert_eq!(std::array::from_fn::<_, 8, _>(|_| rng.sample()), expected);
        }
    }
    #[test]
    fn native_seed_and_carry_vectors() {
        assert_eq!(base_seed(123, Some(100), 16, 1520), 65236);
        assert_eq!(base_seed(i32::MAX, None, 1, 0), i32::MIN);
        assert_eq!(
            els_carries(None, 16),
            [0.640657901763916_f32, 0.012451973743736744_f32]
        );
    }
    #[test]
    fn discarded_first_sample_and_inclusive_roll() {
        let mut rng = wave_stream(0, None, 16, 2, 5_854_109);
        let _ = rng.unit();
        let second = rng.unit() as f32;
        assert_eq!(
            skip_landing(16, 0, 2, 2, f32::from_bits(second.to_bits() - 1), 0.),
            2
        );
        assert!(skip_landing(16, 0, 2, 2, second, 0.) > 2);
    }
}
