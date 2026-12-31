//! Groups: which threads a group shows, the columns of the sidebar and keyboard movement.

use crate::hosts::Host;
use crate::number;
use crate::shell::{Indicator, Project, ThreadRow};
use async_graphql::{Enum, InputObject, SimpleObject};
use model::{Cursor, Kind, Problem, Status, Tree, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

leanfran::lean! {
    /// The verified group tree. Groups are a flat list with parent ids.
    pub mod model;
    r#"
    /-! Rules. -/

    inductive Status where
      | input | working | failed | done | idle
      deriving DecidableEq, Repr

    structure Thread where
      id : String
      title : String
      project : String
      projectTitle : String
      host : String
      status : Status
      pinned : Bool
      settled : Bool
      deriving DecidableEq, Repr

    inductive Rule where
      | all
      /-- Threads that no manual group lists. -/
      | unassigned
      /-- The title has this word after `#`. -/
      | tag (name : String)
      | title (text : String)
      /-- The id or the title of the project. -/
      | project (name : String)
      | host (name : String)
      | status (status : Status)
      | pinned
      | settled
      deriving DecidableEq, Repr

    inductive Kind where
      | auto (rule : Rule)
      | manual (threads : List String)
      deriving DecidableEq, Repr

    /-- What a group can generate its subgroups from. -/
    inductive Dimension where
      | project | host | status
      deriving DecidableEq, Repr

    /-- A stored group. The parent of a top group is the empty text. Every entry of `splits` adds one
    tier of generated groups below. -/
    structure Group where
      id : String
      parent : String
      title : String
      kind : Kind
      splits : List Dimension
      deriving DecidableEq, Repr

    def lower (text : List Char) : List Char := text.map Char.toLower

    def isTagChar (c : Char) : Bool :=
      c.isAlphanum || c = '#' || c = '-' || c = '_' || (128 ≤ c.toNat && c.toNat ≠ 0x3000)

    /-- Splits a text into words. `word` is the reversed start of the current one. -/
    def wordsFrom (word : List Char) : List Char → List (List Char)
      | [] => [word.reverse]
      | c :: rest => if isTagChar c then wordsFrom (c :: word) rest else word.reverse :: wordsFrom [] rest

    def hasTag (title name : List Char) : Bool :=
      (wordsFrom [] (lower title)).contains ('#' :: lower name)

    def containsText (part : List Char) : List Char → Bool
      | [] => part.isEmpty
      | c :: rest => part.isPrefixOf (c :: rest) || containsText part rest

    def listedBy (thread : String) (group : Group) : Bool :=
      match group.kind with
      | .manual threads => threads.contains thread
      | .auto _ => false

    def isAssigned (groups : List Group) (thread : String) : Bool := groups.any (listedBy thread)

    def matchesRule (groups : List Group) (rule : Rule) (thread : Thread) : Bool :=
      match rule with
      | .all => true
      | .unassigned => !isAssigned groups thread.id
      | .tag name => hasTag thread.title.toList name.toList
      | .title text => containsText (lower text.toList) (lower thread.title.toList)
      | .project name => thread.project = name || lower thread.projectTitle.toList = lower name.toList
      | .host name => lower thread.host.toList = lower name.toList
      | .status status => thread.status = status
      | .pinned => thread.pinned
      | .settled => thread.settled

    /-- A manual group shows its own threads and those of the groups below it. -/
    def accepts (groups : List Group) (thread : Thread) : Nat → Group → Bool
      | 0, _ => false
      | fuel + 1, group =>
        match group.kind with
        | .auto rule => matchesRule groups rule thread
        | .manual threads =>
          threads.contains thread.id
            || (groups.filter fun child => child.parent = group.id).any (accepts groups thread fuel)

    /-! The resolved tree. -/

    /-- A value that a thread has in a dimension. -/
    structure Value where
      key : String
      label : String
      deriving DecidableEq, Repr

    /-- `projects` and `hosts` give the order of generated groups, so that slots stay in place. -/
    structure Tree where
      groups : List Group
      projects : List Value
      hosts : List Value
      threads : List Thread
      deriving DecidableEq, Repr

    /-- A group with its threads. `pool` is what the groups below choose from. -/
    structure Node where
      id : String
      title : String
      stored : Bool
      splits : List Dimension
      threads : List Thread
      pool : List Thread
      deriving DecidableEq, Repr

    def maxDepth : Nat := 8

    def statusValue : Status → Value
      | .input => ⟨"input", "Needs input"⟩
      | .working => ⟨"working", "Working"⟩
      | .failed => ⟨"failed", "Failed"⟩
      | .done => ⟨"done", "Done"⟩
      | .idle => ⟨"idle", "Idle"⟩

    def statusValues : List Value := [.input, .working, .failed, .done, .idle].map statusValue

    def valueOf (dimension : Dimension) (thread : Thread) : Value :=
      match dimension with
      | .project => ⟨thread.project, thread.projectTitle⟩
      | .host => ⟨thread.host, thread.host⟩
      | .status => statusValue thread.status

    /-- Keeps the first element of every key. -/
    def distinct {α : Type} (key : α → String) : List α → List α
      | [] => []
      | x :: rest => x :: (distinct key rest).filter fun y => key y ≠ key x

    def values (tree : Tree) (dimension : Dimension) (threads : List Thread) : List Value :=
      let known := match dimension with
        | .project => tree.projects
        | .host => tree.hosts
        | .status => statusValues
      distinct (fun v => v.key) (known ++ threads.map (valueOf dimension))

    def dimensionName : Dimension → String
      | .project => "project"
      | .host => "host"
      | .status => "status"

    /-- One group for every value. Projects and hosts without threads are left out. -/
    def generate (tree : Tree) (node : Node) : List Node :=
      match node.splits with
      | [] => []
      | dimension :: rest =>
        let groups := (values tree dimension node.threads).map fun value =>
          let threads := node.threads.filter fun thread => (valueOf dimension thread).key = value.key
          { id := node.id ++ "/" ++ dimensionName dimension ++ ":" ++ value.key, title := value.label,
            stored := false, splits := rest, threads := threads, pool := threads : Node }
        if dimension = .status then groups else groups.filter fun group => !group.threads.isEmpty

    /-- An automatic group narrows the threads for the groups below it, and a manual one does not. -/
    def enter (tree : Tree) (pool : List Thread) (group : Group) : Node :=
      let threads := pool.filter fun thread => accepts tree.groups thread maxDepth group
      let below := match group.kind with
        | .auto _ => threads
        | .manual _ => pool
      ⟨group.id, group.title, true, group.splits, threads, below⟩

    def children (tree : Tree) (node : Node) : List Node :=
      distinct (fun child => child.id)
        ((tree.groups.filter fun group => group.parent = node.id).map (enter tree node.pool)
          ++ generate tree node)

    def root (tree : Tree) : Node := ⟨"", "", true, [], tree.threads, tree.threads⟩

    /-! Columns. -/

    structure Item where
      id : String
      title : String
      stored : Bool
      count : Nat
      deriving DecidableEq, Repr

    /-- `selected` counts from 0. -/
    structure Column where
      items : List Item
      selected : Option Nat
      deriving DecidableEq, Repr

    /-- What the sidebar shows. `path` holds the selected group of every tier. -/
    structure View where
      columns : List Column
      path : List String
      threads : List String
      deriving DecidableEq, Repr

    def item (node : Node) : Item := ⟨node.id, node.title, node.stored, node.threads.length⟩

    def leaves (node : Node) : List String := node.threads.map fun thread => thread.id

    /-- Follows the path as far as it exists. The groups below its end are shown unselected. -/
    def walk (tree : Tree) : Nat → Node → List String → View
      | 0, node, _ => ⟨[], [], leaves node⟩
      | fuel + 1, node, path =>
        let nodes := children tree node
        if nodes.isEmpty then ⟨[], [], leaves node⟩
        else
          match nodes.findIdx? fun child => path.head? = some child.id with
          | none => ⟨[⟨nodes.map item, none⟩], [], leaves node⟩
          | some index =>
            match nodes[index]? with
            | none => ⟨[⟨nodes.map item, none⟩], [], leaves node⟩
            | some child =>
              let below := walk tree fuel child path.tail
              ⟨⟨nodes.map item, some index⟩ :: below.columns, child.id :: below.path, below.threads⟩

    /-- The first tier always has a selection. -/
    def anchor (tree : Tree) (path : List String) : List String :=
      let nodes := children tree (root tree)
      if nodes.any fun child => path.head? = some child.id then path
      else
        match nodes with
        | first :: _ => [first.id]
        | [] => []

    def view (tree : Tree) (path : List String) : View :=
      walk tree maxDepth (root tree) (anchor tree path)

    /-- The item at a tier and slot, both counted from 1. -/
    def itemAt (view : View) (tier slot : Nat) : Option Item :=
      match tier, slot with
      | tier + 1, slot + 1 => view.columns[tier]?.bind fun column => column.items[slot]?
      | _, _ => none

    /-- The path after selecting a slot. The selection of deeper tiers is dropped, and a slot that does
    not exist changes nothing. -/
    def select (tree : Tree) (path : List String) (tier slot : Nat) : List String :=
      let current := view tree path
      match itemAt current tier slot with
      | some item => current.path.take (tier - 1) ++ [item.id]
      | none => current.path

    theorem distinct_sublist {α : Type} (key : α → String) (xs : List α) :
        (distinct key xs).Sublist xs := by
      induction xs with
      | nil => exact List.Sublist.slnil
      | cons x rest ih => exact (List.filter_sublist.trans ih).cons_cons x

    theorem distinct_nodup {α : Type} (key : α → String) (xs : List α) :
        ((distinct key xs).map key).Nodup := by
      induction xs with
      | nil => simp [distinct]
      | cons x rest ih =>
        simp only [distinct, List.map_cons, List.nodup_cons]
        refine ⟨by simp, ?_⟩
        exact ih.sublist (List.filter_sublist.map key)

    theorem distinct_covers {α : Type} (key : α → String) (xs : List α) (x : α) (h : x ∈ xs) :
        ∃ y ∈ distinct key xs, key y = key x := by
      induction xs with
      | nil => simp at h
      | cons first rest ih =>
        by_cases hk : key first = key x
        . exact ⟨first, by simp [distinct], hk⟩
        . rcases List.mem_cons.1 h with rfl | h
          . exact absurd rfl hk
          . obtain ⟨y, hy, he⟩ := ih h
            exact ⟨y, by simp [distinct, hy, he, Ne.symm hk], he⟩

    theorem walk_columns_le (tree : Tree) (fuel : Nat) (node : Node) (path : List String) :
        (walk tree fuel node path).columns.length ≤ fuel := by
      induction fuel generalizing node path with
      | zero => simp [walk]
      | succ fuel ih =>
        unfold walk
        dsimp only
        split
        . simp
        . split
          . simp
          . split
            . simp
            . next child _ => simpa using ih child path.tail

    theorem walk_path_length (tree : Tree) (fuel : Nat) (node : Node) (path : List String) :
        (walk tree fuel node path).path.length ≤ (walk tree fuel node path).columns.length
          ∧ (walk tree fuel node path).columns.length ≤ (walk tree fuel node path).path.length + 1 := by
      induction fuel generalizing node path with
      | zero => simp [walk]
      | succ fuel ih =>
        unfold walk
        dsimp only
        split
        . simp
        . split
          . simp
          . split
            . simp
            . next child _ => simpa using ih child path.tail

    /-- However deep the stored tree is, there are at most eight group columns, and at most the last
    one has no selection. -/
    theorem view_depth (tree : Tree) (path : List String) :
        (view tree path).columns.length ≤ 8
          ∧ (view tree path).path.length ≤ (view tree path).columns.length
          ∧ (view tree path).columns.length ≤ (view tree path).path.length + 1 :=
      ⟨walk_columns_le tree 8 _ _, walk_path_length tree 8 _ _⟩

    theorem findIdx_id (nodes : List Node) (h : (nodes.map fun n => n.id).Nodup) (index : Nat)
        (child : Node) (hc : nodes[index]? = some child) (rest : List String) :
        nodes.findIdx? (fun n => (child.id :: rest).head? = some n.id) = some index := by
      induction nodes generalizing index with
      | nil => simp at hc
      | cons first tail ih =>
        simp only [List.map_cons, List.nodup_cons, List.mem_map, not_exists, not_and] at h
        cases index with
        | zero => simp at hc; subst hc; simp [List.findIdx?_cons]
        | succ index =>
          simp only [List.getElem?_cons_succ] at hc
          have hne : child.id ≠ first.id := h.1 child (List.mem_of_getElem? hc)
          have := ih h.2 index hc
          simp only [List.head?_cons, Option.some.injEq] at this ⊢
          simp [List.findIdx?_cons, hne, this]

    theorem children_nodup (tree : Tree) (node : Node) :
        ((children tree node).map fun n => n.id).Nodup := distinct_nodup _ _

    theorem walk_cons (tree : Tree) (fuel : Nat) (node child : Node) (index : Nat) (rest : List String)
        (hc : (children tree node)[index]? = some child) :
        walk tree (fuel + 1) node (child.id :: rest)
          = ⟨⟨(children tree node).map item, some index⟩ :: (walk tree fuel child rest).columns,
              child.id :: (walk tree fuel child rest).path, (walk tree fuel child rest).threads⟩ := by
      have hne : (children tree node).isEmpty = false := by
        cases h : children tree node with
        | nil => simp [h] at hc
        | cons => rfl
      have hf := findIdx_id _ (children_nodup tree node) index child hc rest
      rw [walk]
      simp only [hne, hf, hc, Bool.false_eq_true, ite_false, List.tail_cons]

    /-- Every case of one step down. -/
    theorem walk_cases (tree : Tree) (fuel : Nat) (node : Node) (path : List String) :
        (children tree node = [] ∧ walk tree (fuel + 1) node path = ⟨[], [], leaves node⟩)
          ∨ (children tree node ≠ [] ∧ walk tree (fuel + 1) node path
              = ⟨[⟨(children tree node).map item, none⟩], [], leaves node⟩)
          ∨ ∃ (index : Nat) (child : Node), (children tree node)[index]? = some child
              ∧ path.head? = some child.id
              ∧ walk tree (fuel + 1) node path = walk tree (fuel + 1) node (child.id :: path.tail) := by
      cases hn : children tree node with
      | nil => left; simp [walk, hn]
      | cons first others =>
        right
        cases hf : (children tree node).findIdx? fun child => path.head? = some child.id with
        | none => left; rw [walk]; simp only [hf]; simp [hn]
        | some index =>
          right
          obtain ⟨hlt, hp, -⟩ := List.findIdx?_eq_some_iff_getElem.1 hf
          refine ⟨index, (children tree node)[index], ?_, by simpa using hp, ?_⟩
          . rw [← hn]; exact List.getElem?_eq_getElem hlt
          . have : path = (children tree node)[index].id :: path.tail := by
              cases path with
              | nil => simp at hp
              | cons head tail => simp at hp; simp [hp]
            rw [← this]

    /-- The path of a view leads to the same view. -/
    theorem walk_path (tree : Tree) (fuel : Nat) (node : Node) (path : List String) :
        walk tree fuel node (walk tree fuel node path).path = walk tree fuel node path := by
      induction fuel generalizing node path with
      | zero => rfl
      | succ fuel ih =>
        rcases walk_cases tree fuel node path with ⟨hn, h⟩ | ⟨hn, h⟩ | ⟨index, child, hc, -, h⟩
        . rw [h]; simp [walk, hn]
        . have none : (children tree node).findIdx? (fun _ => false) = none := by
            simp [List.findIdx?_eq_none_iff]
          rw [h]; simp [walk, hn, none]
        . rw [h, walk_cons _ _ _ _ _ _ hc, walk_cons _ _ _ _ _ _ hc, ih]

    theorem walk_nil_path (tree : Tree) (fuel : Nat) (node : Node) :
        (walk tree fuel node []).path = [] := by
      cases fuel with
      | zero => rfl
      | succ fuel =>
        rcases walk_cases tree fuel node [] with ⟨-, h⟩ | ⟨-, h⟩ | ⟨_, _, -, hp, -⟩
        . rw [h]
        . rw [h]
        . simp at hp

    def selectedAt (view : View) (tier : Nat) : Option Nat :=
      view.columns[tier]?.bind fun column => column.selected

    theorem walk_select (tree : Tree) (fuel : Nat) (node : Node) (path : List String) (i j : Nat)
        (chosen : Item) (h : itemAt (walk tree fuel node path) (i + 1) (j + 1) = some chosen) :
        let before := walk tree fuel node path
        let after := walk tree fuel node (before.path.take i ++ [chosen.id])
        after.path = before.path.take i ++ [chosen.id] ∧ selectedAt after i = some j
          ∧ after.columns.take i = before.columns.take i := by
      induction fuel generalizing node path i with
      | zero => simp [walk, itemAt] at h
      | succ fuel ih =>
        have top (hi : itemAt ⟨[⟨(children tree node).map item, none⟩], [], []⟩ 1 (j + 1) = some chosen) :
            ∃ child, (children tree node)[j]? = some child ∧ child.id = chosen.id := by
          simp only [itemAt, List.getElem?_cons_zero, Option.bind_some, List.getElem?_map,
            Option.map_eq_some_iff] at hi
          obtain ⟨child, hc, rfl⟩ := hi
          exact ⟨child, hc, rfl⟩
        have first (child : Node) (hc : (children tree node)[j]? = some child) :
            (walk tree (fuel + 1) node [child.id]).path = [child.id]
              ∧ selectedAt (walk tree (fuel + 1) node [child.id]) 0 = some j := by
          rw [walk_cons _ _ _ _ _ _ hc]
          simp [walk_nil_path, selectedAt]
        rcases walk_cases tree fuel node path with ⟨hn, hw⟩ | ⟨hn, hw⟩ | ⟨index, child, hc, -, hw⟩
        . rw [hw] at h; simp [itemAt] at h
        . rw [hw] at h ⊢
          cases i with
          | succ i => simp [itemAt] at h
          | zero =>
            obtain ⟨child, hc, he⟩ := top (by simpa [itemAt] using h)
            have := first child hc
            rw [he] at this
            simpa using this
        . rw [hw, walk_cons _ _ _ _ _ _ hc] at h ⊢
          cases i with
          | zero =>
            obtain ⟨other, ho, he⟩ := top (by simpa [itemAt] using h)
            have := first other ho
            rw [he] at this
            simpa using this
          | succ i =>
            have := ih child path.tail i (by simpa [itemAt] using h)
            dsimp only at this ⊢
            rw [List.take_succ_cons, List.cons_append, walk_cons _ _ _ _ _ _ hc]
            simpa [selectedAt] using this

    theorem anchor_of_path (tree : Tree) (path : List String) (hne : path ≠ [])
        (h : (walk tree maxDepth (root tree) path).path = path) : anchor tree path = path := by
      rcases walk_cases tree 7 (root tree) path with ⟨-, hw⟩ | ⟨-, hw⟩ | ⟨index, child, hc, hp, -⟩
      . rw [show maxDepth = 7 + 1 from rfl, hw] at h; exact absurd h.symm hne
      . rw [show maxDepth = 7 + 1 from rfl, hw] at h; exact absurd h.symm hne
      . have : ((children tree (root tree)).any fun child => path.head? = some child.id) = true := by
          rw [List.any_eq_true]
          exact ⟨child, List.mem_of_getElem? hc, by simpa using hp⟩
        simp only [anchor, this, ite_true]

    /-- The path of a view leads back to the same view, so a stored path stays valid. -/
    theorem view_path (tree : Tree) (path : List String) :
        view tree (view tree path).path = view tree path := by
      have hw := walk_path tree maxDepth (root tree) (anchor tree path)
      by_cases hne : (view tree path).path = []
      . have none : children tree (root tree) = [] := by
          cases hn : children tree (root tree) with
          | nil => rfl
          | cons first rest =>
            exfalso
            have found : ∃ child ∈ children tree (root tree),
                (anchor tree path).head? = some child.id := by
              unfold anchor
              dsimp only
              split
              . next h =>
                obtain ⟨child, hm, hp⟩ := List.any_eq_true.1 h
                exact ⟨child, hm, by simpa using hp⟩
              . exact ⟨first, by simp [hn], by rw [hn]; rfl⟩
            obtain ⟨child, hm, hp⟩ := found
            obtain ⟨index, hi⟩ := List.getElem?_of_mem hm
            have : anchor tree path = child.id :: (anchor tree path).tail := by
              cases h : anchor tree path with
              | nil => simp [h] at hp
              | cons head tail => simp [h] at hp; simp [hp]
            unfold view at hne
            rw [this, show maxDepth = 7 + 1 from rfl, walk_cons _ _ _ _ _ _ hi] at hne
            simp at hne
        simp [view, walk, maxDepth, none]
      . have : anchor tree (view tree path).path = (view tree path).path :=
          anchor_of_path tree _ hne (by unfold view; rw [hw])
        unfold view at this ⊢
        rw [this, hw]

    /-- A slot exists exactly when its column has that many items. -/
    theorem itemAt_exists (view : View) (tier slot : Nat) :
        (itemAt view tier slot).isSome
          = (1 ≤ tier && 1 ≤ slot
            && slot ≤ ((view.columns.map fun column => column.items.length)[tier - 1]?).getD 0) := by
      cases tier with
      | zero => simp [itemAt]
      | succ tier =>
        cases slot with
        | zero => simp [itemAt]
        | succ slot =>
          simp only [itemAt, Nat.add_one_sub_one, List.getElem?_map]
          cases view.columns[tier]? with
          | none => simp
          | some column =>
            simp only [Option.bind_some, Option.map_some, Option.getD_some]
            rw [Bool.eq_iff_iff]
            by_cases h : slot < column.items.length
            . simp [List.getElem?_eq_getElem h, Nat.succ_le_of_lt h]
            . simp only [List.getElem?_eq_none_iff.2 (Nat.not_lt.1 h), Option.isSome_none, Bool.and_eq_true,
                decide_eq_true_eq, Bool.false_eq_true, false_iff]
              omega

    /-- The first column shows every top group, and one of them is always selected. -/
    theorem view_anchored (tree : Tree) (path : List String) :
        let top := (children tree (root tree)).length
        ((view tree path).columns.head?.map fun column => (column.items.length, column.selected.isSome))
          = if top = 0 then none else some (top, true) := by
      dsimp only
      cases hn : children tree (root tree) with
      | nil => simp [view, walk, maxDepth, hn]
      | cons first rest =>
        have found : ∃ child ∈ children tree (root tree),
            (anchor tree path).head? = some child.id := by
          unfold anchor
          dsimp only
          split
          . next h =>
            obtain ⟨child, hm, hp⟩ := List.any_eq_true.1 h
            exact ⟨child, hm, by simpa using hp⟩
          . exact ⟨first, by simp [hn], by rw [hn]; rfl⟩
        obtain ⟨child, hm, hp⟩ := found
        obtain ⟨index, hi⟩ := List.getElem?_of_mem hm
        have : anchor tree path = child.id :: (anchor tree path).tail := by
          cases h : anchor tree path with
          | nil => simp [h] at hp
          | cons head tail => simp [h] at hp; simp [hp]
        rw [view, this, show maxDepth = 7 + 1 from rfl, walk_cons _ _ _ _ _ _ hi]
        simp [hn]

    /-- Selecting an existing slot selects exactly that slot, keeps the tiers before it and drops the
    selection of the tiers after it. -/
    theorem select_selects (tree : Tree) (path : List String) (tier slot : Nat) :
        (itemAt (view tree path) (tier + 1) (slot + 1)).all (fun chosen =>
          let before := view tree path
          let after := view tree (select tree path (tier + 1) (slot + 1))
          after.path = before.path.take tier ++ [chosen.id] && selectedAt after tier = some slot
            && after.columns.take tier = before.columns.take tier) = true := by
      cases h : itemAt (view tree path) (tier + 1) (slot + 1) with
      | none => rfl
      | some chosen =>
        have hw := walk_select tree maxDepth (root tree) (anchor tree path) tier slot chosen h
        dsimp only at hw
        have hs : select tree path (tier + 1) (slot + 1)
            = (view tree path).path.take tier ++ [chosen.id] := by
          simp [select, h]
        have ha : anchor tree ((view tree path).path.take tier ++ [chosen.id])
            = (view tree path).path.take tier ++ [chosen.id] := anchor_of_path tree _ (by simp) hw.1
        rw [Option.all_some, hs]
        have hv : view tree ((view tree path).path.take tier ++ [chosen.id])
            = walk tree maxDepth (root tree) ((view tree path).path.take tier ++ [chosen.id]) := by
          rw [view, ha]
        rw [hv]
        simp only [Bool.and_eq_true, decide_eq_true_eq]
        exact ⟨⟨hw.1, hw.2.1⟩, hw.2.2⟩

    /-- A slot that does not exist changes nothing. -/
    theorem select_missing (tree : Tree) (path : List String) (tier slot : Nat) :
        (itemAt (view tree path) tier slot).isSome = true
          ∨ view tree (select tree path tier slot) = view tree path := by
      cases h : itemAt (view tree path) tier slot with
      | some => left; rfl
      | none => right; simp only [select, h]; exact view_path tree path

    /-! Classification. -/

    theorem containsText_iff (part text : List Char) : containsText part text = true ↔ part <:+: text := by
      induction text with
      | nil => simp [containsText]
      | cons c rest ih => simp [containsText, ih, List.infix_cons_iff]

    /-- A title rule finds its text at every place, whatever the case of the letters. -/
    theorem title_found (before part after : List Char) :
        containsText (lower part) (lower (before ++ part ++ after)) = true := by
      rw [containsText_iff]
      exact ⟨lower before, lower after, by simp [lower]⟩

    theorem title_found_only (part text : List Char) :
        containsText part text = (List.range (text.length + 1)).any fun start =>
          (text.drop start).take part.length = part := by
      rw [Bool.eq_iff_iff, containsText_iff, List.any_eq_true]
      constructor
      . rintro ⟨before, after, rfl⟩
        refine ⟨before.length, by simp; omega, ?_⟩
        simp
      . rintro ⟨start, -, h⟩
        simp only [decide_eq_true_eq] at h
        refine ⟨text.take start, (text.drop start).drop part.length, ?_⟩
        have := List.take_append_drop part.length (text.drop start)
        rw [h] at this
        rw [List.append_assoc, this, List.take_append_drop]

    theorem wordsFrom_word (word text rest : List Char) (h : text.all isTagChar = true) :
        wordsFrom word (text ++ ' ' :: rest) = (word.reverse ++ text) :: wordsFrom [] rest := by
      induction text generalizing word with
      | nil => simp [wordsFrom, show isTagChar ' ' = false by decide]
      | cons c tail ih =>
        simp only [List.all_cons, Bool.and_eq_true] at h
        simp [wordsFrom, h.1, ih _ h.2]

    /-- The first word of a title is compared as a whole, so `#jobs` does not have the tag `job`. The
    rest of the title is searched in the same way. -/
    theorem hasTag_first_word (word rest name : List Char)
        (h : (lower word).all isTagChar = true) :
        hasTag (word ++ ' ' :: rest) name = (decide (lower word = '#' :: lower name) || hasTag rest name) := by
      have hl : lower (word ++ ' ' :: rest) = lower word ++ ' ' :: lower rest := by
        simp only [lower, List.map_append, List.map_cons]
        rw [show ' '.toLower = ' ' by decide]
      rw [hasTag, hl, wordsFrom_word _ _ _ h, List.reverse_nil, List.nil_append, List.contains_cons,
        hasTag]
      congr 1
      rw [Bool.eq_iff_iff, beq_iff_eq, decide_eq_true_eq]
      exact eq_comm

    /-- A title of one word has a tag exactly when the word is the tag. -/
    theorem hasTag_only_word (word name : List Char) (h : (lower word).all isTagChar = true) :
        hasTag word name = decide (lower word = '#' :: lower name) := by
      have last (word text : List Char) (h : text.all isTagChar = true) :
          wordsFrom word text = [word.reverse ++ text] := by
        induction text generalizing word with
        | nil => simp [wordsFrom]
        | cons c tail ih =>
          simp only [List.all_cons, Bool.and_eq_true] at h
          simp [wordsFrom, h.1, ih _ h.2]
      rw [hasTag, last _ _ h, List.reverse_nil, List.nil_append, Bool.eq_iff_iff]
      simp only [List.contains_cons, List.contains_nil, Bool.or_false, beq_iff_eq, decide_eq_true_eq]
      exact eq_comm

    theorem distinct_append {α : Type} (key : α → String) (xs ys : List α) :
        distinct key xs <+: distinct key (xs ++ ys) := by
      induction xs with
      | nil => simp [distinct]
      | cons x rest ih =>
        simp only [distinct, List.cons_append]
        exact List.cons_prefix_cons.2 ⟨rfl, ih.filter _⟩

    theorem statusValue_mem (status : Status) : statusValue status ∈ statusValues := by
      cases status <;> decide

    /-- Known projects and hosts come first in their order, and the statuses never change, so a new
    thread does not move the slots before it. -/
    theorem values_order (tree : Tree) (threads : List Thread) :
        (distinct (fun v => v.key) tree.projects).isPrefixOf (values tree .project threads) = true
          ∧ (distinct (fun v => v.key) tree.hosts).isPrefixOf (values tree .host threads) = true
          ∧ values tree .status threads = statusValues := by
      refine ⟨List.isPrefixOf_iff_prefix.2 (distinct_append _ _ _),
        List.isPrefixOf_iff_prefix.2 (distinct_append _ _ _), ?_⟩
      have h : ∀ ys : List Value, (∀ y ∈ ys, y ∈ statusValues) →
          distinct (fun v => v.key) (statusValues ++ ys) = statusValues := by
        intro ys hy
        obtain ⟨tail, ht⟩ := distinct_append (fun v : Value => v.key) statusValues ys
        have hd : distinct (fun v : Value => v.key) statusValues = statusValues := by decide
        rw [hd] at ht
        cases tail with
        | nil => rw [← ht]; simp
        | cons v rest =>
          exfalso
          have hm : v ∈ distinct (fun v : Value => v.key) (statusValues ++ ys) := by rw [← ht]; simp
          have : v ∈ statusValues := by
            rcases List.mem_append.1 ((distinct_sublist _ _).subset hm) with h | h
            . exact h
            . exact hy v h
          have hn := distinct_nodup (fun v : Value => v.key) (statusValues ++ ys)
          rw [← ht, List.map_append, List.nodup_append] at hn
          exact hn.2.2 v.key (List.mem_map_of_mem this) v.key (by simp) rfl
      apply h
      intro y hy
      obtain ⟨thread, -, rfl⟩ := List.mem_map.1 hy
      exact statusValue_mem _

    theorem values_partition (tree : Tree) (dimension : Dimension) (threads : List Thread) :
        ∀ thread ∈ threads,
          ((values tree dimension threads).filter fun value =>
            (valueOf dimension thread).key = value.key).length = 1 := by
      intro thread ht
      have hn : ((values tree dimension threads).map fun v => v.key).Nodup := distinct_nodup _ _
      obtain ⟨value, hv, hk⟩ : ∃ v ∈ values tree dimension threads,
          v.key = (valueOf dimension thread).key :=
        distinct_covers (fun v : Value => v.key) _ (valueOf dimension thread)
          (List.mem_append_right _ (List.mem_map_of_mem ht))
      revert hv hn
      generalize values tree dimension threads = vs
      intro hn hv
      induction vs with
      | nil => simp at hv
      | cons first rest ih =>
        simp only [List.map_cons, List.nodup_cons, List.mem_map, not_exists, not_and] at hn
        by_cases hf : (valueOf dimension thread).key = first.key
        . have : rest.filter (fun v => decide ((valueOf dimension thread).key = v.key)) = [] := by
            rw [List.filter_eq_nil_iff]
            intro v hm
            simp only [decide_eq_true_eq]
            exact fun e => hn.1 v hm (e.symm.trans hf)
          simp [hf]
          simpa [hf] using this
        . rcases List.mem_cons.1 hv with rfl | hv
          . exact absurd hk.symm hf
          . simpa [List.filter_cons, hf] using ih hn.2 hv

    /-- Splitting a group loses no thread and shows none twice. -/
    theorem generate_count (tree : Tree) (node : Node) :
        node.splits.isEmpty = true
          ∨ ∀ thread ∈ node.threads,
            ((generate tree node).filter fun group => group.threads.contains thread).length = 1 := by
      cases hs : node.splits with
      | nil => left; rfl
      | cons dimension rest =>
        right
        intro thread ht
        have one := values_partition tree dimension node.threads thread ht
        let make (value : Value) : Node :=
          let threads := node.threads.filter fun thread => (valueOf dimension thread).key = value.key
          { id := node.id ++ "/" ++ dimensionName dimension ++ ":" ++ value.key, title := value.label,
            stored := false, splits := rest, threads := threads, pool := threads : Node }
        have holds (value : Value) :
            (make value).threads.contains thread = decide ((valueOf dimension thread).key = value.key) := by
          rw [Bool.eq_iff_iff]
          simp [make, ht]
        have all : (((values tree dimension node.threads).map make).filter
            fun group => group.threads.contains thread).length = 1 := by
          rw [List.filter_map, List.length_map, ← one]
          congr 2
          funext value
          exact holds value
        have shape : generate tree node
            = if dimension = .status then (values tree dimension node.threads).map make
              else ((values tree dimension node.threads).map make).filter
                fun group => !group.threads.isEmpty := by
          simp only [generate, hs, make]
        rw [shape]
        split
        . exact all
        . rw [List.filter_filter, ← all]
          congr 2
          funext group
          cases group.threads <;> simp

    /-- The id of a generated group starts with the id of the group above it. A status without threads
    keeps its place, and other groups without threads are left out. -/
    theorem generate_shape (tree : Tree) (node : Node) :
        (generate tree node).all (fun group => (node.id ++ "/").toList.isPrefixOf group.id.toList) = true
          ∧ (node.splits.head? = some .status → (generate tree node).length = 5)
          ∧ (node.splits.head? = some .status
              ∨ (generate tree node).all (fun group => !group.threads.isEmpty) = true) := by
      cases hs : node.splits with
      | nil => simp [generate, hs]
      | cons dimension rest =>
        refine ⟨?_, ?_, ?_⟩
        . rw [List.all_eq_true]
          intro group hg
          have named (value : Value) : (node.id ++ "/").toList.isPrefixOf
              (node.id ++ "/" ++ dimensionName dimension ++ ":" ++ value.key).toList = true := by
            rw [List.isPrefixOf_iff_prefix]
            simp only [String.toList_append, List.append_assoc]
            exact ⟨_, by rw [List.append_assoc]⟩
          simp only [generate, hs] at hg
          split at hg
          . obtain ⟨value, -, rfl⟩ := List.mem_map.1 hg; exact named value
          . obtain ⟨value, -, rfl⟩ := List.mem_map.1 (List.mem_filter.1 hg).1; exact named value
        . intro h
          simp only [List.head?_cons, Option.some.injEq] at h
          subst h
          simp only [generate, hs, ite_true, List.length_map, (values_order tree node.threads).2.2]
          decide
        . by_cases h : dimension = .status
          . left; simp [h]
          . right; simp [generate, hs, h]

    theorem children_sublist (tree : Tree) (node : Node) (all : List Thread)
        (hp : node.pool.Sublist all) (ht : node.threads.Sublist all) :
        ∀ child ∈ children tree node, child.pool.Sublist all ∧ child.threads.Sublist all := by
      intro child hc
      rcases List.mem_append.1 ((distinct_sublist _ _).subset hc) with hm | hm
      . obtain ⟨group, -, rfl⟩ := List.mem_map.1 hm
        have hf : (node.pool.filter fun thread =>
            accepts tree.groups thread maxDepth group).Sublist all := List.filter_sublist.trans hp
        refine ⟨?_, hf⟩
        unfold enter
        dsimp only
        split
        . exact hf
        . exact hp
      . unfold generate at hm
        split at hm
        . simp at hm
        . dsimp only at hm
          split at hm
          . obtain ⟨value, -, rfl⟩ := List.mem_map.1 hm
            exact ⟨List.filter_sublist.trans ht, List.filter_sublist.trans ht⟩
          . obtain ⟨value, -, rfl⟩ := List.mem_map.1 (List.mem_filter.1 hm).1
            exact ⟨List.filter_sublist.trans ht, List.filter_sublist.trans ht⟩

    theorem walk_threads (tree : Tree) (fuel : Nat) (node : Node) (path : List String)
        (all : List Thread) (hp : node.pool.Sublist all) (ht : node.threads.Sublist all) :
        (walk tree fuel node path).threads.Sublist (all.map fun thread => thread.id) := by
      induction fuel generalizing node path with
      | zero => exact ht.map _
      | succ fuel ih =>
        rcases walk_cases tree fuel node path with ⟨-, h⟩ | ⟨-, h⟩ | ⟨index, child, hc, -, h⟩
        . rw [h]; exact ht.map _
        . rw [h]; exact ht.map _
        . rw [h, walk_cons _ _ _ _ _ _ hc]
          have := children_sublist tree node all hp ht child (List.mem_of_getElem? hc)
          exact ih child _ this.1 this.2

    /-- The thread column shows only given threads, each at most as often as given and in their order. -/
    theorem view_threads (tree : Tree) (path : List String) :
        (view tree path).threads.isSublist (tree.threads.map fun thread => thread.id) = true := by
      rw [List.isSublist_iff_sublist]
      exact walk_threads tree _ _ _ _ (List.Sublist.refl _) (List.Sublist.refl _)

    /-! Manual groups. -/

    /-- Moves a thread to a manual group, or out of all of them without a target. -/
    def assign (groups : List Group) (thread : String) (target : Option String) : List Group :=
      groups.map fun group =>
        match group.kind with
        | .auto _ => group
        | .manual threads =>
          let others := threads.filter fun other => other ≠ thread
          { group with kind := .manual (if target = some group.id then thread :: others else others) }

    def isManual (group : Group) : Bool :=
      match group.kind with
      | .manual _ => true
      | .auto _ => false

    /-- Afterwards the thread is in the target and in no other group. -/
    theorem assign_exclusive (groups : List Group) (thread : String) (target : Option String) :
        (assign groups thread target).map (listedBy thread)
          = groups.map fun group => isManual group && decide (target = some group.id) := by
      simp only [assign, List.map_map]
      apply List.map_congr_left
      intro group _
      obtain ⟨id, parent, title, kind, splits⟩ := group
      cases kind with
      | auto rule => simp [listedBy, isManual]
      | manual threads => by_cases h : target = some id <;> simp [listedBy, isManual, h]

    /-- Every other thread stays where it is, and so do the groups themselves. -/
    theorem assign_keeps (groups : List Group) (thread other : String) (target : Option String) :
        other = thread
          ∨ ((assign groups thread target).map fun g => (g.id, g.parent, listedBy other g))
            = groups.map fun g => (g.id, g.parent, listedBy other g) := by
      by_cases h : other = thread
      . left; exact h
      . right
        simp only [assign, List.map_map]
        apply List.map_congr_left
        intro group _
        obtain ⟨id, parent, title, kind, splits⟩ := group
        cases kind with
        | auto rule => simp
        | manual threads => by_cases ht : target = some id <;> simp [listedBy, ht, h]

    /-- A thread is unassigned exactly when its target is not a manual group. -/
    theorem assign_unassigned (groups : List Group) (thread : Thread) (target : Option String) :
        matchesRule (assign groups thread.id target) .unassigned thread
          = !(groups.any fun group => isManual group && decide (target = some group.id)) := by
      have h := assign_exclusive groups thread.id target
      have any (gs : List Group) (p : Group → Bool) : gs.any p = (gs.map p).any id := by
        simp [List.any_map]
      rw [matchesRule, isAssigned, any, h, ← any]

    /-- A group below an automatic group shows only threads of that group. -/
    theorem auto_narrows (tree : Tree) (pool : List Thread) (group : Group) :
        isManual group = true
          ∨ ∀ child ∈ children tree (enter tree pool group),
            child.threads.isSublist (enter tree pool group).threads = true := by
      obtain ⟨id, parent, title, kind, splits⟩ := group
      cases kind with
      | manual threads => left; rfl
      | auto rule =>
        right
        intro child hc
        rw [List.isSublist_iff_sublist]
        exact (children_sublist tree _ _ (by simp [enter]) (List.Sublist.refl _) child hc).2

    /-- A manual group does not limit the groups below it. -/
    theorem manual_passes (tree : Tree) (pool : List Thread) (group : Group) :
        isManual group = false ∨ (enter tree pool group).pool = pool := by
      obtain ⟨id, parent, title, kind, splits⟩ := group
      cases kind with
      | auto rule => left; rfl
      | manual threads => right; rfl

    /-- A manual group shows the threads that it lists and those of the groups below it. -/
    theorem accepts_manual (groups : List Group) (thread : Thread) (fuel : Nat) (group : Group) :
        isManual group = false
          ∨ accepts groups thread (fuel + 1) group
            = (listedBy thread.id group
              || groups.any fun child => child.parent = group.id && accepts groups thread fuel child) := by
      obtain ⟨id, parent, title, kind, splits⟩ := group
      cases kind with
      | auto rule => left; rfl
      | manual threads => right; simp [accepts, listedBy, List.any_filter]

    /-! Stored trees. -/

    inductive Problem where
      | missingId | duplicateId | tooDeep | missingTitle | missingValue
      deriving DecidableEq, Repr

    /-- The tier of a group, found through its parents. -/
    def tierOf (groups : List Group) : Nat → String → Option Nat
      | 0, id => if id = "" then some 0 else none
      | fuel + 1, id =>
        if id = "" then some 0
        else
          match groups.find? fun group => group.id = id with
          | some group => (tierOf groups fuel group.parent).map fun tier => tier + 1
          | none => none

    def isBlank (text : String) : Bool := text.toList.all Char.isWhitespace

    def missesValue : Kind → Bool
      | .auto (.tag name) => isBlank name
      | .auto (.title text) => isBlank text
      | .auto (.project name) => isBlank name
      | .auto (.host name) => isBlank name
      | _ => false

    def groupProblem (groups : List Group) (group : Group) : Option Problem :=
      if group.id = "" then some .missingId
      else if 1 < (groups.filter fun other => other.id = group.id).length then some .duplicateId
      else if maxDepth < ((tierOf groups maxDepth group.id).getD (maxDepth + 1)) + group.splits.length then
        some .tooDeep
      else if isBlank group.title then some .missingTitle
      else if missesValue group.kind then some .missingValue
      else none

    /-- The first group that cannot be stored, and why. -/
    def treeProblem (groups : List Group) : Option (String × Problem) :=
      groups.findSome? fun group => (groupProblem groups group).map fun problem => (group.id, problem)

    /-- A tree is stored exactly when every group has its own id, a tier from 1 to 8 with room for the
    groups that it generates, a title and a complete rule. -/
    theorem treeProblem_none_iff (groups : List Group) :
        (treeProblem groups).isNone = groups.all fun group =>
          group.id ≠ "" && (groups.filter fun other => other.id = group.id) = [group]
            && ((tierOf groups 8 group.id).any fun tier => tier + group.splits.length ≤ 8)
            && !isBlank group.title && !missesValue group.kind := by
      rw [Bool.eq_iff_iff, Option.isNone_iff_eq_none, List.all_eq_true]
      simp only [treeProblem, List.findSome?_eq_none_iff, Option.map_eq_none_iff]
      refine forall_congr' fun group => forall_congr' fun hg => ?_
      have hm : group ∈ groups.filter fun other => other.id = group.id := by simp [hg]
      have single : (groups.filter fun other => other.id = group.id) = [group]
          ↔ ¬ 1 < (groups.filter fun other => other.id = group.id).length := by
        constructor
        . intro h; rw [h]; simp
        . intro h
          cases hf : groups.filter fun other => other.id = group.id with
          | nil => simp [hf] at hm
          | cons first rest =>
            cases rest with
            | nil => rw [hf] at hm; simp at hm; rw [hm]
            | cons => rw [hf] at h; simp at h
      unfold groupProblem
      constructor
      . intro h
        split at h
        . simp at h
        split at h
        . simp at h
        split at h
        . simp at h
        split at h
        . simp at h
        split at h
        . simp at h
        next hid hdup hdeep htitle hvalue =>
          have ht : ((tierOf groups 8 group.id).any fun tier => tier + group.splits.length ≤ 8) = true := by
            cases h : tierOf groups 8 group.id with
            | none => simp [maxDepth, h] at hdeep; omega
            | some tier => simpa [maxDepth, h] using hdeep
          simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true']
          exact ⟨⟨⟨⟨hid, single.2 hdup⟩, ht⟩, by simpa using htitle⟩, by simpa using hvalue⟩
      . intro h
        simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true'] at h
        obtain ⟨⟨⟨⟨hid, hf⟩, ht⟩, htitle⟩, hvalue⟩ := h
        obtain ⟨tier, hs, hle⟩ := (Option.any_eq_true _ _).1 ht
        simp only [decide_eq_true_eq] at hle
        have hdeep : ¬ maxDepth < ((tierOf groups maxDepth group.id).getD (maxDepth + 1))
            + group.splits.length := by simp [maxDepth, hs]; omega
        simp only [hid, single.1 hf, hdeep, htitle, hvalue, ite_false, Bool.false_eq_true]

    /-- A group without a parent is in tier 1. -/
    theorem tierOf_top (groups : List Group) (fuel : Nat) (id : String) :
        id = "" ∨ (groups.find? fun group => group.id = id).all (fun group =>
          group.parent ≠ "" || tierOf groups (fuel + 1) id = some 1) = true := by
      by_cases hid : id = ""
      . left; exact hid
      . right
        cases h : groups.find? fun group => group.id = id with
        | none => rfl
        | some group =>
          by_cases hp : group.parent = ""
          . have top : tierOf groups fuel "" = some 0 := by cases fuel <;> simp [tierOf]
            simp [tierOf, hid, h, hp, top]
          . simp [hp]

    theorem tierOf_more (groups : List Group) (fuel : Nat) (id : String) (tier : Nat)
        (h : tierOf groups fuel id = some tier) : tierOf groups (fuel + 1) id = some tier := by
      induction fuel generalizing id tier with
      | zero =>
        simp only [tierOf] at h
        split at h
        . next hid => simpa [tierOf, hid] using h
        . simp at h
      | succ fuel ih =>
        rw [tierOf] at h ⊢
        split
        . next hid => simpa [hid] using h
        . next hid =>
          simp only [hid, ite_false] at h
          split
          . next group hf =>
            simp only [hf, Option.map_eq_some_iff] at h
            obtain ⟨above, ha, rfl⟩ := h
            simp [ih _ _ ha]
          . next hf => simp [hf] at h

    /-- In a stored tree a group is one tier below its parent, and the top groups are in tier 1. -/
    theorem tierOf_parent (groups : List Group) :
        (treeProblem groups).isSome = true ∨ ∀ group ∈ groups, tierOf groups 8 group.id = (tierOf groups 8 group.parent).map (fun tier => tier + 1)
          ∧ tierOf groups 8 "" = some 0 := by
      cases h : treeProblem groups with
      | some => left; rfl
      | none =>
      right
      intro group hg
      have hi := treeProblem_none_iff groups
      rw [h, Option.isNone_none] at hi
      have := List.all_eq_true.1 hi.symm group hg
      simp only [Bool.and_eq_true, decide_eq_true_eq] at this
      obtain ⟨⟨⟨⟨hid, hf⟩, ht⟩, -⟩, -⟩ := this
      refine ⟨?_, by simp [tierOf]⟩
      obtain ⟨tier, hs, -⟩ := (Option.any_eq_true _ _).1 ht
      have step : tierOf groups 8 group.id = (tierOf groups 7 group.parent).map fun tier => tier + 1 := by
        rw [tierOf]
        simp only [hid, ite_false]
        rw [← List.head?_filter, hf]
        rfl
      rw [step] at hs ⊢
      simp only [Option.map_eq_some_iff] at hs
      obtain ⟨above, ha, -⟩ := hs
      rw [ha, tierOf_more _ _ _ _ ha]

    /-! Moving with the keyboard. -/

    /-- `focus` is the active column, counted from 1. The thread column follows the last group column. -/
    structure Cursor where
      path : List String
      focus : Nat
      deriving DecidableEq, Repr

    inductive Move where
      | group (tier slot : Nat)
      | thread (slot : Nat)
      | next
      | previous
      | parent
      | child
      deriving DecidableEq, Repr

    /-- The neighbor in a column. The ends stay where they are. -/
    def neighbor (count : Nat) (current : Option Nat) (forward : Bool) : Option Nat :=
      if count = 0 then none
      else
        match current with
        | none => some 0
        | some index => some (min (count - 1) (if forward then index + 1 else index - 1))

    def focusOf (view : View) (focus : Nat) : Nat := max 1 (min focus (view.columns.length + 1))

    /-- The active column is always one that exists. A column that exists stays active. -/
    theorem focusOf_spec (view : View) (focus : Nat) :
        1 ≤ focusOf view focus ∧ focusOf view focus ≤ view.columns.length + 1
          ∧ (focusOf view focus = focus ∨ focus = 0 ∨ view.columns.length + 1 < focus) := by
      unfold focusOf
      omega

    /-- One step inside the active column. The thread column opens the thread that it reaches. -/
    def advance (tree : Tree) (now : View) (focus : Nat) (current : Option String) (forward : Bool) :
        Cursor × Option String :=
      match now.columns[focus - 1]? with
      | some column =>
        match neighbor column.items.length column.selected forward with
        | some index => (⟨select tree now.path focus (index + 1), focus⟩, none)
        | none => (⟨now.path, focus⟩, none)
      | none =>
        let index := neighbor now.threads.length
          (now.threads.findIdx? fun thread => current = some thread) forward
        (⟨now.path, focus⟩, index.bind fun index => now.threads[index]?)

    /-- The cursor after a move and the thread to open. `current` is the open thread. -/
    def navigate (tree : Tree) (cursor : Cursor) (current : Option String) (move : Move) :
        Cursor × Option String :=
      let now := view tree cursor.path
      let focus := focusOf now cursor.focus
      match move with
      | .group tier slot =>
        if (itemAt now tier slot).isSome then (⟨select tree now.path tier slot, tier⟩, none)
        else (⟨now.path, focus⟩, none)
      | .thread slot =>
        if slot = 0 then (⟨now.path, focus⟩, none)
        else
          match now.threads[slot - 1]? with
          | some thread => (⟨now.path, now.columns.length + 1⟩, some thread)
          | none => (⟨now.path, focus⟩, none)
      | .next => advance tree now focus current true
      | .previous => advance tree now focus current false
      | .parent => (⟨now.path, max 1 (focus - 1)⟩, none)
      | .child => (⟨now.path, min (now.columns.length + 1) (focus + 1)⟩, none)

    /-- A neighbor exists in every column that has items, is one of them and is one step away. -/
    theorem neighbor_spec (count index : Nat) (forward : Bool) :
        (neighbor count (some index) forward).isSome = decide (0 < count)
          ∧ (neighbor count (some index) forward).all (fun next =>
              next < count && (count ≤ index
                || next = if forward then min (count - 1) (index + 1) else index - 1)) = true := by
      unfold neighbor
      split
      . next h => simp [h]
      . next h =>
        refine ⟨by simp; omega, ?_⟩
        cases forward <;> simp <;> omega

    theorem walk_items (tree : Tree) (fuel : Nat) (node : Node) (path : List String) :
        ∀ column ∈ (walk tree fuel node path).columns, column.items ≠ [] := by
      induction fuel generalizing node path with
      | zero => simp [walk]
      | succ fuel ih =>
        rcases walk_cases tree fuel node path with ⟨-, h⟩ | ⟨hn, h⟩ | ⟨index, child, hc, -, h⟩
        . rw [h]; simp
        . rw [h]; simpa using hn
        . rw [h, walk_cons _ _ _ _ _ _ hc]
          have hn : children tree node ≠ [] := by intro e; simp [e] at hc
          simpa [hn] using ih child path.tail

    /-- A jump selects its slot and makes its column active. A slot that does not exist changes
    nothing. -/
    theorem navigate_group (tree : Tree) (cursor : Cursor) (current : Option String) (tier slot : Nat) :
        let now := view tree cursor.path
        let after := navigate tree cursor current (.group (tier + 1) (slot + 1))
        if (itemAt now (tier + 1) (slot + 1)).isSome = true then
          selectedAt (view tree after.1.path) tier = some slot ∧ after.1.focus = tier + 1
        else after.1 = ⟨now.path, focusOf now cursor.focus⟩ := by
      dsimp only
      simp only [navigate]
      cases h : itemAt (view tree cursor.path) (tier + 1) (slot + 1) with
      | none => simp
      | some chosen =>
        have hs := select_selects tree (view tree cursor.path).path tier slot
        rw [view_path, h] at hs
        simp only [Option.all_some, Bool.and_eq_true, decide_eq_true_eq] at hs
        simpa using hs.1.2

    /-- In a group column a step selects the neighbor of the selected group. In the thread column it
    opens the neighbor of the open thread. -/
    theorem navigate_step (tree : Tree) (cursor : Cursor) (current : Option String) (forward : Bool) :
        let now := view tree cursor.path
        let focus := focusOf now cursor.focus
        let after := navigate tree cursor current (if forward then .next else .previous)
        match now.columns[focus - 1]? with
          | some column => after.1.focus = focus ∧ after.2 = none
              ∧ selectedAt (view tree after.1.path) (focus - 1)
                = neighbor column.items.length column.selected forward
          | none => after.1 = ⟨now.path, focus⟩ ∧ after.2
              = (neighbor now.threads.length (current.bind fun thread => now.threads.idxOf? thread)
                  forward).bind fun index => now.threads[index]? := by
      dsimp only
      have along : navigate tree cursor current (if forward then .next else .previous)
          = match (view tree cursor.path).columns[focusOf (view tree cursor.path) cursor.focus - 1]? with
            | some column =>
              match neighbor column.items.length column.selected forward with
              | some index => (⟨select tree (view tree cursor.path).path
                  (focusOf (view tree cursor.path) cursor.focus) (index + 1),
                  focusOf (view tree cursor.path) cursor.focus⟩, none)
              | none => (⟨(view tree cursor.path).path, focusOf (view tree cursor.path) cursor.focus⟩, none)
            | none =>
              (⟨(view tree cursor.path).path, focusOf (view tree cursor.path) cursor.focus⟩,
                (neighbor (view tree cursor.path).threads.length
                  ((view tree cursor.path).threads.findIdx? fun thread => current = some thread)
                  forward).bind fun index => (view tree cursor.path).threads[index]?) := by
        cases forward <;> rfl
      rw [along]
      have hf : 1 ≤ focusOf (view tree cursor.path) cursor.focus := by unfold focusOf; omega
      generalize focusOf (view tree cursor.path) cursor.focus = focus at hf
      obtain ⟨tier, rfl⟩ : ∃ tier, focus = tier + 1 := ⟨focus - 1, by omega⟩
      simp only [Nat.add_one_sub_one]
      cases hc : (view tree cursor.path).columns[tier]? with
      | none =>
        refine ⟨rfl, ?_⟩
        dsimp only
        congr 2
        cases current with
        | none => simp [List.findIdx?_eq_none_iff]
        | some thread =>
          simp only [Option.some.injEq, Option.bind_some, List.idxOf?]
          congr 1
          funext other
          rw [Bool.eq_iff_iff, decide_eq_true_eq, beq_iff_eq]
          exact eq_comm
      | some column =>
        have hne : column.items ≠ [] := walk_items tree _ _ _ column (List.mem_of_getElem? hc)
        have hpos : 0 < column.items.length := List.length_pos_iff.2 hne
        dsimp only
        cases hn : neighbor column.items.length column.selected forward with
        | none =>
          unfold neighbor at hn
          rw [ite_eq_right (by omega)] at hn
          split at hn <;> simp at hn
        | some index =>
          have hlt : index < column.items.length := by
            unfold neighbor at hn
            rw [ite_eq_right (by omega)] at hn
            split at hn <;> simp at hn <;> omega
          refine ⟨rfl, rfl, ?_⟩
          dsimp only
          have hi : itemAt (view tree cursor.path) (tier + 1) (index + 1) = some column.items[index] := by
            simp [itemAt, hc, List.getElem?_eq_getElem hlt]
          have hs := select_selects tree (view tree cursor.path).path tier index
          rw [view_path, hi] at hs
          simp only [Option.all_some, Bool.and_eq_true, decide_eq_true_eq] at hs
          exact hs.1.2

    /-- Going to the column below and back returns to the active column, except from the last one. -/
    theorem navigate_child_parent (tree : Tree) (cursor : Cursor) (current : Option String) :
        let now := view tree cursor.path
        let below := navigate tree cursor current .child
        navigate tree below.1 current .parent
          = (⟨now.path, max 1 (min (focusOf now cursor.focus) now.columns.length)⟩, none) := by
      simp only [navigate, view_path, focusOf]
      congr 2
      omega

    /-- The same the other way, except from the first column. -/
    theorem navigate_parent_child (tree : Tree) (cursor : Cursor) (current : Option String) :
        let now := view tree cursor.path
        let above := navigate tree cursor current .parent
        navigate tree above.1 current .child
          = (⟨now.path, min (now.columns.length + 1) (max 2 (focusOf now cursor.focus))⟩, none) := by
      simp only [navigate, view_path, focusOf]
      congr 2
      omega

    /-- A move opens only a thread that the thread column shows. -/
    theorem navigate_opens (tree : Tree) (cursor : Cursor) (current : Option String) (move : Move) :
        (navigate tree cursor current move).2.all
          (fun thread => (view tree cursor.path).threads.contains thread) = true := by
      have opened (threads : List String) (index : Option Nat) :
          (index.bind fun index => threads[index]?).all threads.contains = true := by
        cases h : index.bind fun index => threads[index]? with
        | none => rfl
        | some thread =>
          obtain ⟨i, -, hi⟩ := Option.bind_eq_some_iff.1 h
          simpa using List.mem_of_getElem? hi
      have along (forward : Bool) (m : Move) (hm : m = if forward then .next else .previous) :
          (navigate tree cursor current m).2.all
            (fun thread => (view tree cursor.path).threads.contains thread) = true := by
        cases forward <;> simp only [Bool.false_eq_true, ite_true, ite_false] at hm <;> subst hm <;>
          . simp only [navigate, advance]
            split
            . split <;> rfl
            . exact opened _ _
      cases move with
      | group tier slot => simp only [navigate]; split <;> rfl
      | thread slot =>
        simp only [navigate]
        split
        . rfl
        . split
          . next thread h => simpa using List.mem_of_getElem? h
          . rfl
      | next => exact along true _ rfl
      | previous => exact along false _ rfl
      | parent => rfl
      | child => rfl

    /-- Selecting a slot of the thread column opens that thread and makes the column active. -/
    theorem navigate_thread (tree : Tree) (cursor : Cursor) (current : Option String) (slot : Nat) :
        let now := view tree cursor.path
        let after := navigate tree cursor current (.thread (slot + 1))
        after.2 = now.threads[slot]? ∧ after.1 = ⟨now.path,
          if slot < now.threads.length then now.columns.length + 1 else focusOf now cursor.focus⟩ := by
      simp only [navigate, Nat.add_one_sub_one, Nat.succ_ne_zero, ite_false]
      split
      . next thread h =>
        have hlt := (List.getElem?_eq_some_iff.1 h).1
        exact ⟨h.symm, by simp only [hlt, ite_true]⟩
      . next h =>
        have hle : ¬ slot < (view tree cursor.path).threads.length := by
          have := List.getElem?_eq_none_iff.1 h
          omega
        exact ⟨h.symm, by simp only [hle, ite_false]⟩
    "#
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GroupKind {
    /// Shows the threads that match a rule
    Auto,
    /// Shows the threads that the user put there
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleKind {
    All,
    /// Threads that no manual group lists
    Unassigned,
    /// A word after `#` in the title
    Tag,
    /// A part of the title
    Title,
    /// The title or the id of the project
    Project,
    /// The label of the host
    Host,
    /// One of `input`, `working`, `failed`, `done` and `idle`
    Status,
    Pinned,
    Settled,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, InputObject, Serialize, Deserialize)]
#[graphql(input_name = "RuleInput")]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Rule {
    pub kind: RuleKind,
    /// The compared text. Rules without one ignore it
    #[graphql(default)]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dimension {
    Project,
    Host,
    Status,
}

/// A stored group with the groups below it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, InputObject, Serialize, Deserialize)]
#[graphql(input_name = "GroupInput")]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub kind: GroupKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
    /// Ids of the threads of a manual group
    #[graphql(default)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub threads: Vec<String>,
    /// Tiers of generated groups below this one, from the top
    #[graphql(default)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<Dimension>,
    #[graphql(default)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
}

