//! Critério 5: edição em documento grande (~5 mil linhas).

use std::time::Instant;
use umbra_core::Buffer;

fn big_doc() -> String {
    (0..5000).map(|i| format!("linha {i}: um texto razoável com acentuação, ç e ã.\n")).collect()
}

#[test]
fn mil_edicoes_aleatorias_e_undo_total_dentro_do_orcamento() {
    let mut b = Buffer::new(&big_doc());
    let original = b.text();
    let len = b.len_chars();

    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let start = Instant::now();
    for _ in 0..1000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let pos = (seed >> 33) as usize % len;
        b.set_cursor(pos);
        b.insert("é");
    }
    for _ in 0..1000 {
        b.undo();
    }
    let elapsed = start.elapsed();

    assert_eq!(b.text(), original, "undo total deve restaurar o documento");
    assert!(elapsed.as_millis() < 3000, "levou {elapsed:?}");
}

#[test]
fn acesso_a_linha_e_por_indice_nao_varre_o_documento() {
    let b = Buffer::new(&big_doc());
    assert_eq!(b.line_count(), 5001); // última linha vazia depois do \n final
    let start = Instant::now();
    for line in (0..5000).step_by(7) {
        assert!(b.line_text(line).starts_with("linha "));
    }
    assert!(start.elapsed().as_millis() < 500);
}
