//! Writes what the Lean core does with many keys to a file, against which the frontend tests check
//! the interceptor of the pages.

use serde_json::json;
use t3deck::keys::{Awaiting, KeyInput, KeyStage, Keybindings, Os, press};

const PATH: &str = "frontend/src/key-vectors.json";

const KEYS: [(&str, &str); 27] = [
    ("Digit1", "1"),
    ("Digit1", "¡"),
    ("Digit1", "&"),
    ("Digit9", "("),
    ("Digit0", "0"),
    ("Digit0", "à"),
    ("", "5"),
    ("", "%"),
    ("", "("),
    ("", ")"),
    ("Unidentified", "0"),
    ("Numpad3", "3"),
    ("KeyX", "x"),
    ("KeyX", "X"),
    ("KeyX", "ч"),
    ("KeyB", "x"),
    ("KeyN", "Dead"),
    ("KeyN", "˜"),
    ("KeyP", "p"),
    ("", "f"),
    ("Slash", "/"),
    ("Slash", "?"),
    ("KeyQ", "q"),
    ("Escape", "Escape"),
    ("Tab", "Tab"),
    ("ControlLeft", "Control"),
    ("ShiftLeft", "Shift"),
];

fn stages() -> [KeyStage; 3] {
    let tier = |awaiting, tier| KeyStage { awaiting, tier };
    [
        KeyStage::IDLE,
        tier(Awaiting::Tier, 0),
        tier(Awaiting::Slot, 4),
    ]
}

fn custom() -> Keybindings {
    let mut custom = Keybindings::preset(Os::Linux);
    custom.tiers = vec!["s-".into(), String::new(), "S-".into()];
    custom.leaf = String::new();
    custom.prefix = "C-/".into();
    custom.next = "M-0".into();
    custom.previous = "C-S-?".into();
    custom.parent = String::new();
    custom.validated().unwrap()
}

/// One letter per key: `-` stays with the page, `i` ends in the idle stage, `t` waits for a tier and
/// a digit waits for a slot of that tier.
fn outcome(bindings: &Keybindings, stage: KeyStage, input: &KeyInput) -> char {
    let (_, resolution) = press(bindings.keymap().unwrap(), stage, input);
    match resolution.stage {
        _ if resolution.ignored => '-',
        KeyStage {
            awaiting: Awaiting::Idle,
            ..
        } => 'i',
        KeyStage {
            awaiting: Awaiting::Tier,
            ..
        } => 't',
        KeyStage { tier, .. } => char::from_digit(tier, 10).unwrap(),
    }
}

#[test]
fn the_vectors_of_the_interceptor_are_current() {
    let mut keymaps = Os::ALL.map(Keybindings::preset).to_vec();
    keymaps.push(custom());
    let vectors: Vec<_> = keymaps
        .iter()
        .map(|bindings| {
            let outcomes = stages().map(|stage| {
                let keys = KEYS.iter().map(|(code, key)| {
                    // Bits: Ctrl, Alt, Shift, Meta, AltGraph.
                    let outcomes = (0..32).map(|bits: u32| {
                        let input = KeyInput {
                            code: code.to_string(),
                            key: key.to_string(),
                            ctrl: bits & 1 != 0,
                            alt: bits & 2 != 0,
                            shift: bits & 4 != 0,
                            meta: bits & 8 != 0,
                            alt_graph: bits & 16 != 0,
                        };
                        outcome(bindings, stage, &input)
                    });
                    outcomes.collect::<String>()
                });
                keys.collect::<Vec<_>>()
            });
            json!({"shortcuts": bindings.shortcuts(), "outcomes": outcomes})
        })
        .collect();
    let all: String = vectors
        .iter()
        .map(|vector| vector["outcomes"].to_string())
        .collect();
    assert!(
        ['-', 'i', 't', '0', '5']
            .iter()
            .all(|outcome| all.contains(*outcome))
    );
    let text = json!({"keys": KEYS, "keymaps": vectors}).to_string() + "\n";
    if std::env::var_os("UPDATE_VECTORS").is_some() {
        std::fs::write(PATH, &text).unwrap();
    }
    assert!(
        std::fs::read_to_string(PATH).unwrap_or_default() == text,
        "run: UPDATE_VECTORS=1 cargo test --test keys"
    );
}
