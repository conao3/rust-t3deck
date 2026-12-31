//! Keybindings: notation, key events, conflicts and the prefix chord.

use crate::number;
use async_graphql::{Enum, InputObject, SimpleObject};
use model::{Action, Chord, Command, Direction, Keymap, Modifiers, Stage, Target};
use serde::{Deserialize, Serialize};

leanfran::lean! {
    /// The verified keymap. The browser sends raw key events and `step` decides what they do.
    pub mod model;
    r#"
    /-! Emacs notation. -/

    /-- The modifier keys of a stroke. -/
    structure Modifiers where
      ctrl : Bool
      alt : Bool
      shift : Bool
      super : Bool
      deriving DecidableEq, Repr

    def noModifiers : Modifiers := ⟨false, false, false, false⟩

    def modifierChars (m : Modifiers) : List Char :=
      (if m.ctrl then ['C', '-'] else []) ++ (if m.alt then ['M', '-'] else [])
        ++ (if m.shift then ['S', '-'] else []) ++ (if m.super then ['s', '-'] else [])

    /-- The canonical notation, such as `C-M-`. -/
    def formatModifiers (m : Modifiers) : String := String.ofList (modifierChars m)

    /-- Adds the modifier that a letter names. A letter that is already set gives `none`. -/
    def addModifier (m : Modifiers) (c : Char) : Option Modifiers :=
      if c = 'C' && !m.ctrl then some { m with ctrl := true }
      else if c = 'M' && !m.alt then some { m with alt := true }
      else if c = 'S' && !m.shift then some { m with shift := true }
      else if c = 's' && !m.super then some { m with super := true }
      else none

    /-- Reads leading modifiers in any order and returns the rest of the text. -/
    def readModifiers (m : Modifiers) : List Char → Modifiers × List Char
      | c :: '-' :: rest =>
        match addModifier m c with
        | some next => readModifiers next rest
        | none => (m, c :: '-' :: rest)
      | text => (m, text)

    /-- Reads the modifiers of a digit binding. At least one is needed. -/
    def parseModifiers (text : String) : Option Modifiers :=
      match readModifiers noModifiers text.toList with
      | (m, []) => if m = noModifiers then none else some m
      | _ => none

    /-- A character key with modifiers, such as `C-x`. -/
    structure Chord where
      modifiers : Modifiers
      key : Char
      deriving DecidableEq, Repr

    /-- Printable ASCII without capitals, which Shift expresses, and without the slot digits. -/
    def isChordKey (c : Char) : Bool :=
      '!' ≤ c && c ≤ '~' && !('A' ≤ c && c ≤ 'Z') && !('1' ≤ c && c ≤ '9')

    /-- The slot digits as Shift types them on a US keyboard. -/
    def shiftedDigits : List Char := ['!', '@', '#', '$', '%', '^', '&', '*', '(']

    /-- A chord needs more than Shift, because it would take a typed character otherwise. A shifted
    digit is refused, because it names a slot. -/
    def isChord (chord : Chord) : Bool :=
      isChordKey chord.key && (chord.modifiers.ctrl || chord.modifiers.alt || chord.modifiers.super)
        && !(chord.modifiers.shift && shiftedDigits.contains chord.key)

    def formatChord (chord : Chord) : String :=
      String.ofList (modifierChars chord.modifiers ++ [chord.key])

    def parseChord (text : String) : Option Chord :=
      match readModifiers noModifiers text.toList with
      | (m, [c]) => if isChord ⟨m, c⟩ then some ⟨m, c⟩ else none
      | _ => none

    theorem readModifiers_modifierChars (m : Modifiers) (rest : List Char)
        (h : ∀ c tail, rest ≠ c :: '-' :: tail) :
        readModifiers noModifiers (modifierChars m ++ rest) = (m, rest) := by
      have stop (m : Modifiers) : readModifiers m rest = (m, rest) := by
        unfold readModifiers
        split
        . next c tail => exact absurd rfl (h c tail)
        . rfl
      obtain ⟨c, a, s, u⟩ := m
      cases c <;> cases a <;> cases s <;> cases u <;>
        simp [modifierChars, noModifiers, readModifiers, addModifier, stop]

    /-- Every set of modifiers is read back from its notation, and the empty set is refused. -/
    theorem parseModifiers_format (m : Modifiers) :
        parseModifiers (formatModifiers m) = if m = noModifiers then none else some m := by
      have h := readModifiers_modifierChars m [] (by simp)
      simp only [List.append_nil] at h
      simp [parseModifiers, formatModifiers, h]

    /-- Every chord is read back from its notation, and other characters are refused. -/
    theorem parseChord_format (chord : Chord) :
        parseChord (formatChord chord) = if isChord chord then some chord else none := by
      have h := readModifiers_modifierChars chord.modifiers [chord.key] (by simp)
      simp [parseChord, formatChord, h]

    /-- The notation names the modifiers in the order that Emacs prints them. -/
    theorem formatModifiers_order (m : Modifiers) :
        (formatModifiers m).toList.isSublist ['C', '-', 'M', '-', 'S', '-', 's', '-'] = true := by
      obtain ⟨c, a, s, u⟩ := m
      cases c <;> cases a <;> cases s <;> cases u <;> decide

    theorem addModifier_chars (m next : Modifiers) (c : Char) (h : addModifier m c = some next) :
        (modifierChars m ++ [c, '-']).Perm (modifierChars next) := by
      obtain ⟨x, a, s, u⟩ := m
      unfold addModifier at h
      split at h
      . next hc => simp at hc h; obtain ⟨rfl, rfl⟩ := hc; subst h; cases a <;> cases s <;> cases u <;> decide
      . split at h
        . next hc => simp at hc h; obtain ⟨rfl, rfl⟩ := hc; subst h; cases x <;> cases s <;> cases u <;> decide
        . split at h
          . next hc => simp at hc h; obtain ⟨rfl, rfl⟩ := hc; subst h; cases x <;> cases a <;> cases u <;> decide
          . split at h
            . next hc => simp at hc h; obtain ⟨rfl, rfl⟩ := hc; subst h; cases x <;> cases a <;> cases s <;> decide
            . simp at h

    theorem readModifiers_chars (m : Modifiers) (text : List Char) :
        (modifierChars m ++ text).Perm
          (modifierChars (readModifiers m text).1 ++ (readModifiers m text).2) := by
      fun_induction readModifiers m text with
      | case1 m c rest next h ih =>
        have step := (addModifier_chars m next c h).append_right rest
        simp only [List.append_assoc, List.cons_append, List.nil_append] at step
        exact step.trans ih
      | case2 => exact List.Perm.refl _
      | case3 => exact List.Perm.refl _

    /-- An accepted text names every modifier of the result exactly once and nothing else. -/
    theorem parseModifiers_perm (text : String) :
        (parseModifiers text).all (fun m => (formatModifiers m).toList.isPerm text.toList) = true := by
      have h := readModifiers_chars noModifiers text.toList
      unfold parseModifiers
      split
      . next m hm =>
        rw [hm] at h
        split
        . rfl
        . simp only [List.append_nil] at h
          simpa [formatModifiers, List.isPerm_iff, noModifiers, modifierChars] using h.symm
      . rfl

    /-! Key events. -/

    /-- A `keydown` event of a browser. -/
    structure KeyInput where
      code : String
      key : String
      modifiers : Modifiers
      altGraph : Bool
      deriving DecidableEq, Repr

    def digitValue (c : Char) : Option Nat :=
      if '0' ≤ c && c ≤ '9' then some (c.toNat - 48) else none

    /-- The digit of the physical key, which no layout and no modifier changes. -/
    def physicalDigit (code : String) : Option Nat :=
      match code.toList with
      | ['D', 'i', 'g', 'i', 't', c] => digitValue c
      | _ => none

    def typedDigit (key : String) (shift : Bool) : Option Nat :=
      match key.toList with
      | [c] =>
        match digitValue c with
        | some digit => some digit
        | none => if shift then (shiftedDigits.idxOf? c).map (. + 1) else none
      | _ => none

    /-- The physical key comes first. A virtual keyboard can leave `code` empty, and then the typed
    character counts. -/
    def digit (input : KeyInput) : Option Nat :=
      match physicalDigit input.code with
      | some digit => some digit
      | none => typedDigit input.key input.modifiers.shift

    /-- The slot that a digit key from 1 to 9 names. -/
    def slot (input : KeyInput) : Option Nat :=
      match digit input with
      | some (n + 1) => some (n + 1)
      | _ => none

    /-- The character of a chord: the typed one, or the physical letter when Option or another script
    typed something else. -/
    def chordKey (input : KeyInput) : Option Char :=
      let typed := match input.key.toList with
        | [c] => if isChordKey c.toLower then some c.toLower else none
        | _ => none
      match typed with
      | some c => some c
      | none =>
        match input.code.toList with
        | ['K', 'e', 'y', c] => if isChordKey c.toLower then some c.toLower else none
        | _ => none

    inductive Trigger where
      | digits
      | char (key : Char)
      deriving DecidableEq, Repr

    /-- What a binding reacts to: a digit row with modifiers, or one chord. -/
    structure Stroke where
      modifiers : Modifiers
      trigger : Trigger
      deriving DecidableEq, Repr

    /-- AltGr types characters, so it never starts a shortcut. -/
    def strokeOf (input : KeyInput) : Option Stroke :=
      if input.altGraph then none
      else if (slot input).isSome then some ⟨input.modifiers, .digits⟩
      else (chordKey input).map fun c => ⟨input.modifiers, .char c⟩

    /-! Keymaps. -/

    inductive Target where
      /-- A group column, counted from 1. -/
      | group (tier : Nat)
      /-- The thread column. -/
      | thread
      deriving DecidableEq, Repr

    inductive Direction where
      | next | previous | parent | child
      deriving DecidableEq, Repr

    inductive Command where
      | jump (target : Target)
      | leader
      | move (direction : Direction)
      deriving DecidableEq, Repr

    /-- `none` leaves a tier to the prefix chord. -/
    structure Keymap where
      tiers : List (Option Modifiers)
      leaf : Option Modifiers
      leader : Option Chord
      next : Option Chord
      previous : Option Chord
      parent : Option Chord
      child : Option Chord
      deriving DecidableEq, Repr

    structure Binding where
      command : Command
      stroke : Stroke
      deriving DecidableEq, Repr

    def digitBinding (target : Target) (modifiers : Option Modifiers) : List Binding :=
      match modifiers with
      | some m => [⟨.jump target, ⟨m, .digits⟩⟩]
      | none => []

    def chordBinding (command : Command) (chord : Option Chord) : List Binding :=
      match chord with
      | some c => [⟨command, ⟨c.modifiers, .char c.key⟩⟩]
      | none => []

    def tierBindings (tier : Nat) : List (Option Modifiers) → List Binding
      | [] => []
      | some m :: rest => ⟨.jump (.group tier), ⟨m, .digits⟩⟩ :: tierBindings (tier + 1) rest
      | none :: rest => tierBindings (tier + 1) rest

    def moveChord (keymap : Keymap) : Direction → Option Chord
      | .next => keymap.next
      | .previous => keymap.previous
      | .parent => keymap.parent
      | .child => keymap.child

    def directions : List Direction := [.next, .previous, .parent, .child]

    def bindings (keymap : Keymap) : List Binding :=
      tierBindings 1 keymap.tiers ++ digitBinding .thread keymap.leaf
        ++ chordBinding .leader keymap.leader
        ++ directions.flatMap fun direction => chordBinding (.move direction) (moveChord keymap direction)

    /-- Two commands on one stroke. -/
    structure Conflict where
      first : Command
      second : Command
      stroke : Stroke
      deriving DecidableEq, Repr

    /-- Every binding whose stroke occurs again, with the next binding of that stroke. -/
    def conflicts : List Binding → List Conflict
      | [] => []
      | b :: rest =>
        match rest.find? fun other => other.stroke = b.stroke with
        | some other => ⟨b.command, other.command, b.stroke⟩ :: conflicts rest
        | none => conflicts rest

    def lookup (table : List Binding) (stroke : Stroke) : Option Command :=
      (table.find? fun b => b.stroke = stroke).map fun b => b.command

    /-- A table has no conflict exactly when no stroke occurs twice. -/
    theorem conflicts_nil_iff (table : List Binding) :
        conflicts table = [] ↔ (table.map fun b => b.stroke).Nodup := by
      induction table with
      | nil => simp [conflicts]
      | cons b rest ih =>
        simp only [conflicts, List.map_cons, List.nodup_cons, ← ih]
        cases h : rest.find? fun other => other.stroke = b.stroke with
        | none =>
          simp only [List.find?_eq_none, decide_eq_true_eq] at h
          have : b.stroke ∉ rest.map fun b => b.stroke := by
            simpa only [List.mem_map, not_exists, not_and] using h
          simp [this]
        | some other =>
          have hs := List.find?_some h
          have hm := List.mem_of_find?_eq_some h
          simp only [decide_eq_true_eq] at hs
          have : b.stroke ∈ rest.map fun b => b.stroke := List.mem_map.2 ⟨other, hm, hs⟩
          simp [this]

    /-- Without conflicts every binding is reachable, whatever its position. -/
    theorem lookup_every_binding (table : List Binding) (h : conflicts table = []) :
        ∀ b ∈ table, lookup table b.stroke = some b.command := by
      rw [conflicts_nil_iff] at h
      induction table with
      | nil => simp
      | cons first rest ih =>
        simp only [List.map_cons, List.nodup_cons, List.mem_map, not_exists, not_and] at h
        intro b hb
        rcases List.mem_cons.1 hb with rfl | hb
        . simp [lookup]
        . have hne : first.stroke ≠ b.stroke := fun e => h.1 b hb e.symm
          have := ih h.2 b hb
          simpa [lookup, List.find?_cons, hne] using this

    /-- Only strokes of the table do something. -/
    theorem lookup_sound (table : List Binding) (stroke : Stroke) :
        (lookup table stroke).all (fun command => table.contains ⟨command, stroke⟩) = true := by
      unfold lookup
      cases h : table.find? fun b => b.stroke = stroke with
      | none => rfl
      | some b =>
        have hs := List.find?_some h
        have hm := List.mem_of_find?_eq_some h
        simp at hs
        subst hs
        simpa using hm

    /-! The prefix chord. -/

    inductive Stage where
      | idle
      /-- After the prefix chord: 1 to 9 names a group column and 0 the threads. -/
      | awaitingTier
      | awaitingSlot (target : Target)
      deriving DecidableEq, Repr

    inductive Action where
      /-- The key belongs to the page. -/
      | ignore
      | wait
      | cancel
      | select (target : Target) (slot : Nat)
      | move (direction : Direction)
      deriving DecidableEq, Repr

    def modifierKeys : List String :=
      ["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "NumLock", "Super", "Hyper", "OS",
        "Fn", "FnLock", "ScrollLock", "Symbol", "SymbolLock"]

    def isModifierKey (key : String) : Bool := modifierKeys.contains key

    def tierTarget (digit : Nat) : Target := if digit = 0 then .thread else .group digit

    /-- One `keydown`. Pressing a modifier alone changes nothing, so `C-x` can be released in any
    order. -/
    def step (keymap : Keymap) (stage : Stage) (input : KeyInput) : Stage × Action :=
      if isModifierKey input.key then (stage, .ignore)
      else
        match stage with
        | .idle =>
          match (strokeOf input).bind (lookup (bindings keymap)) with
          | some (.jump target) =>
            match slot input with
            | some slot => (.idle, .select target slot)
            | none => (.idle, .ignore)
          | some .leader => (.awaitingTier, .wait)
          | some (.move direction) => (.idle, .move direction)
          | none => (.idle, .ignore)
        | .awaitingTier =>
          match digit input with
          | some digit => (.awaitingSlot (tierTarget digit), .wait)
          | none => (.idle, .cancel)
        | .awaitingSlot target =>
          match slot input with
          | some slot => (.idle, .select target slot)
          | none => (.idle, .cancel)

    /-- The key of a digit on the physical number row. -/
    def digitInput (n : Fin 10) (key : String) (modifiers : Modifiers) : KeyInput :=
      ⟨String.ofList ['D', 'i', 'g', 'i', 't', Char.ofNat (48 + n.val)], key, modifiers, false⟩

    /-- The key of a character from a keyboard that reports no `code`. -/
    def charInput (c : Char) (modifiers : Modifiers) : KeyInput :=
      ⟨"", String.ofList [c], modifiers, false⟩

    /-- The layout, Shift and Option change the typed character but not the digit. -/
    theorem digit_physical (n : Fin 10) (key : String) (modifiers : Modifiers) :
        digit (digitInput n key modifiers) = some n.val := by
      have h : physicalDigit (digitInput n key modifiers).code = some n.val := by
        simp only [physicalDigit, digitInput, String.toList_ofList]
        revert n; decide
      simp [digit, h]

    /-- Without a `code`, both the digit and its shifted US character name the slot. -/
    theorem digit_typed (n : Fin 9) (modifiers : Modifiers) :
        digit (charInput (Char.ofNat (49 + n.val)) modifiers) = some (n.val + 1)
          ∧ digit (charInput (shiftedDigits.getD n.val ' ') modifiers)
            = if modifiers.shift then some (n.val + 1) else none := by
      have empty : physicalDigit "" = none := by decide
      obtain ⟨c, a, s, u⟩ := modifiers
      simp only [digit, charInput, empty, typedDigit, String.toList_ofList]
      cases c <;> cases a <;> cases s <;> cases u <;> revert n <;> decide

    /-- Escape always ends a sequence and is left to the page otherwise. -/
    theorem escape_resets (keymap : Keymap) (stage : Stage) (modifiers : Modifiers) (altGraph : Bool) :
        step keymap stage ⟨"Escape", "Escape", modifiers, altGraph⟩
          = (.idle, if stage = .idle then .ignore else .cancel) := by
      have hk : isModifierKey "Escape" = false := by decide
      have hd : digit ⟨"Escape", "Escape", modifiers, altGraph⟩ = none := by
        have p : physicalDigit "Escape" = none := by decide
        have t : "Escape".toList = ['E', 's', 'c', 'a', 'p', 'e'] := by decide
        simp [digit, p, typedDigit, t]
      have hc : chordKey ⟨"Escape", "Escape", modifiers, altGraph⟩ = none := by
        have t : "Escape".toList = ['E', 's', 'c', 'a', 'p', 'e'] := by decide
        simp [chordKey, t]
      cases stage <;> simp [step, hk, hd, slot, strokeOf, hc]

    def remaining : Stage → Nat
      | .idle => 0
      | .awaitingSlot _ => 1
      | .awaitingTier => 2

    /-- A started sequence ends after at most two more keys, whatever they are. -/
    theorem sequence_ends (keymap : Keymap) (stage : Stage) (input : KeyInput) :
        remaining (step keymap stage input).1 < remaining stage
          ∨ stage = .idle ∨ isModifierKey input.key = true := by
      by_cases hk : isModifierKey input.key = true
      . simp [hk]
      . cases stage with
        | idle => simp
        | awaitingTier => left; simp only [step, hk]; cases digit input <;> simp [remaining]
        | awaitingSlot target => left; simp only [step, hk]; cases slot input <;> simp [remaining]

    def run (keymap : Keymap) (stage : Stage) : List KeyInput → List Action
      | [] => []
      | input :: rest =>
        let (next, action) := step keymap stage input
        action :: run keymap next rest

    theorem char_not_modifierKey (c : Char) : isModifierKey (String.ofList [c]) = false := by
      have h : ∀ k ∈ modifierKeys, k.toList.length ≠ 1 := by decide
      simp only [isModifierKey, List.contains_eq_mem, decide_eq_false_iff_not]
      intro hm
      exact h _ hm (by simp)

    theorem slot_digitInput (n : Fin 9) (key : String) (modifiers : Modifiers) :
        slot (digitInput n.succ key modifiers) = some (n.val + 1) := by
      simp [slot, digit_physical]

    theorem chordKey_cases (c : Char) (hc : isChordKey c = true) :
        c.toLower = c ∧ (digitValue c = some 0 ∨ digitValue c = none) := by
      have small : ∀ n : Fin 127, isChordKey (Char.ofNat n.val) = true →
          (Char.ofNat n.val).toLower = Char.ofNat n.val
            ∧ (digitValue (Char.ofNat n.val) = some 0 ∨ digitValue (Char.ofNat n.val) = none) := by
        decide
      have bound : c.toNat < 127 := by
        simp only [isChordKey, Bool.and_eq_true, decide_eq_true_eq] at hc
        have := hc.1.1.2
        rw [Char.le_def, UInt32.le_iff_toNat_le] at this
        exact Nat.lt_succ_of_le this
      have hn := small ⟨c.toNat, bound⟩
      simp only [Char.ofNat_toNat] at hn
      exact hn hc

    /-- A chord is accepted exactly when pressing its character is recognized as that chord and when
    it holds more than Shift. -/
    theorem isChord_iff_recognized (chord : Chord) :
        isChord chord
          = (decide (strokeOf (charInput chord.key chord.modifiers)
                = some ⟨chord.modifiers, .char chord.key⟩)
              && (chord.modifiers.ctrl || chord.modifiers.alt || chord.modifiers.super)) := by
      obtain ⟨m, c⟩ := chord
      have empty : physicalDigit "" = none := by decide
      have noCode : "".toList = [] := by decide
      cases hc : isChordKey c with
      | false =>
        have : chordKey (charInput c m) ≠ some c := by
          simp only [chordKey, charInput, String.toList_ofList, noCode]
          by_cases hl : isChordKey c.toLower = true
          . simp only [hl, ite_true]
            intro e
            simp only [Option.some.injEq] at e
            rw [e, hc] at hl
            simp at hl
          . simp [hl]
        have hs : strokeOf (charInput c m) ≠ some ⟨m, .char c⟩ := by
          unfold strokeOf
          split
          . simp
          . split
            . simp
            . intro e
              simp only [Option.map_eq_some_iff, Stroke.mk.injEq, Trigger.char.injEq] at e
              obtain ⟨d, hd, -, rfl⟩ := e
              exact this hd
        simp [isChord, hc, hs]
      | true =>
        obtain ⟨lower, value⟩ := chordKey_cases c hc
        have hk : chordKey (charInput c m) = some c := by simp [chordKey, charInput, lower, hc]
        have hslot : (slot (charInput c m)).isSome = (m.shift && shiftedDigits.contains c) := by
          rcases value with value | value
          . have : c ∉ shiftedDigits := by
              have all : ∀ d ∈ shiftedDigits, digitValue d ≠ some 0 := by decide
              exact fun h => all c h value
            simp [slot, digit, charInput, empty, typedDigit, value, this]
          . cases shift : m.shift with
            | false => simp [slot, digit, charInput, empty, typedDigit, value, shift]
            | true =>
              cases h : List.idxOf? c shiftedDigits with
              | none =>
                have := List.idxOf?_eq_none_iff.1 h
                simp [slot, digit, charInput, empty, typedDigit, value, shift, h, this]
              | some index =>
                have : c ∈ shiftedDigits := by
                  by_cases hm : c ∈ shiftedDigits
                  . exact hm
                  . simp [List.idxOf?_eq_none_iff.2 hm] at h
                simp [slot, digit, charInput, empty, typedDigit, value, shift, h, this]
        have hs : decide (strokeOf (charInput c m) = some ⟨m, .char c⟩)
            = !(m.shift && shiftedDigits.contains c) := by
          unfold strokeOf
          rw [hslot, hk]
          cases h : m.shift && shiftedDigits.contains c <;> simp [charInput]
        rw [hs]
        simp only [isChord, hc, Bool.true_and]
        exact Bool.and_comm _ _

    theorem strokeOf_charInput (chord : Chord) (h : isChord chord = true) :
        strokeOf (charInput chord.key chord.modifiers) = some ⟨chord.modifiers, .char chord.key⟩ := by
      rw [isChord_iff_recognized, Bool.and_eq_true, decide_eq_true_eq] at h
      exact h.1

    /-- With a table free of conflicts, the prefix chord and two digits reach every slot of every
    column, also those without a modifier of their own. -/
    theorem prefix_dispatch (keymap : Keymap) (tier : Fin 10) (n : Fin 9) (modifiers : Modifiers)
        (hk : keymap.leader.all isChord = true) (hc : conflicts (bindings keymap) = []) :
        keymap.leader.all (fun chord =>
          run keymap .idle [charInput chord.key chord.modifiers, digitInput tier "" modifiers,
              digitInput n.succ "" modifiers]
            = [.wait, .wait, .select (tierTarget tier.val) (n.val + 1)]) = true := by
      cases hl : keymap.leader with
      | none => rfl
      | some chord =>
        simp only [hl, Option.all_some] at hk
        simp only [Option.all_some, decide_eq_true_eq]
        have hm : (⟨.leader, ⟨chord.modifiers, .char chord.key⟩⟩ : Binding) ∈ bindings keymap := by
          simp [bindings, hl, chordBinding]
        have hb := lookup_every_binding _ hc _ hm
        have empty : isModifierKey "" = false := by decide
        have h1 : step keymap .idle (charInput chord.key chord.modifiers) = (.awaitingTier, .wait) := by
          simp only [step, strokeOf_charInput chord hk, Option.bind_some, hb]
          simp only [charInput, char_not_modifierKey, Bool.false_eq_true, ite_false]
        have h2 : step keymap .awaitingTier (digitInput tier "" modifiers)
            = (.awaitingSlot (tierTarget tier.val), .wait) := by
          simp [step, digit_physical, show (digitInput tier "" modifiers).key = "" from rfl, empty]
        have h3 : step keymap (.awaitingSlot (tierTarget tier.val)) (digitInput n.succ "" modifiers)
            = (.idle, .select (tierTarget tier.val) (n.val + 1)) := by
          simp only [step, slot_digitInput]
          simp [show (digitInput n.succ "" modifiers).key = "" from rfl, empty]
        simp only [run, h1, h2, h3]

    /-- The movement chords do what they are named after. -/
    theorem move_dispatch (keymap : Keymap) (direction : Direction)
        (hk : (moveChord keymap direction).all isChord = true)
        (hc : conflicts (bindings keymap) = []) :
        (moveChord keymap direction).all (fun chord =>
          step keymap .idle (charInput chord.key chord.modifiers) = (.idle, .move direction)) = true := by
      cases hl : moveChord keymap direction with
      | none => rfl
      | some chord =>
        simp only [hl, Option.all_some] at hk
        simp only [Option.all_some, decide_eq_true_eq]
        have hm : (⟨.move direction, ⟨chord.modifiers, .char chord.key⟩⟩ : Binding)
            ∈ bindings keymap := by
          have hd : direction ∈ directions := by cases direction <;> decide
          simp only [bindings, List.mem_append, List.mem_flatMap]
          exact Or.inr ⟨direction, hd, by simp [hl, chordBinding]⟩
        have hb := lookup_every_binding _ hc _ hm
        simp only [step, strokeOf_charInput chord hk, Option.bind_some, hb]
        simp only [charInput, char_not_modifierKey, Bool.false_eq_true, ite_false]

    theorem tierBindings_mem (tiers : List (Option Modifiers)) (start index : Nat) (m : Modifiers)
        (h : tiers[index]? = some (some m)) :
        (⟨.jump (.group (start + index)), ⟨m, .digits⟩⟩ : Binding) ∈ tierBindings start tiers := by
      induction tiers generalizing start index with
      | nil => simp at h
      | cons first rest ih =>
        cases index with
        | zero => simp at h; subst h; simp [tierBindings]
        | succ index =>
          have := ih (start + 1) index (by simpa using h)
          rw [show start + 1 + index = start + (index + 1) by omega] at this
          cases first <;> simp [tierBindings, this]

    theorem jump_dispatch (keymap : Keymap) (target : Target) (m : Modifiers) (n : Fin 9)
        (hm : (⟨.jump target, ⟨m, .digits⟩⟩ : Binding) ∈ bindings keymap)
        (hc : conflicts (bindings keymap) = []) :
        step keymap .idle (digitInput n.succ "" m) = (.idle, .select target (n.val + 1)) := by
      have hb := lookup_every_binding _ hc _ hm
      have empty : isModifierKey "" = false := by decide
      have hs : strokeOf (digitInput n.succ "" m) = some ⟨m, .digits⟩ := by
        simp [strokeOf, slot_digitInput, show (digitInput n.succ "" m).altGraph = false from rfl,
          show (digitInput n.succ "" m).modifiers = m from rfl]
      simp only [step, hs, Option.bind_some, hb, slot_digitInput]
      simp [show (digitInput n.succ "" m).key = "" from rfl, empty]

    /-- A tier with modifiers of its own selects the slot at once, on every layout. -/
    theorem direct_dispatch (keymap : Keymap) (index : Fin 8) (n : Fin 9)
        (hc : conflicts (bindings keymap) = []) :
        (keymap.tiers.getD index.val none).all (fun m =>
          step keymap .idle (digitInput n.succ "" m)
            = (.idle, .select (.group (index.val + 1)) (n.val + 1))) = true := by
      cases h : keymap.tiers.getD index.val none with
      | none => rfl
      | some m =>
        have hi : keymap.tiers[index.val]? = some (some m) := by
          rw [List.getD_eq_getElem?_getD] at h
          cases ht : keymap.tiers[index.val]? with
          | none => simp [ht] at h
          | some tier => simp [ht] at h; rw [h]
        simp only [Option.all_some, decide_eq_true_eq]
        refine jump_dispatch keymap _ m n ?_ hc
        have := tierBindings_mem keymap.tiers 1 index.val m hi
        rw [Nat.add_comm] at this
        simp [bindings, this]

    /-- The same for the thread column. -/
    theorem thread_dispatch (keymap : Keymap) (n : Fin 9) (hc : conflicts (bindings keymap) = []) :
        keymap.leaf.all (fun m =>
          step keymap .idle (digitInput n.succ "" m) = (.idle, .select .thread (n.val + 1))) = true := by
      cases h : keymap.leaf with
      | none => rfl
      | some m =>
        simp only [Option.all_some, decide_eq_true_eq]
        exact jump_dispatch keymap _ m n (by simp [bindings, h, digitBinding]) hc

    def commands (tiers : Nat) : List Command :=
      (List.range tiers).map (fun index => .jump (.group (index + 1)))
        ++ [.jump .thread, .leader] ++ directions.map .move

    theorem tierBindings_commands (tiers : List (Option Modifiers)) (start : Nat) :
        ((tierBindings (start + 1) tiers).map fun b => b.command).Sublist
          ((List.range' start tiers.length).map fun index => .jump (.group (index + 1))) := by
      induction tiers generalizing start with
      | nil => simp [tierBindings]
      | cons first rest ih =>
        cases first with
        | none => simpa [tierBindings, List.range'_succ] using (ih (start + 1)).cons _
        | some m => simpa [tierBindings, List.range'_succ] using ih (start + 1)

    /-- Every command has at most one binding, and the table lists them from the first tier down. -/
    theorem bindings_commands (keymap : Keymap) :
        (((bindings keymap).map fun b => b.command).isSublist (commands keymap.tiers.length)) = true := by
      rw [List.isSublist_iff_sublist]
      have chord (command : Command) (c : Option Chord) :
          ((chordBinding command c).map fun b => b.command).Sublist [command] := by
        cases c <;> simp [chordBinding]
      have leaf : ((digitBinding .thread keymap.leaf).map fun b => b.command).Sublist [.jump .thread] := by
        cases keymap.leaf <;> simp [digitBinding]
      have tiers := tierBindings_commands keymap.tiers 0
      rw [← List.range_eq_range'] at tiers
      have moves := (chord (.move .next) keymap.next).append
        ((chord (.move .previous) keymap.previous).append
          ((chord (.move .parent) keymap.parent).append (chord (.move .child) keymap.child)))
      have all := ((tiers.append leaf).append (chord .leader keymap.leader)).append moves
      simpa [bindings, commands, directions, moveChord] using all

    /-! Presets. -/

    inductive Os where
      | linux | macos | windows
      deriving DecidableEq, Repr

    def ctrl : Modifiers := ⟨true, false, false, false⟩
    def alt : Modifiers := ⟨false, true, false, false⟩
    def ctrlAlt : Modifiers := ⟨true, true, false, false⟩
    def ctrlShift : Modifiers := ⟨true, false, true, false⟩
    def altShift : Modifiers := ⟨false, true, true, false⟩
    def ctrlAltShift : Modifiers := ⟨true, true, true, false⟩
    def ctrlSuper : Modifiers := ⟨true, false, false, true⟩

    /-- Windows reports AltGr as Ctrl and Alt, so its preset leaves `C-M-` alone. macOS takes
    screenshots with Shift and Command, and Linux desktops use Super. -/
    def preset (os : Os) : Keymap :=
      let moves := if os = .windows then altShift else ctrlAlt
      { tiers := match os with
          | .linux => [some alt, some ctrlAlt, some altShift, some ctrlShift, some ctrlAltShift]
          | .macos => [some alt, some ctrlAlt, some ctrlSuper, some altShift, some ctrlShift]
          | .windows => [some alt, some altShift, some ctrlShift, none, none]
        leaf := some ctrl
        leader := some ⟨ctrl, 'x'⟩
        next := some ⟨moves, 'n'⟩
        previous := some ⟨moves, 'p'⟩
        parent := some ⟨moves, 'b'⟩
        child := some ⟨moves, 'f'⟩ }

    /-- The dispatch theorems apply to every preset. -/
    theorem preset_usable (os : Os) :
        conflicts (bindings (preset os)) = [] ∧ (preset os).leader.all isChord = true
          ∧ ∀ direction ∈ directions, (moveChord (preset os) direction).all isChord = true := by
      cases os <;> decide
    "#
}

/// The number of group columns that the sidebar can show.
pub const TIERS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::Linux, Os::Macos, Os::Windows];

    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else {
            Os::Linux
        }
    }

    /// Modifiers that the system takes before a window sees them.
    pub fn notes(self) -> Vec<&'static str> {
        match self {
            Os::Linux => vec![
                "Desktops usually keep s- (Super) for themselves.",
                "H- (Hyper) never reaches a web page.",
            ],
            Os::Macos => vec![
                "s- is Command. Shift and Command with 3, 4 or 5 takes a screenshot.",
                "M- is Option. C- with a digit can switch desktops when Mission Control uses it.",
                "H- (Hyper) never reaches a web page.",
            ],
            Os::Windows => vec![
                "s- is the Windows key, which the taskbar uses with digits.",
                "AltGr arrives as Ctrl and Alt, so C-M- can block characters of some layouts.",
                "H- (Hyper) never reaches a web page.",
            ],
        }
    }
}

/// Keybindings in Emacs notation. An empty text leaves a command to the prefix chord, or unbound.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, InputObject, Serialize, Deserialize)]
#[graphql(input_name = "KeybindingsInput")]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Keybindings {
    /// The preset that these bindings started from
    pub os: Os,
    /// Modifiers of the group columns, from tier 1
    pub tiers: Vec<String>,
    /// Modifiers of the thread column
    pub leaf: String,
    pub prefix: String,
    pub next: String,
    pub previous: String,
    pub parent: String,
    pub child: String,
}

