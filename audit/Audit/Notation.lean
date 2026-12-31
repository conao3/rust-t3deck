import Audit.KeyInputs

#assay model.formatModifiers using model.parseModifiers_format
#assay model.modifierChars using model.parseModifiers_format model.formatModifiers_order model.parseChord_format
#assay model.addModifier using model.parseModifiers_format model.parseModifiers_perm model.parseChord_format
#assay model.readModifiers using model.parseModifiers_format model.parseChord_format
#assay model.parseModifiers using model.parseModifiers_format
#assay model.formatChord using model.parseChord_format
#assay model.parseChord using model.parseChord_format
