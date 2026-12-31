//! Folders: how they are changed, the columns of the sidebar and keyboard movement.

use crate::number;
use crate::shell::{Indicator, ThreadRow};
use async_graphql::SimpleObject;
use model::{Cursor, Filer, Item, Move, Problem, Tree};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

leanfran::lean! {
    /// The verified folders. The page and the settings use the same nested form.
    pub mod model;
    r#"
    /-! Folders. -/

    /-- A folder with its own threads and the folders in it. -/
    structure Folder where
      id : String
      title : String
      threads : List String
      folders : List Folder
      deriving Repr

    /-- What the settings store. A thread that is not in it is unfiled. -/
    structure Tree where
      /-- The threads that the user put directly in Root. -/
      threads : List String
      folders : List Folder
      /-- The folder that shows the unfiled threads. Without one, Root does. -/
      defaultFolder : Option String
      deriving Repr

    /-- The number of levels that the sidebar can show. The first one is Root, so folders nest at most
    seven deep, and every folder can be opened. -/
    def maxLevels : Nat := 8

    /-- A folder without the folders in it. The parent of a folder in Root is `none`. -/
    structure Row where
      id : String
      title : String
      parent : Option String
      threads : List String
      deriving DecidableEq, Repr

    /-- All folders below `parent`, each one before the folders in it. -/
    def rows (parent : Option String) : List Folder → List Row
      | [] => []
      | ⟨id, title, threads, folders⟩ :: rest =>
        ⟨id, title, parent, threads⟩ :: (rows (some id) folders ++ rows parent rest)

    def ids (folders : List Folder) : List String := (rows none folders).map fun row => row.id

    /-- The threads of all folders. -/
    def filed (folders : List Folder) : List String := (rows none folders).flatMap fun row => row.threads

    def height : List Folder → Nat
      | [] => 0
      | ⟨_, _, _, folders⟩ :: rest => max (height folders + 1) (height rest)

    /-- The folder with an id, at any depth. -/
    def find (id : String) : List Folder → Option Folder
      | [] => none
      | ⟨other, title, threads, folders⟩ :: rest =>
        if other = id then some ⟨other, title, threads, folders⟩ else (find id folders).or (find id rest)

    /-- The ids from a folder in Root down to `id`, or nothing for an unknown folder. -/
    def pathTo (id : String) : List Folder → List String
      | [] => []
      | ⟨other, _, _, folders⟩ :: rest =>
        if other = id then [other]
        else
          match pathTo id folders with
          | [] => pathTo id rest
          | below => other :: below

    /-! Stored folders. -/

    inductive Problem where
      | missingId
      | duplicateId (id : String)
      | missingTitle (id : String)
      | duplicateThread (thread : String)
      | tooDeep
      | unknownFolder (id : String)
      /-- A folder cannot move into itself or into a folder in it. -/
      | intoItself
      deriving DecidableEq, Repr

    def isBlank (text : String) : Bool := text.toList.all Char.isWhitespace

    /-- The first element that occurs again. -/
    def repeated : List String → Option String
      | [] => none
      | first :: rest => if rest.contains first then some first else repeated rest

    /-- Why the folders cannot be stored. -/
    def folderProblem (folders : List Folder) : Option Problem :=
      if (ids folders).contains "" then some .missingId
      else
        match repeated (ids folders) with
        | some id => some (.duplicateId id)
        | none =>
          match (rows none folders).find? fun row => isBlank row.title with
          | some row => some (.missingTitle row.id)
          | none =>
            match repeated (filed folders) with
            | some thread => some (.duplicateThread thread)
            | none => if maxLevels ≤ height folders then some .tooDeep else none

    def checked (folders : List Folder) : Except Problem (List Folder) :=
      match folderProblem folders with
      | some problem => .error problem
      | none => .ok folders

    /-! Changes. A directory is a folder, or Root without an id. -/

    /-- Adds a folder at the end of the folder `target`. -/
    def put (target : String) (added : Folder) : List Folder → List Folder
      | [] => []
      | ⟨id, title, threads, folders⟩ :: rest =>
        let below := put target added folders
        ⟨id, title, threads, if id = target then below ++ [added] else below⟩ :: put target added rest

    def insert (target : Option String) (added : Folder) (folders : List Folder) : List Folder :=
      match target with
      | some id => put id added folders
      | none => folders ++ [added]

    /-- Takes a folder out, with everything in it. -/
    def remove (id : String) : List Folder → List Folder
      | [] => []
      | ⟨other, title, threads, folders⟩ :: rest =>
        if other = id then remove id rest
        else ⟨other, title, threads, remove id folders⟩ :: remove id rest

    /-- The directory that does not exist. -/
    def unknown (target : Option String) (folders : List Folder) : Option Problem :=
      target.bind fun id => if (ids folders).contains id then none else some (.unknownFolder id)

    def createFolder (folders : List Folder) (parent : Option String) (id title : String) :
        Except Problem (List Folder) :=
      match unknown parent folders with
      | some problem => .error problem
      | none => checked (insert parent ⟨id, title, [], []⟩ folders)

    /-- Moves a folder with everything in it to the end of a directory. -/
    def moveFolder (folders : List Folder) (id : String) (target : Option String) :
        Except Problem (List Folder) :=
      match find id folders with
      | none => .error (.unknownFolder id)
      | some moved =>
        match unknown target folders with
        | some problem => .error problem
        | none =>
          if target.any (ids [moved]).contains then .error .intoItself
          else checked (insert target moved (remove id folders))

    def retitle (id title : String) : List Folder → List Folder
      | [] => []
      | ⟨other, before, threads, folders⟩ :: rest =>
        ⟨other, if other = id then title else before, threads, retitle id title folders⟩
          :: retitle id title rest

    def renameFolder (folders : List Folder) (id title : String) : Except Problem (List Folder) :=
      match unknown (some id) folders with
      | some problem => .error problem
      | none => checked (retitle id title folders)

    /-- Whether the move of `id` swaps these two neighbors. -/
    def swaps (id : String) (down : Bool) (first second : String) : Bool :=
      (if down then first else second) = id

    /-- Swaps a folder with the next or the previous one in its directory. -/
    def swap (id : String) (down : Bool) : List Folder → List Folder
      | [] => []
      | [⟨other, title, threads, folders⟩] => [⟨other, title, threads, swap id down folders⟩]
      | ⟨other, title, threads, folders⟩ :: next :: rest =>
        if swaps id down other next.id then next :: ⟨other, title, threads, folders⟩ :: rest
        else ⟨other, title, threads, swap id down folders⟩ :: swap id down (next :: rest)

    /-- Moves a folder one place. The first and the last place are the ends. -/
    def reorderFolder (folders : List Folder) (id : String) (down : Bool) :
        Except Problem (List Folder) :=
      match unknown (some id) folders with
      | some problem => .error problem
      | none => .ok (swap id down folders)

    /-- Takes a thread out of every folder and puts it in the folder `target`. -/
    def file (thread : String) (target : Option String) : List Folder → List Folder
      | [] => []
      | ⟨id, title, threads, folders⟩ :: rest =>
        let others := threads.filter fun other => other ≠ thread
        ⟨id, title, if target = some id then thread :: others else others, file thread target folders⟩
          :: file thread target rest

    /-! The tree: the threads in Root and the folder of the unfiled threads besides the folders. -/

    /-- Every thread that has a place of its own. -/
    def stored (tree : Tree) : List String := tree.threads ++ filed tree.folders

    /-- Why the tree cannot be stored. -/
    def problem (tree : Tree) : Option Problem :=
      match folderProblem tree.folders with
      | some problem => some problem
      | none =>
        match repeated (stored tree) with
        | some thread => some (.duplicateThread thread)
        | none => unknown tree.defaultFolder tree.folders

    /-- Moves a thread to a folder, or to Root without a target. -/
    def moveThread (tree : Tree) (thread : String) (target : Option String) : Except Problem Tree :=
      match unknown target tree.folders with
      | some problem => .error problem
      | none =>
        let others := tree.threads.filter fun other => other ≠ thread
        .ok ⟨if target = none then thread :: others else others, file thread target tree.folders,
          tree.defaultFolder⟩

    /-- The directory that holds a folder. -/
    def parentOf (id : String) (folders : List Folder) : Option String :=
      ((rows none folders).find? fun row => row.id = id).bind fun row => row.parent

    /-- What a deleted folder leaves. -/
    structure Deleted where
      tree : Tree
      /-- The threads that were stored in the folder or in a folder in it. -/
      threads : List String
      /-- Whether the unfiled threads were in it too. -/
      hadUnfiled : Bool
      deriving Repr

    /-- Deletes a folder with everything in it. When it showed the unfiled threads, the directory above
    shows them from then on. -/
    def deleteFolder (tree : Tree) (id : String) : Except Problem Deleted :=
      match find id tree.folders with
      | none => .error (.unknownFolder id)
      | some gone =>
        let hadUnfiled := tree.defaultFolder.any (ids [gone]).contains
        .ok ⟨⟨tree.threads, remove id tree.folders,
            if hadUnfiled then parentOf id tree.folders else tree.defaultFolder⟩,
          filed [gone], hadUnfiled⟩

    /-- Those of the threads `live` that were in the deleted folder. -/
    def leaving (tree : Tree) (deleted : Deleted) (live : List String) : List String :=
      let places := stored tree
      live.filter fun thread =>
        deleted.threads.contains thread || (deleted.hadUnfiled && !places.contains thread)

    /-- Puts everything into a new folder, which makes room for a level above. -/
    def wrapInbox (tree : Tree) (id : String) : Except Problem Tree :=
      let after : Tree := ⟨[], [⟨id, "Inbox", tree.threads, tree.folders⟩], tree.defaultFolder.or (some id)⟩
      match problem after with
      | some problem => .error problem
      | none => .ok after

    /-- Takes the only folder of Root away and leaves what is in it. Nothing happens when Root holds
    anything else. -/
    def unwrapTop (tree : Tree) : Option Tree :=
      match tree.threads, tree.folders with
      | [], [⟨id, _, threads, folders⟩] =>
        some ⟨threads, folders, if tree.defaultFolder = some id then none else tree.defaultFolder⟩
      | _, _ => none

    /-! What the changes do. -/

    theorem forest {P : List Folder → Prop} (nil : P [])
        (cons : ∀ id title threads folders rest, P folders → P rest →
          P (⟨id, title, threads, folders⟩ :: rest)) : ∀ folders, P folders
      | [] => nil
      | ⟨id, title, threads, folders⟩ :: rest =>
        cons id title threads folders rest (forest nil cons folders) (forest nil cons rest)

    theorem rows_parent (p q : Option String) (folders : List Folder) :
        (rows p folders).map (fun row => (row.id, row.threads))
          = (rows q folders).map (fun row => (row.id, row.threads)) := by
      match folders with
      | [] => simp [rows]
      | ⟨id, title, threads, folders⟩ :: rest => simp [rows, rows_parent p q rest]

    theorem rows_ids (parent : Option String) (folders : List Folder) :
        (rows parent folders).map (fun row => row.id) = ids folders := by
      have := congrArg (List.map Prod.fst) (rows_parent parent none folders)
      simpa [ids, Function.comp_def] using this

    theorem rows_filed (parent : Option String) (folders : List Folder) :
        (rows parent folders).flatMap (fun row => row.threads) = filed folders := by
      have := congrArg (List.flatMap Prod.snd) (rows_parent parent none folders)
      simpa [filed, List.flatMap_map] using this

    theorem rows_titles (parent : Option String) (folders : List Folder) :
        (rows parent folders).map (fun row => row.title) = (rows none folders).map fun row => row.title := by
      match folders with
      | [] => simp [rows]
      | ⟨id, title, threads, folders⟩ :: rest => simp [rows, rows_titles parent rest]

    theorem ids_cons (id title : String) (threads : List String) (folders rest : List Folder) :
        ids (⟨id, title, threads, folders⟩ :: rest) = id :: (ids folders ++ ids rest) := by
      rw [ids, rows, List.map_cons, List.map_append, rows_ids, rows_ids]

    theorem filed_cons (id title : String) (threads : List String) (folders rest : List Folder) :
        filed (⟨id, title, threads, folders⟩ :: rest) = threads ++ (filed folders ++ filed rest) := by
      rw [filed, rows, List.flatMap_cons, List.flatMap_append, rows_filed, rows_filed]

    theorem ids_nil : ids [] = [] := by simp [ids, rows]
    theorem filed_nil : filed [] = [] := by simp [filed, rows]

    theorem rows_append (parent : Option String) (a b : List Folder) :
        rows parent (a ++ b) = rows parent a ++ rows parent b := by
      induction a with
      | nil => simp [rows]
      | cons first rest ih => obtain ⟨id, title, threads, folders⟩ := first; simp [rows, ih]

    theorem ids_append (a b : List Folder) : ids (a ++ b) = ids a ++ ids b := by
      simp [ids, rows_append]

    /-- Renaming changes one title and nothing else. -/
    theorem retitle_rows (id title : String) (parent : Option String) (folders : List Folder) :
        rows parent (retitle id title folders)
          = (rows parent folders).map fun row => if row.id = id then { row with title := title } else row := by
      induction folders using forest generalizing parent with
      | nil => simp [retitle, rows]
      | cons other before threads folders rest ih1 ih2 =>
        simp only [retitle, rows, ih1, ih2, List.map_cons, List.map_append]
        split <;> rfl

    theorem file_rows (thread : String) (target parent : Option String) (folders : List Folder) :
        rows parent (file thread target folders)
          = (rows parent folders).map fun row => { row with threads :=
              (if target = some row.id then [thread] else []) ++ row.threads.filter (fun t => t ≠ thread) } := by
      induction folders using forest generalizing parent with
      | nil => simp [file, rows]
      | cons id title threads folders rest ih1 ih2 =>
        simp only [file, rows, ih1, ih2, List.map_cons, List.map_append]
        split <;> simp

    theorem repeated_none (texts : List String) : repeated texts = none ↔ texts.Nodup := by
      induction texts with
      | nil => simp [repeated]
      | cons first rest ih => by_cases h : first ∈ rest <;> simp [repeated, h, ih]

    theorem repeated_some (texts : List String) (text : String) (h : repeated texts = some text) :
        1 < texts.count text := by
      induction texts with
      | nil => simp [repeated] at h
      | cons first rest ih =>
        simp only [repeated] at h
        split at h
        . next hm =>
          simp at h hm; subst h
          have := List.count_pos_iff.2 hm
          simp; omega
        . have := ih h
          rw [List.count_cons]; omega

    /-- Folders are stored exactly when their ids are there and differ, every folder has a title, no
    thread is in two places, and Root and the folders fit into eight levels. -/
    theorem folderProblem_none_iff (folders : List Folder) :
        (folderProblem folders).isNone
          = (!(ids folders).contains "" && decide (ids folders).Nodup
            && (rows none folders).all (fun row => !isBlank row.title)
            && decide (filed folders).Nodup && decide (height folders < 8)) := by
      have h1 := repeated_none (ids folders)
      have h2 := repeated_none (filed folders)
      have h3 : ((rows none folders).find? fun row => isBlank row.title) = none
          ↔ (rows none folders).all (fun row => !isBlank row.title) = true := by simp
      rw [Bool.eq_iff_iff]
      simp only [Bool.and_eq_true, decide_eq_true_eq, ← h1, ← h2, ← h3]
      unfold folderProblem
      cases (ids folders).contains "" with
      | true => simp
      | false =>
        cases repeated (ids folders) with
        | some => simp
        | none =>
          cases (rows none folders).find? fun row => isBlank row.title with
          | some => simp
          | none =>
            cases repeated (filed folders) with
            | some => simp
            | none => by_cases h : 8 ≤ height folders <;> simp [maxLevels, h] <;> omega

    /-- The reported problem is there. -/
    theorem folderProblem_names (folders : List Folder) :
        (match folderProblem folders with
          | none => true
          | some .missingId => (ids folders).contains ""
          | some (.duplicateId id) => decide (1 < (ids folders).count id)
          | some (.missingTitle id) => (rows none folders).any fun row => row.id = id && isBlank row.title
          | some (.duplicateThread thread) => decide (1 < (filed folders).count thread)
          | some .tooDeep => decide (8 ≤ height folders)
          | some _ => false) = true := by
      unfold folderProblem
      cases h1 : (ids folders).contains "" with
      | true => simp
      | false =>
        cases h2 : repeated (ids folders) with
        | some id => simpa using repeated_some _ _ h2
        | none =>
          cases h3 : (rows none folders).find? fun row => isBlank row.title with
          | some row =>
            have hb := List.find?_some h3
            have hm := List.mem_of_find?_eq_some h3
            simp only [Bool.false_eq_true, ite_false, List.any_eq_true]
            exact ⟨row, hm, by simpa using hb⟩
          | none =>
            cases h4 : repeated (filed folders) with
            | some thread => simpa using repeated_some _ _ h4
            | none => by_cases h : 8 ≤ height folders <;> simp [maxLevels, h]

    theorem valid_spec (folders : List Folder) (h : (folderProblem folders).isSome = false) :
        (ids folders).Nodup ∧ (filed folders).Nodup ∧ height folders < 8 := by
      have := folderProblem_none_iff folders
      rw [show (folderProblem folders).isNone = true by simpa using h] at this
      simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.true_eq] at this
      exact ⟨this.1.1.1.2, this.1.2, this.2⟩

    theorem checked_ok (folders after : List Folder) (h : checked folders = .ok after) :
        after = folders ∧ folderProblem folders = none := by
      unfold checked at h
      split at h
      . simp at h
      . next hp => simp at h; exact ⟨h.symm, hp⟩

    /-- The folders directly in a directory, in their order. -/
    def within (parent directory : Option String) (folders : List Folder) : List String :=
      ((rows parent folders).filter fun row => row.parent = directory).map fun row => row.id

    theorem within_nil (q p : Option String) : within q p [] = [] := by simp [within, rows]

    theorem within_cons (q p : Option String) (id title : String) (threads : List String)
        (folders rest : List Folder) :
        within q p (⟨id, title, threads, folders⟩ :: rest)
          = (if q = p then [id] else []) ++ (within (some id) p folders ++ within q p rest) := by
      by_cases h : q = p <;> simp [within, rows, h]

    theorem within_append (q p : Option String) (a b : List Folder) :
        within q p (a ++ b) = within q p a ++ within q p b := by simp [within, rows_append]

    theorem within_empty (q p : Option String) (folders : List Folder) (h : q ≠ p)
        (hp : ∀ id ∈ ids folders, p ≠ some id) : within q p folders = [] := by
      induction folders using forest generalizing q with
      | nil => exact within_nil q p
      | cons id title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append] at hp
        rw [within_cons, ih1 _ (hp id (.inl rfl)).symm (fun i hi => hp i (.inr (.inl hi))),
          ih2 _ h (fun i hi => hp i (.inr (.inr hi)))]
        simp [h]

    theorem within_ids (q p : Option String) (folders : List Folder) :
        ∀ id ∈ within q p folders, id ∈ ids folders := by
      intro id h
      simp only [within, List.mem_map, List.mem_filter] at h
      obtain ⟨row, ⟨hm, -⟩, rfl⟩ := h
      rw [← rows_ids q]
      exact List.mem_map_of_mem hm

    /-- Two parts of a tree that share no ids do not hold the same directory. -/
    theorem within_comm (q q' p : Option String) (a b : List Folder) (hq : q ≠ q')
        (hab : ∀ id ∈ ids a, id ∉ ids b) (ha : ∀ id ∈ ids b, q ≠ some id) (hb : ∀ id ∈ ids a, q' ≠ some id) :
        within q p a ++ within q' p b = within q' p b ++ within q p a := by
      by_cases h : q ≠ p ∧ ∀ id ∈ ids a, p ≠ some id
      . simp [within_empty q p a h.1 h.2]
      . have : within q' p b = [] := by
          apply within_empty
          . intro e; subst e
            exact h ⟨hq, hb⟩
          . intro id hi e; subst e
            exact h ⟨ha id hi, fun i hi' e => by simp at e; subst e; exact hab _ hi' hi⟩
        simp [this]

    theorem put_missing (target : String) (added : Folder) (folders : List Folder)
        (h : target ∉ ids folders) : put target added folders = folders := by
      induction folders using forest with
      | nil => simp [put]
      | cons id title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, not_or] at h
        simp [put, ih1 h.2.1, ih2 h.2.2, Ne.symm h.1]

    theorem remove_missing (id : String) (folders : List Folder) (h : id ∉ ids folders) :
        remove id folders = folders := by
      induction folders using forest with
      | nil => simp [remove]
      | cons other title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, not_or] at h
        simp [remove, ih1 h.2.1, ih2 h.2.2, Ne.symm h.1]

    theorem find_none (id : String) (folders : List Folder) : find id folders = none ↔ id ∉ ids folders := by
      induction folders using forest with
      | nil => simp [find, ids_nil]
      | cons other title threads folders rest ih1 ih2 =>
        simp only [find, ids_cons, List.mem_cons, List.mem_append]
        by_cases h : other = id
        . simp [h]
        . simp [h, Ne.symm h, ih1, ih2]

    theorem find_id (id : String) (folders : List Folder) (found : Folder) (h : find id folders = some found) :
        found.id = id := by
      induction folders using forest with
      | nil => simp [find] at h
      | cons other title threads folders rest ih1 ih2 =>
        simp only [find] at h
        split at h
        . next e => simp at h; subst h; exact e
        . cases hf : find id folders with
          | none => simp [hf] at h; exact ih2 h
          | some x => simp [hf] at h; subst h; exact ih1 hf

    theorem find_ids (id : String) (folders : List Folder) (found : Folder) (h : find id folders = some found) :
        ∀ i ∈ ids [found], i ∈ ids folders := by
      induction folders using forest with
      | nil => simp [find] at h
      | cons other title threads folders rest ih1 ih2 =>
        simp only [find] at h
        intro i hi
        rw [ids_cons, List.mem_cons, List.mem_append]
        split at h
        . simp at h; subst h; simp [ids_cons, ids_nil] at hi; exact hi.imp_right .inl
        . cases hf : find id folders with
          | none => simp [hf] at h; exact .inr (.inr (ih2 h i hi))
          | some x => simp [hf] at h; subst h; exact .inr (.inl (ih1 hf i hi))

    theorem put_within (target : String) (added : Folder) (q p : Option String) (folders : List Folder)
        (hn : (ids folders).Nodup) (ht : target ∈ ids folders) (hq : q ≠ some target)
        (hf : ∀ i ∈ ids folders, q ≠ some i)
        (ha : ∀ i ∈ ids folders, i ∉ ids [added]) (hqa : ∀ i ∈ ids [added], q ≠ some i) :
        within q p (put target added folders)
          = within q p folders ++ within (some target) p [added] := by
      induction folders using forest generalizing q with
      | nil => simp [ids_nil] at ht
      | cons id title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, List.nodup_cons, List.nodup_append, not_or]
          at hn ht hf ha
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        have comm (htr : target ∉ ids rest) := within_comm (some target) q p [added] rest hq.symm
          (fun i hi hr => ha i (.inr (.inr hr)) hi)
          (fun i hi e => by simp at e; subst e; exact htr hi)
          hqa
        simp only [put, within_cons]
        by_cases e : id = target
        . subst e
          rw [put_missing _ _ _ hib, put_missing _ _ _ hir]
          simp only [ite_true, within_append, List.append_assoc, comm hir]
        . simp only [e, ite_false]
          rcases ht with ht | ht | ht
          . exact absurd ht.symm e
          . have hr : target ∉ ids rest := fun hr => hbr _ ht _ hr rfl
            rw [put_missing _ _ rest hr, ih1 (some id) hnb ht (by simpa using e)
              (fun i hi e => by simp at e; subst e; exact hib hi)
              (fun i hi => ha i (.inr (.inl hi)))
              (fun i hi e => by simp at e; subst e; exact ha _ (.inl rfl) hi)]
            simp only [List.append_assoc, comm hr]
          . have hb : target ∉ ids folders := fun hb => hbr _ hb _ ht rfl
            rw [put_missing _ _ folders hb, ih2 q hnr ht hq (fun i hi => hf i (.inr (.inr hi)))
              (fun i hi => ha i (.inr (.inr hi))) hqa]
            simp only [List.append_assoc]

    theorem filter_missing (id : String) (list : List String) (h : id ∉ list) :
        list.filter (fun i => i ≠ id) = list := by
      rw [List.filter_eq_self]; intro i hi; simp; rintro rfl; exact h hi

    theorem remove_within (id : String) (q p : Option String) (folders : List Folder) (moved : Folder)
        (hn : (ids folders).Nodup) (hm : find id folders = some moved)
        (hf : ∀ i ∈ ids folders, q ≠ some i) :
        (within q p folders).filter (fun i => i ≠ id)
          = within q p (remove id folders) ++ within (some id) p moved.folders := by
      induction folders using forest generalizing q with
      | nil => simp [find] at hm
      | cons other title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, List.nodup_cons, List.nodup_append, not_or]
          at hn hf
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        have keep (q' : Option String) (fs : List Folder) (h : id ∉ ids fs) :
            (within q' p fs).filter (fun i => i ≠ id) = within q' p fs :=
          filter_missing _ _ fun hi => h (within_ids _ _ _ _ hi)
        simp only [find] at hm
        simp only [remove, within_cons, List.filter_append]
        by_cases e : other = id
        . subst e
          simp only [ite_true, Option.some.injEq] at hm ⊢
          subst hm
          rw [keep _ _ hib, keep _ _ hir, remove_missing _ _ hir]
          have : (if q = p then [other] else []).filter (fun i => i ≠ other) = [] := by split <;> simp
          rw [this, List.nil_append]
          exact within_comm _ _ _ _ _ (hf other (.inl rfl)).symm (fun i hi hr => hbr _ hi _ hr rfl)
            (fun i hi e => by simp at e; subst e; exact hir hi) (fun i hi => hf i (.inr (.inl hi)))
        . have head : (if q = p then [other] else []).filter (fun i => i ≠ id)
              = if q = p then [other] else [] := by split <;> simp [e]
          simp only [e, ite_false, within_cons, head] at hm ⊢
          cases hb : find id folders with
          | none =>
            have := (find_none _ _).1 hb
            simp only [hb, Option.none_or] at hm
            rw [keep _ _ this, remove_missing _ _ this, ih2 q hnr hm (fun i hi => hf i (.inr (.inr hi)))]
            simp only [List.append_assoc]
          | some found =>
            simp only [hb, Option.some_or, Option.some.injEq] at hm
            subst hm
            have inb : id ∈ ids folders := by
              by_cases h : id ∈ ids folders
              . exact h
              . rw [(find_none _ _).2 h] at hb; simp at hb
            have hr : id ∉ ids rest := fun hr => hbr _ inb _ hr rfl
            have sub := find_ids _ _ _ hb
            have inside : ∀ i ∈ ids found.folders, i ∈ ids folders := by
              intro i hi
              obtain ⟨a, b, c, d⟩ := found
              exact sub i (by simp [ids_cons]; exact .inr (.inl hi))
            rw [keep _ _ hr, remove_missing _ _ hr, ih1 (some other) hnb hb
              (fun i hi e => by simp at e; subst e; exact hib hi)]
            have := within_comm (some id) q p found.folders rest (hf id (.inr (.inl inb))).symm
              (fun i hi hr => hbr _ (inside i hi) _ hr rfl)
              (fun i hi e => by simp at e; subst e; exact hr hi)
              (fun i hi => hf i (.inr (.inl (inside i hi))))
            simp only [List.append_assoc, this]

    theorem remove_ids (id : String) (folders : List Folder) (moved : Folder)
        (hn : (ids folders).Nodup) (hm : find id folders = some moved) :
        (ids folders).Perm (ids (remove id folders) ++ ids [moved]) := by
      induction folders using forest with
      | nil => simp [find] at hm
      | cons other title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.nodup_cons, List.mem_append, List.nodup_append, not_or] at hn
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [find] at hm
        by_cases e : other = id
        . subst e
          simp only [ite_true, Option.some.injEq] at hm
          subst hm
          simp only [remove, ite_true, remove_missing _ _ hir, ids_cons, ids_nil, List.append_nil]
          exact (List.perm_append_comm (l₁ := other :: ids folders)).trans (.refl _)
        . simp only [e, ite_false, remove, ids_cons] at hm ⊢
          cases hb : find id folders with
          | none =>
            have := (find_none _ _).1 hb
            simp only [hb, Option.none_or] at hm
            rw [remove_missing _ _ this]
            simpa using (ih2 hnr hm).append_left (ids folders)
          | some found =>
            simp only [hb, Option.some_or, Option.some.injEq] at hm
            subst hm
            have inb : id ∈ ids folders := by
              by_cases h : id ∈ ids folders
              . exact h
              . rw [(find_none _ _).2 h] at hb; simp at hb
            have hr : id ∉ ids rest := fun hr => hbr _ inb _ hr rfl
            rw [remove_missing _ _ hr]
            have := (ih1 hnb hb).append_right (ids rest)
            simp only [List.cons_append, List.perm_cons, List.append_assoc] at this ⊢
            exact this.trans (List.perm_append_comm.append_left _)

    theorem remove_rows (id : String) (q target : Option String) (folders : List Folder) (moved : Folder)
        (hn : (ids folders).Nodup) (hm : find id folders = some moved) :
        ((rows q folders).map fun row => if row.id = id then { row with parent := target } else row).Perm
          (rows q (remove id folders) ++ rows target [moved]) := by
      have keep (q' : Option String) (fs : List Folder) (h : id ∉ ids fs) :
          ((rows q' fs).map fun row => if row.id = id then { row with parent := target } else row)
            = rows q' fs := by
        conv => rhs; rw [← List.map_id (rows q' fs)]
        apply List.map_congr_left
        intro row hr
        have : row.id ≠ id := fun e => h (by rw [← rows_ids q', ← e]; exact List.mem_map_of_mem hr)
        simp [this]
      induction folders using forest generalizing q with
      | nil => simp [find] at hm
      | cons other title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.nodup_cons, List.mem_append, List.nodup_append, not_or] at hn
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [find] at hm
        simp only [rows, List.map_cons, List.map_append]
        by_cases e : other = id
        . subst e
          simp only [ite_true, Option.some.injEq] at hm
          subst hm
          simp only [remove, ite_true, remove_missing _ _ hir, keep _ _ hib, keep _ _ hir, rows, List.append_nil]
          exact List.perm_append_comm (l₁ := _ :: rows (some other) folders)
        . simp only [e, ite_false, remove, rows] at hm ⊢
          cases hb : find id folders with
          | none =>
            have := (find_none _ _).1 hb
            simp only [hb, Option.none_or] at hm
            rw [remove_missing _ _ this, keep _ _ this]
            simpa using (ih2 q hnr hm).append_left (rows (some other) folders)
          | some found =>
            simp only [hb, Option.some_or, Option.some.injEq] at hm
            subst hm
            have inb : id ∈ ids folders := by
              by_cases h : id ∈ ids folders
              . exact h
              . rw [(find_none _ _).2 h] at hb; simp at hb
            have hr : id ∉ ids rest := fun hr => hbr _ inb _ hr rfl
            rw [remove_missing _ _ hr, keep _ _ hr]
            have := (ih1 (some other) hnb hb).append_right (rows q rest)
            simp only [List.cons_append, List.perm_cons, List.append_assoc] at this ⊢
            exact this.trans (List.perm_append_comm.append_left _)

    theorem put_rows (target : String) (added : Folder) (q : Option String) (folders : List Folder)
        (hn : (ids folders).Nodup) (ht : target ∈ ids folders) :
        (rows q (put target added folders)).Perm (rows q folders ++ rows (some target) [added]) := by
      induction folders using forest generalizing q with
      | nil => simp [ids_nil] at ht
      | cons id title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, List.nodup_cons, List.nodup_append, not_or]
          at hn ht
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [put, rows, List.cons_append, List.perm_cons]
        by_cases e : id = target
        . subst e
          rw [put_missing _ _ _ hib, put_missing _ _ _ hir]
          simp only [ite_true, rows_append, List.append_assoc]
          exact List.perm_append_comm.append_left _
        . simp only [e, ite_false]
          rcases ht with ht | ht | ht
          . exact absurd ht.symm e
          . have hr : target ∉ ids rest := fun hr => hbr _ ht _ hr rfl
            rw [put_missing _ _ rest hr]
            have := (ih1 (some id) hnb ht).append_right (rows q rest)
            simp only [List.append_assoc] at this ⊢
            exact this.trans (List.perm_append_comm.append_left _)
          . have hb : target ∉ ids folders := fun hb => hbr _ hb _ ht rfl
            rw [put_missing _ _ folders hb]
            simpa using (ih2 q hnr ht).append_left (rows (some id) folders)

    /-- What a directory holds. -/
    def siblings (folders : List Folder) (directory : Option String) : List String :=
      within none directory folders

    theorem unknown_none (target : Option String) (folders : List Folder)
        (h : unknown target folders = none) : ∀ id, target = some id → id ∈ ids folders := by
      intro id e
      subst e
      simpa [unknown] using h

    /-- Adding a folder to a directory puts it last there, and changes no other directory. -/
    theorem insert_siblings (target p : Option String) (added : Folder) (folders : List Folder)
        (hn : (ids folders).Nodup) (ht : ∀ id, target = some id → id ∈ ids folders)
        (ha : ∀ i ∈ ids folders, i ∉ ids [added]) :
        siblings (insert target added folders) p = siblings folders p ++ within target p [added] := by
      cases target with
      | none => exact within_append _ _ _ _
      | some target =>
        exact put_within target added none p folders hn (ht _ rfl) (by simp) (by simp) ha (by simp)

    theorem insert_rows (target : Option String) (added : Folder) (folders : List Folder)
        (hn : (ids folders).Nodup) (ht : ∀ id, target = some id → id ∈ ids folders) :
        (rows none (insert target added folders)).Perm (rows none folders ++ rows target [added]) := by
      cases target with
      | none => simp [insert, rows_append]
      | some target => exact put_rows target added none folders hn (ht _ rfl)

    theorem insert_ids (target : Option String) (added : Folder) (folders : List Folder)
        (hn : (ids folders).Nodup) (ht : ∀ id, target = some id → id ∈ ids folders) :
        (ids (insert target added folders)).Perm (ids folders ++ ids [added]) := by
      have := (insert_rows target added folders hn ht).map fun row => row.id
      simpa only [List.map_append, rows_ids] using this

    /-- Root and every folder. -/
    def directories (folders : List Folder) : List (Option String) :=
      none :: (ids folders).map some

    /-- A new folder is empty and the last one of its directory. Everything else stays. -/
    theorem create_spec (folders : List Folder) (parent : Option String) (id title : String) :
        (folderProblem folders).isSome = true ∨ (createFolder folders parent id title).toOption.all (fun after =>
          (folderProblem after).isNone
            && decide ((rows none after).Perm (rows none folders ++ [⟨id, title, parent, []⟩]))
            && (directories folders).all fun p =>
              siblings after p = siblings folders p ++ if parent = p then [id] else []) = true := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have hn := (valid_spec folders hv).1
        unfold createFolder
        cases hu : unknown parent folders with
        | some => rfl
        | none =>
          have ht := unknown_none _ _ hu
          cases hc : checked (insert parent ⟨id, title, [], []⟩ folders) with
          | error => simp [Except.toOption]
          | ok after =>
            obtain ⟨rfl, hp⟩ := checked_ok _ _ hc
            have nodup : (ids (insert parent ⟨id, title, [], []⟩ folders)).Nodup :=
              (valid_spec _ (by simp [hp])).1
            rw [(insert_ids _ _ _ hn ht).nodup_iff, List.nodup_append] at nodup
            have hs (p : Option String) := insert_siblings parent p ⟨id, title, [], []⟩ folders hn ht
              (fun i hi hi' => nodup.2.2 i hi i hi' rfl)
            have hr := insert_rows parent ⟨id, title, [], []⟩ folders hn ht
            simp only [rows, List.append_nil] at hr
            simp only [Except.toOption, Option.all_some, hp, Option.isNone_none, hs, within_cons, within_nil,
              List.append_nil, hr, decide_true, Bool.and_self, Bool.true_and,
                  List.all_eq_true, implies_true]

    /-- A new folder is refused in an unknown directory, without an id or a title, with an id that is
    taken, and below the last level. -/
    theorem create_refused (folders : List Folder) (parent : Option String) (id title : String) :
        (folderProblem folders).isSome = true ∨
          (match createFolder folders parent id title with
            | .error (.unknownFolder i) => parent = some i && !(ids folders).contains i
            | .error .missingId => id = ""
            | .error (.duplicateId i) => i = id && (ids folders).contains id
            | .error (.missingTitle i) => i = id && isBlank title
            | .error .tooDeep => decide (8 ≤ height (insert parent ⟨id, title, [], []⟩ folders))
            | .error _ => false
            | .ok _ => parent.all (ids folders).contains) = true := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have valid := folderProblem_none_iff folders
        rw [show (folderProblem folders).isNone = true by simpa using hv] at valid
        simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.true_eq, Bool.not_eq_true'] at valid
        obtain ⟨⟨⟨⟨blank, hn⟩, titles⟩, once⟩, -⟩ := valid
        unfold createFolder
        cases hu : unknown parent folders with
        | some =>
          cases parent with
          | none => simp [unknown] at hu
          | some parent =>
            simp only [unknown, Option.bind_some] at hu
            split at hu
            . simp at hu
            . next h => simp at hu; subst hu; simpa using h
        | none =>
          have ht := unknown_none _ _ hu
          have hr := insert_rows parent ⟨id, title, [], []⟩ folders hn ht
          have hi := insert_ids parent ⟨id, title, [], []⟩ folders hn ht
          have hf : (filed (insert parent ⟨id, title, [], []⟩ folders)).Perm (filed folders) := by
            have := hr.flatMap_right fun row => row.threads
            simpa [rows, filed] using this
          cases hc : checked (insert parent ⟨id, title, [], []⟩ folders) with
          | ok =>
            cases parent with
            | none => rfl
            | some parent => simpa using ht parent rfl
          | error reason =>
            have names := folderProblem_names (insert parent ⟨id, title, [], []⟩ folders)
            unfold checked at hc
            split at hc
            . next reason' hp =>
              simp at hc; subst hc
              rw [hp] at names
              cases reason' with
              | missingId =>
                simp only [List.contains_eq_mem, decide_eq_true_eq, hi.mem_iff, List.mem_append, ids_cons,
                  ids_nil, List.append_nil, List.mem_singleton] at names blank ⊢
                simp only [decide_eq_false_iff_not] at blank
                exact (names.resolve_left blank).symm
              | duplicateId i =>
                simp only [decide_eq_true_eq, hi.count_eq, List.count_append, ids_cons, ids_nil, List.append_nil]
                  at names
                have := List.nodup_iff_count.1 hn i
                by_cases e : i = id
                . subst e
                  simp at names
                  simpa using names
                . have : [id].count i = 0 := by simp [List.count_eq_zero, e]
                  omega
              | missingTitle i =>
                simp only [List.any_eq_true, hr.mem_iff, List.mem_append, rows, List.append_nil,
                  List.mem_singleton] at names
                obtain ⟨row, hm | rfl, hb⟩ := names
                . have := List.all_eq_true.1 titles row hm
                  simp_all
                . simp at hb; simp [hb]
              | duplicateThread t =>
                simp only [decide_eq_true_eq] at names
                have := List.nodup_iff_count.1 (hf.nodup_iff.2 once) t
                omega
              | tooDeep => simpa using names
              | unknownFolder => simp at names
              | intoItself => simp at names
            . simp at hc

    /-- A moved folder is the last one of its new directory and keeps everything in it. All other folders
    keep their directory and their order. -/
    theorem move_spec (folders : List Folder) (id : String) (target : Option String) :
        (folderProblem folders).isSome = true ∨ (moveFolder folders id target).toOption.all (fun after =>
          (folderProblem after).isNone
            && decide ((rows none after).Perm ((rows none folders).map fun row =>
                if row.id = id then { row with parent := target } else row))
            && (directories folders).all fun p => siblings after p
              = (siblings folders p).filter (fun i => i ≠ id) ++ if target = p then [id] else [])
          = true := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have hn := (valid_spec folders hv).1
        unfold moveFolder
        cases hf : find id folders with
        | none => rfl
        | some moved =>
          cases hu : unknown target folders with
          | some => rfl
          | none =>
            cases hi : target.any (ids [moved]).contains with
            | true => simp only [hi, ite_true, Except.toOption, Option.all_none]
            | false =>
              simp only [hi, Bool.false_eq_true, ite_false]
              cases hc : checked (insert target moved (remove id folders)) with
              | error => simp [Except.toOption]
              | ok after =>
                obtain ⟨rfl, hp⟩ := checked_ok _ _ hc
                have perm := remove_ids id folders moved hn hf
                have nodup := perm.nodup_iff.1 hn
                rw [List.nodup_append] at nodup
                have ht : ∀ i, target = some i → i ∈ ids (remove id folders) := by
                  intro i e
                  have hm := perm.mem_iff.1 (unknown_none _ _ hu i e)
                  subst e
                  rcases List.mem_append.1 hm with h | h
                  . exact h
                  . simp [h] at hi
                have hs (p : Option String) := insert_siblings target p moved (remove id folders) nodup.1 ht
                  (fun i hi hi' => nodup.2.2 i hi i hi' rfl)
                have hr := (insert_rows target moved (remove id folders) nodup.1 ht).trans
                  (remove_rows id none target folders moved hn hf).symm
                have hw (p : Option String) := remove_within id none p folders moved hn hf (by simp)
                have hid := find_id _ _ _ hf
                have order (p : Option String) : siblings (insert target moved (remove id folders)) p
                    = (siblings folders p).filter (fun i => i ≠ id) ++ if target = p then [id] else [] := by
                  rw [hs, siblings, siblings, hw]
                  obtain ⟨i, title, threads, below⟩ := moved
                  simp only at hid
                  subst hid
                  rw [within_cons, within_nil, List.append_nil, List.append_assoc]
                  congr 1
                  by_cases e : target = p
                  . subst e
                    rw [within_empty (some i) target below]
                    . simp
                    . rintro rfl; simp [ids_cons] at hi
                    . rintro j hj rfl; simp [ids_cons, hj] at hi
                  . simp [e]
                simp only [Except.toOption, Option.all_some, hp, Option.isNone_none, order, hr, decide_true,
                  Bool.and_self, Bool.true_and,
                  List.all_eq_true, implies_true]

    /-- A move is refused for an unknown folder or directory, into the folder itself or a folder in it,
    and when the folders do not fit into eight levels afterwards. -/
    theorem move_refused (folders : List Folder) (id : String) (target : Option String) :
        (folderProblem folders).isSome = true ∨
          (match moveFolder folders id target with
            | .error (.unknownFolder i) => !(ids folders).contains i && (i = id || target = some i)
            | .error .intoItself => (find id folders).any fun moved => target.any (ids [moved]).contains
            | .error .tooDeep => (find id folders).any fun moved =>
                decide (8 ≤ height (insert target moved (remove id folders)))
            | .error _ => false
            | .ok _ => (ids folders).contains id && (find id folders).all fun moved =>
                !target.any (ids [moved]).contains) = true := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have valid := folderProblem_none_iff folders
        rw [show (folderProblem folders).isNone = true by simpa using hv] at valid
        simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.true_eq, Bool.not_eq_true'] at valid
        obtain ⟨⟨⟨⟨blank, hn⟩, titles⟩, once⟩, -⟩ := valid
        unfold moveFolder
        cases hf : find id folders with
        | none => simpa using (find_none _ _).1 hf
        | some moved =>
          have known : id ∈ ids folders := by
            by_cases h : id ∈ ids folders
            . exact h
            . rw [(find_none _ _).2 h] at hf; simp at hf
          cases hu : unknown target folders with
          | some =>
            cases target with
            | none => simp [unknown] at hu
            | some target =>
              simp only [unknown, Option.bind_some] at hu
              split at hu
              . simp at hu
              . next h => simp at hu; subst hu; simpa using h
          | none =>
            cases hi : target.any (ids [moved]).contains with
            | true => simp only [hi, ite_true, Option.any_some]
            | false =>
              simp only [hi, Bool.false_eq_true, ite_false]
              have perm := remove_ids id folders moved hn hf
              have nodup := perm.nodup_iff.1 hn
              rw [List.nodup_append] at nodup
              have ht : ∀ i, target = some i → i ∈ ids (remove id folders) := by
                intro i e
                have hm := perm.mem_iff.1 (unknown_none _ _ hu i e)
                subst e
                rcases List.mem_append.1 hm with h | h
                . exact h
                . simp [h] at hi
              have hr := (insert_rows target moved (remove id folders) nodup.1 ht).trans
                (remove_rows id none target folders moved hn hf).symm
              have iperm : (ids (insert target moved (remove id folders))).Perm (ids folders) :=
                (insert_ids _ _ _ nodup.1 ht).trans perm.symm
              have fperm : (filed (insert target moved (remove id folders))).Perm (filed folders) := by
                have := hr.flatMap_right fun row => row.threads
                rw [List.flatMap_map] at this
                have same : (fun row : Row => (if row.id = id then { row with parent := target } else row).threads)
                    = fun row => row.threads := by funext row; split <;> rfl
                rw [same] at this
                exact this
              cases hc : checked (insert target moved (remove id folders)) with
              | ok => simp [known, hi]
              | error reason =>
                have why := folderProblem_none_iff (insert target moved (remove id folders))
                have names := folderProblem_names (insert target moved (remove id folders))
                unfold checked at hc
                split at hc
                . next reason' hp =>
                  simp at hc; subst hc
                  rw [hp] at names
                  cases reason' with
                  | missingId => simp [iperm.mem_iff] at names; simp [names] at blank
                  | duplicateId i =>
                    simp only [decide_eq_true_eq] at names
                    have := List.nodup_iff_count.1 (iperm.nodup_iff.2 hn) i
                    omega
                  | missingTitle i =>
                    simp only [List.any_eq_true, hr.mem_iff, List.mem_map] at names
                    obtain ⟨row, ⟨before, hm, rfl⟩, hb⟩ := names
                    have := List.all_eq_true.1 titles before hm
                    split at hb <;> simp_all
                  | duplicateThread t =>
                    simp only [decide_eq_true_eq] at names
                    have := List.nodup_iff_count.1 (fperm.nodup_iff.2 once) t
                    omega
                  | tooDeep => simpa using names
                  | unknownFolder => simp at names
                  | intoItself => simp at names
                . simp at hc

    theorem rename_spec (folders : List Folder) (id title : String) :
        renameFolder folders id title
          = if !(ids folders).contains id then .error (.unknownFolder id)
            else checked (retitle id title folders) := by
      unfold renameFolder unknown
      by_cases h : id ∈ ids folders <;> simp [h]

    /-- Only the title of the folder changes. -/
    theorem rename_rows (folders : List Folder) (id title : String) :
        (renameFolder folders id title).toOption.all (fun after =>
          (folderProblem after).isNone && (ids folders).contains id
            && rows none after = (rows none folders).map fun row =>
              if row.id = id then { row with title := title } else row) = true := by
      rw [rename_spec]
      cases hk : (ids folders).contains id with
      | false => rfl
      | true =>
        simp only [Bool.not_true, Bool.false_eq_true, ite_false]
        cases hc : checked (retitle id title folders) with
        | error => rfl
        | ok after =>
          obtain ⟨rfl, hp⟩ := checked_ok _ _ hc
          simp [Except.toOption, hp, retitle_rows]

    theorem rows_of_id (q : Option String) (folders : List Folder) (row : Row) (h : row ∈ rows q folders) :
        row.id ∈ ids folders := by rw [← rows_ids q]; exact List.mem_map_of_mem h

    /-! Deletion. -/

    theorem mem_filed (q : Option String) (folders : List Folder) (row : Row) (h : row ∈ rows q folders) :
        ∀ thread ∈ row.threads, thread ∈ filed folders := by
      intro thread ht
      rw [← rows_filed q]
      exact List.mem_flatMap.2 ⟨row, h, ht⟩

    theorem known_of_find (id : String) (folders : List Folder) (gone : Folder) (h : find id folders = some gone) :
        id ∈ ids folders := by
      by_cases hi : id ∈ ids folders
      . exact hi
      . rw [(find_none _ _).2 hi] at h; simp at h

    theorem find_part (id : String) (folders rest : List Folder) (gone : Folder)
        (hr : ∀ i ∈ ids folders, i ∉ ids rest) (h : (find id folders).or (find id rest) = some gone) :
        (find id folders = some gone ∧ id ∉ ids rest) ∨ (find id rest = some gone ∧ id ∉ ids folders) := by
      cases hb : find id folders with
      | none => exact .inr ⟨by simpa [hb] using h, (find_none _ _).1 hb⟩
      | some found =>
        simp only [hb, Option.some_or, Option.some.injEq] at h
        exact .inl ⟨by rw [h], hr _ (known_of_find _ _ _ hb)⟩

    /-- Taking a folder out keeps every row that is not in it. -/
    theorem remove_filter (id : String) (q : Option String) (folders : List Folder) (gone : Folder)
        (hn : (ids folders).Nodup) (hg : find id folders = some gone) :
        rows q (remove id folders) = (rows q folders).filter fun row => !(ids [gone]).contains row.id := by
      have keep (q : Option String) (fs : List Folder) (h : ∀ i ∈ ids fs, i ∉ ids [gone]) :
          (rows q fs).filter (fun row => !(ids [gone]).contains row.id) = rows q fs := by
        rw [List.filter_eq_self]
        intro row hr
        simpa using h _ (rows_of_id _ _ _ hr)
      induction folders using forest generalizing q with
      | nil => simp [find] at hg
      | cons other title threads folders rest ih1 ih2 =>
        simp only [ids_cons, List.nodup_cons, List.mem_append, List.nodup_append, not_or] at hn
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [find] at hg
        simp only [remove]
        by_cases e : other = id
        . subst e
          simp only [ite_true, Option.some.injEq] at hg
          subst hg
          have all : (rows (some other) folders).filter
              (fun row => !(ids [⟨other, title, threads, folders⟩]).contains row.id) = [] := by
            rw [List.filter_eq_nil_iff]
            intro row hr
            simp [ids_cons, rows_of_id _ _ _ hr]
          have others := keep q rest (by
            intro i hi h
            simp only [ids_cons, ids_nil, List.append_nil, List.mem_cons] at h
            rcases h with rfl | h
            . exact hir hi
            . exact hbr _ h _ hi rfl)
          simp only [ite_true, remove_missing _ _ hir, rows, List.filter_cons, List.filter_append, all, others]
          simp [ids_cons]
        . simp only [e, ite_false] at hg
          simp only [e, ite_false, rows, List.filter_cons, List.filter_append]
          rcases find_part _ _ _ _ (fun i hi hr => hbr _ hi _ hr rfl) hg with ⟨h, hr⟩ | ⟨h, hb⟩
          . have sub := find_ids _ _ _ h
            have first : other ∉ ids [gone] := fun h => hib (sub _ h)
            rw [ih1 _ hnb h, remove_missing _ _ hr, keep q rest fun i hi h => hbr _ (sub _ h) _ hi rfl]
            simp [first]
          . have sub := find_ids _ _ _ h
            have first : other ∉ ids [gone] := fun h => hir (sub _ h)
            rw [ih2 _ hnr h, remove_missing _ _ hb, keep _ folders fun i hi h => hbr _ hi _ (sub _ h) rfl]
            simp [first]

    theorem pathTo_ids (id : String) (folders : List Folder) : ∀ i ∈ pathTo id folders, i ∈ ids folders := by
      induction folders using forest with
      | nil => simp [pathTo]
      | cons other title threads below rest ih1 ih2 =>
        intro i hi
        simp only [ids_cons, List.mem_cons, List.mem_append]
        simp only [pathTo] at hi
        split at hi
        . simp at hi; exact .inl hi
        . split at hi
          . exact .inr (.inr (ih2 i hi))
          . next hp =>
            rcases List.mem_cons.1 hi with h | h
            . exact .inl h
            . exact .inr (.inl (ih1 i h))

    theorem pathTo_nil (id : String) (folders : List Folder) : pathTo id folders = [] ↔ id ∉ ids folders := by
      induction folders using forest with
      | nil => simp [pathTo, ids_nil]
      | cons other title threads below rest ih1 ih2 =>
        simp only [pathTo, ids_cons, List.mem_cons, List.mem_append, not_or]
        by_cases e : other = id
        . simp [e]
        . simp only [e, ite_false, Ne.symm e, not_false_eq_true, true_and]
          split
          . next h => simp [ih1.1 h, ih2]
          . next h => simp [mt ih1.2 h]

    theorem pathTo_missing (id : String) (folders : List Folder) (h : id ∉ ids folders) : pathTo id folders = [] :=
      (pathTo_nil id folders).2 h

    theorem pathTo_known (id : String) (folders : List Folder) (h : id ∈ ids folders) : pathTo id folders ≠ [] :=
      mt (pathTo_nil id folders).1 (not_not_intro h)

    theorem pathTo_below (id other title : String) (threads : List String) (below rest : List Folder)
        (e : other ≠ id) (h : id ∈ ids below) :
        pathTo id (⟨other, title, threads, below⟩ :: rest) = other :: pathTo id below := by
      have := pathTo_known _ _ h
      simp only [pathTo, e, ite_false]

    /-- A folder is in another one exactly when the path to it leads through that one. -/
    theorem pathTo_through (id : String) (folders : List Folder) (gone : Folder) (hn : (ids folders).Nodup)
        (hg : find id folders = some gone) :
        ∀ i ∈ ids folders, id ∈ pathTo i folders ↔ i ∈ ids [gone] := by
      induction folders using forest with
      | nil => simp [find] at hg
      | cons other title threads below rest ih1 ih2 =>
        simp only [ids_cons, List.nodup_cons, List.mem_append, List.nodup_append, not_or] at hn
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [find] at hg
        intro i hi
        simp only [ids_cons, List.mem_cons, List.mem_append] at hi
        have inRest (h : i ∈ ids rest) : pathTo i (⟨other, title, threads, below⟩ :: rest) = pathTo i rest := by
          have ne : other ≠ i := fun e => hir (e ▸ h)
          simp only [pathTo, ne, ite_false, pathTo_missing _ _ fun hb => hbr _ hb _ h rfl]
        by_cases e : other = id
        . subst e
          simp only [ite_true, Option.some.injEq] at hg
          subst hg
          simp only [ids_cons, ids_nil, List.append_nil, List.mem_cons]
          rcases hi with rfl | hi | hi
          . simp [pathTo]
          . have ne : other ≠ i := fun e => hib (e ▸ hi)
            simp [pathTo_below _ _ _ _ _ _ ne hi, hi]
          . rw [inRest hi]
            constructor
            . intro h; exact absurd (pathTo_ids _ _ _ h) hir
            . rintro (rfl | h)
              . exact absurd hi hir
              . exact absurd rfl (hbr _ h _ hi)
        . simp only [e, ite_false] at hg
          rcases find_part _ _ _ _ (fun i hi hr => hbr _ hi _ hr rfl) hg with ⟨h, hr⟩ | ⟨h, hb⟩
          . have sub := find_ids _ _ _ h
            rcases hi with rfl | hi | hi
            . simp only [pathTo, ite_true, List.mem_singleton, Ne.symm e, false_iff]
              exact fun h => hib (sub _ h)
            . have ne : other ≠ i := fun e => hib (e ▸ hi)
              simp [pathTo_below _ _ _ _ _ _ ne hi, Ne.symm e, ih1 hnb h i hi]
            . rw [inRest hi]
              exact ⟨fun h => absurd (pathTo_ids _ _ _ h) hr, fun h => absurd rfl (hbr _ (sub _ h) _ hi)⟩
          . have sub := find_ids _ _ _ h
            rcases hi with rfl | hi | hi
            . simp only [pathTo, ite_true, List.mem_singleton, Ne.symm e, false_iff]
              exact fun h => hir (sub _ h)
            . have ne : other ≠ i := fun e => hib (e ▸ hi)
              simp only [pathTo_below _ _ _ _ _ _ ne hi, List.mem_cons, Ne.symm e, false_or]
              exact ⟨fun h => absurd (pathTo_ids _ _ _ h) hb, fun h => absurd rfl (hbr _ hi _ (sub _ h))⟩
            . rw [inRest hi]; exact ih2 hnr h i hi

    /-- The directory of a folder is not in that folder. -/
    theorem parent_outside (id : String) (q : Option String) (folders : List Folder) (gone : Folder)
        (hn : (ids folders).Nodup) (hg : find id folders = some gone) :
        ∀ row ∈ rows q folders, row.id = id →
          row.parent = q ∨ ∃ p ∈ ids folders, row.parent = some p ∧ p ∉ ids [gone] := by
      induction folders using forest generalizing q with
      | nil => simp [find] at hg
      | cons other title threads below rest ih1 ih2 =>
        simp only [ids_cons, List.nodup_cons, List.mem_append, List.nodup_append, not_or] at hn
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        simp only [find] at hg
        intro row hr hid
        simp only [rows, List.mem_cons, List.mem_append] at hr
        simp only [ids_cons, List.mem_cons, List.mem_append]
        rcases hr with rfl | hr | hr
        . exact .inl rfl
        . have hm := hid ▸ rows_of_id _ _ _ hr
          have ne : other ≠ id := fun e => hib (e ▸ hm)
          simp only [ne, ite_false] at hg
          rcases find_part _ _ _ _ (fun i hi hr => hbr _ hi _ hr rfl) hg with ⟨h, -⟩ | ⟨-, hb⟩
          . have sub := find_ids _ _ _ h
            rcases ih1 _ hnb h row hr hid with h | ⟨p, hp, h, ho⟩
            . exact .inr ⟨other, .inl rfl, h, fun h => hib (sub _ h)⟩
            . exact .inr ⟨p, .inr (.inl hp), h, ho⟩
          . exact absurd hm hb
        . have hm := hid ▸ rows_of_id _ _ _ hr
          have ne : other ≠ id := fun e => hir (e ▸ hm)
          simp only [ne, ite_false] at hg
          rcases find_part _ _ _ _ (fun i hi hr => hbr _ hi _ hr rfl) hg with ⟨-, hb⟩ | ⟨h, -⟩
          . exact absurd hm hb
          . rcases ih2 q hnr h row hr hid with h | ⟨p, hp, h, ho⟩
            . exact .inl h
            . exact .inr ⟨p, .inr (.inr hp), h, ho⟩

    theorem remove_height (id : String) (folders : List Folder) : height (remove id folders) ≤ height folders := by
      induction folders using forest with
      | nil => simp [remove]
      | cons other title threads below rest ih1 ih2 =>
        simp only [remove]
        split <;> simp only [height] <;> omega

    theorem sublist_threads {a b : List Row} (h : a.Sublist b) :
        (a.flatMap fun row => row.threads).Sublist (b.flatMap fun row => row.threads) := by
      induction h with
      | slnil => simp
      | cons row _ ih => exact ih.trans (List.sublist_append_right _ _)
      | cons_cons row _ ih => exact ih.append_left _

    /-- Folders that lose rows can still be stored. -/
    theorem folderProblem_less (folders after : List Folder) (h : folderProblem folders = none)
        (hr : (rows none after).Sublist (rows none folders)) (hh : height after ≤ height folders) :
        folderProblem after = none := by
      have before := folderProblem_none_iff folders
      have now := folderProblem_none_iff after
      rw [h] at before
      simp only [Option.isNone_none, Bool.true_eq, Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true',
        List.contains_eq_mem, decide_eq_false_iff_not, List.all_eq_true] at before
      obtain ⟨⟨⟨⟨blank, hn⟩, titles⟩, once⟩, depth⟩ := before
      have hi : (ids after).Sublist (ids folders) := hr.map _
      have hf : (filed after).Sublist (filed folders) := sublist_threads hr
      rw [← Option.isNone_iff_eq_none, now]
      simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true',
        List.contains_eq_mem, decide_eq_false_iff_not, List.all_eq_true]
      exact ⟨⟨⟨⟨fun h => blank (hi.subset h), hn.sublist hi⟩, fun row h => titles row (hr.subset h)⟩,
        once.sublist hf⟩, by omega⟩

    /-- A tree is stored exactly when its folders are, no thread is in two places, Root included, and the
    folder of the unfiled threads is there. -/
    theorem problem_none_iff (tree : Tree) :
        (problem tree).isNone
          = ((folderProblem tree.folders).isNone && decide (tree.threads ++ filed tree.folders).Nodup
            && tree.defaultFolder.all (ids tree.folders).contains) := by
      have h := repeated_none (stored tree)
      unfold stored at h
      rw [Bool.eq_iff_iff]
      simp only [Bool.and_eq_true, decide_eq_true_eq, ← h]
      unfold problem stored
      cases folderProblem tree.folders with
      | some => simp
      | none =>
        cases repeated (tree.threads ++ filed tree.folders) with
        | some => simp
        | none =>
          cases tree.defaultFolder with
          | none => simp [unknown]
          | some id => by_cases h : id ∈ ids tree.folders <;> simp [unknown, h]

    /-- The reported problem is there. -/
    theorem problem_names (tree : Tree) :
        (match problem tree with
          | none => true
          | some (.unknownFolder id) => tree.defaultFolder = some id && !(ids tree.folders).contains id
          | some (.duplicateThread thread) => decide (1 < (tree.threads ++ filed tree.folders).count thread)
          | some reason => folderProblem tree.folders = some reason) = true := by
      have names := folderProblem_names tree.folders
      unfold problem
      cases hf : folderProblem tree.folders with
      | some reason =>
        rw [hf] at names
        cases reason <;> simp_all
        omega
      | none =>
        cases hr : repeated (stored tree) with
        | some thread => simpa [stored] using repeated_some _ _ hr
        | none =>
          cases hd : tree.defaultFolder with
          | none => simp [unknown]
          | some id => by_cases h : id ∈ ids tree.folders <;> simp [unknown, h]

    theorem tree_valid (tree : Tree) (h : (problem tree).isSome = false) :
        folderProblem tree.folders = none ∧ (stored tree).Nodup
          ∧ ∀ id, tree.defaultFolder = some id → id ∈ ids tree.folders := by
      have := problem_none_iff tree
      rw [show (problem tree).isNone = true by simpa using h] at this
      simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.true_eq, Option.isNone_iff_eq_none] at this
      refine ⟨this.1.1, this.1.2, fun id e => ?_⟩
      simpa [e] using this.2

    theorem tree_stored (tree : Tree) (hf : folderProblem tree.folders = none) (hn : (stored tree).Nodup)
        (hd : ∀ id, tree.defaultFolder = some id → id ∈ ids tree.folders) : problem tree = none := by
      rw [← Option.isNone_iff_eq_none, problem_none_iff]
      have : tree.defaultFolder.all (ids tree.folders).contains = true := by
        cases e : tree.defaultFolder with
        | none => rfl
        | some id => simpa using hd id e
      simp only [stored] at hn
      simp [hf, hn, this]

    /-- The other changes touch the folders alone. They keep a tree that can be stored when they keep the
    threads in the folders and every folder. -/
    theorem folders_keep_tree (tree : Tree) (folders : List Folder) (h : problem tree = none)
        (hf : folderProblem folders = none) (ht : (filed folders).Perm (filed tree.folders))
        (hi : ∀ id ∈ ids tree.folders, id ∈ ids folders) : problem { tree with folders := folders } = none := by
      obtain ⟨-, hn, hd⟩ := tree_valid tree (by simp [h])
      exact tree_stored _ hf ((ht.append_left tree.threads).nodup_iff.2 hn) fun id e => hi id (hd id e)

    theorem delete_stored (tree : Tree) (id : String) (gone : Folder) (h : (problem tree).isSome = false)
        (hg : find id tree.folders = some gone) :
        (filed tree.folders).Perm (filed (remove id tree.folders) ++ filed [gone]) := by
      have := (remove_rows id none none tree.folders gone (valid_spec _ (by simp [(tree_valid tree h).1])).1 hg).flatMap_right
        fun row => row.threads
      rw [List.flatMap_append, List.flatMap_map] at this
      have same : (fun row : Row => (if row.id = id then { row with parent := none } else row).threads)
          = fun row => row.threads := by funext row; split <;> rfl
      rw [same] at this
      exact this

    /-- The folder goes with every folder whose path leads through it, and with their threads. All other
    rows stay, and so do the threads in Root. The unfiled threads go to the directory above only when they
    were in one of those folders. -/
    theorem delete_spec (tree : Tree) (id : String) :
        (problem tree).isSome = true ∨
          (match (rows none tree.folders).find? (fun row => row.id = id), deleteFolder tree id with
            | some gone, .ok ⟨after, threads, hadUnfiled⟩ =>
              let inside (folder : String) := (pathTo folder tree.folders).contains id
              (problem after).isNone
                && rows none after.folders = (rows none tree.folders).filter (fun row => !inside row.id)
                && after.threads = tree.threads
                && decide ((filed after.folders ++ threads).Perm (filed tree.folders))
                && hadUnfiled = tree.defaultFolder.any inside
                && after.defaultFolder = if hadUnfiled then gone.parent else tree.defaultFolder
            | none, .error reason => reason = .unknownFolder id
            | _, _ => false) = true := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, hs, hd⟩ := tree_valid tree hv
        have hn := (valid_spec tree.folders (by simp [hf])).1
        unfold deleteFolder
        cases hg : find id tree.folders with
        | none =>
          have := (find_none _ _).1 hg
          have : (rows none tree.folders).find? (fun row => row.id = id) = none := by
            rw [List.find?_eq_none]
            intro row hr e
            simp only [decide_eq_true_eq] at e
            exact this (e ▸ rows_of_id _ _ _ hr)
          simp [this]
        | some gone =>
          cases hr : (rows none tree.folders).find? (fun row => row.id = id) with
          | none =>
            have known := known_of_find _ _ _ hg
            simp only [ids, List.mem_map] at known
            obtain ⟨row, hm, e⟩ := known
            exact absurd (by simpa using e) (List.find?_eq_none.1 hr row hm)
          | some row =>
            have hm := List.mem_of_find?_eq_some hr
            have hid : row.id = id := by simpa using List.find?_some hr
            have through := pathTo_through id tree.folders gone hn hg
            have hrows := remove_filter id none tree.folders gone hn hg
            have perm := delete_stored tree id gone hv hg
            have any : tree.defaultFolder.any (ids [gone]).contains
                = tree.defaultFolder.any fun folder => (pathTo folder tree.folders).contains id := by
              cases e : tree.defaultFolder with
              | none => rfl
              | some folder => simp [through folder (hd folder e)]
            have kept (i : String) (hi : i ∈ ids tree.folders) (ho : i ∉ ids [gone]) :
                i ∈ ids (remove id tree.folders) := by
              have := (remove_ids id tree.folders gone hn hg).mem_iff.1 hi
              exact (List.mem_append.1 this).resolve_right ho
            have hp : parentOf id tree.folders = row.parent := by simp [parentOf, hr]
            have valid : problem ⟨tree.threads, remove id tree.folders,
                if tree.defaultFolder.any (ids [gone]).contains then parentOf id tree.folders
                else tree.defaultFolder⟩ = none := by
              apply tree_stored
              . apply folderProblem_less _ _ hf _ (remove_height _ _)
                rw [hrows]; exact List.filter_sublist
              . have := (perm.append_left tree.threads).nodup_iff.1 hs
                rw [← List.append_assoc] at this
                exact (List.nodup_append.1 this).1
              . intro i e
                simp only at e
                split at e
                . rw [hp] at e
                  rcases parent_outside id none tree.folders gone hn hg row hm hid with h | ⟨p, h, h', ho⟩
                  . rw [h] at e; simp at e
                  . rw [h'] at e; simp at e; subst e; exact kept _ h ho
                . next h => exact kept i (hd i e) (by simpa [e] using h)
            have same : (rows none tree.folders).filter (fun row => !(ids [gone]).contains row.id)
                = (rows none tree.folders).filter
                  fun row => !(pathTo row.id tree.folders).contains id := by
              apply List.filter_congr
              intro row hr
              simp [through row.id (rows_of_id _ _ _ hr)]
            rw [any, hp] at valid
            simp only [valid, hrows, same, any, hp, Option.isNone_none, decide_true, Bool.and_self,
              perm.symm]

    /-- The folder of a thread. A thread that no folder names has none. -/
    def holder (folders : List Folder) (thread : String) : Option String :=
      ((rows none folders).find? fun row => row.threads.contains thread).map fun row => row.id

    /-- The directory that shows the unfiled threads. -/
    def landing (tree : Tree) : Option String := tree.defaultFolder.filter (ids tree.folders).contains

    /-- The directory of a thread: Root when the user put it there, then its folder, and the directory of
    the unfiled threads otherwise. -/
    def place (tree : Tree) (thread : String) : Option String :=
      if tree.threads.contains thread then none else (holder tree.folders thread).or (landing tree)

    theorem holder_root (folders : List Folder) (thread : String) :
        holder folders thread = none ↔ thread ∉ filed folders := by
      simp [holder, filed]

    theorem find_row (list : List Row) (row : Row) (thread : String) (hr : row ∈ list)
        (hi : (list.map fun row => row.id).Nodup) (ht : (list.flatMap fun row => row.threads).Nodup) :
        (((list.find? fun row => row.threads.contains thread).map fun row => row.id) = some row.id)
          ↔ thread ∈ row.threads := by
      induction list with
      | nil => simp at hr
      | cons first rest ih =>
        simp only [List.map_cons, List.nodup_cons, List.flatMap_cons, List.nodup_append, List.mem_flatMap] at hi ht
        rw [List.find?_cons]
        by_cases hc : thread ∈ first.threads
        . simp only [List.contains_eq_mem, hc, decide_true, Option.map_some, Option.some.injEq]
          rcases List.mem_cons.1 hr with rfl | hr
          . simp [hc]
          . constructor
            . intro e; exact absurd (e ▸ List.mem_map_of_mem hr) hi.1
            . intro h; exact absurd rfl (ht.2.2 _ hc _ ⟨row, hr, h⟩)
        . simp only [List.contains_eq_mem, hc, decide_false]
          rcases List.mem_cons.1 hr with rfl | hr
          . simp only [hc, iff_false]
            intro e
            simp only [Option.map_eq_some_iff] at e
            obtain ⟨other, ho, e⟩ := e
            exact hi.1 (e ▸ List.mem_map_of_mem (List.mem_of_find?_eq_some ho))
          . simpa using ih hr hi.2 ht.2.1

    theorem holder_ids (folders : List Folder) (thread id : String) (h : holder folders thread = some id) :
        id ∈ ids folders := by
      simp only [holder, Option.map_eq_some_iff] at h
      obtain ⟨row, hr, rfl⟩ := h
      exact List.mem_map_of_mem (List.mem_of_find?_eq_some hr)

    theorem holder_parent (q : Option String) (folders : List Folder) (thread : String) :
        ((rows q folders).find? fun row => row.threads.contains thread).map (fun row => row.id)
          = holder folders thread := by
      have := congrArg (fun list => (list.find? fun row => row.2.contains thread).map Prod.fst) (rows_parent q none folders)
      simpa [List.find?_map, Function.comp_def, holder] using this

    theorem landing_valid (tree : Tree) (h : (problem tree).isSome = false) : landing tree = tree.defaultFolder := by
      have := (tree_valid tree h).2.2
      unfold landing
      cases e : tree.defaultFolder with
      | none => rfl
      | some id => simp [Option.filter, this id e]

    /-- The unfiled threads are always in a directory that exists: in their folder, or in Root without it. -/
    theorem landing_spec (tree : Tree) :
        landing tree = match tree.defaultFolder with
          | some id => if (ids tree.folders).contains id then some id else none
          | none => none := by
      unfold landing
      cases tree.defaultFolder with
      | none => rfl
      | some id => simp only [Option.filter]

    /-- Exactly those threads leave that were shown in the deleted folder or in a folder in it. -/
    theorem delete_leaving (tree : Tree) (id : String) (live : List String) :
        (problem tree).isSome = true ∨ (deleteFolder tree id).toOption.all (fun deleted =>
          leaving tree deleted live = live.filter fun thread =>
            (place tree thread).any fun folder => (pathTo folder tree.folders).contains id) = true := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, hs, hd⟩ := tree_valid tree hv
        have hn := (valid_spec tree.folders (by simp [hf])).1
        unfold deleteFolder
        cases hg : find id tree.folders with
        | none => rfl
        | some gone =>
          have through := pathTo_through id tree.folders gone hn hg
          simp only [Except.toOption, Option.all_some, leaving]
          apply decide_eq_true
          apply List.filter_congr
          intro thread _
          have perm := delete_stored tree id gone hv hg
          unfold stored at hs ⊢
          by_cases h1 : thread ∈ tree.threads
          . have : thread ∉ filed [gone] := fun h =>
              (List.nodup_append.1 hs).2.2 _ h1 _ (perm.mem_iff.2 (List.mem_append_right _ h)) rfl
            simp [place, h1, this]
          . cases hh : holder tree.folders thread with
            | none =>
              have h2 := (holder_root _ _).1 hh
              have : thread ∉ filed [gone] := fun h => h2 (perm.mem_iff.2 (List.mem_append_right _ h))
              simp only [place, List.contains_eq_mem, h1, hh, landing_valid tree hv, this, List.mem_append, h2]
              cases e : tree.defaultFolder with
              | none => simp
              | some folder => simp [through folder (hd folder e)]
            | some folder =>
              have known := holder_ids _ _ _ hh
              have h2 : thread ∈ filed tree.folders := by
                by_cases h : thread ∈ filed tree.folders
                . exact h
                . rw [(holder_root _ _).2 h] at hh; simp at hh
              have : thread ∈ filed [gone] ↔ folder ∈ ids [gone] := by
                have hr := hh
                simp only [holder, Option.map_eq_some_iff] at hr
                obtain ⟨row, hr, e⟩ := hr
                have hm := List.mem_of_find?_eq_some hr
                have ht : thread ∈ row.threads := by simpa using List.find?_some hr
                have kept := remove_filter id none tree.folders gone hn hg
                constructor
                . intro h
                  by_cases ho : folder ∈ ids [gone]
                  . exact ho
                  . have : thread ∈ filed (remove id tree.folders) := by
                      apply mem_filed none _ row _ _ ht
                      rw [kept, List.mem_filter]
                      exact ⟨hm, by simpa [e] using ho⟩
                    have once := perm.nodup_iff.1 (List.nodup_append.1 hs).2.1
                    exact absurd rfl ((List.nodup_append.1 once).2.2 _ this _ h)
                . intro ho
                  rcases List.mem_append.1 (perm.mem_iff.1 h2) with h | h
                  . simp only [filed, List.mem_flatMap] at h
                    obtain ⟨other, hother, hot⟩ := h
                    rw [kept, List.mem_filter] at hother
                    have := (find_row (rows none tree.folders) other thread hother.1 hn (List.nodup_append.1 hs).2.1).2 hot
                    have same : other.id = folder := by
                      have h := this.symm.trans hh
                      simpa using h
                    rw [same] at hother
                    simp [ho] at hother
                  . exact h
              simp [place, h1, hh, h2, this, through folder known]

    theorem file_count (thread other : String) (target : Option String) (folders : List Folder) :
        (filed (file thread target folders)).count other
          = if other = thread then (target.map fun id => (ids folders).count id).getD 0
            else (filed folders).count other := by
      induction folders using forest with
      | nil => cases target <;> simp [file, filed_nil, ids_nil]
      | cons id title threads folders rest ih1 ih2 =>
        simp only [file, filed_cons, List.count_append, ih1, ih2, ids_cons, List.count_cons]
        by_cases e : other = thread
        . subst e
          have gone : (threads.filter fun t => !decide (t = other)).count other = 0 := by simp [List.count_eq_zero]
          cases target with
          | none => simpa using gone
          | some target =>
            by_cases h : target = id
            . subst h; simp [gone]; omega
            . simp [h, Ne.symm h, gone]
        . have same : (threads.filter fun t => t ≠ thread).count other = threads.count other := by
            rw [List.count_filter]; simpa using e
          simp only [e, ite_false]
          split
          . simp only [List.count_cons, same]; simp [Ne.symm e]
          . simp only [same]

    theorem file_height (thread : String) (target : Option String) (folders : List Folder) :
        height (file thread target folders) = height folders := by
      induction folders using forest with
      | nil => simp [file]
      | cons id title threads folders rest ih1 ih2 => simp [file, height, ih1, ih2]

    /-- Afterwards the target holds the thread, once, and no other directory names it. The tree can still be
    stored. -/
    theorem thread_exclusive (tree : Tree) (thread : String) (target : Option String) :
        (problem tree).isSome = true ∨ (moveThread tree thread target).toOption.all (fun after =>
          (problem after).isNone && place after thread = target
            && after.threads.count thread = (if target = none then 1 else 0)
            && (rows none after.folders).map (fun row => (row.id, row.threads.count thread))
              = (ids tree.folders).map fun id => (id, if target = some id then 1 else 0)) = true := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, hs, hd⟩ := tree_valid tree hv
        have hn := (valid_spec tree.folders (by simp [hf])).1
        unfold moveThread
        cases hu : unknown target tree.folders with
        | some => rfl
        | none =>
          have known := unknown_none _ _ hu
          have counts : (rows none (file thread target tree.folders)).map (fun row => (row.id, row.threads.count thread))
              = (ids tree.folders).map fun id => (id, if target = some id then 1 else 0) := by
            simp only [file_rows, ids, List.map_map]
            apply List.map_congr_left
            intro row _
            have : (row.threads.filter fun t => t ≠ thread).count thread = 0 := by simp [List.count_eq_zero]
            simp only [Function.comp_apply, List.count_append, this]
            split <;> simp
          have hids : ids (file thread target tree.folders) = ids tree.folders := by
            simp [ids, file_rows, Function.comp_def]
          have gone : (tree.threads.filter fun t => !decide (t = thread)).count thread = 0 := by
            simp [List.count_eq_zero]
          have own : (if target = none then thread :: tree.threads.filter (fun t => t ≠ thread)
              else tree.threads.filter fun t => t ≠ thread).count thread = if target = none then 1 else 0 := by
            split <;> simp [gone]
          have nodup : (stored ⟨if target = none then thread :: tree.threads.filter (fun t => t ≠ thread)
              else tree.threads.filter fun t => t ≠ thread, file thread target tree.folders, tree.defaultFolder⟩).Nodup := by
            rw [List.nodup_iff_count]
            intro other
            have before := List.nodup_iff_count.1 hs other
            simp only [stored, List.count_append] at before ⊢
            rw [file_count]
            by_cases e : other = thread
            . subst e
              rw [own]
              cases target with
              | none => simp
              | some id => simpa using List.nodup_iff_count.1 hn id
            . have same : (tree.threads.filter fun t => t ≠ thread).count other = tree.threads.count other := by
                rw [List.count_filter]; simpa using e
              simp only [e, ite_false]
              split
              . rw [List.count_cons, same]; simp [Ne.symm e]; omega
              . rw [same]; omega
          have valid : problem ⟨if target = none then thread :: tree.threads.filter (fun t => t ≠ thread)
              else tree.threads.filter fun t => t ≠ thread, file thread target tree.folders, tree.defaultFolder⟩ = none := by
            apply tree_stored _ _ nodup
            . intro id e; simp only [hids]; exact hd id e
            . have before := folderProblem_none_iff tree.folders
              rw [hf] at before
              simp only [Option.isNone_none, Bool.true_eq, Bool.and_eq_true] at before
              rw [← Option.isNone_iff_eq_none, folderProblem_none_iff, hids, file_height]
              have titles : (rows none (file thread target tree.folders)).all (fun row => !isBlank row.title)
                  = (rows none tree.folders).all fun row => !isBlank row.title := by
                simp [file_rows, List.all_map, Function.comp_def]
              simp only [titles, before.1.1, before.2, Bool.true_and, Bool.and_true, decide_eq_true_eq]
              simp only [stored] at nodup
              exact (List.nodup_append.1 nodup).2.1
          have placed : place ⟨if target = none then thread :: tree.threads.filter (fun t => t ≠ thread)
              else tree.threads.filter fun t => t ≠ thread, file thread target tree.folders, tree.defaultFolder⟩ thread
                = target := by
            cases target with
            | none => simp [place]
            | some id =>
              have hm : id ∈ ids tree.folders := known id rfl
              simp only [ids, List.mem_map] at hm
              obtain ⟨row, hr, e⟩ := hm
              have hr' : (⟨row.id, row.title, row.parent, thread :: row.threads.filter fun t => t ≠ thread⟩ : Row)
                  ∈ rows none (file thread (some id) tree.folders) := by
                rw [file_rows, List.mem_map]
                exact ⟨row, hr, by simp [e]⟩
              simp only [stored, reduceCtorEq, ite_false] at nodup
              have := (find_row _ _ thread hr' (by rw [← hids] at hn; exact hn) (List.nodup_append.1 nodup).2.1).2
                (by simp)
              simp only [e] at this
              have hh : holder (file thread (some id) tree.folders) thread = some id := this
              simp [place, hh]
          simp only [Except.toOption, Option.all_some, valid, placed, own, counts, Option.isNone_none, decide_true,
            Bool.and_self]

    /-- Every other thread and every folder stay where they are. -/
    theorem thread_keeps (tree : Tree) (thread : String) (target : Option String) :
        (match moveThread tree thread target with
          | .ok after => target.all (ids tree.folders).contains
              && after.defaultFolder = tree.defaultFolder
              && after.threads.filter (fun t => t ≠ thread) = tree.threads.filter (fun t => t ≠ thread)
              && (rows none after.folders).map (fun row => { row with threads := row.threads.filter fun t => t ≠ thread })
                = (rows none tree.folders).map fun row =>
                  { row with threads := row.threads.filter fun t => t ≠ thread }
          | .error reason => target.any fun id => !(ids tree.folders).contains id && reason = .unknownFolder id)
          = true := by
      unfold moveThread
      cases hu : unknown target tree.folders with
      | some =>
        cases target with
        | none => simp [unknown] at hu
        | some target =>
          simp only [unknown, Option.bind_some] at hu
          split at hu
          . simp at hu
          . next h => simp at hu; subst hu; simpa using h
      | none =>
        have ht := unknown_none _ _ hu
        simp only [Bool.and_eq_true, decide_eq_true_eq, file_rows, List.map_map]
        refine ⟨⟨⟨?_, trivial⟩, ?_⟩, ?_⟩
        . cases target with
          | none => rfl
          | some target => simpa using ht target rfl
        . split <;> simp [List.filter_filter]
        . apply List.map_congr_left
          intro row _
          simp only [Function.comp_apply, List.filter_append, List.filter_filter, Bool.and_self]
          split <;> simp

    /-! Levels. -/

    /-- A new level is refused without an id, with an id that is taken, and when the folders do not fit
    below it. Otherwise one folder holds everything that was in Root. -/
    theorem wrap_spec (tree : Tree) (id : String) :
        (problem tree).isSome = true ∨ wrapInbox tree id
          = if id = "" then .error .missingId
            else if (ids tree.folders).contains id then .error (.duplicateId id)
            else if 7 ≤ height tree.folders then .error .tooDeep
            else .ok ⟨[], [⟨id, "Inbox", tree.threads, tree.folders⟩], some (tree.defaultFolder.getD id)⟩ := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, hs, hd⟩ := tree_valid tree hv
        have before := folderProblem_none_iff tree.folders
        rw [hf] at before
        simp only [Option.isNone_none, Bool.true_eq, Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true',
          List.contains_eq_mem, decide_eq_false_iff_not, List.all_eq_true] at before
        obtain ⟨⟨⟨⟨blank, hn⟩, titles⟩, -⟩, depth⟩ := before
        have or (id : String) : tree.defaultFolder.or (some id) = some (tree.defaultFolder.getD id) := by
          cases tree.defaultFolder <;> rfl
        have hids : ids [⟨id, "Inbox", tree.threads, tree.folders⟩] = id :: ids tree.folders := by
          simp [ids_cons, ids_nil]
        have hfiled : filed [⟨id, "Inbox", tree.threads, tree.folders⟩] = stored tree := by
          simp [filed_cons, filed_nil, stored]
        have hheight : height [⟨id, "Inbox", tree.threads, tree.folders⟩] = height tree.folders + 1 := by
          simp [height]
        have named : ((rows none [⟨id, "Inbox", tree.threads, tree.folders⟩]).find? fun row => isBlank row.title)
            = none := by
          rw [List.find?_eq_none]
          intro row hr
          simp only [rows, List.append_nil, List.mem_cons] at hr
          rcases hr with rfl | hr
          . simp [isBlank]
          . have hm : (row.title) ∈ (rows none tree.folders).map fun row => row.title := by
              rw [← rows_titles (some id)]; exact List.mem_map_of_mem hr
            obtain ⟨other, ho, e⟩ := List.mem_map.1 hm
            simpa [e] using titles other ho
        unfold wrapInbox problem folderProblem
        simp only [hids, hfiled, hheight, named, or]
        by_cases h1 : id = ""
        . simp [h1]
        . by_cases h2 : id ∈ ids tree.folders
          . simp [h1, h2, repeated, Ne.symm h1, blank]
          . have h3 := (repeated_none _).2 hn
            have h4 := (repeated_none _).2 hs
            have known : tree.defaultFolder.getD id = id ∨ tree.defaultFolder.getD id ∈ ids tree.folders := by
              cases e : tree.defaultFolder with
              | none => exact .inl rfl
              | some folder => exact .inr (hd folder e)
            by_cases h5 : 7 ≤ height tree.folders
            . simp [h1, h2, h3, h4, repeated, Ne.symm h1, blank, maxLevels, h5]
            . have h6 : ¬ 8 ≤ height tree.folders + 1 := by omega
              have h7 : repeated (stored ⟨[], [⟨id, "Inbox", tree.threads, tree.folders⟩],
                  some (tree.defaultFolder.getD id)⟩) = none := by
                simp only [stored, hfiled, List.nil_append]; exact h4
              simp [h1, h2, h3, h4, repeated, Ne.symm h1, blank, maxLevels, h5, h6, h7, unknown, hids, known]

    /-- What Root showed is in the new folder afterwards, and every other thread stays where it is. -/
    theorem wrap_place (tree : Tree) (id thread : String) :
        (problem tree).isSome = true ∨ (wrapInbox tree id).toOption.all (fun after =>
          (problem after).isNone && place after thread = some ((place tree thread).getD id)) = true := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        unfold wrapInbox
        dsimp only
        cases hp : problem ⟨[], [⟨id, "Inbox", tree.threads, tree.folders⟩], tree.defaultFolder.or (some id)⟩ with
        | some => rfl
        | none =>
          have hl := landing_valid _ (show (problem _).isSome = false by rw [hp]; rfl)
          have hl' := landing_valid tree hv
          simp only [Except.toOption, Option.all_some, hp, Option.isNone_none, Bool.true_and, decide_eq_true_eq]
          simp only [place, hl, hl']
          have hh : holder [⟨id, "Inbox", tree.threads, tree.folders⟩] thread
              = if thread ∈ tree.threads then some id else holder tree.folders thread := by
            rw [← holder_parent (some id) tree.folders]
            simp only [holder, rows, List.append_nil, List.find?_cons]
            by_cases h : thread ∈ tree.threads <;> simp [h]
          rw [hh]
          by_cases h : thread ∈ tree.threads
          . simp [h]
          . cases holder tree.folders thread with
            | some => simp [h]
            | none => cases tree.defaultFolder <;> simp [h]

    /-- Taking the new level away again gives the same tree. -/
    theorem unwrap_wrap (tree : Tree) (id : String) :
        (problem tree).isSome = true ∨
          match wrapInbox tree id with
          | .ok after => unwrapTop after = some tree
          | .error _ => True := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        have spec := (wrap_spec tree id).resolve_left (by simp [hv])
        have hd := (tree_valid tree hv).2.2
        rw [spec]
        by_cases h1 : id = ""
        . simp [h1]
        . by_cases h : (ids tree.folders).contains id = true
          . simp only [h1, h, ite_true, ite_false]
          . by_cases h2 : 7 ≤ height tree.folders
            . simp only [h1, h, h2, Bool.false_eq_true, ite_true, ite_false]
            . simp only [h1, h, h2, Bool.false_eq_true, ite_false, unwrapTop, Option.some.injEq]
              obtain ⟨threads, folders, folder⟩ := tree
              cases folder with
              | none => simp
              | some folder =>
                have : folder ≠ id := by rintro rfl; exact h (by simpa using hd folder rfl)
                simp [this]

    /-- Only a single folder without threads beside it goes, and only what it showed itself moves. -/
    theorem unwrap_spec (tree : Tree) (thread : String) :
        (problem tree).isSome = true ∨
          (match unwrapTop tree, tree.folders with
            | some after, [top] => tree.threads = [] && (problem after).isNone
                && place after thread = (place tree thread).filter fun folder => folder ≠ top.id
            | some _, _ => false
            | none, folders => !tree.threads.isEmpty || folders.length ≠ 1) = true := by
      cases hv : (problem tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, hs, hd⟩ := tree_valid tree hv
        have hl := landing_valid tree hv
        obtain ⟨threads, folders, folder⟩ := tree
        cases threads with
        | cons => simp [unwrapTop]
        | nil =>
          match folders with
          | [] => simp [unwrapTop]
          | _ :: _ :: _ => simp [unwrapTop]
          | [⟨id, title, threads, below⟩] =>
            simp only [ids_cons, ids_nil, List.append_nil, List.mem_cons] at hd
            have valid := folderProblem_none_iff [⟨id, title, threads, below⟩]
            rw [hf] at valid
            simp only [Option.isNone_none, Bool.true_eq, Bool.and_eq_true, decide_eq_true_eq, ids_cons, ids_nil,
              List.append_nil, List.nodup_cons, height] at valid
            have hn := valid.1.1.1.2
            have hs' : (threads ++ filed below).Nodup := by simpa [stored, filed_cons, filed_nil] using hs
            have low : folderProblem below = none := by
              have before := folderProblem_none_iff below
              rw [← Option.isNone_iff_eq_none, before]
              have titles : (rows none below).all (fun row => !isBlank row.title) = true := by
                have h := valid.1.1.2
                simp only [rows, List.append_nil, List.all_cons, Bool.and_eq_true] at h
                have : ((rows (some id) below).map fun row => row.title).all (fun title => !isBlank title) = true := by
                  simpa [List.all_map, Function.comp_def] using h.2
                rw [rows_titles (some id)] at this
                simpa [List.all_map, Function.comp_def] using this
              have blank : (ids below).contains "" = false := by
                have h := valid.1.1.1.1
                simp only [Bool.not_eq_true', List.contains_eq_mem, List.mem_cons, decide_eq_false_iff_not, not_or] at h
                simpa using h.2
              have depth : height below < 8 := by omega
              simp only [titles, blank, hn.2, (List.nodup_append.1 hs').2.1, depth, decide_true, Bool.not_false, Bool.and_self]
            have after : problem ⟨threads, below, if folder = some id then none else folder⟩ = none := by
              refine tree_stored ⟨threads, below, _⟩ low hs' ?_
              intro i e
              simp only at e
              split at e
              . simp at e
              . next h => exact (hd i e).resolve_left fun h' => h (h' ▸ e)
            have hl' := landing_valid _ (show (problem _).isSome = false by rw [after]; rfl)
            have hh : holder [⟨id, title, threads, below⟩] thread
                = if thread ∈ threads then some id else holder below thread := by
              rw [← holder_parent (some id) below]
              simp only [holder, rows, List.append_nil, List.find?_cons]
              by_cases h : thread ∈ threads <;> simp [h]
            simp only [unwrapTop, after, Option.isNone_none, decide_true, Bool.true_and, decide_eq_true_eq, place, hl,
              hl', hh]
            by_cases h : thread ∈ threads
            . simp [h, Option.filter]
            . cases hb : holder below thread with
              | some other =>
                have : other ≠ id := fun e => hn.1 (e ▸ holder_ids _ _ _ hb)
                simp [h, Option.filter, this]
              | none =>
                cases folder with
                | none => simp [h]
                | some folder => by_cases e : folder = id <;> simp [h, e, Option.filter]

    /-! Order. -/

    /-- Swaps an element with the next or the previous one. The ends stay. -/
    def exchange (id : String) (down : Bool) : List String → List String
      | [] => []
      | [only] => [only]
      | first :: second :: rest =>
        if (down = true ∧ first = id) ∨ (down = false ∧ second = id) then second :: first :: rest
        else first :: exchange id down (second :: rest)

    theorem swap_perm (id : String) (down : Bool) (q : Option String) (folders : List Folder) :
        (rows q (swap id down folders)).Perm (rows q folders) := by
      fun_induction swap id down folders generalizing q with
      | case1 => simp [rows]
      | case2 other title threads folders ih => simpa [rows] using ih _
      | case3 other title threads folders next rest h =>
        obtain ⟨i, t, th, below⟩ := next
        simp only [rows]
        simp only [← List.cons_append, ← List.append_assoc]
        exact List.perm_append_comm.append_right _
      | case4 other title threads folders next rest h ih1 ih2 =>
        simp only [rows, List.perm_cons]
        exact (ih1 _).append (ih2 _)

    theorem swaps_iff (id : String) (down : Bool) (first second : String) :
        swaps id down first second = true ↔ (down = true ∧ first = id) ∨ (down = false ∧ second = id) := by
      cases down <;> simp [swaps]

    theorem swap_ids (id : String) (down : Bool) (folders : List Folder) :
        (ids (swap id down folders)).Perm (ids folders) := by
      simpa only [ids] using (swap_perm id down none folders).map fun row => row.id

    theorem exchange_missing (id : String) (down : Bool) (list : List String) (h : id ∉ list) :
        exchange id down list = list := by
      fun_induction exchange id down list with
      | case1 => rfl
      | case2 => rfl
      | case3 first second rest e => cases down <;> simp_all
      | case4 first second rest e ih =>
        simp only [List.mem_cons, not_or] at h ih
        rw [ih h.2]

    /-- A folder that is directly in `q` is in no other directory. -/
    theorem within_once (q p : Option String) (a b rest : List Folder) (id title : String)
        (threads : List String) (hn : (ids (a ++ ⟨id, title, threads, b⟩ :: rest)).Nodup) (h : p ≠ q) :
        id ∉ within q p (a ++ ⟨id, title, threads, b⟩ :: rest) := by
      rw [ids_append, ids_cons, List.nodup_append, List.nodup_cons, List.mem_append, not_or] at hn
      rw [within_append, within_cons]
      simp only [Ne.symm h, ite_false, List.nil_append, List.mem_append, not_or]
      exact ⟨fun hi => hn.2.2 id (within_ids _ _ _ _ hi) id (by simp) rfl,
        fun hi => hn.2.1.1.1 (within_ids _ _ _ _ hi), fun hi => hn.2.1.1.2 (within_ids _ _ _ _ hi)⟩

    theorem swap_within (id : String) (down : Bool) (q p : Option String) (folders : List Folder)
        (hn : (ids folders).Nodup) (hf : ∀ i ∈ ids folders, q ≠ some i) :
        within q p (swap id down folders) = exchange id down (within q p folders) := by
      fun_induction swap id down folders generalizing q with
      | case1 => simp [within_nil, exchange]
      | case2 other title threads folders ih =>
        simp only [ids_cons, ids_nil, List.append_nil, List.nodup_cons, List.mem_cons] at hn hf
        simp only [within_cons, within_nil, List.append_nil]
        by_cases e : q = p
        . subst e
          have h1 := within_empty (some other) q folders (hf other (.inl rfl)).symm (fun i hi => hf i (.inr hi))
          have h2 := within_empty (some other) q (swap id down folders) (hf other (.inl rfl)).symm
            (fun i hi => hf i (.inr ((swap_ids _ _ _).mem_iff.1 hi)))
          simp [h1, h2, exchange]
        . simp only [e, ite_false, List.nil_append]
          exact ih (some other) hn.2 (fun i hi e => by simp at e; exact hn.1 (e ▸ hi))
      | case3 other title threads folders next rest h =>
        obtain ⟨i, t, th, below⟩ := next
        have first := within_once q p [] folders (⟨i, t, th, below⟩ :: rest) other title threads hn
        have second := within_once q p [⟨other, title, threads, folders⟩] below rest i t th hn
        simp only [ids_cons, List.nodup_cons, List.nodup_append, List.mem_append, List.mem_cons, not_or] at hn hf
        by_cases e : q = p
        . subst e
          have h1 := within_empty (some other) q folders (hf other (.inl rfl)).symm
            (fun j hj => hf j (.inr (.inl hj)))
          have h2 := within_empty (some i) q below (hf i (.inr (.inr (.inl rfl)))).symm
            (fun j hj => hf j (.inr (.inr (.inr (.inl hj)))))
          simp only [within_cons, h1, h2, ite_true, List.nil_append, List.cons_append, exchange, (swaps_iff ..).1 h]
        . have gone : id ∉ within q p (⟨other, title, threads, folders⟩ :: ⟨i, t, th, below⟩ :: rest) := by
            cases down with
            | true => simp [swaps] at h; subst h; exact first (Ne.symm e)
            | false => simp [swaps] at h; subst h; exact second (Ne.symm e)
          rw [exchange_missing _ _ _ gone]
          simp only [within_cons, e, ite_false, List.nil_append, ← List.append_assoc]
          congr 1
          apply within_comm
          . intro e'; simp at e'; exact hn.1.2.1 e'.symm
          . intro j hj hj'; exact hn.2.2.2 j hj' j (.inr (.inl hj)) rfl
          . intro j hj e'; simp at e'; subst e'; exact hn.2.2.2 _ hj _ (.inl rfl) rfl
          . intro j hj e'; simp at e'; subst e'; exact hn.1.2.2.1 hj
      | case4 other title threads folders next rest h ih1 ih2 =>
        rw [ids_cons] at hn hf
        simp only [List.nodup_cons, List.nodup_append, List.mem_append, List.mem_cons, not_or] at hn hf
        have ih2 := ih2 q hn.2.2.1 (fun j hj => hf j (.inr (.inr hj)))
        have ih1 := ih1 (some other) hn.2.1 (fun j hj e => by simp at e; exact hn.1.1 (e ▸ hj))
        rw [within_cons, within_cons, ih1, ih2]
        by_cases e : q = p
        . subst e
          have h1 := within_empty (some other) q folders (hf other (.inl rfl)).symm
            (fun j hj => hf j (.inr (.inl hj)))
          obtain ⟨i, t, th, below⟩ := next
          simp only [h1, ite_true, exchange, List.nil_append, within_cons, List.cons_append]
          simp only [mt (swaps_iff ..).2 h, ite_false]
        . simp only [e, ite_false, List.nil_append]
          by_cases hp : ∃ i ∈ ids folders, p = some i
          . have : within q p (next :: rest) = [] := by
              apply within_empty _ _ _ e
              obtain ⟨i, hi, rfl⟩ := hp
              intro j hj e'; simp at e'; exact hn.2.2.2 i hi j hj e'
            simp [this, exchange]
          . by_cases ho : some other = p
            . have : within q p (next :: rest) = [] := by
                apply within_empty _ _ _ e
                subst ho
                intro j hj e'; simp at e'; exact hn.1.2 (e' ▸ hj)
              simp [this, exchange]
            . have : within (some other) p folders = [] :=
                within_empty _ _ _ ho (fun i hi e' => hp ⟨i, hi, e'⟩)
              simp [this, exchange]

    /-- The folder swaps with its neighbor in its directory, and nothing else changes. -/
    theorem reorder_spec (folders : List Folder) (id : String) (down : Bool) :
        (folderProblem folders).isSome = true ∨
          (match reorderFolder folders id down with
            | .ok after => (ids folders).contains id && decide ((rows none after).Perm (rows none folders))
                && (directories folders).all fun p => siblings after p = exchange id down (siblings folders p)
            | .error reason => !(ids folders).contains id && reason = .unknownFolder id) = true := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have hn := (valid_spec folders hv).1
        unfold reorderFolder unknown
        by_cases h : id ∈ ids folders
        . simp [h, swap_perm, siblings, fun p => swap_within id down none p folders hn]
        . simp [h]

    /-! Columns. -/

    /-- What the columns show: the folders, and the threads of all hosts in their live order. -/
    structure Filer where
      tree : Tree
      threads : List String
      deriving Repr

    structure Directory where
      id : Option String
      folders : List Folder
      threads : List String
      deriving Repr

    /-- Root shows the threads that the user put there, and the unfiled ones without a folder for them. -/
    def root (filer : Filer) : Directory :=
      let places := stored filer.tree
      let isLanding := (landing filer.tree).isNone
      ⟨none, filer.tree.folders, filer.threads.filter fun thread =>
        filer.tree.threads.contains thread || (isLanding && !places.contains thread)⟩

    def enter (filer : Filer) (folder : Folder) : Directory :=
      let places := stored filer.tree
      let isLanding := landing filer.tree = some folder.id
      ⟨some folder.id, folder.folders, filer.threads.filter fun thread =>
        folder.threads.contains thread || (isLanding && !places.contains thread)⟩

    /-- The folder that a selection means. -/
    def chosen (now : Directory) (selection : Option String) : Option Folder :=
      now.folders.find? fun folder => selection = some folder.id

    /-- One column. Without a directory it waits for a selection on its left. -/
    structure Column where
      level : Nat
      isOpen : Bool
      /-- The folder that the column shows, or `none` for Root. -/
      directory : Option String
      folders : List String
      threads : List String
      /-- The folder that the next column shows. -/
      selected : Option String
      deriving DecidableEq, Repr

    /-- The columns from `level` down to level 1. `path` has the selected folder of every column. -/
    def walk (filer : Filer) : Nat → Option Directory → List String → List Column
      | 0, _, _ => []
      | level + 1, none, _ => ⟨level + 1, false, none, [], [], none⟩ :: walk filer level none []
      | level + 1, some now, path =>
        let selected := chosen now path.head?
        ⟨level + 1, true, now.id, now.folders.map fun folder => folder.id, now.threads,
            selected.map fun folder => folder.id⟩
          :: walk filer level (selected.map (enter filer)) path.tail

    /-- The highest level shows Root, and every other one the folder that is selected on its left. -/
    def columns (filer : Filer) (levels : Nat) (path : List String) : List Column :=
      walk filer levels (some (root filer)) path

    def pathOf (columns : List Column) : List String := columns.filterMap fun column => column.selected

    inductive Item where
      | folder (id : String)
      | thread (id : String)
      deriving DecidableEq, Repr

    /-- The entries of a column in the order of their slots. -/
    def items (column : Column) : List Item :=
      column.folders.map Item.folder ++ column.threads.map Item.thread

    /-- The entry at a slot, counted from 1. -/
    def itemAt (columns : List Column) (level slot : Nat) : Option Item :=
      match slot with
      | 0 => none
      | slot + 1 => (columns.find? fun column => column.level = level).bind fun column => (items column)[slot]?

    /-! Moving with the keyboard. -/

    /-- `focus` is the active column, counted from Root as 0. `onThread` tells whether the last entry that
    was chosen there is a thread, because a column can have a selected folder and the open thread. -/
    structure Cursor where
      path : List String
      focus : Nat
      onThread : Bool
      deriving DecidableEq, Repr

    inductive Move where
      | slot (level slot : Nat)
      | next
      | previous
      | parent
      | child
      deriving DecidableEq, Repr

    /-- The number of columns that show a directory. They are the first ones. -/
    def openCount (columns : List Column) : Nat := (columns.filter fun column => column.isOpen).length

    /-- The active column is one that shows a directory. -/
    def focusOf (columns : List Column) (focus : Nat) : Nat := min focus (openCount columns - 1)

    /-- Chooses an entry of the column `focus`. A folder is selected, and a thread is opened. -/
    def choose (columns : List Column) (focus : Nat) : Item → Cursor × Option String
      | .folder id => (⟨(pathOf columns).take focus ++ [id], focus, false⟩, none)
      | .thread id => (⟨pathOf columns, focus, true⟩, some id)

    /-- Where a step starts: at the selected folder or at the open thread. -/
    def position (column : Column) (onThread : Bool) (current : Option String) : Option Nat :=
      let folder := column.selected.bind fun id => (items column).idxOf? (.folder id)
      let thread := current.bind fun id => (items column).idxOf? (.thread id)
      if onThread then thread.or folder else folder.or thread

    /-- The neighbor in a column. The ends stay where they are. -/
    def neighbor (count : Nat) (current : Option Nat) (forward : Bool) : Option Nat :=
      if count = 0 then none
      else
        match current with
        | none => some 0
        | some index => some (min (count - 1) (if forward then index + 1 else index - 1))

    def advance (columns : List Column) (cursor : Cursor) (current : Option String) (forward : Bool) :
        Option Item :=
      columns[cursor.focus]?.bind fun column =>
        (neighbor (items column).length (position column cursor.onThread current) forward).bind
          fun index => (items column)[index]?

    /-- The cursor after a move and the thread to open. `current` is the open thread. -/
    def navigate (filer : Filer) (levels : Nat) (cursor : Cursor) (current : Option String) (move : Move) :
        Cursor × Option String :=
      let now := columns filer levels cursor.path
      let here : Cursor := ⟨pathOf now, focusOf now cursor.focus, cursor.onThread⟩
      let go (focus : Nat) (item : Option Item) := (item.map (choose now focus)).getD (here, none)
      match move with
      | .slot level slot => go (levels - level) (itemAt now level slot)
      | .next => go here.focus (advance now here current true)
      | .previous => go here.focus (advance now here current false)
      | .parent => ({ here with focus := here.focus - 1, onThread := false }, none)
      | .child => ({ here with focus := focusOf now (here.focus + 1), onThread := false }, none)

    /-- The selection at the start: the folder of the unfiled threads, as far as the columns reach. -/
    def initialCursor (tree : Tree) (levels : Nat) : Cursor :=
      let path := ((tree.defaultFolder.map fun id => pathTo id tree.folders).getD []).take (levels - 1)
      ⟨path, path.length, false⟩

    /-- All folders with what is in them. -/
    def every : List Folder → List Folder
      | [] => []
      | ⟨id, title, threads, folders⟩ :: rest =>
        ⟨id, title, threads, folders⟩ :: (every folders ++ every rest)

    theorem every_top (folders : List Folder) : ∀ folder ∈ folders, folder ∈ every folders := by
      induction folders with
      | nil => simp
      | cons first rest ih =>
        obtain ⟨id, title, threads, below⟩ := first
        intro folder h
        simp only [every, List.mem_cons, List.mem_append] at h ⊢
        exact h.imp_right fun h => .inr (ih _ h)

    theorem every_inside (folders : List Folder) (folder : Folder) (h : folder ∈ every folders) :
        ∀ child ∈ folder.folders, child ∈ every folders := by
      induction folders using forest with
      | nil => simp [every] at h
      | cons id title threads below rest ih1 ih2 =>
        intro child hc
        simp only [every, List.mem_cons, List.mem_append] at h ⊢
        rcases h with rfl | h | h
        . exact .inr (.inl (every_top _ _ hc))
        . exact .inr (.inl (ih1 h child hc))
        . exact .inr (.inr (ih2 h child hc))

    theorem every_row (q : Option String) (folders : List Folder) (folder : Folder)
        (h : folder ∈ every folders) :
        ∃ row ∈ rows q folders, row.id = folder.id ∧ row.threads = folder.threads := by
      induction folders using forest generalizing q with
      | nil => simp [every] at h
      | cons id title threads below rest ih1 ih2 =>
        simp only [every, List.mem_cons, List.mem_append] at h
        simp only [rows, List.mem_cons, List.mem_append]
        rcases h with rfl | h | h
        . exact ⟨_, .inl rfl, rfl, rfl⟩
        . obtain ⟨row, hr, e⟩ := ih1 (some id) h; exact ⟨row, .inr (.inl hr), e⟩
        . obtain ⟨row, hr, e⟩ := ih2 q h; exact ⟨row, .inr (.inr hr), e⟩

    theorem every_id (folders : List Folder) (folder : Folder) (h : folder ∈ every folders) :
        folder.id ∈ ids folders := by
      obtain ⟨row, hr, e, -⟩ := every_row none folders folder h
      exact e ▸ rows_of_id _ _ _ hr

    theorem within_top (q : Option String) (folders : List Folder) (hf : ∀ i ∈ ids folders, q ≠ some i) :
        within q q folders = folders.map fun folder => folder.id := by
      induction folders with
      | nil => simp [within_nil]
      | cons first rest ih =>
        obtain ⟨id, title, threads, below⟩ := first
        simp only [ids_cons, List.mem_cons, List.mem_append] at hf
        rw [within_cons, within_empty (some id) q below (hf id (.inl rfl)).symm (fun i hi => hf i (.inr (.inl hi))),
          ih (fun i hi => hf i (.inr (.inr hi)))]
        simp

    theorem every_within (q : Option String) (folders : List Folder) (folder : Folder)
        (h : folder ∈ every folders) (hn : (ids folders).Nodup) (hf : ∀ i ∈ ids folders, q ≠ some i) :
        within q (some folder.id) folders = folder.folders.map fun child => child.id := by
      induction folders using forest generalizing q with
      | nil => simp [every] at h
      | cons id title threads below rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append, List.nodup_cons, List.nodup_append, not_or]
          at hn hf
        obtain ⟨⟨hib, hir⟩, hnb, hnr, hbr⟩ := hn
        have fresh : ∀ i ∈ ids below, some id ≠ some i := by
          intro i hi e; simp at e; exact hib (e ▸ hi)
        simp only [every, List.mem_cons, List.mem_append] at h
        rw [within_cons]
        rcases h with rfl | h | h
        . rw [within_top (some id) below fresh, within_empty q _ rest (hf id (.inl rfl))
            (fun i hi e => by simp at e; exact hir (e ▸ hi))]
          simp [hf id (.inl rfl)]
        . have hm := every_id _ _ h
          rw [ih1 _ h hnb fresh, within_empty q _ rest (hf _ (.inr (.inl hm)))
            (fun i hi e => by simp at e; exact hbr _ hm _ hi e)]
          simp [hf _ (.inr (.inl hm))]
        . have hm := every_id _ _ h
          rw [ih2 q h hnr (fun i hi => hf i (.inr (.inr hi))), within_empty (some id) _ below
            (by simp; rintro rfl; exact hir hm) (fun i hi e => by simp at e; exact hbr _ hi _ hm e.symm)]
          simp [hf _ (.inr (.inr hm))]

    /-- A directory of the stored tree. -/
    def Stored (filer : Filer) (now : Directory) : Prop :=
      (now.folders.map fun folder => folder.id) = siblings filer.tree.folders now.id
        ∧ now.threads = filer.threads.filter (fun thread => place filer.tree thread = now.id)
        ∧ ∀ folder ∈ now.folders, folder ∈ every filer.tree.folders

    theorem stored_root (filer : Filer) : Stored filer (root filer) := by
      refine ⟨(within_top none _ (by simp)).symm, ?_, every_top _⟩
      apply List.filter_congr
      intro thread _
      by_cases h1 : thread ∈ filer.tree.threads
      . simp [root, place, h1]
      . by_cases h2 : thread ∈ filed filer.tree.folders
        . have := mt (holder_root filer.tree.folders thread).1 (not_not_intro h2)
          cases hh : holder filer.tree.folders thread with
          | none => exact absurd hh this
          | some => simp [root, place, stored, h1, h2, hh]
        . have := (holder_root filer.tree.folders thread).2 h2
          cases hl : landing filer.tree <;> simp [root, place, stored, h1, h2, this, hl]

    theorem stored_enter (filer : Filer) (folder : Folder) (h : folder ∈ every filer.tree.folders)
        (hv : (problem filer.tree).isSome = false) : Stored filer (enter filer folder) := by
      obtain ⟨hf, hs, -⟩ := tree_valid _ hv
      have hi := (valid_spec _ (show (folderProblem filer.tree.folders).isSome = false by simp [hf])).1
      have ht := (List.nodup_append.1 hs).2.1
      refine ⟨(every_within none _ _ h hi (by simp)).symm, ?_, every_inside _ _ h⟩
      apply List.filter_congr
      intro thread _
      obtain ⟨row, hr, e, et⟩ := every_row none _ _ h
      have held := find_row (rows none filer.tree.folders) row thread hr hi ht
      rw [e, et] at held
      change holder filer.tree.folders thread = some folder.id ↔ _ at held
      rw [Bool.eq_iff_iff]
      by_cases h1 : thread ∈ filer.tree.threads
      . have : thread ∉ folder.threads := fun h =>
          (List.nodup_append.1 hs).2.2 _ h1 _ (mem_filed none _ row hr _ (et ▸ h)) rfl
        simp [enter, place, stored, h1, this]
      . by_cases h2 : thread ∈ filed filer.tree.folders
        . have := mt (holder_root filer.tree.folders thread).1 (not_not_intro h2)
          cases hh : holder filer.tree.folders thread with
          | none => exact absurd hh this
          | some other =>
            rw [hh] at held
            simp only [enter, place, stored, h1, h2, hh, ← held, List.contains_eq_mem, List.mem_append, or_true,
              decide_true, Bool.not_true, Bool.and_false, Bool.or_false, decide_eq_true_eq, decide_false,
              Bool.false_eq_true, ite_false, Option.some_or]
        . have hn := (holder_root filer.tree.folders thread).2 h2
          have : thread ∉ folder.threads := fun h => h2 (mem_filed none _ row hr _ (et ▸ h))
          simp [enter, place, stored, h1, h2, hn, this]

    theorem chosen_some {now : Directory} {selection : Option String} {folder : Folder}
        (h : chosen now selection = some folder) : selection = some folder.id ∧ folder ∈ now.folders :=
      ⟨by simpa using List.find?_some h, List.mem_of_find?_eq_some h⟩

    theorem chosen_none (now : Directory) : chosen now none = none := by simp [chosen]

    theorem chosen_mem (now : Directory) (folder : Folder) (h : folder ∈ now.folders) :
        ∃ other, chosen now (some folder.id) = some other ∧ other.id = folder.id := by
      cases hc : chosen now (some folder.id) with
      | none =>
        simp only [chosen, List.find?_eq_none, decide_eq_true_eq] at hc
        exact absurd rfl (hc folder h)
      | some other => exact ⟨other, rfl, by simpa using (chosen_some hc).1.symm⟩

    theorem walk_contents (filer : Filer) (hv : (problem filer.tree).isSome = false)
        (level : Nat) (now : Option Directory) (path : List String) (hs : ∀ d, now = some d → Stored filer d) :
        ∀ column ∈ walk filer level now path,
          if column.isOpen then
            column.folders = siblings filer.tree.folders column.directory
              ∧ column.threads = filer.threads.filter fun thread => place filer.tree thread = column.directory
          else column = ⟨column.level, false, none, [], [], none⟩ := by
      induction level generalizing now path with
      | zero => simp [walk]
      | succ level ih =>
        cases now with
        | none =>
          simp only [walk, List.mem_cons, forall_eq_or_imp]
          exact ⟨by simp, ih none [] (by simp)⟩
        | some now =>
          obtain ⟨h1, h2, h3⟩ := hs now rfl
          simp only [walk, List.mem_cons, forall_eq_or_imp]
          refine ⟨by simp [h1, h2], ih _ _ ?_⟩
          intro d hd
          simp only [Option.map_eq_some_iff] at hd
          obtain ⟨folder, hf, rfl⟩ := hd
          exact stored_enter filer folder (h3 _ (chosen_some hf).2) hv

    /-- An open column shows exactly the folders and threads of its directory, in their order. -/
    theorem columns_contents (filer : Filer) (levels : Nat) (path : List String) :
        (problem filer.tree).isSome = true ∨ (columns filer levels path).all (fun column =>
          if column.isOpen then
            column.folders = siblings filer.tree.folders column.directory
              && column.threads = filer.threads.filter fun thread => place filer.tree thread = column.directory
          else column = ⟨column.level, false, none, [], [], none⟩) = true := by
      cases hv : (problem filer.tree).isSome with
      | true => left; rfl
      | false =>
        right
        rw [List.all_eq_true]
        intro column hc
        have := walk_contents filer hv levels _ path
          (by intro d hd; simp at hd; subst hd; exact stored_root filer) column hc
        by_cases ho : column.isOpen = true
        . simp only [ho, ite_true] at this ⊢
          simp [← this.1, ← this.2]
        . simp only [ho, Bool.false_eq_true, ite_false] at this ⊢
          exact decide_eq_true this

    theorem walk_none_threads (filer : Filer) (level : Nat) (path : List String) :
        (walk filer level none path).flatMap (fun column => column.threads) = [] := by
      induction level generalizing path with
      | zero => simp [walk]
      | succ level ih => simp only [walk, List.flatMap_cons, ih, List.append_nil]

    theorem ids_in (folders : List Folder) (folder : Folder) (h : folder ∈ folders) :
        folder.id ∈ ids folders ∧ (ids folder.folders).Sublist (ids folders)
          ∧ ((ids folders).Nodup → folder.id ∉ ids folder.folders) := by
      induction folders with
      | nil => simp at h
      | cons first rest ih =>
        obtain ⟨id, title, threads, below⟩ := first
        rw [ids_cons]
        rcases List.mem_cons.1 h with rfl | h
        . refine ⟨List.mem_cons_self, (List.sublist_append_left _ _).cons _, fun hn => ?_⟩
          simp only [List.nodup_cons, List.mem_append, not_or] at hn
          exact hn.1.1
        . obtain ⟨h1, h2, h3⟩ := ih h
          refine ⟨List.mem_cons_of_mem _ (List.mem_append_right _ h1),
            (h2.trans (List.sublist_append_right _ _)).cons _, fun hn => ?_⟩
          rw [List.nodup_cons, List.nodup_append] at hn
          exact h3 hn.2.2.1

    theorem walk_shows (filer : Filer) (hv : (problem filer.tree).isSome = false) (level : Nat) (now : Directory)
        (path : List String) (hs : Stored filer now) :
        ∀ thread ∈ (walk filer level (some now) path).flatMap (fun column => column.threads),
          place filer.tree thread = now.id ∨ ∃ id ∈ ids now.folders, place filer.tree thread = some id := by
      induction level generalizing now path with
      | zero => simp [walk]
      | succ level ih =>
        intro thread h
        simp only [walk, List.flatMap_cons, List.mem_append] at h
        rcases h with h | h
        . rw [hs.2.1, List.mem_filter] at h; exact .inl (by simpa using h.2)
        . cases hc : chosen now path.head? with
          | none => simp [hc, walk_none_threads] at h
          | some folder =>
            have hm := (chosen_some hc).2
            obtain ⟨known, below, -⟩ := ids_in _ _ hm
            simp only [hc, Option.map_some] at h
            rcases ih _ _ (stored_enter filer folder (hs.2.2 _ hm) hv) thread h with h | ⟨id, hi, h⟩
            . exact .inr ⟨folder.id, known, h⟩
            . exact .inr ⟨id, below.subset hi, h⟩

    theorem walk_once (filer : Filer) (hv : (problem filer.tree).isSome = false) (hn : filer.threads.Nodup)
        (level : Nat) (now : Directory) (path : List String) (hs : Stored filer now) (hi : (ids now.folders).Nodup)
        (ho : ∀ id ∈ ids now.folders, now.id ≠ some id) :
        ((walk filer level (some now) path).flatMap fun column => column.threads).Nodup := by
      induction level generalizing now path with
      | zero => simp [walk]
      | succ level ih =>
        simp only [walk, List.flatMap_cons]
        have own : now.threads.Nodup := by rw [hs.2.1]; exact hn.filter _
        cases hc : chosen now path.head? with
        | none => simpa [walk_none_threads] using own
        | some folder =>
          have hm := (chosen_some hc).2
          obtain ⟨known, below, apart⟩ := ids_in _ _ hm
          have he := stored_enter filer folder (hs.2.2 _ hm) hv
          simp only [Option.map_some, List.nodup_append]
          refine ⟨own, ih _ _ he (hi.sublist below) ?_, ?_⟩
          . intro id h e
            simp only [enter, Option.some.injEq] at e
            exact apart hi (e ▸ h)
          . intro a ha b hb e
            subst e
            rw [hs.2.1, List.mem_filter] at ha
            have ha : place filer.tree a = now.id := by simpa using ha.2
            rcases walk_shows filer hv _ _ _ he a hb with h | ⟨id, h', h⟩
            . exact ho _ known (ha.symm.trans h)
            . exact ho _ (below.subset h') (ha.symm.trans h)

    /-- No thread shows twice, in one column or in two. -/
    theorem columns_once (filer : Filer) (levels : Nat) (path : List String) :
        (problem filer.tree).isSome = true ∨ (!decide filer.threads.Nodup
          || decide ((columns filer levels path).flatMap fun column => column.threads).Nodup) = true := by
      cases hv : (problem filer.tree).isSome with
      | true => left; rfl
      | false =>
        right
        by_cases hn : filer.threads.Nodup
        . have hi := (valid_spec _ (show (folderProblem filer.tree.folders).isSome = false by
            simp [(tree_valid _ hv).1])).1
          have : ((columns filer levels path).flatMap fun column => column.threads).Nodup :=
            walk_once filer hv hn levels (root filer) path (stored_root filer) hi (by simp [root])
          simp [this]
        . simp [hn]

    theorem walk_levels (filer : Filer) (level : Nat) (now : Option Directory) (path : List String) :
        (walk filer level now path).map (fun column => column.level) = (List.range' 1 level).reverse := by
      induction level generalizing now path with
      | zero => simp [walk]
      | succ level ih =>
        have : List.range' 1 (level + 1) = List.range' 1 level ++ [level + 1] := by
          rw [List.range'_concat, Nat.one_mul, Nat.add_comm 1 level]
        rw [this]
        cases now <;> simp only [walk, List.map_cons, ih, List.reverse_append] <;> rfl

    /-- There is one column for every level, from the highest one on the left down to level 1. -/
    theorem columns_levels (filer : Filer) (levels : Nat) (path : List String) :
        (columns filer levels path).map (fun column => column.level) = (List.range' 1 levels).reverse :=
      walk_levels _ _ _ _

    /-- What a column has to do with the one on its left. -/
    def follows : Option String → Bool → List Column → Bool
      | _, _, [] => true
      | directory, isOpen, column :: rest =>
        column.directory = directory && column.isOpen = isOpen
          && column.selected.all column.folders.contains
          && follows column.selected column.selected.isSome rest

    theorem walk_follows (filer : Filer) (level : Nat) (now : Option Directory) (path : List String) :
        follows (now.bind fun d => d.id) now.isSome (walk filer level now path) = true := by
      induction level generalizing now path with
      | zero => simp [walk, follows]
      | succ level ih =>
        cases now with
        | none => simpa [walk, follows] using ih none []
        | some now =>
          simp only [walk, follows, Option.bind_some, Option.isSome_some, decide_true, Bool.and_self, Bool.true_and,
            Bool.and_eq_true]
          constructor
          . cases h : chosen now path.head? with
            | none => rfl
            | some folder => simpa using ⟨folder, (chosen_some h).2, rfl⟩
          . have := ih ((chosen now path.head?).map (enter filer)) path.tail
            cases h : chosen now path.head? <;> simpa [h, enter] using this

    /-- The first column shows Root. Every other one shows the folder that is selected on its left, and
    nothing without one. -/
    theorem columns_follow (filer : Filer) (levels : Nat) (path : List String) :
        follows none true (columns filer levels path) = true :=
      walk_follows filer levels (some (root filer)) path

    theorem walk_none (filer : Filer) (level : Nat) (path : List String) :
        ∀ column ∈ walk filer level none path, column.isOpen = false ∧ column.selected = none := by
      induction level generalizing path with
      | zero => simp [walk]
      | succ level ih => simpa [walk] using ih []

    theorem walk_none_path (filer : Filer) (level : Nat) (path : List String) :
        pathOf (walk filer level none path) = [] := by
      simp only [pathOf, List.filterMap_eq_nil_iff]
      exact fun column h => (walk_none filer level path column h).2

    theorem walk_none_any (filer : Filer) (level : Nat) (path : List String) :
        walk filer level none path = walk filer level none [] := by cases level <;> simp [walk]

    theorem walk_path (filer : Filer) (level : Nat) (now : Option Directory) (path : List String) :
        walk filer level now (pathOf (walk filer level now path)) = walk filer level now path := by
      induction level generalizing now path with
      | zero => simp [walk]
      | succ level ih =>
        cases now with
        | none => simp [walk]
        | some now =>
          cases h : chosen now path.head? with
          | none =>
            have h1 : pathOf (walk filer (level + 1) (some now) path) = [] := by
              rw [walk]
              simp only [h, Option.map_none]
              simpa [pathOf] using walk_none_path filer level path.tail
            rw [h1]
            simp only [walk, h, List.head?_nil, chosen_none, Option.map_none, List.tail_nil]
            rw [walk_none_any filer level path.tail]
          | some folder =>
            have hp := (chosen_some h).1
            have h1 : pathOf (walk filer (level + 1) (some now) path)
                = folder.id :: pathOf (walk filer level (some (enter filer folder)) path.tail) := by
              rw [walk]
              simp [h, pathOf]
            rw [h1]
            rw [hp] at h
            simp only [walk, List.head?_cons, h, hp, Option.map_some, List.tail_cons, ih]

    /-- The selected folders lead back to the same columns, so that a stored path stays valid. -/
    theorem columns_path (filer : Filer) (levels : Nat) (path : List String) :
        columns filer levels (pathOf (columns filer levels path)) = columns filer levels path :=
      walk_path filer levels (some (root filer)) path

    theorem walk_open (filer : Filer) (level : Nat) (now : Option Directory) (path : List String) (index : Nat) :
        ((walk filer level now path)[index]?.any fun column => column.isOpen)
          = decide (index < openCount (walk filer level now path)) := by
      have closed (level : Nat) (path : List String) (index : Nat) :
          ((walk filer level none path)[index]?.any fun column => column.isOpen) = false := by
        cases h : (walk filer level none path)[index]? with
        | none => rfl
        | some column => simpa using (walk_none filer level path column (List.mem_of_getElem? h)).1
      have none_open (level : Nat) (path : List String) : openCount (walk filer level none path) = 0 := by
        simp only [openCount, List.length_eq_zero_iff, List.filter_eq_nil_iff]
        intro column h
        simp [(walk_none filer level path column h).1]
      induction level generalizing now path index with
      | zero => simp [walk, openCount]
      | succ level ih =>
        cases now with
        | none => rw [closed, none_open]; simp
        | some now =>
          have := ih ((chosen now path.head?).map (enter filer)) path.tail
          rw [walk]
          cases index with
          | zero => simp [openCount]
          | succ index =>
            rw [List.getElem?_cons_succ, this index]
            congr 1
            simp [openCount]

    /-- The first columns show a directory, and `openCount` says how many. -/
    theorem openCount_first (filer : Filer) (levels index : Nat) (path : List String) :
        ((columns filer levels path)[index]?.any fun column => column.isOpen)
          = decide (index < openCount (columns filer levels path)) :=
      walk_open filer levels (some (root filer)) path index

    /-- The active column always shows a directory, and one that does so stays active. -/
    theorem focusOf_open (filer : Filer) (levels focus : Nat) (path : List String) :
        let now := columns filer (levels + 1) path
        (now[focusOf now focus]?.any fun column => column.isOpen) = true
          ∧ ((now[focus]?.any fun column => column.isOpen) = false ∨ focusOf now focus = focus) := by
      dsimp only
      have pos : 0 < openCount (columns filer (levels + 1) path) := by simp [columns, walk, openCount]
      have h := walk_open filer (levels + 1) (some (root filer)) path
      change ∀ index, ((columns filer (levels + 1) path)[index]?.any fun column : Column => column.isOpen) = _ at h
      have lt : focusOf (columns filer (levels + 1) path) focus < openCount (columns filer (levels + 1) path) := by
        unfold focusOf; omega
      refine ⟨(h _).trans (decide_eq_true lt), ?_⟩
      by_cases hf : focus < openCount (columns filer (levels + 1) path)
      . right; unfold focusOf; omega
      . left; exact (h _).trans (decide_eq_false hf)

    theorem column_level (filer : Filer) (levels index : Nat) (path : List String) (column : Column)
        (h : (columns filer levels path)[index]? = some column) : index < levels ∧ column.level = levels - index := by
      have hl := congrArg (fun list => list[index]?) (columns_levels filer levels path)
      simp only [List.getElem?_map, h, Option.map_some] at hl
      have lt : index < levels := by
        have := (List.getElem?_eq_some_iff.1 hl.symm).1
        simpa using this
      refine ⟨lt, ?_⟩
      rw [List.getElem?_reverse (by simpa using lt)] at hl
      simp only [List.length_range'] at hl
      rw [List.getElem?_range' (by omega)] at hl
      simp at hl
      omega

    theorem level_find (filer : Filer) (levels index : Nat) (path : List String) (h : index < levels) :
        ((columns filer levels path).find? fun column => column.level = levels - index)
          = (columns filer levels path)[index]? := by
      have len : (columns filer levels path).length = levels := by
        have := congrArg List.length (columns_levels filer levels path)
        simpa using this
      have hi : index < (columns filer levels path).length := by omega
      rw [List.getElem?_eq_getElem hi, List.find?_eq_some_iff_getElem]
      have at' (i : Nat) (hi : i < (columns filer levels path).length) :=
        column_level filer levels i path _ (List.getElem?_eq_getElem hi)
      refine ⟨by simp [(at' index hi).2], index, hi, rfl, ?_⟩
      intro j hj
      have := (at' j (by omega)).2
      simp [this]
      omega

    /-- Slots start at 1. -/
    theorem itemAt_zero (columns : List Column) (level : Nat) : itemAt columns level 0 = none := rfl

    /-- The slots of a column count its folders first and then its threads. -/
    theorem itemAt_slots (filer : Filer) (levels index slot : Nat) (path : List String) :
        let now := columns filer levels path
        itemAt now (levels - index) (slot + 1)
          = now[index]?.bind fun column =>
            if slot < column.folders.length then column.folders[slot]?.map Item.folder
            else column.threads[slot - column.folders.length]?.map Item.thread := by
      simp only [itemAt]
      by_cases h : index < levels
      . rw [level_find filer levels index path h]
        congr 1
        funext column
        simp only [items, List.getElem?_append, List.length_map, List.getElem?_map]
      . have none1 : (columns filer levels path)[index]? = none := by
          cases hc : (columns filer levels path)[index]? with
          | none => rfl
          | some column => exact absurd (column_level _ _ _ _ _ hc).1 h
        have none2 : ((columns filer levels path).find? fun column => column.level = levels - index) = none := by
          rw [List.find?_eq_none]
          intro column hc
          obtain ⟨i, hi⟩ := List.getElem?_of_mem hc
          have := column_level _ _ _ _ _ hi
          simp; omega
        rw [none1, none2]; rfl

    theorem walk_choose (filer : Filer) (level index : Nat) (now : Option Directory) (path : List String)
        (column : Column) (id : String) (hc : (walk filer level now path)[index]? = some column)
        (hf : id ∈ column.folders) :
        let before := walk filer level now path
        let after := walk filer level now ((pathOf before).take index ++ [id])
        pathOf after = (pathOf before).take index ++ [id]
          ∧ after.take index = before.take index
          ∧ after[index]?.bind (fun column => column.selected) = some id := by
      induction level generalizing now path index with
      | zero => simp [walk] at hc
      | succ level ih =>
        cases now with
        | none =>
          have := walk_none filer (level + 1) path column (List.mem_of_getElem? hc)
          have empty : ∀ (level : Nat) (path : List String),
              ∀ column ∈ walk filer level none path, column.folders = [] := by
            intro level
            induction level with
            | zero => simp [walk]
            | succ level ih => intro path; simpa [walk] using ih []
          rw [empty _ _ column (List.mem_of_getElem? hc)] at hf
          simp at hf
        | some now =>
          cases index with
          | zero =>
            simp only [walk, List.getElem?_cons_zero, Option.some.injEq] at hc
            subst hc
            simp only [List.mem_map] at hf
            obtain ⟨folder, hm, rfl⟩ := hf
            obtain ⟨other, ho, e⟩ := chosen_mem now folder hm
            have below : pathOf (walk filer level (some (enter filer other)) []) = [] := by
              cases level with
              | zero => simp [walk, pathOf]
              | succ level =>
                rw [walk]
                simp only [List.head?_nil, chosen_none, Option.map_none]
                simpa [pathOf] using walk_none_path filer level []
            simp only [List.take_zero, List.nil_append, walk, List.head?_cons, ho, Option.map_some, List.tail_cons,
              List.getElem?_cons_zero, Option.bind_some, e, and_self, and_true]
            simpa [pathOf, e] using below
          | succ index =>
            rw [walk] at hc
            simp only [List.getElem?_cons_succ] at hc
            cases h : chosen now path.head? with
            | none =>
              simp only [h, Option.map_none] at hc
              have empty : ∀ (level : Nat) (path : List String),
                  ∀ column ∈ walk filer level none path, column.folders = [] := by
                intro level
                induction level with
                | zero => simp [walk]
                | succ level ih => intro path; simpa [walk] using ih []
              rw [empty _ _ column (List.mem_of_getElem? hc)] at hf
              simp at hf
            | some folder =>
              have hp := (chosen_some h).1
              simp only [h, Option.map_some] at hc
              have := ih index _ _ hc
              dsimp only at this ⊢
              have h1 : pathOf (walk filer (level + 1) (some now) path)
                  = folder.id :: pathOf (walk filer level (some (enter filer folder)) path.tail) := by
                rw [walk]; simp [h, pathOf]
              rw [h1, List.take_succ_cons, List.cons_append]
              have h' := h
              rw [hp] at h'
              have h2 (rest : List String) : walk filer (level + 1) (some now) (folder.id :: rest)
                  = ⟨level + 1, true, now.id, now.folders.map (fun folder => folder.id), now.threads, some folder.id⟩
                    :: walk filer level (some (enter filer folder)) rest := by
                rw [walk]; simp only [List.head?_cons, h', Option.map_some, List.tail_cons]
              rw [h2]
              refine ⟨by simpa [pathOf] using this.1, ?_, by simpa using this.2.2⟩
              rw [walk]
              simp only [h, Option.map_some, List.take_succ_cons, this.2.1]

    theorem itemAt_column (filer : Filer) (levels level slot : Nat) (path : List String) (item : Item)
        (h : itemAt (columns filer levels path) level slot = some item) :
        ∃ column, (columns filer levels path)[levels - level]? = some column ∧ item ∈ items column := by
      unfold itemAt at h
      split at h
      . simp at h
      . obtain ⟨column, hf, hi⟩ := Option.bind_eq_some_iff.1 h
        have hl := List.find?_some hf
        simp only [decide_eq_true_eq] at hl
        obtain ⟨index, hx⟩ := List.getElem?_of_mem (List.mem_of_find?_eq_some hf)
        have := column_level _ _ _ _ _ hx
        have e : levels - level = index := by omega
        exact ⟨column, e ▸ hx, List.mem_of_getElem? hi⟩

    /-- A slot with a folder selects it, keeps the columns on the left and closes the selection on the
    right. A slot with a thread opens it and keeps every selection. An empty slot changes nothing. -/
    theorem navigate_slot (filer : Filer) (levels level slot : Nat) (cursor : Cursor) (current : Option String) :
        let now := columns filer levels cursor.path
        let after := navigate filer levels cursor current (.slot level slot)
        let next := columns filer levels after.1.path
        match itemAt now level slot with
          | some (.folder id) => after.2 = none ∧ after.1.focus = levels - level ∧ after.1.onThread = false
              ∧ next.take (levels - level) = now.take (levels - level)
              ∧ next[levels - level]?.bind (fun column => column.selected) = some id
              ∧ pathOf next = (pathOf now).take (levels - level) ++ [id]
          | some (.thread id) => after = (⟨pathOf now, levels - level, true⟩, some id)
          | none => after = (⟨pathOf now, focusOf now cursor.focus, cursor.onThread⟩, none) := by
      dsimp only
      simp only [navigate]
      cases h : itemAt (columns filer levels cursor.path) level slot with
      | none => rfl
      | some item =>
        cases item with
        | thread id => rfl
        | folder id =>
          obtain ⟨column, hc, hi⟩ := itemAt_column _ _ _ _ _ _ h
          have hf : id ∈ column.folders := by simpa [items] using hi
          have := walk_choose filer levels (levels - level) (some (root filer)) cursor.path column id hc hf
          exact ⟨rfl, rfl, rfl, this.2.1, this.2.2, this.1⟩

    /-- A step does what the slot of the neighbor does. -/
    theorem navigate_step (filer : Filer) (levels : Nat) (cursor : Cursor) (current : Option String)
        (forward : Bool) :
        let now := columns filer levels cursor.path
        let focus := focusOf now cursor.focus
        navigate filer levels cursor current (if forward then .next else .previous)
          = match now[focus]?.bind fun column =>
              neighbor (items column).length (position column cursor.onThread current) forward with
            | some index => navigate filer levels cursor current (.slot (levels - focus) (index + 1))
            | none => (⟨pathOf now, focus, cursor.onThread⟩, none) := by
      dsimp only
      have along : navigate filer levels cursor current (if forward then .next else .previous)
          = ((advance (columns filer levels cursor.path)
                ⟨pathOf (columns filer levels cursor.path), focusOf (columns filer levels cursor.path) cursor.focus,
                  cursor.onThread⟩ current forward).map
              (choose (columns filer levels cursor.path) (focusOf (columns filer levels cursor.path) cursor.focus))).getD
            (⟨pathOf (columns filer levels cursor.path), focusOf (columns filer levels cursor.path) cursor.focus,
              cursor.onThread⟩, none) := by cases forward <;> rfl
      rw [along]
      simp only [advance]
      cases hc : (columns filer levels cursor.path)[focusOf (columns filer levels cursor.path) cursor.focus]? with
      | none => rfl
      | some column =>
        simp only [Option.bind_some]
        cases hn : neighbor (items column).length (position column cursor.onThread current) forward with
        | none => rfl
        | some index =>
          have lt := (column_level _ _ _ _ _ hc).1
          simp only [navigate, Option.bind_some, itemAt, level_find filer levels _ cursor.path lt, hc]
          rw [show levels - (levels - focusOf (columns filer levels cursor.path) cursor.focus)
            = focusOf (columns filer levels cursor.path) cursor.focus by omega]

    /-- A neighbor exists in every column that has entries, is one of them and is one step away. -/
    theorem neighbor_spec (count index : Nat) (forward : Bool) :
        neighbor count none forward = (if count = 0 then none else some 0)
          ∧ (neighbor count (some index) forward).isSome = decide (0 < count)
          ∧ (neighbor count (some index) forward).all (fun next =>
              next < count && (count ≤ index
                || next = if forward then min (count - 1) (index + 1) else index - 1)) = true := by
      unfold neighbor
      split
      . next h => simp [h]
      . next h =>
        refine ⟨rfl, by simp; omega, ?_⟩
        cases forward <;> simp <;> omega

    /-- A step starts at the entry of the kind that was chosen last, and at the other one without it. -/
    theorem position_spec (column : Column) (onThread : Bool) (current : Option String) :
        let folder := column.selected.filter column.folders.contains
        let thread := current.filter column.threads.contains
        (position column onThread current).bind (fun index => (items column)[index]?)
          = if onThread then (thread.map Item.thread).or (folder.map Item.folder)
            else (folder.map Item.folder).or (thread.map Item.thread) := by
      have look (item : Item) : ((items column).idxOf? item).bind (fun index => (items column)[index]?)
          = if item ∈ items column then some item else none := by
        cases h : (items column).idxOf? item with
        | none => simp [List.idxOf?_eq_none_iff.1 h]
        | some index =>
          rw [List.idxOf?, List.findIdx?_eq_some_iff_getElem] at h
          obtain ⟨hlt, e, -⟩ := h
          simp only [beq_iff_eq] at e
          have : item ∈ items column := e ▸ List.getElem_mem hlt
          simp [this, List.getElem?_eq_getElem hlt, e]
      have orBind (a b : Option Nat) (f : Nat → Option Item) (h : ∀ i, a = some i → (f i).isSome = true) :
          (a.or b).bind f = (a.bind f).or (b.bind f) := by
        cases a with
        | none => simp
        | some i => cases hf : f i with
          | none => have := h i rfl; simp [hf] at this
          | some => simp [hf]
      have some? (item : Item) : ∀ i, (items column).idxOf? item = some i → ((items column)[i]?).isSome = true := by
        intro i h
        rw [List.idxOf?, List.findIdx?_eq_some_iff_getElem] at h
        simp [List.getElem?_eq_getElem h.1]
      have hf : ∀ id, Item.folder id ∈ items column ↔ id ∈ column.folders := by simp [items]
      have ht : ∀ id, Item.thread id ∈ items column ↔ id ∈ column.threads := by simp [items]
      dsimp only
      cases hs : column.selected with
      | none =>
        cases current with
        | none => cases onThread <;> simp [position, hs]
        | some thread =>
          cases onThread <;> simp only [position, hs] <;> by_cases h : thread ∈ column.threads <;>
            simp [look, ht, h, Option.filter]
      | some folder =>
        cases current with
        | none =>
          cases onThread <;> simp only [position, hs] <;> by_cases h : folder ∈ column.folders <;>
            simp [look, hf, h, Option.filter]
        | some thread =>
          cases onThread <;> simp only [position, hs, Option.bind_some, ite_true, Bool.false_eq_true, ite_false] <;>
            rw [orBind _ _ _ (some? _), look, look] <;> by_cases h : folder ∈ column.folders <;>
            by_cases h' : thread ∈ column.threads <;> simp [hf, ht, h, h', Option.filter]

    /-- Going right and back returns to the active column, except from the last open one. -/
    theorem navigate_child_parent (filer : Filer) (levels : Nat) (cursor : Cursor) (current : Option String) :
        let now := columns filer levels cursor.path
        let right := navigate filer levels cursor current .child
        navigate filer levels right.1 current .parent
          = (⟨pathOf now, min (focusOf now cursor.focus) (openCount now - 2), false⟩, none) := by
      simp only [navigate, columns_path, focusOf]
      congr 2
      omega

    /-- The same the other way, except from Root. -/
    theorem navigate_parent_child (filer : Filer) (levels : Nat) (cursor : Cursor) (current : Option String) :
        let now := columns filer levels cursor.path
        let left := navigate filer levels cursor current .parent
        navigate filer levels left.1 current .child
          = (⟨pathOf now, min (openCount now - 1) (max 1 (focusOf now cursor.focus)), false⟩, none) := by
      simp only [navigate, columns_path, focusOf]
      congr 2
      omega

    /-! Reaching every folder. -/

    theorem pathTo_step (id : String) (folders : List Folder) (h : id ∈ ids folders) :
        ∃ folder ∈ folders, ∃ rest, pathTo id folders = folder.id :: rest
          ∧ (folder.id = id ∧ rest = [] ∨ rest = pathTo id folder.folders ∧ id ∈ ids folder.folders) := by
      induction folders with
      | nil => simp [ids_nil] at h
      | cons first others ih =>
        obtain ⟨other, title, threads, below⟩ := first
        simp only [ids_cons, List.mem_cons, List.mem_append] at h
        simp only [pathTo]
        by_cases e : other = id
        . exact ⟨_, List.mem_cons_self, [], by simp [e], .inl ⟨e, rfl⟩⟩
        . by_cases hb : id ∈ ids below
          . refine ⟨_, List.mem_cons_self, pathTo id below, ?_, .inr ⟨rfl, hb⟩⟩
            simp only [e, ite_false]
            split
            . next none => exact absurd ((pathTo_nil id below).1 none) (not_not_intro hb)
            . rfl
          . have ho : id ∈ ids others := (h.resolve_left (Ne.symm e)).resolve_left hb
            obtain ⟨folder, hm, rest, hp, hr⟩ := ih ho
            exact ⟨folder, List.mem_cons_of_mem _ hm, rest, by simp [e, (pathTo_nil id below).2 hb, hp], hr⟩

    theorem pathTo_height (id : String) (folders : List Folder) : (pathTo id folders).length ≤ height folders := by
      induction folders using forest with
      | nil => simp [pathTo]
      | cons other title threads below rest ih1 ih2 =>
        simp only [pathTo, height]
        split
        . simp; omega
        . split
          . omega
          . simp; omega

    theorem ids_top (folders : List Folder) : ∀ folder ∈ folders, folder.id ∈ ids folders :=
      fun folder h => every_id _ _ (every_top _ folder h)

    theorem ids_below (folders : List Folder) (folder : Folder) (h : folder ∈ folders) :
        (ids folder.folders).Sublist (ids folders) := by
      induction folders with
      | nil => simp at h
      | cons first rest ih =>
        obtain ⟨id, title, threads, below⟩ := first
        rw [ids_cons]
        rcases List.mem_cons.1 h with rfl | h
        . exact (List.sublist_append_left _ _).cons _
        . exact ((ih h).trans (List.sublist_append_right _ _)).cons _

    theorem chosen_top (now : Directory) (folder : Folder) (h : folder ∈ now.folders)
        (hn : (ids now.folders).Nodup) : chosen now (some folder.id) = some folder := by
      obtain ⟨id, folders, threads⟩ := now
      simp only [chosen] at h hn ⊢
      induction folders with
      | nil => simp at h
      | cons first rest ih =>
        rcases List.mem_cons.1 h with rfl | hr
        . simp
        . obtain ⟨id, title, threads, below⟩ := first
          rw [ids_cons, List.nodup_cons, List.nodup_append] at hn
          have : folder.id ≠ id := by
            rintro e; exact hn.1 (List.mem_append_right _ (e ▸ ids_top _ _ hr))
          have ih := ih hr hn.2.2.1
          simp only [Option.some.injEq] at ih ⊢
          simp [this, ih]

    theorem walk_reaches (filer : Filer) (id : String) (level : Nat) (now : Directory)
        (hn : (ids now.folders).Nodup) (hi : id ∈ ids now.folders) (hl : (pathTo id now.folders).length < level) :
        ((walk filer level (some now) (pathTo id now.folders)).any fun column =>
          column.isOpen && column.directory = some id) = true := by
      induction level generalizing now with
      | zero => omega
      | succ level ih =>
        obtain ⟨folder, hm, rest, hp, hr⟩ := pathTo_step id now.folders hi
        rw [hp] at hl ⊢
        simp only [List.length_cons] at hl
        simp only [walk, List.head?_cons, chosen_top _ _ hm hn, Option.map_some, List.tail_cons, List.any_cons]
        rcases hr with ⟨e, rfl⟩ | ⟨rfl, hb⟩
        . obtain ⟨level, rfl⟩ : ∃ n, level = n + 1 := ⟨level - 1, by simp at hl; omega⟩
          simp [walk, enter, e]
        . have : (walk filer level (some (enter filer folder)) (pathTo id folder.folders)).any (fun column =>
              column.isOpen && column.directory = some id) = true :=
            ih (enter filer folder) (hn.sublist (ids_below _ _ hm)) hb (by simpa [enter] using hl)
          rw [this, Bool.or_true]

    /-- With eight levels, the path of every stored folder opens it. This is why folders have a greatest
    depth: a deeper one could never show what it holds. -/
    theorem pathTo_opens (filer : Filer) :
        (folderProblem filer.tree.folders).isSome = true ∨ (ids filer.tree.folders).all (fun id =>
          (columns filer 8 (pathTo id filer.tree.folders)).any fun column =>
            column.isOpen && column.directory = some id) = true := by
      cases hv : (folderProblem filer.tree.folders).isSome with
      | true => left; rfl
      | false =>
        right
        have valid := valid_spec _ hv
        rw [List.all_eq_true]
        intro id hi
        exact walk_reaches filer id 8 (root filer) valid.1 hi
          (Nat.lt_of_le_of_lt (pathTo_height id filer.tree.folders) valid.2.2)

    theorem walk_start (filer : Filer) (level : Nat) (now : Directory) :
        pathOf (walk filer (level + 1) (some now) []) = []
          ∧ ((walk filer (level + 1) (some now) [])[0]?.any fun column =>
            column.isOpen && column.directory = now.id) = true := by
      constructor
      . rw [walk]
        simp only [List.head?_nil, chosen_none, Option.map_none]
        simpa [pathOf] using walk_none_path filer level []
      . simp [walk]

    theorem walk_along (filer : Filer) (id : String) (level : Nat) (now : Directory)
        (hn : (ids now.folders).Nodup) (hi : id ∈ ids now.folders) :
        let path := (pathTo id now.folders).take level
        pathOf (walk filer (level + 1) (some now) path) = path
          ∧ ((walk filer (level + 1) (some now) path)[path.length]?.any fun column =>
            column.isOpen && column.directory = path.getLast?.or now.id) = true := by
      induction level generalizing now with
      | zero => exact walk_start filer 0 now
      | succ level ih =>
        obtain ⟨folder, hm, rest, hp, hr⟩ := pathTo_step id now.folders hi
        have hc := chosen_top _ _ hm hn
        have below : pathOf (walk filer (level + 1) (some (enter filer folder)) (rest.take level)) = rest.take level
            ∧ ((walk filer (level + 1) (some (enter filer folder)) (rest.take level))[(rest.take level).length]?.any
              fun column => column.isOpen && column.directory = (rest.take level).getLast?.or (some folder.id)) = true := by
          rcases hr with ⟨-, rfl⟩ | ⟨rfl, hb⟩
          . simpa [enter] using walk_start filer level (enter filer folder)
          . exact ih (enter filer folder) (hn.sublist (ids_below _ _ hm)) hb
        dsimp only
        rw [hp, List.take_succ_cons]
        rw [walk]
        simp only [List.head?_cons, hc, Option.map_some, List.tail_cons]
        constructor
        . simpa [pathOf] using below.1
        . simp only [List.length_cons, List.getElem?_cons_succ]
          rw [below.2.symm]
          congr 1
          funext column
          cases h : rest.take level <;> simp [List.getLast?_cons]

    theorem pathTo_last (id : String) (folders : List Folder) (h : id ∈ ids folders) :
        (pathTo id folders).getLast? = some id := by
      induction folders using forest with
      | nil => simp [ids_nil] at h
      | cons other title threads below rest ih1 ih2 =>
        simp only [ids_cons, List.mem_cons, List.mem_append] at h
        simp only [pathTo]
        split
        . next e => simp [e]
        . next e =>
          split
          . next hp => exact ih2 ((h.resolve_left (Ne.symm e)).resolve_left fun hb => pathTo_known _ _ hb hp)
          . next hp =>
            have hb : id ∈ ids below := by
              by_cases hb : id ∈ ids below
              . exact hb
              . exact absurd (pathTo_missing _ _ hb) hp
            rw [List.getLast?_cons, ih1 hb]; rfl

    /-- At the start the active column shows the folder of the unfiled threads, or the last folder on the
    way to it that has a column. -/
    theorem initial_opens (filer : Filer) (levels : Nat) :
        (problem filer.tree).isSome = true ∨
          (let cursor := initialCursor filer.tree (levels + 1)
            let now := columns filer (levels + 1) cursor.path
            let path := (filer.tree.defaultFolder.map fun id => pathTo id filer.tree.folders).getD []
            cursor.path = path.take levels && !cursor.onThread && pathOf now = cursor.path
              && focusOf now cursor.focus = cursor.focus
              && now[cursor.focus]?.any fun column => column.isOpen && column.directory
                = if path.length ≤ levels then filer.tree.defaultFolder else cursor.path.getLast?) = true := by
      cases hv : (problem filer.tree).isSome with
      | true => left; rfl
      | false =>
        right
        obtain ⟨hf, -, hd⟩ := tree_valid _ hv
        have hn := (valid_spec _ (show (folderProblem filer.tree.folders).isSome = false by simp [hf])).1
        have focused (focus : Nat) (path : List String)
            (h : ((columns filer (levels + 1) path)[focus]?.any fun column => column.isOpen) = true) :
            focusOf (columns filer (levels + 1) path) focus = focus :=
          ((focusOf_open filer levels focus path).2).resolve_left (by simp [h])
        have weaken (focus : Nat) (path : List String) (directory : Option String)
            (h : ((columns filer (levels + 1) path)[focus]?.any fun column =>
              column.isOpen && column.directory = directory) = true) :
            ((columns filer (levels + 1) path)[focus]?.any fun column => column.isOpen) = true := by
          cases hc : (columns filer (levels + 1) path)[focus]? with
          | none => simp [hc] at h
          | some column => simp [hc] at h; simp [h.1]
        cases e : filer.tree.defaultFolder with
        | none =>
          have h := walk_start filer levels (root filer)
          have ho := focused 0 [] (weaken 0 [] none h.2)
          simp only [initialCursor, e, Option.map_none, Option.getD_none, List.take_nil, List.length_nil, ho,
            Nat.zero_le, ite_true, Bool.not_false, decide_true, Bool.true_and, Bool.and_eq_true, decide_eq_true_eq]
          exact ⟨⟨h.1, trivial⟩, h.2⟩
        | some id =>
          have h := walk_along filer id levels (root filer) hn (hd id e)
          dsimp only [root] at h
          have ho := focused _ _ (weaken _ _ _ h.2)
          simp only [initialCursor, e, Option.map_some, Option.getD_some, Nat.add_sub_cancel, ho, Bool.not_false,
            decide_true, Bool.true_and, Bool.and_eq_true, decide_eq_true_eq]
          refine ⟨⟨h.1, trivial⟩, ?_⟩
          have last : (if (pathTo id filer.tree.folders).length ≤ levels then some id
              else ((pathTo id filer.tree.folders).take levels).getLast?)
              = ((pathTo id filer.tree.folders).take levels).getLast?.or none := by
            split
            . next hl => rw [List.take_of_length_le hl, pathTo_last _ _ (hd id e)]; rfl
            . simp
          rw [last]
          exact h.2

    /-- The height is the length of the longest path. -/
    theorem height_paths (folders : List Folder) :
        (folderProblem folders).isSome = true
          ∨ height folders = ((ids folders).map fun id => (pathTo id folders).length).foldr max 0 := by
      cases hv : (folderProblem folders).isSome with
      | true => left; rfl
      | false =>
        right
        have hn := (valid_spec _ hv).1
        have upper (list : List Nat) (bound : Nat) (h : ∀ n ∈ list, n ≤ bound) : list.foldr max 0 ≤ bound := by
          induction list with
          | nil => simp
          | cons n rest ih =>
            have first := h n (by simp)
            have others := ih fun m hm => h m (by simp [hm])
            simp only [List.foldr_cons]
            omega
        have lower (list : List Nat) : ∀ n ∈ list, n ≤ list.foldr max 0 := by
          induction list with
          | nil => simp
          | cons n rest ih =>
            intro m hm
            simp only [List.foldr_cons]
            rcases List.mem_cons.1 hm with rfl | hm
            . omega
            . have := ih m hm; omega
        have longest (folders : List Folder) (hn : (ids folders).Nodup) :
            folders = [] ∨ ∃ id ∈ ids folders, (pathTo id folders).length = height folders := by
          induction folders using forest with
          | nil => left; rfl
          | cons other title threads below rest ih1 ih2 =>
            right
            rw [ids_cons, List.nodup_cons, List.nodup_append, List.mem_append, not_or] at hn
            simp only [ids_cons, List.mem_cons, List.mem_append, height, pathTo]
            have first : ∃ id, (id = other ∨ id ∈ ids below) ∧ (pathTo id (⟨other, title, threads, below⟩ :: rest)).length
                = height below + 1 := by
              rcases ih1 hn.2.1 with rfl | ⟨id, hi, e⟩
              . exact ⟨other, .inl rfl, by simp [pathTo, height]⟩
              . have ne : other ≠ id := fun e => hn.1.1 (e ▸ hi)
                have := mt (pathTo_nil id below).1 (not_not_intro hi)
                exact ⟨id, .inr hi, by simp [pathTo, ne, e]⟩
            by_cases hh : height rest ≤ height below + 1
            . obtain ⟨id, hi, e⟩ := first
              rw [pathTo] at e
              exact ⟨id, hi.imp_right .inl, by rw [e]; omega⟩
            . rcases ih2 hn.2.2.1 with rfl | ⟨id, hi, e⟩
              . simp [height] at hh
              . have ne : other ≠ id := fun e => hn.1.2 (e ▸ hi)
                have : pathTo id below = [] := (pathTo_nil id below).2 fun h => hn.2.2.2 _ h _ hi rfl
                exact ⟨id, .inr (.inr hi), by simp only [ne, ite_false, this, e]; omega⟩
        apply Nat.le_antisymm
        . rcases longest folders hn with rfl | ⟨id, hi, e⟩
          . simp [height]
          . rw [← e]; exact lower _ _ (List.mem_map_of_mem hi)
        . apply upper
          intro n h
          obtain ⟨id, -, rfl⟩ := List.mem_map.1 h
          exact pathTo_height id folders
    "#
}

/// The number of levels that the sidebar can show. Root is one of them, so folders nest up to seven
/// deep.
pub const MAX_LEVELS: u8 = 8;

/// A stored folder with the folders in it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Folder {
    pub id: String,
    pub title: String,
    /// Ids of the threads that the user put here. A thread of a host that is away stays listed
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
}

impl Folder {
    /// Removes spaces around the titles.
    pub fn normalize(&mut self) {
        self.title = self.title.trim().to_string();
        self.folders.iter_mut().for_each(Self::normalize);
    }
}

impl From<&Folder> for model::Folder {
    fn from(folder: &Folder) -> Self {
        Self {
            id: folder.id.clone(),
            title: folder.title.clone(),
            threads: folder.threads.clone(),
            folders: modeled(&folder.folders),
        }
    }
}

impl From<model::Folder> for Folder {
    fn from(folder: model::Folder) -> Self {
        Self {
            id: folder.id,
            title: folder.title,
            threads: folder.threads,
            folders: folder.folders.into_iter().map(Self::from).collect(),
        }
    }
}

fn modeled(folders: &[Folder]) -> Vec<model::Folder> {
    folders.iter().map(model::Folder::from).collect()
}

/// The verified form of what the settings store.
pub fn stored(threads: &[String], folders: &[Folder], default_folder_id: Option<&str>) -> Tree {
    Tree {
        threads: threads.to_vec(),
        folders: modeled(folders),
        default_folder: default_folder_id.map(str::to_string),
    }
}

fn message(folders: &[model::Folder], problem: Problem) -> String {
    let title = |id: &str| {
        model::find(id, folders.to_vec()).map_or_else(|| id.to_string(), |folder| folder.title)
    };
    match problem {
        Problem::MissingId => "A folder has no id.".to_string(),
        Problem::DuplicateId { id } => format!("{}: two folders have the id {id}.", title(&id)),
        Problem::MissingTitle { .. } => "A folder needs a name.".to_string(),
        Problem::DuplicateThread { thread } => {
            format!("The thread {thread} is in two places. A thread is in Root or in one folder.")
        }
        Problem::TooDeep => format!(
            "Folders nest up to {} deep, because Root and the folders share {MAX_LEVELS} levels.",
            MAX_LEVELS - 1
        ),
        Problem::UnknownFolder { id } => format!("There is no folder with the id {id}."),
        Problem::IntoItself => {
            "A folder cannot move into itself or into a folder in it.".to_string()
        }
    }
}

/// Why the tree cannot be stored.
pub fn problem(tree: &Tree) -> Option<String> {
    model::problem(tree.clone()).map(|problem| message(&tree.folders, problem))
}

/// A change that keeps every thread. A directory is a folder, or Root without an id.
#[derive(Debug, Clone)]
pub enum Change {
    Create {
        parent: Option<String>,
        id: String,
        title: String,
    },
    Rename {
        id: String,
        title: String,
    },
    Move {
        id: String,
        target: Option<String>,
    },
    Reorder {
        id: String,
        down: bool,
    },
    File {
        thread: String,
        target: Option<String>,
    },
}

/// The tree after a change, or why it is refused.
pub fn change(tree: &Tree, change: Change) -> Result<Tree, String> {
    let before = tree.folders.clone();
    let folders = match change {
        Change::Create { parent, id, title } => {
            model::create_folder(before, parent, id, title.trim())
        }
        Change::Rename { id, title } => model::rename_folder(before, id, title.trim()),
        Change::Move { id, target } => model::move_folder(before, id, target),
        Change::Reorder { id, down } => model::reorder_folder(before, id, down),
        Change::File { thread, target } => {
            return model::move_thread(tree.clone(), thread, target)
                .map_err(|problem| message(&tree.folders, problem));
        }
    };
    let folders = folders.map_err(|problem| message(&tree.folders, problem))?;
    Ok(Tree {
        folders,
        ..tree.clone()
    })
}

/// Adds or removes levels on the left. A new level holds the ones before in a folder `Inbox`, which
/// gets an id of `fresh`. A level goes while Root holds one folder and nothing else, and deeper
/// folders stay stored otherwise.
pub fn relevel(
    mut tree: Tree,
    mut cursor: Cursor,
    from: u8,
    to: u8,
    fresh: impl Fn() -> Result<String, String>,
) -> Result<(Tree, Cursor), String> {
    let mut focus = number(cursor.focus);
    for _ in from..to {
        let id = fresh()?;
        tree = model::wrap_inbox(tree.clone(), &id)
            .map_err(|problem| message(&tree.folders, problem))?;
        cursor.path.insert(0, id);
        focus += 1;
    }
    for _ in to..from {
        let Some(after) = model::unwrap_top(tree.clone()) else {
            break;
        };
        // Nothing was selected below when the cursor does not name the folder.
        if cursor.path.first() == tree.folders.first().map(|folder| &folder.id) {
            cursor.path.remove(0);
            focus = focus.saturating_sub(1);
        }
        tree = after;
    }
    cursor.focus = u64::from(focus).into();
    Ok((tree, cursor))
}

/// The cursor at the start, which selects the folder of the unfiled threads.
pub fn initial_cursor(tree: Tree, levels: u8) -> Cursor {
    model::initial_cursor(tree, levels.into())
}

/// The cursor that selects a folder at any depth.
pub fn reveal(tree: &Tree, id: &str) -> Cursor {
    let path = model::path_to(id, tree.folders.clone());
    Cursor {
        focus: (path.len().saturating_sub(1) as u64).into(),
        path,
        on_thread: false,
    }
}

#[derive(Debug, Clone, SimpleObject)]
pub struct Thread {
    pub id: String,
    /// The host of the thread, which is a part of its route in T3 Code. Empty while the environment
    /// of the primary host is unknown
    pub environment_id: String,
    /// The label of the host
    pub host: String,
    pub title: String,
    pub indicator: Indicator,
    pub pinned: bool,
    pub settled: bool,
    /// The folder of the thread, or null in Root
    pub folder_id: Option<String>,
}

/// A folder in a column.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct FolderItem {
    pub id: String,
    pub title: String,
    /// The folders and threads directly in it
    pub item_count: u32,
    pub folder_count: u32,
    /// Shown threads only, without those of hosts that are away
    pub thread_count: u32,
    /// The shown threads in it and in all folders below it that are not settled. Deleting the folder
    /// settles them
    pub subtree_unsettled_count: u32,
}

/// A column of the sidebar: one directory, or nothing while no folder is selected on its left.
#[derive(Debug, Clone, SimpleObject)]
pub struct Column {
    /// From the number of levels on the left down to 1 on the right
    pub level: u32,
    /// Whether the column shows a directory
    pub is_open: bool,
    /// The folder that an open column shows. Null means Root in an open column, and nothing in a closed
    /// one
    pub directory_id: Option<String>,
    /// The title of the folder, or the name of the level in Root and in a closed column
    pub title: String,
    /// The folder that the column on the right shows
    pub selected_folder_id: Option<String>,
    /// Slots count the folders first and then the threads
    pub folders: Vec<FolderItem>,
    pub threads: Vec<Thread>,
}

/// The folders and threads that the columns choose from.
pub struct Deck<'a> {
    pub tree: Tree,
    /// The threads of all hosts in their live order
    pub threads: &'a [ThreadRow],
    pub levels: u8,
}

impl Deck<'_> {
    fn filer(&self) -> Filer {
        Filer {
            tree: self.tree.clone(),
            threads: self.threads.iter().map(|row| row.id.clone()).collect(),
        }
    }

    fn model_columns(&self, cursor: &Cursor) -> Vec<model::Column> {
        model::columns(self.filer(), self.levels.into(), cursor.path.clone())
    }

    /// The cursor after a move and the thread to open. `current` is the open thread.
    pub fn navigate(
        &self,
        cursor: Cursor,
        current: Option<String>,
        step: Move,
    ) -> (Cursor, Option<String>) {
        model::navigate(self.filer(), self.levels.into(), cursor, current, step)
    }

    /// The slot of an entry. An id stays right when the list changed since the page drew it.
    pub fn slot(&self, cursor: &Cursor, level: u32, item: &Item) -> Option<Move> {
        let columns = self.model_columns(cursor);
        let column = columns
            .into_iter()
            .find(|column| number(column.level.clone()) == level)?;
        let index = model::items(column)
            .iter()
            .position(|other| other == item)?;
        Some(Move::Slot {
            level: u64::from(level).into(),
            slot: (index as u64 + 1).into(),
        })
    }

    /// The tree without a folder and everything in it, and the threads to settle for that.
    pub fn delete(&self, id: &str) -> Result<(Tree, Vec<&ThreadRow>), String> {
        let deleted = model::delete_folder(self.tree.clone(), id)
            .map_err(|problem| message(&self.tree.folders, problem))?;
        let live = self.threads.iter().filter(|row| !row.settled);
        let live = live.map(|row| row.id.clone()).collect();
        let leaving = model::leaving(self.tree.clone(), deleted.clone(), live);
        let leaving: HashSet<String> = leaving.into_iter().collect();
        let rows = self.threads.iter();
        let rows = rows.filter(|row| leaving.contains(&row.id)).collect();
        Ok((deleted.tree, rows))
    }

    /// The columns for a cursor and the level of the active one.
    pub fn columns(&self, cursor: &Cursor) -> (Vec<Column>, u32) {
        let columns = self.model_columns(cursor);
        let focus = number(model::focus_of(columns.clone(), cursor.focus.clone()));
        let rows = model::rows(None, self.tree.folders.clone());
        let landing = model::landing(self.tree.clone());
        let filed = rows
            .iter()
            .flat_map(|row| row.threads.iter().map(|id| (id, Some(row.id.as_str()))));
        let in_root = self.tree.threads.iter().map(|id| (id, None));
        let places: HashMap<&String, Option<&str>> = in_root.chain(filed).collect();
        let mut thread_counts: HashMap<&str, u32> = HashMap::new();
        let mut unsettled_counts: HashMap<&str, u32> = HashMap::new();
        for thread in self.threads {
            let place = places.get(&thread.id).copied();
            if let Some(folder) = place.unwrap_or(landing.as_deref()) {
                *thread_counts.entry(folder).or_default() += 1;
                *unsettled_counts.entry(folder).or_default() += u32::from(!thread.settled);
            }
        }
        // Every folder comes after the one that holds it, so that its own sum is complete here.
        for row in rows.iter().rev() {
            if let Some(parent) = row.parent.as_deref() {
                let below = unsettled_counts.get(row.id.as_str()).copied();
                *unsettled_counts.entry(parent).or_default() += below.unwrap_or(0);
            }
        }
        let mut folder_counts: HashMap<&str, u32> = HashMap::new();
        for parent in rows.iter().filter_map(|row| row.parent.as_deref()) {
            *folder_counts.entry(parent).or_default() += 1;
        }
        let titles: HashMap<&str, &str> = rows
            .iter()
            .map(|row| (row.id.as_str(), row.title.as_str()))
            .collect();
        let title = |id: &str| titles.get(id).copied().unwrap_or_default().to_string();
        let threads: HashMap<&str, &ThreadRow> = self
            .threads
            .iter()
            .map(|row| (row.id.as_str(), row))
            .collect();
        let folder = |id: String| {
            let folder_count = folder_counts.get(id.as_str()).copied().unwrap_or(0);
            let thread_count = thread_counts.get(id.as_str()).copied().unwrap_or(0);
            FolderItem {
                title: title(&id),
                item_count: folder_count + thread_count,
                folder_count,
                thread_count,
                subtree_unsettled_count: unsettled_counts.get(id.as_str()).copied().unwrap_or(0),
                id,
            }
        };
        let columns = columns.into_iter().map(|column| {
            let level = number(column.level);
            let shown = column
                .threads
                .iter()
                .filter_map(|id| threads.get(id.as_str()));
            Column {
                level,
                is_open: column.is_open,
                title: match &column.directory {
                    Some(id) => title(id),
                    None => format!("Level {level}"),
                },
                threads: shown
                    .map(|row| Thread {
                        id: row.id.clone(),
                        environment_id: row.environment_id.clone(),
                        host: row.host.clone(),
                        title: row.title.clone(),
                        indicator: row.indicator,
                        pinned: row.pinned,
                        settled: row.settled,
                        folder_id: column.directory.clone(),
                    })
                    .collect(),
                directory_id: column.directory,
                selected_folder_id: column.selected,
                folders: column.folders.into_iter().map(folder).collect(),
            }
        });
        (columns.collect(), u32::from(self.levels) - focus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> ThreadRow {
        ThreadRow {
            id: id.into(),
            environment_id: "helm-id".into(),
            host: "helm".into(),
            title: id.to_uppercase(),
            indicator: Indicator::Idle,
            pinned: false,
            settled: false,
            latest: String::new(),
        }
    }

    fn folder(id: &str, threads: &[&str], folders: Vec<Folder>) -> Folder {
        Folder {
            id: id.into(),
            title: id.to_uppercase(),
            threads: threads.iter().map(|id| id.to_string()).collect(),
            folders,
        }
    }

    fn tree(threads: &[&str], folders: Vec<Folder>, landing: Option<&str>) -> Tree {
        let threads: Vec<_> = threads.iter().map(|id| id.to_string()).collect();
        stored(&threads, &folders, landing)
    }

    /// `work` with `front` (`t2`) and `back`, and `home` (`t3` and a thread of a host that is away).
    /// Root has `t4`, and `t5` is unfiled.
    fn sample(landing: Option<&str>) -> Tree {
        let folders = vec![
            folder(
                "work",
                &["t1"],
                vec![
                    folder("front", &["t2"], vec![]),
                    folder("back", &[], vec![]),
                ],
            ),
            folder("home", &["t3", "away"], vec![]),
        ];
        tree(&["t4"], folders, landing)
    }

    fn entries(folders: &[model::Folder], threads: &[String]) -> String {
        let folders = folders.iter().map(|folder| {
            let inside = entries(&folder.folders, &folder.threads);
            format!("{}({inside})", folder.id)
        });
        let all: Vec<_> = folders.chain(threads.iter().cloned()).collect();
        all.join(" ")
    }

    /// Everything in Root, and the folder of the unfiled threads.
    fn outline(tree: &Tree) -> String {
        let landing = tree.default_folder.as_deref().unwrap_or("Root");
        format!("{} > {landing}", entries(&tree.folders, &tree.threads))
    }

    /// The columns with their folders, `*` after the selected one, and their threads.
    fn shown(tree: &Tree, levels: u8, cursor: &Cursor) -> Vec<String> {
        let threads = ["t1", "t2", "t3", "t4", "t5"].map(row);
        let deck = Deck {
            tree: tree.clone(),
            threads: &threads,
            levels,
        };
        let column = |column: Column| {
            let folders = column.folders.iter().map(|folder| {
                let selected = column.selected_folder_id.as_ref() == Some(&folder.id);
                let mark = if selected { "*" } else { "" };
                format!(
                    "{}{mark}:{}+{}",
                    folder.id, folder.folder_count, folder.thread_count
                )
            });
            let threads = column.threads.iter().map(|thread| thread.id.clone());
            let entries: Vec<_> = folders.chain(threads).collect();
            let state = if column.is_open { "" } else { " closed" };
            format!(
                "{} {}{state} | {}",
                column.level,
                column.title,
                entries.join(" ")
            )
        };
        deck.columns(cursor).0.into_iter().map(column).collect()
    }

    fn at(path: &[&str]) -> Cursor {
        Cursor {
            path: path.iter().map(|id| id.to_string()).collect(),
            focus: 0u64.into(),
            on_thread: false,
        }
    }

    #[test]
    fn root_is_on_the_left_and_level_one_on_the_right() {
        let tree = sample(None);
        assert_eq!(
            shown(&tree, 2, &at(&[])),
            ["2 Level 2 | work:2+1 home:0+1 t4 t5", "1 Level 1 closed | "]
        );
        assert_eq!(
            shown(&tree, 3, &at(&["work"])),
            [
                "3 Level 3 | work*:2+1 home:0+1 t4 t5",
                "2 WORK | front:0+1 back:0+0 t1",
                "1 Level 1 closed | "
            ]
        );
        assert_eq!(
            shown(&tree, 2, &at(&["work", "front"])),
            [
                "2 Level 2 | work*:2+1 home:0+1 t4 t5",
                "1 WORK | front*:0+1 back:0+0 t1"
            ]
        );
        assert_eq!(
            shown(&tree, 1, &at(&[])),
            ["1 Level 1 | work:2+1 home:0+1 t4 t5"]
        );
        let all = shown(&tree, MAX_LEVELS, &at(&["work", "back"]));
        assert_eq!(all.len(), 8);
        assert_eq!(all[2], "6 BACK | ");
    }

    #[test]
    fn unfiled_threads_are_in_their_folder() {
        let tree = sample(Some("back"));
        let cursor = initial_cursor(tree.clone(), 3);
        assert_eq!(cursor.path, ["work", "back"]);
        assert_eq!(
            shown(&tree, 3, &cursor),
            [
                "3 Level 3 | work*:2+1 home:0+1 t4",
                "2 WORK | front:0+1 back*:0+1 t1",
                "1 BACK | t5"
            ]
        );
        // With fewer columns, the last one shows the way to the folder.
        let cursor = initial_cursor(tree.clone(), 2);
        assert_eq!((cursor.path.len(), number(cursor.focus)), (1, 1));
        assert_eq!(initial_cursor(tree, 1), at(&[]));
        assert_eq!(initial_cursor(sample(None), 2), at(&[]));
    }

    #[test]
    fn folders_count_what_a_deletion_settles() {
        let mut threads = ["t1", "t2", "t3", "t4", "t5"].map(row);
        threads[0].settled = true;
        let deck = |landing: Option<&str>| Deck {
            tree: sample(landing),
            threads: &threads,
            levels: 2,
        };
        let counts = |landing: Option<&str>| {
            let (columns, _) = deck(landing).columns(&at(&["work"]));
            let folders = columns.iter().flat_map(|column| &column.folders);
            let counts = folders.map(|folder| folder.subtree_unsettled_count);
            counts.collect::<Vec<_>>()
        };
        let deleted = |landing: Option<&str>, id: &str| {
            let deck = deck(landing);
            let (tree, rows) = deck.delete(id).unwrap();
            assert_eq!(problem(&tree), None);
            let rows: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
            format!("{}: {}", outline(&tree), rows.join(" "))
        };
        // `work`, `home`, `front` and `back`.
        assert_eq!(counts(None), [1, 1, 1, 0]);
        assert_eq!(counts(Some("back")), [2, 1, 1, 1]);
        let without_work = "home(t3 away) t4 > Root";
        assert_eq!(deleted(None, "work"), format!("{without_work}: t2"));
        assert_eq!(
            deleted(Some("back"), "work"),
            format!("{without_work}: t2 t5")
        );
        assert_eq!(
            deleted(Some("back"), "back"),
            "work(front(t2) t1) home(t3 away) t4 > work: t5"
        );
        assert_eq!(
            deleted(Some("back"), "home"),
            "work(front(t2) back() t1) t4 > back: t3"
        );
        assert!(deck(None).delete("gone").unwrap_err().contains("id gone"));
    }

    #[test]
    fn a_new_level_holds_the_ones_before() {
        let id = || Ok("new".to_string());
        let start = Cursor {
            focus: 1u64.into(),
            ..at(&["work"])
        };
        let (up, cursor) = relevel(sample(None), start.clone(), 2, 3, id).unwrap();
        let inside = "work(front(t2) back() t1) home(t3 away) t4";
        assert_eq!(outline(&up), format!("new({inside}) > new"));
        assert_eq!(
            (cursor.path.join(" "), number(cursor.focus.clone())),
            ("new work".into(), 2)
        );
        assert_eq!(
            shown(&up, 3, &cursor)[1..],
            [
                "2 INBOX | work*:2+1 home:0+1 t4 t5".replace("INBOX", "Inbox"),
                "1 WORK | front:0+1 back:0+0 t1".to_string()
            ]
        );
        let down = relevel(up.clone(), cursor, 3, 2, id).unwrap();
        assert_eq!(down, (sample(None), start.clone()));

        // Anything beside the folder keeps it.
        let file = Change::File {
            thread: "t5".into(),
            target: None,
        };
        let beside = change(&up, file).unwrap();
        let kept = relevel(beside.clone(), at(&["new"]), 3, 1, id).unwrap();
        assert_eq!(kept, (beside, at(&["new"])));

        let named = std::cell::Cell::new(0);
        let fresh = || {
            named.set(named.get() + 1);
            Ok(format!("n{}", named.get()))
        };
        let (deep, cursor) = relevel(sample(None), start.clone(), 2, 7, fresh).unwrap();
        assert_eq!(cursor.path.join(" "), "n5 n4 n3 n2 n1 work");
        let error = relevel(deep.clone(), cursor.clone(), 7, 8, fresh).unwrap_err();
        assert!(error.contains("up to 7 deep"), "{error}");
        let back = relevel(deep, cursor, 7, 1, fresh).unwrap();
        assert_eq!(back, (sample(None), start));
    }

    #[test]
    fn changes_keep_every_thread() {
        let text = |id: &str| id.to_string();
        let to = |id: &str| Some(id.to_string());
        for (step, expected) in [
            (
                Change::Create {
                    parent: to("work"),
                    id: text("new"),
                    title: text(" New "),
                },
                "work(front(t2) back() new() t1) home(t3 away) t4 > back",
            ),
            (
                Change::Move {
                    id: text("home"),
                    target: to("back"),
                },
                "work(front(t2) back(home(t3 away)) t1) t4 > back",
            ),
            (
                Change::Move {
                    id: text("front"),
                    target: None,
                },
                "work(back() t1) home(t3 away) front(t2) t4 > back",
            ),
            (
                Change::Reorder {
                    id: text("back"),
                    down: false,
                },
                "work(back() front(t2) t1) home(t3 away) t4 > back",
            ),
            (
                Change::File {
                    thread: text("t2"),
                    target: to("home"),
                },
                "work(front() back() t1) home(t2 t3 away) t4 > back",
            ),
            (
                Change::File {
                    thread: text("t2"),
                    target: None,
                },
                "work(front() back() t1) home(t3 away) t2 t4 > back",
            ),
        ] {
            let changed = change(&sample(Some("back")), step.clone()).unwrap();
            assert_eq!(outline(&changed), expected, "{step:?}");
            assert_eq!(problem(&changed), None);
        }
        let renamed = Change::Rename {
            id: text("back"),
            title: text(" Backend "),
        };
        let renamed = change(&sample(Some("back")), renamed).unwrap();
        assert_eq!(renamed.folders[0].folders[1].title, "Backend");
        assert_eq!(renamed.default_folder.as_deref(), Some("back"));
    }

    #[test]
    fn refused_changes_say_why() {
        let refused = |step| change(&sample(None), step).unwrap_err();
        let shift = |id: &str, target: &str| Change::Move {
            id: id.into(),
            target: Some(target.into()),
        };
        assert!(refused(shift("work", "front")).contains("into itself"));
        assert!(refused(shift("work", "work")).contains("into itself"));
        assert!(refused(shift("work", "gone")).contains("id gone"));
        let blank = Change::Rename {
            id: "work".into(),
            title: " ".into(),
        };
        assert!(refused(blank).contains("needs a name"));
        let mut deep = folder("f7", &[], vec![]);
        for depth in (1..7).rev() {
            deep = folder(&format!("f{depth}"), &[], vec![deep]);
        }
        let deep = tree(&[], vec![deep, folder("other", &[], vec![])], None);
        assert_eq!(problem(&deep), None);
        let error = change(&deep, shift("other", "f7")).unwrap_err();
        assert!(error.contains("up to 7 deep"), "{error}");
        assert!(change(&deep, shift("other", "f6")).is_ok());
    }

    #[test]
    fn a_stored_tree_is_checked() {
        let twice = vec![folder("a", &[], vec![folder("a", &[], vec![])])];
        assert!(
            problem(&tree(&[], twice, None))
                .unwrap()
                .contains("the id a")
        );
        let shared = vec![folder("a", &["t"], vec![folder("b", &["t"], vec![])])];
        assert!(
            problem(&tree(&[], shared, None))
                .unwrap()
                .contains("The thread t")
        );
        let one = || vec![folder("a", &["t"], vec![])];
        assert!(
            problem(&tree(&["t"], one(), None))
                .unwrap()
                .contains("The thread t")
        );
        assert!(
            problem(&tree(&[], one(), Some("b")))
                .unwrap()
                .contains("the id b")
        );
        assert_eq!(problem(&tree(&["u"], one(), Some("a"))), None);
    }

    #[test]
    fn keys_move_through_folders_and_threads() {
        let threads = ["t1", "t2", "t3", "t4", "t5"].map(row);
        let deck = Deck {
            tree: sample(None),
            threads: &threads,
            levels: 3,
        };
        let mut cursor = at(&[]);
        let mut go = |step: Move, current: Option<&str>| {
            let (next, open) = deck.navigate(cursor.clone(), current.map(str::to_string), step);
            cursor = next;
            (cursor.path.join(" "), deck.columns(&cursor).1, open)
        };
        let slot = |level: u64, slot: u64| Move::Slot {
            level: level.into(),
            slot: slot.into(),
        };
        let open = |id: &str| Some(id.to_string());
        assert_eq!(go(Move::Child, None), (String::new(), 3, None));
        assert_eq!(go(Move::Next, None), ("work".into(), 3, None));
        assert_eq!(go(Move::Next, None), ("home".into(), 3, None));
        assert_eq!(go(Move::Next, None), ("home".into(), 3, open("t4")));
        assert_eq!(go(Move::Next, Some("t4")).2, open("t5"));
        assert_eq!(go(Move::Previous, Some("t4")), ("home".into(), 3, None));
        assert_eq!(go(Move::Previous, Some("t4")).0, "work");
        assert_eq!(go(Move::Child, None), ("work".into(), 2, None));
        assert_eq!(go(slot(2, 3), None), ("work".into(), 2, open("t1")));
        assert_eq!(go(slot(2, 1), None), ("work front".into(), 2, None));
        assert_eq!(go(slot(1, 1), None), ("work front".into(), 1, open("t2")));
        assert_eq!(go(slot(1, 2), None), ("work front".into(), 1, None));
        assert_eq!(go(slot(7, 1), None), ("work front".into(), 1, None));
        assert_eq!(go(Move::Parent, None).1, 2);
        assert_eq!(go(slot(3, 2), None), ("home".into(), 3, None));
    }

    #[test]
    fn a_folder_is_revealed_with_its_path() {
        let cursor = reveal(&sample(None), "back");
        assert_eq!(cursor.path, ["work", "back"]);
        assert_eq!(number(cursor.focus), 1);
        assert_eq!(reveal(&sample(None), "gone"), at(&[]));
    }
}
