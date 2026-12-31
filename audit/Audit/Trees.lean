import Leanassay
import LeanRustGen.Embed.t3deck.h9794019b962b8829.model

open Plausible

namespace Trees

def pick {α : Type} (first : α) (rest : List α) : Gen α := do
  let index ← Gen.choose Nat 0 rest.length (by omega)
  pure ((first :: rest).getD index.val first)

def some? {α : Type} (max : Nat) (value : Gen α) : Gen (List α) := do
  let count ← Gen.choose Nat 0 max (by omega)
  (List.range count.val).mapM fun _ => value

/-- Few names, so that rules, parents and paths often match. -/
def names : List String := ["b", "c", "d"]

instance (priority := high) : Arbitrary String where
  arbitrary := pick "a" (names ++ ["", " "])

instance (priority := high) : Arbitrary (List Char) where
  arbitrary := some? 6 (pick 'a' ['b', 'A', 'B', '#', ' ', ',', '-', 'é'])

def titles : List String := ["b #a", "#A c", "c #ab", "#b"]

instance (priority := high) : Arbitrary model.Thread where
  arbitrary := do
    let project ← pick "a" names
    pure ⟨← pick "a" names, ← pick "a" titles, project, project, ← pick "a" names,
      ← pick .idle [.input, .working, .done], ← pick true [false], ← pick true [false]⟩

instance (priority := high) : Arbitrary model.Kind where
  arbitrary := do
    match (← Gen.choose Nat 0 6 (by omega)).val with
    | 0 => pure (.auto .unassigned)
    | 1 => pure (.auto (.tag (← pick "a" names)))
    | 2 => pure (.auto (.project (← pick "a" names)))
    | 3 => pure (.auto .all)
    | _ => pure (.manual (← some? 3 (pick "a" names)))

/-- Groups with a parent before them. Every third tree gets one more group, which can repeat an id,
miss a title or have an unknown parent. -/
instance (priority := high) : Arbitrary (List model.Group) where
  arbitrary := do
    let ids := ["a", "b", "c", "d"]
    let count ← Gen.choose Nat 0 4 (by omega)
    let groups ← (List.range count.val).mapM fun index => do
      pure (⟨ids.getD index "a", ← pick "" (ids.take index), "t", ← Arbitrary.arbitrary,
        ← some? 1 (pick .project [.host, .status])⟩ : model.Group)
    if (← Gen.choose Nat 0 2 (by omega)).val = 0 then
      let extra : model.Group := ⟨← Arbitrary.arbitrary, ← Arbitrary.arbitrary, ← Arbitrary.arbitrary,
        .auto .all, ← some? 9 (pick .project [])⟩
      pure (groups ++ [extra])
    else pure groups

instance (priority := high) : Arbitrary model.Tree where
  arbitrary := do
    pure ⟨← Arbitrary.arbitrary, [⟨"b", "b"⟩, ⟨"a", "a"⟩], [⟨"c", "c"⟩],
      ← some? 5 Arbitrary.arbitrary⟩

instance (priority := high) : Arbitrary model.Node where
  arbitrary := do
    let threads ← some? 5 Arbitrary.arbitrary
    pure ⟨← pick "a" names, "a", true, ← some? 2 (pick .project [.host, .status]), threads, threads⟩

end Trees