impl Keybindings {
    pub fn preset(os: Os) -> Self {
        let keymap = model::preset(match os {
            Os::Linux => model::Os::Linux,
            Os::Macos => model::Os::Macos,
            Os::Windows => model::Os::Windows,
        });
        Self::from_keymap(os, &keymap)
    }

    fn from_keymap(os: Os, keymap: &Keymap) -> Self {
        let chord = |chord: &Option<Chord>| chord.clone().map_or(String::new(), format_chord);
        Self {
            os,
            tiers: keymap.tiers.iter().map(format_modifiers).collect(),
            leaf: format_modifiers(&keymap.leaf),
            prefix: chord(&keymap.leader),
            next: chord(&keymap.next),
            previous: chord(&keymap.previous),
            parent: chord(&keymap.parent),
            child: chord(&keymap.child),
        }
    }

    /// Reads the notation. The error lists every text that is not valid.
    pub fn keymap(&self) -> Result<Keymap, Vec<String>> {
        let mut problems = Vec::new();
        if self.tiers.len() > TIERS {
            problems.push(format!("There are at most {TIERS} group tiers."));
        }
        let mut modifiers = |name: String, text: &str| {
            let text = text.trim();
            let parsed = model::parse_modifiers(text);
            if parsed.is_none() && !text.is_empty() {
                problems.push(format!("{name}: {text} is not a modifier such as C-M-."));
            }
            parsed
        };
        let tiers = self.tiers.iter().enumerate();
        let tiers = tiers
            .map(|(index, text)| modifiers(format!("Tier {}", index + 1), text))
            .collect();
        let leaf = modifiers("Threads".to_string(), &self.leaf);
        let mut chord = |name: &str, text: &str| {
            let text = text.trim();
            let parsed = model::parse_chord(text);
            if parsed.is_none() && !text.is_empty() {
                problems.push(format!(
                    "{name}: {text} is not a chord such as C-x. It needs C-, M- or s-, and a key \
                     that is not a digit from 1 to 9."
                ));
            }
            parsed
        };
        let keymap = Keymap {
            tiers,
            leaf,
            leader: chord("Prefix", &self.prefix),
            next: chord("Next", &self.next),
            previous: chord("Previous", &self.previous),
            parent: chord("Parent column", &self.parent),
            child: chord("Child column", &self.child),
        };
        if problems.is_empty() {
            Ok(keymap)
        } else {
            Err(problems)
        }
    }

