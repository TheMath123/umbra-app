//! Quebra de linha visual e mapeamento posição ↔ coordenada, sobre uma
//! medida de largura injetável. Com `Monospace`/closures isso é testável sem
//! GPU; na casca de UI a medida vem do shaping real do framework.
//!
//! Todos os offsets são índices de `char` dentro da linha lógica.

pub trait Measure {
    fn advance(&self, c: char) -> f32;
}

pub struct Monospace(pub f32);

impl Measure for Monospace {
    fn advance(&self, _: char) -> f32 {
        self.0
    }
}

impl<F: Fn(char) -> f32> Measure for F {
    fn advance(&self, c: char) -> f32 {
        self(c)
    }
}

/// Uma linha visual (fatia de uma linha lógica que coube na largura).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    /// Fim exclusivo, incluindo espaços pendurados no fim da linha.
    pub end: usize,
    /// Fim sem os espaços finais — onde a tecla End coloca o cursor, para ele
    /// não "pular" para a linha visual seguinte.
    pub content_end: usize,
}

pub fn wrap_line(line: &str, width: f32, m: &dyn Measure) -> Vec<Row> {
    let chars: Vec<char> = line.chars().collect();
    let mut rows = Vec::new();
    let mut row_start = 0;
    let mut x = 0.0_f32;
    let mut i = 0;

    while i < chars.len() {
        let word_start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        let word_end = i;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }

        let word_w: f32 = chars[word_start..word_end].iter().map(|&c| m.advance(c)).sum();
        if x > 0.0 && word_start > row_start && x + word_w > width {
            rows.push(make_row(&chars, row_start, word_start));
            row_start = word_start;
            x = 0.0;
        }
        for (k, &c) in chars[word_start..word_end].iter().enumerate() {
            let pos = word_start + k;
            let adv = m.advance(c);
            if x + adv > width && pos > row_start {
                rows.push(make_row(&chars, row_start, pos));
                row_start = pos;
                x = 0.0;
            }
            x += adv;
        }
        // Espaços "penduram" no fim da linha: nunca causam quebra sozinhos.
        x += chars[word_end..i].iter().map(|&c| m.advance(c)).sum::<f32>();
    }
    rows.push(make_row(&chars, row_start, chars.len()));
    rows
}

fn make_row(chars: &[char], start: usize, end: usize) -> Row {
    let mut content_end = end;
    while content_end > start && chars[content_end - 1].is_whitespace() {
        content_end -= 1;
    }
    Row { start, end, content_end }
}

/// Índice da linha visual que contém o cursor em `col`. Na fronteira entre
/// duas linhas visuais, o cursor pertence à de baixo (início dela).
pub fn row_of(rows: &[Row], col: usize) -> usize {
    rows.iter().rposition(|r| r.start <= col).unwrap_or(0)
}

/// Offset mais próximo de `x` dentro da linha visual `row_idx` (clique).
pub fn hit_test(line: &str, rows: &[Row], row_idx: usize, x: f32, m: &dyn Measure) -> usize {
    let Some(row) = rows.get(row_idx) else { return line.chars().count() };
    let is_last = row_idx + 1 == rows.len();
    let limit = if is_last { row.end } else { row.content_end };
    let mut acc = 0.0_f32;
    for (offset, c) in line.chars().enumerate().skip(row.start).take(limit - row.start) {
        let adv = m.advance(c);
        if x < acc + adv / 2.0 {
            return offset;
        }
        acc += adv;
    }
    limit
}

/// Coordenada x do cursor em `col`, relativa ao início da sua linha visual.
pub fn x_of(line: &str, rows: &[Row], col: usize, m: &dyn Measure) -> f32 {
    let row = rows[row_of(rows, col)];
    line.chars().skip(row.start).take(col - row.start).map(|c| m.advance(c)).sum()
}

/// Tecla Home: início da linha visual (não da linha lógica).
pub fn visual_home(rows: &[Row], col: usize) -> usize {
    rows[row_of(rows, col)].start
}

