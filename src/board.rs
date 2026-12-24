//! The keyboard's layout and typing rules. No SteamVR or Windows calls.
use glam::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Code {
    /// A physical key position, so Windows' own layout decides the character. True for "extended" keys.
    Scan(u16, bool),
    /// Ctrl plus this letter.
    Ctrl(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Labelled by the Windows layout, and repeats.
    Char,
    Repeat,
    Once,
    /// Index into `Board::mods`.
    Mod(usize),
}

pub const SHIFT: usize = 0;
pub const ALTGR: usize = 3;
/// Shares its position with Num Lock, which this keyboard doesn't have.
pub const PAUSE: Code = Code::Scan(0x45, false);

#[derive(Clone, Debug)]
pub struct Key {
    /// Left, top, width, height in key units.
    pub rect: [f32; 4],
    pub label: &'static str,
    pub code: Code,
    pub kind: Kind,
}

const PAD: f32 = 0.15;
/// Between the F keys and the rest, and between the main keys and the ones to their right.
const GAP: f32 = 0.25;
/// The main keys, without the ones to their right.
const MAIN: f32 = 15.0;
/// Whole keyboard in key units.
pub const SIZE: (f32, f32) = (MAIN + GAP + 3.0 + PAD * 2.0, 6.0 + GAP + PAD * 2.0);

fn layout() -> Vec<Key> {
    use Kind::*;
    let mut keys = Vec::new();
    // Row 0 is the F keys. Gives back where the next key along would start.
    let mut add = |row: usize, start: f32, items: &[(&'static str, f32, Code, Kind)]| {
        let y = PAD + row as f32 + if row > 0 { GAP } else { 0.0 };
        items.iter().fold(start, |x, &(label, w, code, kind)| {
            keys.push(Key { rect: [PAD + x, y, w, 1.0], label, code, kind });
            x + w
        })
    };
    let s = |c| Code::Scan(c, false);
    let e = |c| Code::Scan(c, true);
    let chars = |codes: std::ops::RangeInclusive<u16>| codes.map(|c| ("", 1.0, s(c), Char)).collect::<Vec<_>>();

    add(0, 0.0, &[("Esc", 1.0, s(0x01), Once)]);
    add(0, 2.0, &[("F1", 1.0, s(0x3B), Once), ("F2", 1.0, s(0x3C), Once), ("F3", 1.0, s(0x3D), Once), ("F4", 1.0, s(0x3E), Once)]);
    add(0, 6.5, &[("F5", 1.0, s(0x3F), Once), ("F6", 1.0, s(0x40), Once), ("F7", 1.0, s(0x41), Once), ("F8", 1.0, s(0x42), Once)]);
    add(0, 11.0, &[("F9", 1.0, s(0x43), Once), ("F10", 1.0, s(0x44), Once), ("F11", 1.0, s(0x57), Once), ("F12", 1.0, s(0x58), Once)]);

    // Both Shifts and both Ctrls send the left one, so either can let go of what the other pressed.
    let main = [
        [vec![("", 1.0, s(0x29), Char)], chars(0x02..=0x0D), vec![("Backspace", 2.0, s(0x0E), Repeat)]].concat(),
        [vec![("Tab", 1.5, s(0x0F), Repeat)], chars(0x10..=0x1B), vec![("", 1.5, s(0x2B), Char)]].concat(),
        [vec![("Caps", 1.75, s(0x3A), Once)], chars(0x1E..=0x28), vec![("Enter", 2.25, s(0x1C), Repeat)]].concat(),
        [vec![("Shift", 1.25, s(0x2A), Mod(SHIFT)), ("", 1.0, s(0x56), Char)], chars(0x2C..=0x35), vec![("Shift", 2.75, s(0x2A), Mod(SHIFT))]].concat(),
        vec![
            ("Ctrl", 1.25, s(0x1D), Mod(1)),
            ("Win", 1.25, e(0x5B), Mod(4)),
            ("Alt", 1.25, s(0x38), Mod(2)),
            ("", 6.25, s(0x39), Repeat),
            ("AltGr", 1.25, e(0x38), Mod(ALTGR)),
            ("Copy", 1.25, Code::Ctrl(b'C'), Once),
            ("Paste", 1.25, Code::Ctrl(b'V'), Once),
            ("Ctrl", 1.25, s(0x1D), Mod(1)),
        ],
    ];
    for (i, row) in main.iter().enumerate() {
        let end = add(i + 1, 0.0, row);
        debug_assert!((end - MAIN).abs() < 1e-3, "row {i} is {end} wide");
    }

    let side = MAIN + GAP;
    add(0, side, &[("PrtSc", 1.0, e(0x37), Once), ("ScrLk", 1.0, s(0x46), Once), ("Pause", 1.0, PAUSE, Once)]);
    add(1, side, &[("Insert", 1.0, e(0x52), Once), ("Home", 1.0, e(0x47), Once), ("PgUp", 1.0, e(0x49), Repeat)]);
    add(2, side, &[("Delete", 1.0, e(0x53), Repeat), ("End", 1.0, e(0x4F), Once), ("PgDn", 1.0, e(0x51), Repeat)]);
    add(4, side + 1.0, &[("↑", 1.0, e(0x48), Repeat)]);
    add(5, side, &[("←", 1.0, e(0x4B), Repeat), ("↓", 1.0, e(0x50), Repeat), ("→", 1.0, e(0x4D), Repeat)]);
    keys
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mod {
    Up,
    /// Held by a trigger. `used` once another key was typed with it.
    Held { hand: usize, used: bool },
    /// Tapped: applies to the next key only.
    Latched,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    Down(Code),
    Up(Code),
    Ctrl(u8),
    Hover(usize),
    Press(usize),
}

pub struct Board {
    pub keys: Vec<Key>,
    pub hover: [Option<usize>; 2],
    held: [Option<(usize, f32)>; 2],
    pub mods: [Mod; 5],
    pub caps: bool,
    was: [bool; 2],
    /// Something visible changed since the last drawing.
    pub dirty: bool,
    /// Seconds before a held key repeats, then between repeats.
    pub repeat: (f32, f32),
}

impl Default for Board {
    fn default() -> Self {
        Board {
            keys: layout(),
            hover: [None; 2],
            held: [None; 2],
            mods: [Mod::Up; 5],
            caps: false,
            was: [true; 2],
            dirty: true,
            repeat: (0.5, 0.033),
        }
    }
}

impl Board {
    /// Neighbouring keys touch, so there are no dead gaps within a block of them.
    fn key_at(&self, uv: Vec2) -> Option<usize> {
        let p = uv * Vec2::new(SIZE.0, SIZE.1);
        self.keys.iter().position(|k| {
            let [x, y, w, h] = k.rect;
            p.x >= x && p.x < x + w && p.y >= y && p.y < y + h
        })
    }

    pub fn is_down(&self, key: usize) -> bool {
        self.held.iter().flatten().any(|h| h.0 == key)
    }

    pub fn holding(&self, hand: usize) -> bool {
        self.held[hand].is_some()
    }

    pub fn active(&self, m: usize) -> bool {
        self.mods[m] != Mod::Up
    }

    fn mod_code(&self, m: usize) -> Code {
        self.keys.iter().find(|k| k.kind == Kind::Mod(m)).unwrap().code
    }

    pub fn step(&mut self, dt: f32, aim: [Option<Vec2>; 2], trigger: [bool; 2]) -> Vec<Out> {
        let mut out = Vec::new();
        for hand in 0..2 {
            let over = aim[hand].and_then(|uv| self.key_at(uv));
            if over != self.hover[hand] {
                self.hover[hand] = over;
                self.dirty = true;
                if over.is_some() {
                    out.push(Out::Hover(hand));
                }
            }
            let (was, now) = (std::mem::replace(&mut self.was[hand], trigger[hand]), trigger[hand]);
            if now && !was {
                if let Some(key) = over {
                    self.press(hand, key, &mut out);
                }
            } else if !now {
                self.release(hand, &mut out);
            } else if let Some((key, wait)) = &mut self.held[hand] {
                let k = &self.keys[*key];
                *wait -= dt;
                if *wait <= 0.0 && matches!(k.kind, Kind::Char | Kind::Repeat) {
                    *wait += self.repeat.1.max(dt);
                    out.push(Out::Down(k.code));
                }
            }
        }
        out
    }

    fn press(&mut self, hand: usize, key: usize, out: &mut Vec<Out>) {
        let Key { code, kind, .. } = self.keys[key];
        self.dirty = true;
        self.held[hand] = Some((key, self.repeat.0));
        out.push(Out::Press(hand));
        if let Kind::Mod(m) = kind {
            match self.mods[m] {
                Mod::Up => {
                    out.push(Out::Down(code));
                    self.mods[m] = Mod::Held { hand, used: false };
                }
                Mod::Latched => {
                    out.push(Out::Up(code));
                    self.mods[m] = Mod::Up;
                }
                Mod::Held { .. } => {}
            }
            return;
        }
        match code {
            Code::Ctrl(letter) => {
                // A latched Shift would turn Paste into something else.
                self.unlatch(out);
                out.push(Out::Ctrl(letter));
            }
            Code::Scan(scan, _) => {
                out.push(Out::Down(code));
                self.caps ^= scan == 0x3A;
                // Let go straight away, so fast typing with both hands can't capitalise the next letter too.
                self.unlatch(out);
            }
        }
        for m in &mut self.mods {
            if let Mod::Held { used, .. } = m {
                *used = true;
            }
        }
    }

    fn unlatch(&mut self, out: &mut Vec<Out>) {
        for m in 0..self.mods.len() {
            if self.mods[m] == Mod::Latched {
                self.mods[m] = Mod::Up;
                out.push(Out::Up(self.mod_code(m)));
            }
        }
    }

    fn release(&mut self, hand: usize, out: &mut Vec<Out>) {
        let Some((key, _)) = self.held[hand].take() else { return };
        self.dirty = true;
        let Key { code, kind, .. } = self.keys[key];
        match kind {
            Kind::Mod(m) => match self.mods[m] {
                Mod::Held { hand: h, used } if h == hand => {
                    self.mods[m] = if used { Mod::Up } else { Mod::Latched };
                    if used {
                        out.push(Out::Up(code));
                    }
                }
                _ => {}
            },
            _ if matches!(code, Code::Scan(..)) => out.push(Out::Up(code)),
            _ => {}
        }
    }

    /// Lets go of every key, so nothing stays stuck down in Windows.
    pub fn cancel(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        for hand in 0..2 {
            self.release(hand, &mut out);
        }
        self.unlatch(&mut out);
        for m in 0..self.mods.len() {
            if self.active(m) {
                self.mods[m] = Mod::Up;
                out.push(Out::Up(self.mod_code(m)));
            }
        }
        self.hover = [None; 2];
        self.was = [true; 2];
        self.dirty = true;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 72.0;
    const A: Code = Code::Scan(0x1E, false);
    const B: Code = Code::Scan(0x30, false);
    const LSHIFT: Code = Code::Scan(0x2A, false);

    fn at(b: &Board, code: Code) -> Option<Vec2> {
        let [x, y, w, h] = b.keys.iter().find(|k| k.code == code).unwrap().rect;
        Some(Vec2::new((x + w / 2.0) / SIZE.0, (y + h / 2.0) / SIZE.1))
    }
    fn ready() -> Board {
        let mut b = Board::default();
        b.step(DT, [None; 2], [false; 2]);
        b
    }
    fn keys(out: Vec<Out>) -> Vec<Out> {
        out.into_iter().filter(|o| !matches!(o, Out::Hover(_) | Out::Press(_))).collect()
    }
    fn tap(b: &mut Board, code: Code) -> Vec<Out> {
        let aim = [None, at(b, code)];
        let mut out = b.step(DT, aim, [false, true]);
        out.extend(b.step(DT, aim, [false, false]));
        keys(out)
    }

    #[test]
    fn keys_fit_the_board_without_overlapping() {
        let b = Board::default();
        for (i, k) in b.keys.iter().enumerate() {
            let [x, y, w, h] = k.rect;
            assert!(x >= PAD && y >= PAD && x + w <= SIZE.0 - PAD + 1e-3 && y + h <= SIZE.1 - PAD + 1e-3, "{k:?}");
            for other in &b.keys[i + 1..] {
                let [u, v, p, q] = other.rect;
                let e = 1e-3;
                assert!(x + w <= u + e || u + p <= x + e || y + h <= v + e || v + q <= y + e, "{k:?} overlaps {other:?}");
            }
        }
    }

    #[test]
    fn main_rows_have_no_gaps() {
        let b = Board::default();
        for y in 1..6 {
            for x in 0..150 {
                let p = Vec2::new((PAD + x as f32 / 10.0 + 0.05) / SIZE.0, (PAD + GAP + y as f32 + 0.5) / SIZE.1);
                assert!(b.key_at(p).is_some(), "row {y}, column {x}");
            }
        }
    }

    #[test]
    fn either_ctrl_or_shift_undoes_the_other() {
        let b = Board::default();
        for m in 0..b.mods.len() {
            assert!(b.keys.iter().filter(|k| k.kind == Kind::Mod(m)).all(|k| k.code == b.mod_code(m)));
        }
    }

    #[test]
    fn a_key_fires_on_the_very_first_frame_of_the_press() {
        let mut b = ready();
        let aim = [None, at(&b, A)];
        assert_eq!(b.step(DT, aim, [false, true]), [Out::Hover(1), Out::Press(1), Out::Down(A)]);
    }

    #[test]
    fn a_tapped_shift_applies_to_one_letter_only() {
        let mut b = ready();
        assert_eq!(tap(&mut b, LSHIFT), [Out::Down(LSHIFT)]);
        assert_eq!(tap(&mut b, A), [Out::Down(A), Out::Up(LSHIFT), Out::Up(A)]);
        assert_eq!(tap(&mut b, B), [Out::Down(B), Out::Up(B)]);
    }

    #[test]
    fn tapping_a_modifier_twice_cancels_it() {
        let mut b = ready();
        tap(&mut b, LSHIFT);
        assert_eq!(tap(&mut b, LSHIFT), [Out::Up(LSHIFT)]);
        assert!(!b.active(SHIFT));
    }

    #[test]
    fn holding_shift_with_one_hand_covers_every_letter_from_the_other() {
        let mut b = ready();
        let shift = at(&b, LSHIFT);
        let mut out = Vec::new();
        for key in [A, B] {
            let aim = [shift, at(&b, key)];
            out.extend(b.step(DT, aim, [true, false]));
            out.extend(b.step(DT, aim, [true, true]));
            out.extend(b.step(DT, aim, [true, false]));
        }
        out.extend(b.step(DT, [shift, None], [false, false]));
        assert_eq!(keys(out), [Out::Down(LSHIFT), Out::Down(A), Out::Up(A), Out::Down(B), Out::Up(B), Out::Up(LSHIFT)]);
    }

    #[test]
    fn overlapping_presses_from_both_hands_both_type() {
        let mut b = ready();
        let aim = [at(&b, A), at(&b, B)];
        let mut out = b.step(DT, aim, [true, false]);
        out.extend(b.step(DT, aim, [true, true]));
        out.extend(b.step(DT, aim, [false, true]));
        out.extend(b.step(DT, aim, [false, false]));
        assert_eq!(keys(out), [Out::Down(A), Out::Down(B), Out::Up(A), Out::Up(B)]);
    }

    #[test]
    fn holding_a_letter_repeats_after_the_delay_but_escape_does_not() {
        for (code, expect) in [(A, 14..=17), (Code::Scan(1, false), 1..=1)] {
            let mut b = ready();
            let aim = [None, at(&b, code)];
            let downs = (0..72).flat_map(|_| b.step(DT, aim, [false, true])).filter(|o| *o == Out::Down(code)).count();
            assert!(expect.contains(&downs), "{code:?} {downs}");
        }
    }

    #[test]
    fn sliding_off_a_key_keeps_holding_that_key() {
        let mut b = ready();
        b.step(DT, [None, at(&b, A)], [false, true]);
        assert!(keys(b.step(DT, [None, at(&b, B)], [false, true])).is_empty());
        assert_eq!(keys(b.step(DT, [None, at(&b, B)], [false, false])), [Out::Up(A)]);
    }

    #[test]
    fn closing_lets_go_of_everything() {
        let mut b = ready();
        tap(&mut b, LSHIFT);
        b.step(DT, [at(&b, Code::Scan(0x1D, false)), None], [true, false]);
        let ups = b.cancel();
        assert!(ups.contains(&Out::Up(LSHIFT)) && ups.contains(&Out::Up(Code::Scan(0x1D, false))));
        assert!(b.mods.iter().all(|m| *m == Mod::Up));
        assert!(b.cancel().is_empty());
    }
}