    pub fn check(&self) -> KeybindingsCheck {
        match self.keymap() {
            Ok(keymap) => KeybindingsCheck {
                problems: Vec::new(),
                conflicts: model::conflicts(model::bindings(keymap))
                    .into_iter()
                    .map(KeyConflict::from)
                    .collect(),
            },
            Err(problems) => KeybindingsCheck {
                problems,
                conflicts: Vec::new(),
            },
        }
    }

    /// The same bindings in canonical notation, or why they cannot be used.
    pub fn validated(&self) -> Result<Self, Vec<String>> {
        let keymap = self.keymap()?;
        let conflicts = self.check().conflicts;
        if conflicts.is_empty() {
            Ok(Self::from_keymap(self.os, &keymap))
        } else {
            Err(conflicts.iter().map(KeyConflict::message).collect())
        }
    }

    /// What the interceptor of the pages compares key events with.
    pub fn shortcuts(&self) -> Shortcuts {
        let given = |texts: &[&String]| {
            let texts = texts.iter().filter(|text| !text.is_empty());
            texts.map(|text| text.to_string()).collect()
        };
        let digits: Vec<&String> = self.tiers.iter().chain([&self.leaf]).collect();
        Shortcuts {
            digits: given(&digits),
            prefix: (!self.prefix.is_empty()).then(|| self.prefix.clone()),
            moves: given(&[&self.next, &self.previous, &self.parent, &self.child]),
        }
    }
}

