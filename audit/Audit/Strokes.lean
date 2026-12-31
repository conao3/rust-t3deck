import Audit.KeyInputs

#assay model.isChord using model.isChord_iff_recognized
#assay model.strokeOf using model.isChord_iff_recognized model.direct_dispatch
#assay model.digit using model.digit_physical model.digit_typed
#assay model.physicalDigit using model.digit_physical
#assay model.typedDigit using model.digit_typed
#assay model.slot using model.direct_dispatch
#assay model.chordKey using model.isChord_iff_recognized
