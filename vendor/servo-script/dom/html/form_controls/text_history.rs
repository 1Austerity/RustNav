/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: lo que hace falta para deshacer y rehacer en un campo de texto. Se guarda
//! qué trozo se quitó y cuál se puso, no el texto entero.

use malloc_size_of_derive::MallocSizeOf;

use crate::dom::html::form_controls::text_input::SelectionDirection;

/// Cuántos pasos se recuerdan, y cuánto texto entre todos.
const MOST_EDITS: usize = 300;
const MOST_TEXT: usize = 4 * 1024 * 1024;

/// Cómo se hizo un cambio: los del mismo tipo que van seguidos se deshacen juntos.
#[derive(Clone, Copy, Debug, MallocSizeOf, PartialEq)]
pub(crate) enum EditKind {
    Typing,
    DeletingBackward,
    DeletingForward,
    Composition,
    Other,
}

/// La selección, en bytes desde el principio del texto.
#[derive(Clone, Copy, Debug, MallocSizeOf, PartialEq)]
pub(crate) struct SavedSelection {
    pub start: usize,
    pub end: usize,
    pub direction: SelectionDirection,
}

#[derive(Clone, Debug, MallocSizeOf, PartialEq)]
pub(crate) struct TextEdit {
    /// Dónde empieza el cambio, en bytes desde el principio del texto.
    pub start: usize,
    pub removed: String,
    pub inserted: String,
    pub kind: EditKind,
    pub selection_before: SavedSelection,
}

impl TextEdit {
    fn size(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    /// Junta con este el cambio que le sigue, si para el usuario son el mismo.
    fn absorb(&mut self, next: &TextEdit) -> bool {
        // Cada paso de una composición sustituye al anterior, y el último es el texto definitivo.
        if self.kind == EditKind::Composition {
            if next.start != self.start || next.removed != self.inserted {
                return false;
            }
            self.inserted.clone_from(&next.inserted);
            self.kind = if next.kind == EditKind::Composition {
                EditKind::Composition
            } else {
                EditKind::Typing
            };
            return true;
        }
        if self.kind != next.kind {
            return false;
        }
        match self.kind {
            EditKind::Typing => {
                let starts_word = self.inserted.ends_with(char::is_whitespace) &&
                    !next.inserted.starts_with(char::is_whitespace);
                if !next.removed.is_empty() ||
                    next.start != self.start + self.inserted.len() ||
                    starts_word
                {
                    return false;
                }
                self.inserted.push_str(&next.inserted);
                true
            },
            EditKind::DeletingBackward => {
                if !self.inserted.is_empty() || next.start + next.removed.len() != self.start {
                    return false;
                }
                self.removed.insert_str(0, &next.removed);
                self.start = next.start;
                true
            },
            EditKind::DeletingForward => {
                if !self.inserted.is_empty() || next.start != self.start {
                    return false;
                }
                self.removed.push_str(&next.removed);
                true
            },
            EditKind::Composition | EditKind::Other => false,
        }
    }
}

#[derive(Debug, Default, MallocSizeOf)]
pub(crate) struct TextHistory {
    undo: Vec<TextEdit>,
    redo: Vec<TextEdit>,
    /// Si el último cambio ya no crece aunque el siguiente sea del mismo tipo.
    sealed: bool,
}

impl TextHistory {
    pub(crate) fn record(&mut self, edit: TextEdit) {
        if edit.removed == edit.inserted {
            return;
        }
        self.redo.clear();
        let sealed = std::mem::take(&mut self.sealed);
        if !sealed && self.undo.last_mut().is_some_and(|last| last.absorb(&edit)) {
            return;
        }
        self.undo.push(edit);

        let mut size: usize = self.undo.iter().map(TextEdit::size).sum();
        let mut forgotten = 0;
        while self.undo.len() - forgotten > MOST_EDITS ||
            (size > MOST_TEXT && forgotten < self.undo.len())
        {
            size -= self.undo[forgotten].size();
            forgotten += 1;
        }
        self.undo.drain(..forgotten);
    }

    /// El siguiente cambio será un paso aparte: el cursor se ha movido.
    pub(crate) fn seal(&mut self) {
        self.sealed = true;
    }

    /// El texto ya no es el que era, y los cambios guardados no se le pueden aplicar.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// El último cambio, que pasa a la lista de los que se pueden rehacer.
    pub(crate) fn undo(&mut self) -> Option<TextEdit> {
        let edit = self.undo.pop()?;
        self.redo.push(edit.clone());
        self.sealed = true;
        Some(edit)
    }

    /// El último cambio deshecho, que vuelve a la lista de los que se pueden deshacer.
    pub(crate) fn redo(&mut self) -> Option<TextEdit> {
        let edit = self.redo.pop()?;
        self.undo.push(edit.clone());
        self.sealed = true;
        Some(edit)
    }
}