const STATUSES: [(&str, Status); 5] = [
    ("input", Status::Input),
    ("working", Status::Working),
    ("failed", Status::Failed),
    ("done", Status::Done),
    ("idle", Status::Idle),
];

impl Rule {
    fn status(&self) -> Option<Status> {
        let found = STATUSES.iter().find(|(name, _)| *name == self.value);
        found.map(|(_, status)| *status)
    }

    fn model(&self) -> model::Rule {
        let value = self.value.clone();
        match self.kind {
            RuleKind::All => model::Rule::All,
            RuleKind::Unassigned => model::Rule::Unassigned,
            RuleKind::Tag => model::Rule::Tag { name: value },
            RuleKind::Title => model::Rule::Title { text: value },
            RuleKind::Project => model::Rule::Project { name: value },
            RuleKind::Host => model::Rule::Host { name: value },
            RuleKind::Status => model::Rule::Status {
                status: self.status().unwrap_or(Status::Idle),
            },
            RuleKind::Pinned => model::Rule::Pinned,
            RuleKind::Settled => model::Rule::Settled,
        }
    }
}

impl Group {
    /// Removes what the kind of the group does not use, and spaces around texts.
    pub fn normalize(&mut self) {
        self.title = self.title.trim().to_string();
        match self.kind {
            GroupKind::Manual => self.rule = None,
            GroupKind::Auto => {
                self.threads.clear();
                let rule = self.rule.get_or_insert(Rule {
                    kind: RuleKind::All,
                    value: String::new(),
                });
                let value = rule.value.trim();
                rule.value = match rule.kind {
                    RuleKind::Tag => value.trim_start_matches('#').to_string(),
                    RuleKind::Status => value.to_ascii_lowercase(),
                    RuleKind::Title | RuleKind::Project | RuleKind::Host => value.to_string(),
                    _ => String::new(),
                };
            }
        }
        for group in &mut self.groups {
            group.normalize();
        }
    }
}

