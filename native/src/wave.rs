//! Experimental deterministic wave-stat kernel. Not a battle/death model.
//! ELS recurrence adapted from TheTowerSDK 0.13.0 (MIT); see SDK-LICENSE and SDK-NOTICE.
use std::{
    env, fs,
    io::{self, BufWriter, Write},
};
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stat {
    pub(crate) hp: f64,
    pub(crate) damage: f64,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Skip {
    p: f64,
    skips: usize,
    remainder: f64,
}
impl Skip {
    pub(crate) fn new(p: f64) -> Result<Self, String> {
        if !p.is_finite() || !(0.0..=1.0).contains(&p) {
            return Err("skip chance must be finite and in [0,1]".into());
        }
        Ok(Self {
            p,
            skips: 0,
            remainder: 0.0,
        })
    }
    pub(crate) fn next(&mut self, w: usize) -> usize {
        if self.p == 0.0 {
            return w;
        }
        if self.p == 1.0 {
            self.skips = w - 1;
            return 1;
        }
        self.remainder += self.p;
        if self.remainder > 1.0 {
            self.remainder -= 1.0;
            self.skips += 1
        }
        w.saturating_sub(self.skips).max(1)
    }
}
pub(crate) fn load(path: &str) -> Result<Vec<Stat>, String> {
    let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for (i, line) in s.lines().enumerate() {
        let a: Vec<_> = line.split('\t').collect();
        if a.len() != 3 || a[0].parse::<usize>().ok() != Some(i + 1) {
            return Err(format!("bad stat row {}", i + 1));
        }
        let hp = a[1].parse::<f64>().map_err(|e| e.to_string())?;
        let damage = a[2].parse::<f64>().map_err(|e| e.to_string())?;
        if !hp.is_finite() || !damage.is_finite() || hp <= 0.0 || damage <= 0.0 {
            return Err("invalid wave stats".into());
        }
        out.push(Stat { hp, damage });
    }
    if out.is_empty() {
        return Err("empty table".into());
    }
    Ok(out)
}
fn run(table: &[Stat], hp: f64, atk: f64, mut out: impl Write) -> Result<(), String> {
    let (mut h, mut a) = (Skip::new(hp)?, Skip::new(atk)?);
    for w in 1..=table.len() {
        let hl = h.next(w);
        let al = a.next(w);
        writeln!(
            out,
            "{}\t{}\t{}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}",
            w,
            hl,
            al,
            table[hl - 1].hp,
            table[al - 1].damage,
            h.remainder,
            a.remainder
        )
        .map_err(|e| e.to_string())?
    }
    out.flush().map_err(|e| e.to_string())
}
#[allow(dead_code)]
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 4 {
        return Err("usage: wave_core STATS.tsv HEALTH_SKIP ATTACK_SKIP".into());
    }
    let table = load(&args[1])?;
    let hp = args[2].parse::<f64>().map_err(|e| e.to_string())?;
    let atk = args[3].parse::<f64>().map_err(|e| e.to_string())?;
    run(&table, hp, atk, BufWriter::new(io::stdout().lock()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_threshold() {
        let mut s = Skip::new(0.5).unwrap();
        assert_eq!(
            (1..=6).map(|w| s.next(w)).collect::<Vec<_>>(),
            vec![1, 2, 2, 3, 3, 4]
        );
    }
    #[test]
    fn bounds() {
        let mut s = Skip::new(1.).unwrap();
        assert_eq!(s.next(100), 1);
        assert_eq!(s.skips, 99);
        assert_eq!(Skip::new(0.).unwrap().next(100), 100);
        assert!(Skip::new(f64::NAN).is_err());
        assert!(Skip::new(1.01).is_err());
    }
    #[test]
    fn independent_axes() {
        let table = [
            Stat { hp: 1., damage: 2. },
            Stat { hp: 3., damage: 4. },
            Stat { hp: 5., damage: 6. },
        ];
        let mut o = vec![];
        run(&table, 1., 0., &mut o).unwrap();
        let s = String::from_utf8(o).unwrap();
        assert!(s.lines().last().unwrap().starts_with("3\t1\t3\t"));
    }
}
