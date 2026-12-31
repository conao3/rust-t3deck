import Leanassay
import LeanRustGen.Embed.t3deck.hdd5ba1bca5a2e982.model

open Plausible

namespace Generators

def pick {α : Type} (first : α) (rest : List α) : Gen α := do
  let index ← Gen.choose Nat 0 rest.length (by omega)
  pure ((first :: rest).getD index.val first)

def shuffle {α : Type} (xs : List α) : Gen (List α) :=
  xs.foldlM (init := []) fun done x => do
    let index ← Gen.choose Nat 0 done.length (by omega)
    pure (done.take index.val ++ x :: done.drop index.val)

def allModifiers : List model.Modifiers :=
  let bools := [false, true]
  bools.flatMap fun c => bools.flatMap fun a => bools.flatMap fun s => bools.map fun u =>
    ⟨c, a, s, u⟩

/-- Short texts in which the letters and hyphens of the notation are common. -/
instance (priority := high) : Arbitrary String where
  arbitrary := do
    let size ← Gen.choose Nat 0 6 (by omega)
    let chars ← (List.range size.val).mapM fun _ => pick '-' ['-', '-', '-', 'C', 'M', 'S', 's', 'x']
    pure (String.ofList chars)

/-- Keys on both sides of every bound of `isChordKey`. -/
def chordKeys : List Char :=
  ['x', 'n', 'a', 'z', 'A', 'M', 'Z', '@', '[', '0', '1', '5', '9', ':', '/', '!', '(', '-', '~',
    ' ', 'é']

instance (priority := high) : Arbitrary model.Chord where
  arbitrary := do
    pure ⟨← pick ⟨true, false, false, false⟩ allModifiers, ← pick 'x' chordKeys⟩

/-- Keymaps in which every binding has modifiers or a key of its own. Some bindings are missing. -/
instance (priority := high) : Arbitrary model.Keymap where
  arbitrary := do
    let modifiers ← shuffle (allModifiers.drop 1)
    let keep {α : Type} (value : α) : Gen (Option α) := do
      pure (if (← Gen.choose Nat 0 3 (by omega)).val = 0 then none else some value)
    let count ← Gen.choose Nat 0 8 (by omega)
    let tiers ← (modifiers.take count.val).mapM keep
    let keys ← shuffle ['x', 'n', 'p', 'b', 'f', '0', '/']
    let chord (index : Nat) : Gen (Option model.Chord) := do
      let m ← pick ⟨true, false, false, false⟩ (allModifiers.filter fun m => m.ctrl || m.alt || m.super)
      keep ⟨m, keys.getD index 'x'⟩
    pure ⟨tiers, ← keep (modifiers.getD 9 ⟨true, true, true, true⟩), ← chord 0, ← chord 1, ← chord 2,
      ← chord 3, ← chord 4⟩

/-- Bindings that share strokes often. -/
instance (priority := high) : Arbitrary model.Stroke where
  arbitrary := do
    let m ← pick ⟨true, false, false, false⟩ [⟨false, true, false, false⟩, ⟨true, true, false, false⟩]
    pure ⟨m, ← pick .digits [.char 'x', .char 'n']⟩

end Generators