fn flatten(groups: &[Group], parent: &str, flat: &mut Vec<model::Group>) {
    for group in groups {
        flat.push(model::Group {
            id: group.id.clone(),
            parent: parent.to_string(),
            title: group.title.clone(),
            kind: match &group.rule {
                Some(rule) if group.kind == GroupKind::Auto => Kind::Auto { rule: rule.model() },
                None if group.kind == GroupKind::Auto => Kind::Auto {
                    rule: model::Rule::All,
                },
                _ => Kind::Manual {
                    threads: group.threads.clone(),
                },
            },
            splits: group.splits.iter().map(|split| split.model()).collect(),
        });
        flatten(&group.groups, &group.id, flat);
    }
}

fn flat(groups: &[Group]) -> Vec<model::Group> {
    let mut flat = Vec::new();
    flatten(groups, "", &mut flat);
    flat
}

impl Dimension {
    fn model(self) -> model::Dimension {
        match self {
            Dimension::Project => model::Dimension::Project,
            Dimension::Host => model::Dimension::Host,
            Dimension::Status => model::Dimension::Status,
        }
    }
}

fn visit<'a>(groups: &'a [Group], see: &mut impl FnMut(&'a Group)) {
    for group in groups {
        see(group);
        visit(&group.groups, see);
    }
}