fn format_modifiers(modifiers: &Option<Modifiers>) -> String {
    let format = |modifiers| model::format_modifiers(modifiers);
    modifiers.clone().map_or(String::new(), format)
}

fn format_chord(chord: Chord) -> String {
    model::format_chord(chord)
}

/// The key events that the pages hand to the deck. Every other key stays with T3 Code.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, Serialize)]
pub struct Shortcuts {
    /// Modifiers that select a slot with a digit from 1 to 9
    pub digits: Vec<String>,
    pub prefix: Option<String>,
    /// Chords that move the active column or its selection
    pub moves: Vec<String>,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct KeybindingsCheck {
    /// Texts that are not valid notation
    pub problems: Vec<String>,
    pub conflicts: Vec<KeyConflict>,
}

/// Two commands on one key.
#[derive(Debug, Clone, SimpleObject)]
pub struct KeyConflict {
    pub stroke: String,
    pub first: String,
    pub second: String,
}

impl KeyConflict {
    fn message(&self) -> String {
        format!(
            "{} is bound to {} and {}.",
            self.stroke, self.first, self.second
        )
    }
}

impl From<model::Conflict> for KeyConflict {
    fn from(conflict: model::Conflict) -> Self {
        let model::Stroke { modifiers, trigger } = conflict.stroke;
        Self {
            stroke: match trigger {
                model::Trigger::Digits => format!("{}1..9", model::format_modifiers(modifiers)),
                model::Trigger::Char { key } => format_chord(Chord { modifiers, key }),
            },
            first: command_name(&conflict.first),
            second: command_name(&conflict.second),
        }
    }
}

fn target_name(target: &Target) -> String {
    match target {
        Target::Group { tier } => format!("tier {tier}"),
        Target::Thread => "threads".to_string(),
    }
}

fn command_name(command: &Command) -> String {
    match command {
        Command::Jump { target } => target_name(target),
        Command::Leader => "the prefix".to_string(),
        Command::Move { direction } => match direction {
            Direction::Next => "next",
            Direction::Previous => "previous",
            Direction::Parent => "parent column",
            Direction::Child => "child column",
        }
        .to_string(),
    }
}

/// A `keydown` event.
#[derive(Debug, Clone, Default, InputObject)]
pub struct KeyInput {
    pub code: String,
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub alt_graph: bool,
}

impl KeyInput {
    fn model(&self) -> model::KeyInput {
        model::KeyInput {
            code: self.code.clone(),
            key: self.key.clone(),
            modifiers: Modifiers {
                ctrl: self.ctrl,
                alt: self.alt,
                shift: self.shift,
                super_: self.meta,
            },
            alt_graph: self.alt_graph,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum Awaiting {
    Idle,
    Tier,
    Slot,
}

/// How far a prefix sequence is. `tier` counts from 1, and 0 stands for the thread column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, SimpleObject, InputObject)]
#[graphql(input_name = "KeyStageInput")]
pub struct KeyStage {
    pub awaiting: Awaiting,
    pub tier: u32,
}

impl KeyStage {
    pub const IDLE: Self = Self {
        awaiting: Awaiting::Idle,
        tier: 0,
    };

    fn model(self) -> Stage {
        match self.awaiting {
            Awaiting::Idle => Stage::Idle,
            Awaiting::Tier => Stage::AwaitingTier,
            Awaiting::Slot => Stage::AwaitingSlot {
                target: model::tier_target(u64::from(self.tier).into()),
            },
        }
    }
}

impl From<Stage> for KeyStage {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Idle => Self::IDLE,
            Stage::AwaitingTier => Self {
                awaiting: Awaiting::Tier,
                tier: 0,
            },
            Stage::AwaitingSlot { target } => Self {
                awaiting: Awaiting::Slot,
                tier: match target {
                    Target::Group { tier } => number(tier),
                    Target::Thread => 0,
                },
            },
        }
    }
}

/// What a key does.
#[derive(Debug, Clone, SimpleObject)]
pub struct KeyResolution {
    /// The key in Emacs notation
    pub notation: String,
    /// The action in words
    pub action: String,
    /// Whether T3 Code gets the key
    pub ignored: bool,
    pub stage: KeyStage,
}

/// Resolves one key. The result says it in words, and the action is for the caller to run.
pub fn press(keymap: Keymap, stage: KeyStage, input: &KeyInput) -> (Action, KeyResolution) {
    let (next, action) = model::step(keymap, stage.model(), input.model());
    let words = match &action {
        Action::Ignore => "Left to T3 Code".to_string(),
        Action::Wait => match &next {
            Stage::AwaitingSlot { target } => {
                format!("Waiting for a slot of {}", target_name(target))
            }
            _ => "Waiting for a tier, or 0 for threads".to_string(),
        },
        Action::Cancel => "Prefix canceled".to_string(),
        Action::Select { target, slot } => format!("Select slot {slot} of {}", target_name(target)),
        Action::Move { direction } => format!(
            "Move to the {}",
            match direction {
                Direction::Next => "next item",
                Direction::Previous => "previous item",
                Direction::Parent => "parent column",
                Direction::Child => "child column",
            }
        ),
    };
    let resolution = KeyResolution {
        notation: notation(input),
        action: words,
        ignored: action == Action::Ignore,
        stage: next.into(),
    };
    (action, resolution)
}

/// The key in Emacs notation. Keys without a character use the name of the browser, as in `<Tab>`.
fn notation(input: &KeyInput) -> String {
    let event = input.model();
    if model::is_modifier_key(&input.key) {
        return format!("<{}>", input.key);
    }
    let key = match (model::digit(event.clone()), model::chord_key(event.clone())) {
        (Some(digit), _) => digit.to_string(),
        (None, Some(key)) => key.to_string(),
        (None, None) if input.key.is_empty() => format!("<{}>", input.code),
        (None, None) => format!("<{}>", input.key),
    };
    model::format_modifiers(event.modifiers) + &key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: &str, key: &str, modifiers: &str) -> KeyInput {
        KeyInput {
            code: code.into(),
            key: key.into(),
            ctrl: modifiers.contains("C-"),
            alt: modifiers.contains("M-"),
            shift: modifiers.contains("S-"),
            meta: modifiers.contains("s-"),
            alt_graph: false,
        }
    }