/// Tecla End: fim da linha visual, antes dos espaços de quebra.
pub fn visual_end(rows: &[Row], col: usize) -> usize {
    let idx = row_of(rows, col);
    let row = rows[idx];
    if idx + 1 == rows.len() { row.end } else { row.content_end }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Monospace = Monospace(1.0);
    const TEXT: &str = "aaaa bbbb cccc dddd eeee ffff"; // 29 chars

    fn rows() -> Vec<Row> {
        wrap_line(TEXT, 10.0, &M)
    }

    // Critério 2: quebra, clique, Home/End em parágrafo quebrado ----------

    #[test]
    fn quebra_nas_palavras() {
        assert_eq!(
            rows(),
            vec![
                Row { start: 0, end: 10, content_end: 9 },
                Row { start: 10, end: 20, content_end: 19 },
                Row { start: 20, end: 29, content_end: 29 },
            ]
        );
    }

    #[test]
    fn clique_cai_na_linha_visual_certa() {
        let rows = rows();
        assert_eq!(hit_test(TEXT, &rows, 0, 2.2, &M), 2);
        assert_eq!(hit_test(TEXT, &rows, 1, 2.2, &M), 12);
        assert_eq!(hit_test(TEXT, &rows, 2, 2.2, &M), 22);
    }

    #[test]
    fn clique_depois_do_fim_fica_na_mesma_linha_visual() {
        let rows = rows();
        // Sem isso o cursor iria para o início da linha de baixo.
        assert_eq!(hit_test(TEXT, &rows, 0, 100.0, &M), 9);
        assert_eq!(hit_test(TEXT, &rows, 1, 100.0, &M), 19);
        assert_eq!(hit_test(TEXT, &rows, 2, 100.0, &M), 29);
    }

    #[test]
    fn home_e_end_respeitam_a_linha_visual() {
        let rows = rows();
        assert_eq!(visual_home(&rows, 12), 10);
        assert_eq!(visual_end(&rows, 12), 19);
        assert_eq!(visual_home(&rows, 25), 20);
        assert_eq!(visual_end(&rows, 25), 29);
        assert_eq!(visual_home(&rows, 3), 0);
    }

    #[test]
    fn fronteira_entre_linhas_pertence_a_de_baixo() {
        let rows = rows();
        assert_eq!(row_of(&rows, 10), 1);
        assert_eq!(row_of(&rows, 9), 0);
        assert_eq!(visual_home(&rows, 10), 10);
    }

    #[test]
    fn x_e_hit_test_sao_inversos() {
        let rows = rows();
        for col in [0, 3, 10, 14, 20, 29] {
            let row = row_of(&rows, col);
            let x = x_of(TEXT, &rows, col, &M);
            assert_eq!(hit_test(TEXT, &rows, row, x, &M), col, "col {col}");
        }
    }

    #[test]
    fn palavra_maior_que_a_largura_quebra_no_caractere() {
        let line = "x".repeat(25);
        let rows = wrap_line(&line, 10.0, &M);
        let spans: Vec<_> = rows.iter().map(|r| (r.start, r.end)).collect();
        assert_eq!(spans, vec![(0, 10), (10, 20), (20, 25)]);
    }

    #[test]
    fn linha_vazia_tem_uma_linha_visual() {
        let rows = wrap_line("", 10.0, &M);
        assert_eq!(rows, vec![Row { start: 0, end: 0, content_end: 0 }]);
        assert_eq!(visual_home(&rows, 0), 0);
        assert_eq!(visual_end(&rows, 0), 0);
    }

    #[test]
    fn caracteres_largos_contam_pela_medida_real() {
        // CJK ocupa 2; 5 ideogramas = 10 cabem, o sexto quebra.
        let m = |c: char| if c.is_ascii() { 1.0 } else { 2.0 };
        let line = "日本語日本語";
        let rows = wrap_line(line, 10.0, &m);
        let spans: Vec<_> = rows.iter().map(|r| (r.start, r.end)).collect();
        assert_eq!(spans, vec![(0, 5), (5, 6)]);
        assert_eq!(hit_test(line, &rows, 0, 3.1, &m), 2);
    }

    #[test]
    fn espacos_finais_nao_forcam_quebra_extra() {
        let rows = wrap_line("abcd      ", 5.0, &M);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].content_end, 4);
    }
}