/// Why the tree cannot be stored.
pub fn problem(groups: &[Group]) -> Option<String> {
    let mut unknown_status = None;
    visit(groups, &mut |group| {
        if let Some(rule) = &group.rule
            && rule.kind == RuleKind::Status
            && rule.status().is_none()
        {
            unknown_status.get_or_insert(format!(
                "{}: {:?} is not a status. Use input, working, failed, done or idle.",
                group.title, rule.value
            ));
        }
    });
    let (id, problem) = match model::tree_problem(flat(groups)) {
        Some(found) => found,
        None => return unknown_status,
    };
    let mut name = id.clone();
    visit(groups, &mut |group| {
        if group.id == id && !group.title.is_empty() {
            name.clone_from(&group.title);
        }
    });
    Some(match problem {
        Problem::MissingId => "A group has no id.".to_string(),
        Problem::DuplicateId => format!("{name}: two groups have the id {id}."),
        Problem::TooDeep => {
            format!("{name}: a tree has at most 8 tiers with its generated groups.")
        }
        Problem::MissingTitle => "A group has no name.".to_string(),
        Problem::MissingValue => format!("{name}: the rule needs a text to compare."),
    })
}

/// Moves a thread to the manual group `target`, or out of every manual group.
pub fn assign(groups: &[Group], thread: &str, target: Option<String>) -> Vec<Group> {
    let mut threads: HashMap<String, Vec<String>> = HashMap::new();
    for group in model::assign(flat(groups), thread, target) {
        if let Kind::Manual { threads: listed } = group.kind {
            threads.insert(group.id, listed);
        }
    }
    fn put(groups: &mut [Group], threads: &mut HashMap<String, Vec<String>>) {
        for group in groups {
            if let Some(listed) = threads.remove(&group.id) {
                group.threads = listed;
            }
            put(&mut group.groups, threads);
        }
    }
    let mut groups = groups.to_vec();
    put(&mut groups, &mut threads);
    groups
}