    fn actions(bindings: &Keybindings, keys: &[KeyInput]) -> Vec<String> {
        let mut stage = KeyStage::IDLE;
        keys.iter()
            .map(|key| {
                let (_, resolution) = press(bindings.keymap().unwrap(), stage, key);
                stage = resolution.stage;
                format!("{}: {}", resolution.notation, resolution.action)
            })
            .collect()
    }

    #[test]
    fn presets_are_valid_and_read_back() {
        for os in Os::ALL {
            let preset = Keybindings::preset(os);
            assert_eq!(preset.validated().unwrap(), preset);
            assert_eq!(preset.tiers[0], "M-");
            assert_eq!(preset.leaf, "C-");
            assert_eq!(preset.prefix, "C-x");
        }
        let windows = Keybindings::preset(Os::Windows);
        assert!(!windows.shortcuts().digits.contains(&"C-M-".to_string()));
    }

    #[test]
    fn the_physical_digit_wins_and_the_character_is_the_fallback() {
        let linux = Keybindings::preset(Os::Linux);
        for (event, expected) in [
            (key("Digit1", "¡", "M-"), "M-1: Select slot 1 of tier 1"),
            (key("Digit2", "é", "C-"), "C-2: Select slot 2 of threads"),
            (key("", "3", "C-M-"), "C-M-3: Select slot 3 of tier 2"),
            (key("", "$", "M-S-"), "M-S-4: Select slot 4 of tier 3"),
            (
                key("Unidentified", "9", "C-"),
                "C-9: Select slot 9 of threads",
            ),
            (key("Digit0", "0", "C-"), "C-0: Left to T3 Code"),
            (key("KeyC", "c", "C-"), "C-c: Left to T3 Code"),
            (key("KeyN", "ñ", "C-M-"), "C-M-n: Move to the next item"),
            (key("", "Tab", "C-"), "C-<Tab>: Left to T3 Code"),
        ] {
            assert_eq!(actions(&linux, &[event]), [expected]);
        }
        let mut alt_graph = key("Digit1", "1", "C-M-");
        alt_graph.alt_graph = true;
        assert_eq!(actions(&linux, &[alt_graph]), ["C-M-1: Left to T3 Code"]);
    }

