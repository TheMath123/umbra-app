use ropey::Rope;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Posições são índices de `char` (não de byte), como no `ropey`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Self { anchor: pos, head: pos }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

struct Edit {
    at: usize,
    removed: String,
    inserted: String,
    sel_before: Selection,
    sel_after: Selection,
    /// Entradas seladas (composições confirmadas) nunca se fundem com a digitação vizinha.
    sealed: bool,
}

/// Composição em andamento (tecla morta ou IME): o texto provisório já está
/// no rope, mas só vira uma entrada de undo — uma só — ao confirmar.
struct Composition {
    start: usize,
    len: usize,
    orig_removed: String,
    sel_before: Selection,
}

pub struct Buffer {
    rope: Rope,
    sel: Selection,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    comp: Option<Composition>,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
            sel: Selection::caret(0),
            undo: Vec::new(),
            redo: Vec::new(),
            comp: None,
        }
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.rope.len_chars()))
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.rope.len_lines()))
    }

    /// Texto da linha sem a quebra no fim (`\n` ou `\r\n`).
    pub fn line_text(&self, line: usize) -> String {
        if line >= self.rope.len_lines() {
            return String::new();
        }
        let mut s = self.rope.line(line).to_string();
        while s.ends_with('\n') || s.ends_with('\r') {
            s.pop();
        }
        s
    }

    pub fn selection(&self) -> Selection {
        self.sel
    }

    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        let max = self.rope.len_chars();
        self.sel = Selection { anchor: anchor.min(max), head: head.min(max) };
    }

    pub fn set_cursor(&mut self, pos: usize) {
        self.set_selection(pos, pos);
    }

    pub fn selected_text(&self) -> String {
        self.rope.slice(self.sel.range()).to_string()
    }

    // ---- edição ----

    /// Substitui a seleção (ou insere no cursor) por `text`.
    pub fn insert(&mut self, text: &str) {
        let range = self.sel.range();
        let end = range.start + text.chars().count();
        self.edit(range, text, Selection::caret(end));
    }

    pub fn delete_backward(&mut self) {
        if !self.sel.is_empty() {
            return self.insert("");
        }
        if self.sel.head == 0 {
            return;
        }
        let start = self.prev_boundary(self.sel.head);
        self.edit(start..self.sel.head, "", Selection::caret(start));
    }

    pub fn delete_forward(&mut self) {
        if !self.sel.is_empty() {
            return self.insert("");
        }
        let end = self.next_boundary(self.sel.head);
        if end == self.sel.head {
            return;
        }
        self.edit(self.sel.head..end, "", Selection::caret(self.sel.head));
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend && !self.sel.is_empty() {
            return self.set_cursor(self.sel.range().start);
        }
        let head = self.prev_boundary(self.sel.head);
        self.move_head(head, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend && !self.sel.is_empty() {
            return self.set_cursor(self.sel.range().end);
        }
        let head = self.next_boundary(self.sel.head);
        self.move_head(head, extend);
    }

    pub fn move_head(&mut self, head: usize, extend: bool) {
        let anchor = if extend { self.sel.anchor } else { head };
        self.set_selection(anchor, head);
    }

    // ---- undo / redo ----

    pub fn undo(&mut self) {
        if self.comp.is_some() {
            return self.cancel_marked();
        }
        let Some(edit) = self.undo.pop() else { return };
        let end = edit.at + edit.inserted.chars().count();
        self.splice(edit.at..end, &edit.removed);
        self.sel = edit.sel_before;
        self.redo.push(edit);
    }

    pub fn redo(&mut self) {
        let Some(edit) = self.redo.pop() else { return };
        let end = edit.at + edit.removed.chars().count();
        self.splice(edit.at..end, &edit.inserted);
        self.sel = edit.sel_after;
        self.undo.push(edit);
    }

    // ---- composição (tecla morta / IME) ----

    /// Texto provisório da composição (ex.: o `´` de uma tecla morta
    /// esperando a próxima letra). Substitui a composição anterior, se houver.
    pub fn set_marked(&mut self, text: &str) {
        let comp = self.comp.take().unwrap_or_else(|| {
            let range = self.sel.range();
            Composition {
                start: range.start,
                len: range.end - range.start,
                orig_removed: self.rope.slice(range).to_string(),
                sel_before: self.sel,
            }
        });
        self.splice(comp.start..comp.start + comp.len, text);
        let len = text.chars().count();
        self.sel = Selection::caret(comp.start + len);
        self.comp = Some(Composition { len, ..comp });
    }

    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.comp.as_ref().map(|c| c.start..c.start + c.len)
    }

    /// Confirma a composição com o texto final (ex.: `á`) — uma única
    /// entrada de undo, independentemente de quantos passos a composição teve.
    pub fn commit_marked(&mut self, text: &str) {
        let Some(comp) = self.comp.take() else {
            return self.insert(text);
        };
        self.splice(comp.start..comp.start + comp.len, text);
        let sel_after = Selection::caret(comp.start + text.chars().count());
        self.sel = sel_after;
        if comp.orig_removed.is_empty() && text.is_empty() {
            return;
        }
        self.push_undo(Edit {
            at: comp.start,
            removed: comp.orig_removed,
            inserted: text.to_string(),
            sel_before: comp.sel_before,
            sel_after,
            sealed: true,
        });
    }

    pub fn cancel_marked(&mut self) {
        if let Some(comp) = self.comp.take() {
            self.splice(comp.start..comp.start + comp.len, &comp.orig_removed);
            self.sel = comp.sel_before;
        }
    }

    // ---- internos ----

    fn splice(&mut self, range: Range<usize>, text: &str) -> String {
        let removed = self.rope.slice(range.clone()).to_string();
        self.rope.remove(range.clone());
        self.rope.insert(range.start, text);
        removed
    }

    fn edit(&mut self, range: Range<usize>, text: &str, sel_after: Selection) {
        let sel_before = self.sel;
        let removed = self.splice(range.clone(), text);
        self.sel = sel_after;
        if removed.is_empty() && text.is_empty() {
            return;
        }
        self.push_undo(Edit {
            at: range.start,
            removed,
            inserted: text.to_string(),
            sel_before,
            sel_after,
            sealed: false,
        });
    }

    /// Limpa o redo e funde digitação contígua numa única entrada de undo.
    fn push_undo(&mut self, edit: Edit) {
        self.redo.clear();
        if let Some(last) = self.undo.last_mut() {
            let contiguous = !last.sealed && last.at + last.inserted.chars().count() == edit.at;
            let typing = last.removed.is_empty()
                && edit.removed.is_empty()
                && !last.inserted.contains('\n')
                && !edit.inserted.contains('\n');
            if contiguous && typing {
                last.inserted.push_str(&edit.inserted);
                last.sel_after = edit.sel_after;
                return;
            }
        }
        self.undo.push(edit);
    }

    /// Início do cluster de grafemas anterior a `pos` (um `ã` decomposto ou
    /// um emoji composto é apagado/pulado de uma vez).
    fn prev_boundary(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let line_start = self.rope.line_to_char(self.rope.char_to_line(pos));
        if pos == line_start {
            let crlf = pos >= 2 && self.rope.char(pos - 2) == '\r';
            return if crlf { pos - 2 } else { pos - 1 };
        }
        let before = self.rope.slice(line_start..pos).to_string();
        let width = before.graphemes(true).next_back().map_or(1, |g| g.chars().count());
        pos - width
    }

    fn next_boundary(&self, pos: usize) -> usize {
        let len = self.rope.len_chars();
        if pos >= len {
            return len;
        }
        match self.rope.char(pos) {
            '\n' => pos + 1,
            '\r' if pos + 1 < len && self.rope.char(pos + 1) == '\n' => pos + 2,
            _ => {
                let after = self.rope.slice(pos..(pos + 64).min(len)).to_string();
                let width = after.graphemes(true).next().map_or(1, |g| g.chars().count());
                pos + width
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Buffer {
        let mut b = Buffer::new("");
        b.insert(text);
        b
    }

    // Critério 1: teclado ABNT2 -----------------------------------------

    #[test]
    fn caracteres_abnt2_diretos() {
        let b = typed("ç ã õ é à ü");
        assert_eq!(b.text(), "ç ã õ é à ü");
        assert_eq!(b.selection(), Selection::caret(11));
    }

    #[test]
    fn tecla_morta_acento_agudo_mais_vogal_vira_um_so_caractere() {
        let mut b = Buffer::new("");
        b.set_marked("´");
        assert_eq!(b.text(), "´");
        assert_eq!(b.marked_range(), Some(0..1));
        b.commit_marked("á");
        assert_eq!(b.text(), "á");
        assert_eq!(b.marked_range(), None);
        assert_eq!(b.selection(), Selection::caret(1));
    }

    #[test]
    fn tecla_morta_til_mais_consoante_mantem_os_dois() {
        let mut b = Buffer::new("");
        b.set_marked("~");
        b.commit_marked("~x");
        assert_eq!(b.text(), "~x");
    }

    #[test]
    fn composicao_e_um_unico_passo_de_undo() {
        let mut b = typed("casa ");
        b.set_marked("´");
        b.commit_marked("é");
        assert_eq!(b.text(), "casa é");
        b.undo();
        assert_eq!(b.text(), "casa ");
        b.redo();
        assert_eq!(b.text(), "casa é");
    }

    #[test]
    fn cancelar_composicao_restaura_o_texto() {
        let mut b = Buffer::new("abc");
        b.set_selection(1, 2);
        b.set_marked("´");
        assert_eq!(b.text(), "a´c");
        b.cancel_marked();
        assert_eq!(b.text(), "abc");
        assert_eq!(b.selection(), Selection { anchor: 1, head: 2 });
    }

    #[test]
    fn composicao_sobre_selecao_substitui_e_desfaz() {
        let mut b = Buffer::new("abc");
        b.set_selection(1, 2);
        b.set_marked("~");
        b.commit_marked("ã");
        assert_eq!(b.text(), "aãc");
        b.undo();
        assert_eq!(b.text(), "abc");
    }

    #[test]
    fn backspace_apaga_so_a_letra_acentuada() {
        let mut b = typed("café");
        b.delete_backward();
        assert_eq!(b.text(), "caf");
    }

    #[test]
    fn backspace_apaga_acento_decomposto_inteiro() {
        let mut b = typed("a\u{0303}");
        assert_eq!(b.len_chars(), 2);
        b.delete_backward();
        assert_eq!(b.text(), "");
    }

    #[test]
    fn setas_pulam_cluster_de_grafemas() {
        let mut b = typed("a\u{0303}b");
        b.set_cursor(0);
        b.move_right(false);
        assert_eq!(b.selection().head, 2);
        b.move_left(false);
        assert_eq!(b.selection().head, 0);
    }

    #[test]
    fn delete_forward_e_crlf() {
        let mut b = Buffer::new("a\r\nb");
        b.set_cursor(1);
        b.delete_forward();
        assert_eq!(b.text(), "ab");
        let mut b = Buffer::new("a\r\nb");
        b.set_cursor(3);
        b.delete_backward();
        assert_eq!(b.text(), "ab");
    }

    // Critério 5 (parte lógica): undo/redo -------------------------------

    #[test]
    fn digitacao_contigua_e_um_passo_de_undo() {
        let mut b = Buffer::new("");
        for c in "olá mundo".chars() {
            b.insert(&c.to_string());
        }
        b.undo();
        assert_eq!(b.text(), "");
        b.redo();
        assert_eq!(b.text(), "olá mundo");
    }

    #[test]
    fn nova_edicao_descarta_o_redo() {
        let mut b = typed("a");
        b.undo();
        b.insert("b");
        b.redo();
        assert_eq!(b.text(), "b");
    }

    #[test]
    fn undo_restaura_a_selecao() {
        let mut b = Buffer::new("hello world");
        b.set_selection(0, 5);
        b.insert("oi");
        assert_eq!(b.text(), "oi world");
        b.undo();
        assert_eq!(b.text(), "hello world");
        assert_eq!(b.selection(), Selection { anchor: 0, head: 5 });
    }

    #[test]
    fn selecao_com_shift_estende_e_seta_sem_shift_colapsa() {
        let mut b = Buffer::new("abcd");
        b.set_cursor(1);
        b.move_right(true);
        b.move_right(true);
        assert_eq!(b.selection(), Selection { anchor: 1, head: 3 });
        assert_eq!(b.selected_text(), "bc");
        b.move_left(false);
        assert_eq!(b.selection(), Selection::caret(1));
    }
}