/// Whether `id` is a manual group.
pub fn is_manual(groups: &[Group], id: &str) -> bool {
    let mut manual = false;
    visit(groups, &mut |group| {
        manual |= group.id == id && group.kind == GroupKind::Manual;
    });
    manual
}

/// The manual group of every assigned thread.
pub fn assignments(groups: &[Group]) -> HashMap<&str, &str> {
    let mut assigned = HashMap::new();
    visit(groups, &mut |group| {
        for thread in &group.threads {
            assigned.insert(thread.as_str(), group.id.as_str());
        }
    });
    assigned
}

/// The key of the group of every project. Hosts that work on the same project give it different ids,
/// so projects of several hosts with the same title share a key. Projects of one host never do. The
/// prefix keeps a key apart from ids and from the titles that project rules compare.
fn project_keys(projects: &[Project]) -> Vec<String> {
    let mut titled = HashSet::new();
    let keys = projects.iter().map(|project| {
        let title = project.title.trim().to_ascii_lowercase();
        if title.is_empty() || !titled.insert((project.environment_id.as_str(), title.clone())) {
            project.id.clone()
        } else {
            format!("title:{title}")
        }
    });
    keys.collect()
}

/// One project for every key.
pub fn logical_projects(projects: Vec<Project>) -> Vec<Project> {
    let mut known = HashSet::new();
    let keys = project_keys(&projects);
    let projects = projects.into_iter().zip(keys);
    projects
        .filter(|(_, key)| known.insert(key.clone()))
        .map(|(project, _)| project)
        .collect()
}

