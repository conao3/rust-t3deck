import Leanassay
import LeanRustGen.Embed.t3deck.h9794019b962b8829.model

open Plausible

namespace Trees

/-! Lean derives no equality for a type that is nested in a list of itself. -/

mutual
  def decideFolder : (a b : model.Folder) → Decidable (a = b)
    | ⟨id, title, threads, folders⟩, ⟨id', title', threads', folders'⟩ =>
      match decEq id id', decEq title title', decEq threads threads', decideFolders folders folders' with
      | isTrue a, isTrue b, isTrue c, isTrue d => isTrue (by rw [a, b, c, d])
      | isFalse a, _, _, _ => isFalse (by simp [a])
      | _, isFalse a, _, _ => isFalse (by simp [a])
      | _, _, isFalse a, _ => isFalse (by simp [a])
      | _, _, _, isFalse a => isFalse (by simp [a])
  def decideFolders : (a b : List model.Folder) → Decidable (a = b)
    | [], [] => isTrue rfl
    | [], _ :: _ => isFalse (by simp)
    | _ :: _, [] => isFalse (by simp)
    | a :: as, b :: bs =>
      match decideFolder a b, decideFolders as bs with
      | isTrue x, isTrue y => isTrue (by rw [x, y])
      | isFalse x, _ => isFalse (by simp [x])
      | _, isFalse x => isFalse (by simp [x])
end

instance : DecidableEq model.Folder := decideFolder

deriving instance DecidableEq for model.Tree
deriving instance DecidableEq for model.Directory

def pick {α : Type} (first : α) (rest : List α) : Gen α := do
  let index ← Gen.choose Nat 0 rest.length (by omega)
  pure ((first :: rest).getD index.val first)

def shuffle {α : Type} (xs : List α) : Gen (List α) :=
  xs.foldlM (init := []) fun done x => do
    let index ← Gen.choose Nat 0 done.length (by omega)
    pure (done.take index.val ++ x :: done.drop index.val)

/-- Few names, so that folders, threads and paths often match. -/
def folderNames : List String := ["a", "b", "c", "d", "e"]

def threadNames : List String := ["s", "t", "u", "v"]

instance (priority := high) : Arbitrary String where
  arbitrary := pick "a" (folderNames ++ folderNames ++ threadNames ++ ["f", "", " "])

/-- Each folder goes to Root or into one of the folders before it. -/
def nest : List model.Folder → Gen (List model.Folder)
  | [] => pure []
  | folder :: rest => do
    let others ← nest rest
    match others with
    | [] => pure [folder]
    | ⟨id, title, threads, folders⟩ :: more =>
      match (← Gen.choose Nat 0 2 (by omega)).val with
      | 0 => pure (folder :: others)
      | 1 => pure (⟨id, title, threads, folders ++ [folder]⟩ :: more)
      | _ => pure (⟨folder.id, folder.title, folder.threads, others⟩ :: [])

/-- Folders around the greatest depth. -/
def chain : Nat → List model.Folder
  | 0 => []
  | depth + 1 => [⟨"n" ++ toString depth, "n", [], chain depth⟩]

/-- Mostly folders that can be stored. The others repeat an id or a thread, or miss an id or a title. -/
def forest : Gen (List model.Folder) := do
  let ids ← shuffle folderNames
  let threads ← shuffle threadNames
  let count ← Gen.choose Nat 0 5 (by omega)
  let folders ← (ids.take count.val).mapM fun id => do
    let index ← Gen.choose Nat 0 5 (by omega)
    pure (id, (threads.drop index.val).take 1)
  let step (state : List model.Folder × List String) (folder : String × List String) :=
    let fresh := folder.2.filter fun thread => !state.2.contains thread
    (state.1 ++ [⟨folder.1, folder.1, fresh, []⟩], state.2 ++ fresh)
  let folders ← nest (folders.foldl step ([], [])).1
  match (← Gen.choose Nat 0 13 (by omega)).val with
  | 0 => pure (folders ++ [⟨"a", "a", [], []⟩])
  | 1 => pure (folders ++ [⟨"f", "f", ["s", "t"], []⟩])
  | 2 => pure (folders ++ [⟨"", "f", [], []⟩])
  | 3 => pure (folders ++ [⟨"f", " ", [], []⟩])
  | 4 | 5 => pure (folders ++ chain (6 + (← Gen.choose Nat 0 3 (by omega)).val))
  | _ => pure folders

instance (priority := high) : Arbitrary (List model.Folder) where
  arbitrary := forest

/-- Mostly trees that can be stored. The others repeat a thread or miss the folder of the unfiled
threads. -/
def tree : Gen model.Tree := do
  let folders ← forest
  let threads ← shuffle threadNames
  let count ← Gen.choose Nat 0 2 (by omega)
  let free := threads.filter fun thread => !(model.filed folders).contains thread
  let own := if (← Gen.choose Nat 0 9 (by omega)).val = 0 then threads else free
  let landing ← match (← Gen.choose Nat 0 9 (by omega)).val with
    | 0 | 1 => pure none
    | 2 => pure (some "gone")
    | _ => pick none ((model.ids folders).map some)
  pure ⟨own.take count.val, folders, landing⟩

/-- Trees with one folder in Root, which can go. -/
def single : Gen model.Tree := do
  let ⟨threads, folders, landing⟩ ← tree
  let landing ← pick landing [landing, some "top"]
  pure ⟨[], [⟨"top", "top", threads, folders⟩], landing⟩

instance (priority := high) : Arbitrary model.Tree where
  arbitrary := do if (← Gen.choose Nat 0 3 (by omega)).val = 0 then single else tree

instance (priority := high) : Arbitrary model.Filer where
  arbitrary := do
    let threads ← shuffle threadNames
    let count ← Gen.choose Nat 0 4 (by omega)
    pure ⟨← tree, threads.take count.val⟩

def somePath : Gen (List String) := do
  let ids ← shuffle folderNames
  let count ← Gen.choose Nat 0 3 (by omega)
  pure (ids.take count.val)

instance (priority := high) : Arbitrary model.Cursor where
  arbitrary := do
    pure ⟨← somePath, (← Gen.choose Nat 0 3 (by omega)).val, ← pick true [false]⟩

instance (priority := high) : Arbitrary model.Column where
  arbitrary := do
    let folders ← shuffle folderNames
    let threads ← shuffle threadNames
    let count ← Gen.choose Nat 0 4 (by omega)
    let selected ← pick none (folderNames.map some)
    pure ⟨1, true, none, folders.take count.val, threads.take count.val, selected⟩

end Trees
