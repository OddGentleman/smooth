//! Tests for the shortcuts of the assistant.
use super::*;
const LWIN: u16 = VK_LWIN.0;
const SHIFT: u16 = VK_LSHIFT.0;
const C: u16 = VK_C.0;
const COPILOT: u16 = VK_F23.0;

fn run(gemini: bool, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
    let mut m = Machine { gemini, ..Default::default() };
    keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
}

#[test]
fn win_c_and_the_copilot_key() {
    let press = [(LWIN, true), (C, true), (C, true), (C, false), (LWIN, false)];
    // A keyboard sends all of this for the one key.
    let copilot = [(LWIN, true), (SHIFT, true), (COPILOT, true), (COPILOT, true), (COPILOT, false), (SHIFT, false), (LWIN, false)];
    // With and without the Windows key itself; Start stays closed afterwards.
    for win in [true, false] {
        let on = On { win, ..Default::default() };
        for (keys, at) in [(&press[..], 1), (&copilot[..], 2)] {
            let v = run(true, &on, keys);
            assert_eq!(v[at], Verdict { swallow: true, mask: true, key: Some(Key::Gemini) });
            assert_eq!((v[at + 1].key, v[at + 1].swallow), (None, true), "holding it says nothing new");
            assert_eq!(v[at + 2], Verdict { swallow: true, mask: false, key: Some(Key::GeminiUp) });
            assert_eq!(*v.last().unwrap(), Verdict { swallow: false, mask: true, key: None });
        }
    }
    // Win let go first.
    let v = run(true, &On::default(), &[(LWIN, true), (C, true), (LWIN, false), (C, false), (C, true), (C, false)]);
    assert_eq!(v[3], Verdict { swallow: true, mask: false, key: Some(Key::GeminiUp) });
    assert!(v[4..].iter().all(|v| *v == Verdict::default()));
    let on = On::default();
    for keys in [&press[..], &copilot[..], &[(C, true), (C, false)], &[(LWIN, true), (SHIFT, true), (C, true), (C, false)]] {
        assert!(run(false, &on, keys).iter().all(|v| *v == Verdict::default()));
    }
    // Win+Shift+C, Ctrl+C and a lone F23 are somebody else's.
    for keys in [&[(LWIN, true), (SHIFT, true), (C, true), (C, false)][..], &[(VK_LCONTROL.0, true), (C, true), (C, false)], &[(COPILOT, true), (COPILOT, false)]] {
        assert!(run(true, &on, keys).iter().all(|v| *v == Verdict::default()));
    }
}