/// What the groups choose from.
pub fn tree(groups: &[Group], projects: &[Project], threads: &[ThreadRow], hosts: &[Host]) -> Tree {
    let keys = project_keys(projects);
    let known: HashMap<(&str, &str), (&str, &str)> = projects
        .iter()
        .zip(&keys)
        .map(|(project, key)| {
            (
                (project.environment_id.as_str(), project.id.as_str()),
                (key.as_str(), project.title.as_str()),
            )
        })
        .collect();
    let mut groups = flat(groups);
    for group in &mut groups {
        // A rule with an id means the project on every host.
        if let Kind::Auto {
            rule: model::Rule::Project { name },
        } = &mut group.kind
            && let Some(index) = projects.iter().position(|project| project.id == *name)
        {
            name.clone_from(&keys[index]);
        }
    }
    let value = |key: &str, label: &str| Value {
        key: key.to_string(),
        label: label.to_string(),
    };
    Tree {
        groups,
        projects: projects
            .iter()
            .zip(&keys)
            .map(|(project, key)| value(key, &project.title))
            .collect(),
        hosts: hosts
            .iter()
            .map(|host| value(&host.label, &host.label))
            .collect(),
        threads: threads
            .iter()
            .map(|thread| {
                let id = thread.project_id.as_str();
                let project = known.get(&(thread.environment_id.as_str(), id));
                let (project, project_title) = *project.unwrap_or(&(id, id));
                model::Thread {
                    id: thread.id.clone(),
                    title: thread.title.clone(),
                    project: project.to_string(),
                    project_title: project_title.to_string(),
                    host: thread.host.clone(),
                    status: match thread.indicator {
                        Indicator::Input => Status::Input,
                        Indicator::Working => Status::Working,
                        Indicator::Failed => Status::Failed,
                        Indicator::Done => Status::Done,
                        Indicator::Idle => Status::Idle,
                    },
                    pinned: thread.pinned,
                    settled: thread.settled,
                }
            })
            .collect(),
    }
}

