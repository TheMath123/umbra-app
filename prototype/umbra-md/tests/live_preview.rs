//! Critérios 3 e 4: live preview, tabela e imagem inline.

use umbra_md::{Align, Kind, decorate, hidden_markers, rendered_blocks};

/// Byte onde começa a primeira ocorrência de `needle`.
fn at(src: &str, needle: &str) -> usize {
    src.find(needle).expect("trecho presente no texto de teste")
}

#[test]
fn negrito_esconde_marcadores_longe_do_cursor() {
    let src = "um **negrito** aqui\n\noutra linha";
    let decos = decorate(src);
    assert_eq!(decos[0].kind, Kind::Strong);
    assert_eq!(hidden_markers(src, &decos, at(src, "outra")), vec![3..5, 12..14]);
}

#[test]
fn negrito_mostra_marcadores_na_linha_do_cursor() {
    let src = "um **negrito** aqui\n\noutra linha";
    let decos = decorate(src);
    assert!(hidden_markers(src, &decos, at(src, "negrito")).is_empty());
    assert!(hidden_markers(src, &decos, 0).is_empty());
}

#[test]
fn titulo_esconde_o_cerquilha_e_o_espaco() {
    let src = "## Título\n\ntexto";
    let decos = decorate(src);
    assert_eq!(decos[0].kind, Kind::Heading(2));
    assert_eq!(hidden_markers(src, &decos, at(src, "texto")), vec![0..3]);
    assert!(hidden_markers(src, &decos, 4).is_empty());
}

#[test]
fn italico_riscado_e_codigo_inline() {
    let src = "a *it* b ~~rs~~ c `x`\n\nfim";
    let decos = decorate(src);
    let kinds: Vec<_> = decos.iter().map(|d| d.kind.clone()).collect();
    assert_eq!(kinds, vec![Kind::Emphasis, Kind::Strikethrough, Kind::Code]);
    let hidden = hidden_markers(src, &decos, at(src, "fim"));
    assert_eq!(hidden, vec![2..3, 5..6, 9..11, 13..15, 18..19, 20..21]);
}

#[test]
fn link_esconde_colchete_e_destino() {
    let src = "[site](https://x.com)\n\nfim";
    let decos = decorate(src);
    assert_eq!(decos[0].kind, Kind::Link { dest: "https://x.com".into() });
    assert_eq!(hidden_markers(src, &decos, at(src, "fim")), vec![0..1, 5..21]);
}

#[test]
fn link_url_encoded_do_notion_preserva_o_destino_cru() {
    // Quem navega decodifica depois; o modelo não pode perder o destino.
    let src = "[nota](Minha%20Nota%20abc123.md)\n\nfim";
    let decos = decorate(src);
    assert_eq!(decos[0].kind, Kind::Link { dest: "Minha%20Nota%20abc123.md".into() });
}

#[test]
fn tabela_vira_modelo_com_cabecalho_linhas_e_alinhamento() {
    let src = "| a | b |\n|---|:-:|\n| 1 | 2 |\n| 3 | 4 |\n\nfim";
    let decos = decorate(src);
    let Kind::Table(t) = &decos[0].kind else { panic!("esperava tabela, veio {:?}", decos[0].kind) };
    assert_eq!(t.header, vec!["a", "b"]);
    assert_eq!(t.rows, vec![vec!["1", "2"], vec!["3", "4"]]);
    assert_eq!(t.aligns, vec![Align::None, Align::Center]);
}

#[test]
fn tabela_e_desenhada_renderizada_fora_do_cursor_e_crua_dentro() {
    let src = "| a | b |\n|---|---|\n| 1 | 2 |\n\nfim";
    let decos = decorate(src);
    assert_eq!(rendered_blocks(src, &decos, at(src, "fim")).len(), 1);
    assert!(rendered_blocks(src, &decos, at(src, "| 1")).is_empty());
}

#[test]
fn tabela_com_formatacao_na_celula_mantem_o_texto() {
    let src = "| a |\n|---|\n| **x** |\n";
    let decos = decorate(src);
    let table = decos.iter().find_map(|d| match &d.kind {
        Kind::Table(t) => Some(t),
        _ => None,
    });
    assert_eq!(table.map(|t| t.rows.clone()), Some(vec![vec!["x".to_string()]]));
}

#[test]
fn imagem_inline_vira_bloco_renderizado() {
    let src = "![gato](img/gato.png)\n\nfim";
    let decos = decorate(src);
    assert_eq!(decos[0].kind, Kind::Image { src: "img/gato.png".into(), alt: "gato".into() });
    assert_eq!(rendered_blocks(src, &decos, at(src, "fim")).len(), 1);
    assert!(rendered_blocks(src, &decos, 0).is_empty());
}

#[test]
fn documento_sem_markdown_nao_gera_decoracao() {
    assert!(decorate("só texto simples, com acentuação: ção.").is_empty());
    assert!(decorate("").is_empty());
}

// Critério 5 (parte do parser): documento grande ---------------------------

#[test]
fn documento_de_5000_linhas_e_decorado_dentro_do_orcamento() {
    let mut src = String::new();
    for i in 0..1000 {
        src.push_str(&format!("# Título {i}\n\nTexto com **negrito**, *itálico* e [link](a%20{i}.md).\n\n"));
        src.push_str("| a | b |\n|---|---|\n| 1 | 2 |\n\n");
    }
    assert!(src.lines().count() >= 5000);
    let start = std::time::Instant::now();
    let decos = decorate(&src);
    let elapsed = start.elapsed();
    assert!(decos.len() >= 5000);
    // Teto folgado (build de debug em máquina carregada); o alvo real é
    // medido no benchmark de release.
    assert!(elapsed.as_millis() < 2000, "decorate levou {elapsed:?}");
}