    #[test]
    fn a_prefix_sequence_reaches_tiers_without_modifiers() {
        let windows = Keybindings::preset(Os::Windows);
        let prefix = key("KeyX", "x", "C-");
        assert_eq!(
            actions(
                &windows,
                &[
                    prefix.clone(),
                    key("ControlLeft", "Control", "C-"),
                    key("Digit5", "5", ""),
                    key("Digit3", "3", ""),
                ]
            ),
            [
                "C-x: Waiting for a tier, or 0 for threads",
                "<Control>: Left to T3 Code",
                "5: Waiting for a slot of tier 5",
                "3: Select slot 3 of tier 5",
            ]
        );
        assert_eq!(
            actions(
                &windows,
                &[prefix.clone(), key("Digit0", "0", ""), key("KeyQ", "q", "")]
            )[1..],
            ["0: Waiting for a slot of threads", "q: Prefix canceled"]
        );
        assert_eq!(
            actions(&windows, &[prefix, key("Escape", "Escape", "")])[1],
            "<Escape>: Prefix canceled"
        );
    }

    #[test]
    fn wrong_notation_and_conflicts_are_reported() {
        let mut bindings = Keybindings::preset(Os::Linux);
        bindings.tiers[1] = "M-C-".into();
        assert_eq!(bindings.validated().unwrap().tiers[1], "C-M-");
        bindings.tiers[1] = "M-".into();
        bindings.next = "C-x".into();
        assert_eq!(
            bindings.validated().unwrap_err(),
            [
                "M-1..9 is bound to tier 1 and tier 2.",
                "C-x is bound to the prefix and next."
            ]
        );
        bindings.leaf = "X-".into();
        bindings.prefix = "x".into();
        assert_eq!(bindings.validated().unwrap_err().len(), 2);
    }
}