pub fn top() -> Cursor {
    Cursor {
        path: Vec::new(),
        focus: 1u64.into(),
    }
}

/// A group in a column.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct GroupItem {
    pub id: String,
    pub title: String,
    /// Generated groups exist only while threads need them, and cannot be edited
    pub generated: bool,
    /// The number of threads
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct GroupColumn {
    /// Counts from 1
    pub tier: u32,
    /// The group that this column belongs to
    pub title: Option<String>,
    /// The slot of the selected group, from 1
    pub selected: Option<u32>,
    pub groups: Vec<GroupItem>,
}

/// The visible columns for a cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Columns {
    pub groups: Vec<GroupColumn>,
    /// Ids of the threads in the thread column
    pub threads: Vec<String>,
    /// The active column, from 1. The thread column follows the last group column
    pub focus: u32,
}

pub fn columns(tree: Tree, cursor: &Cursor) -> Columns {
    let view = model::view(tree, cursor.path.clone());
    let focus = number(model::focus_of(view.clone(), cursor.focus.clone()));
    let mut title = None;
    let groups = view.columns.into_iter().zip(1..).map(|(column, tier)| {
        let selected = column.selected.map(|index| number(index) + 1);
        let groups: Vec<GroupItem> = column
            .items
            .into_iter()
            .map(|item| GroupItem {
                id: item.id,
                title: item.title,
                generated: !item.stored,
                count: number(item.count),
            })
            .collect();
        let below = selected.and_then(|slot| groups.get(slot as usize - 1));
        let below = below.map(|group| group.title.clone());
        GroupColumn {
            tier,
            title: std::mem::replace(&mut title, below),
            selected,
            groups,
        }
    });
    Columns {
        groups: groups.collect(),
        threads: view.threads,
        focus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Template;
    use model::Move;

    fn row(id: &str, project: &str, title: &str, indicator: Indicator) -> ThreadRow {
        ThreadRow {
            id: id.into(),
            environment_id: "helm-id".into(),
            host: "helm".into(),
            project_id: project.into(),
            title: title.into(),
            indicator,
            pinned: id == "pinned",
            settled: id == "settled",
            latest: String::new(),
        }
    }

    fn host(label: &str) -> Host {
        Host {
            environment_id: format!("{label}-id"),
            label: label.into(),
            primary: label == "helm",
            thread_count: 0,
        }
    }

    fn sample(groups: &[Group]) -> Tree {
        let projects = [("p", "Deck"), ("q", "Site"), ("empty", "Empty")]
            .map(|(id, title)| Project::new("helm-id", id, title));
        let threads = [
            row("a", "p", "Fix keys #job", Indicator::Working),
            row("b", "q", "Nightly #Routine", Indicator::Idle),
            row("c", "p", "Read #jobs page", Indicator::Input),
            row("pinned", "gone", "Notes", Indicator::Done),
            row("settled", "q", "Old", Indicator::Failed),
        ];
        tree(groups, &projects, &threads, &[host("helm")])
    }

    fn shown(groups: &[Group], path: &[&str]) -> (Vec<String>, String) {
        shown_in(sample(groups), path)
    }

    fn shown_in(tree: Tree, path: &[&str]) -> (Vec<String>, String) {
        let cursor = Cursor {
            path: path.iter().map(|id| id.to_string()).collect(),
            focus: 1u64.into(),
        };
        let columns = columns(tree, &cursor);
        let titles = columns.groups.iter().map(|column| {
            let titles = column.groups.iter().zip(1..).map(|(group, slot)| {
                let mark = if column.selected == Some(slot) {
                    "*"
                } else {
                    ""
                };
                format!("{mark}{}:{}", group.title, group.count)
            });
            titles.collect::<Vec<_>>().join(" ")
        });
        (titles.collect(), columns.threads.join(" "))
    }

    fn ruled(kind: RuleKind, value: &str) -> Vec<Group> {
        let mut group = Group {
            id: "g".into(),
            title: "G".into(),
            kind: GroupKind::Auto,
            rule: Some(Rule {
                kind,
                value: value.into(),
            }),
            threads: vec![],
            splits: vec![],
            groups: vec![],
        };
        group.normalize();
        vec![group]
    }

    #[test]
    fn rules_choose_threads() {
        for (kind, value, expected) in [
            (RuleKind::All, "", "a b c pinned settled"),
            (RuleKind::Unassigned, "", "a b c pinned settled"),
            (RuleKind::Tag, "#JOB", "a"),
            (RuleKind::Tag, "routine", "b"),
            (RuleKind::Title, "read #", "c"),
            (RuleKind::Project, "deck", "a c"),
            (RuleKind::Project, "q", "b settled"),
            (RuleKind::Host, "HELM", "a b c pinned settled"),
            (RuleKind::Host, "other", ""),
            (RuleKind::Status, "Input", "c"),
            (RuleKind::Pinned, "", "pinned"),
            (RuleKind::Settled, "", "settled"),
        ] {
            assert_eq!(
                shown(&ruled(kind, value), &[]).1,
                expected,
                "{kind:?} {value}"
            );
        }
    }

    #[test]
    fn templates_open_their_tiers() {
        let default = Template::Default.groups();
        assert_eq!(
            shown(&default, &[]),
            (
                vec!["*All:5 Projects:5 #routine:1 Focus:0 Unassigned:5".to_string()],
                "a b c pinned settled".to_string()
            )
        );
        assert_eq!(
            shown(&default, &["projects", "projects/project:title:site"]),
            (
                vec![
                    "All:5 *Projects:5 #routine:1 Focus:0 Unassigned:5".to_string(),
                    "Deck:2 *Site:2 gone:1".to_string(),
                ],
                "b settled".to_string()
            )
        );
        let deep = Template::Deep.groups();
        let path = [
            "hosts",
            "hosts/host:helm",
            "hosts/host:helm/project:title:deck",
            "hosts/host:helm/project:title:deck/status:working",
        ];
        let (columns, threads) = shown(&deep, &path);
        assert_eq!(columns.len(), 4);
        assert_eq!(
            columns[3],
            "Needs input:1 *Working:1 Failed:0 Done:0 Idle:0"
        );
        assert_eq!(threads, "a");
        assert_eq!(
            shown(
                &Template::Workspace.groups(),
                &["projects", "projects/project:title:deck"]
            )
            .0
            .len(),
            3
        );
    }

    /// Two hosts that both have a project `Deck`. The other host has two of them.
    fn two_hosts(groups: &[Group]) -> Tree {
        let projects = [
            Project::new("helm-id", "p", "Deck"),
            Project::new("helm-id", "q", "Site"),
            Project::new("mast-id", "r", " deck"),
            Project::new("mast-id", "s", "Deck"),
            Project::new("mast-id", "t", ""),
        ];
        let mast = |id: &str, project: &str, indicator| ThreadRow {
            environment_id: "mast-id".into(),
            host: "mast".into(),
            ..row(id, project, id, indicator)
        };
        let threads = [
            mast("d", "r", Indicator::Working),
            row("a", "p", "a", Indicator::Idle),
            mast("e", "s", Indicator::Idle),
            row("b", "q", "b", Indicator::Idle),
            mast("f", "t", Indicator::Idle),
        ];
        tree(groups, &projects, &threads, &[host("helm"), host("mast")])
    }

    #[test]
    fn projects_with_one_title_join_across_hosts() {
        let default = Template::Default.groups();
        let deck = ["projects", "projects/project:title:deck"];
        let (columns, threads) = shown_in(two_hosts(&default), &deck);
        assert_eq!(columns[1], "*Deck:2 Site:1 Deck:1 :1");
        assert_eq!(threads, "d a");
        let deep = Template::Deep.groups();
        let mast = [
            "hosts",
            "hosts/host:mast",
            "hosts/host:mast/project:title:deck",
        ];
        let (columns, threads) = shown_in(two_hosts(&deep), &mast);
        assert_eq!(columns[1], "helm:2 *mast:3");
        assert_eq!(columns[2], "*Deck:1 Deck:1 :1");
        assert_eq!(columns[3], "Needs input:0 Working:1 Failed:0 Done:0 Idle:0");
        assert_eq!(threads, "d");
    }

    #[test]
    fn rules_reach_every_host() {
        for (kind, value, expected) in [
            // An id means its project on all hosts, and a title every project that has it.
            (RuleKind::Project, "p", "d a"),
            (RuleKind::Project, "r", "d a"),
            (RuleKind::Project, "s", "e"),
            (RuleKind::Project, "deck", "a e"),
            (RuleKind::Host, "Mast", "d e f"),
        ] {
            let tree = two_hosts(&ruled(kind, value));
            assert_eq!(shown_in(tree, &[]).1, expected, "{kind:?} {value}");
        }
    }

    #[test]
    fn a_thread_moves_between_manual_groups() {
        let mut groups = Template::Default.groups();
        groups = assign(&groups, "a", Some("focus".into()));
        assert_eq!(assignments(&groups), HashMap::from([("a", "focus")]));
        assert_eq!(shown(&groups, &["focus"]).1, "a");
        assert_eq!(shown(&groups, &["unassigned"]).1, "b c pinned settled");
        assert!(is_manual(&groups, "focus") && !is_manual(&groups, "all"));
        groups = assign(&groups, "a", None);
        assert!(assignments(&groups).is_empty());
    }

    #[test]
    fn keys_move_the_selection_and_the_active_column() {
        let groups = Template::Default.groups();
        let mut cursor = top();
        let mut go = |step: Move, current: Option<&str>| {
            let current = current.map(str::to_string);
            let (next, open) = model::navigate(sample(&groups), cursor.clone(), current, step);
            cursor = next;
            (cursor.path.join(" "), number(cursor.focus.clone()), open)
        };
        let group = |tier: u64, slot: u64| Move::Group {
            tier: tier.into(),
            slot: slot.into(),
        };
        assert_eq!(go(group(1, 2), None), ("projects".into(), 1, None));
        assert_eq!(go(group(2, 9), None), ("projects".into(), 1, None));
        assert_eq!(go(Move::Child, None).1, 2);
        assert_eq!(
            go(Move::Next, None).0,
            "projects projects/project:title:deck"
        );
        assert_eq!(
            go(Move::Next, None).0,
            "projects projects/project:title:site"
        );
        assert_eq!(go(Move::Child, None).1, 3);
        assert_eq!(go(Move::Next, Some("b")).2, Some("settled".into()));
        assert_eq!(go(Move::Previous, Some("b")).2, Some("b".into()));
        let first = Move::Thread { slot: 1u64.into() };
        assert_eq!(go(first, None).2, Some("b".into()));
        assert_eq!(go(Move::Parent, None).1, 2);
        assert_eq!(go(group(1, 1), None), ("all".into(), 1, None));
    }

    #[test]
    fn problems_name_the_group() {
        let mut groups = Template::Default.groups();
        groups[1].id = "all".into();
        assert!(problem(&groups).unwrap().contains("the id all"));
        assert!(
            problem(&ruled(RuleKind::Tag, " # "))
                .unwrap()
                .contains("needs a text")
        );
        assert!(
            problem(&ruled(RuleKind::Status, "x"))
                .unwrap()
                .contains("not a status")
        );
        let mut deep = ruled(RuleKind::All, "");
        for depth in 0..8 {
            let mut above = ruled(RuleKind::All, "");
            above[0].id = format!("g{depth}");
            above[0].groups = deep;
            deep = above;
        }
        assert!(problem(&deep).unwrap().contains("at most 8 tiers"));
        assert_eq!(problem(&deep[0].groups), None);
    }
}
