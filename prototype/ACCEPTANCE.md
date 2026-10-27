# Protótipo nativo do Umbra (Rust + GPUI) — critérios de aceite

Objetivo: decidir se o editor nativo é viável antes de migrar o app. O núcleo
é independente de framework (`umbra-core`, `umbra-md`); só a casca de UI
(`umbra-gpui`, ainda não criada) depende do GPUI.

| # | Critério | Teste automatizado | Onde | Estado |
|---|---|---|---|---|
| 1 | Teclado ABNT2: `ç ã õ é`, tecla morta (`´`+`a`, `~`+`x`), backspace por grafema | `buffer::tests::*abnt2*`, `tecla_morta_*`, `composicao_*`, `backspace_*` | umbra-core | escrito |
| 1b | Mesmo fluxo pelo `InputHandler` do GPUI (`replace_and_mark_text_in_range`) | `#[gpui::test]` com `simulate_input` | umbra-gpui | pendente (precisa compilar GPUI) |
| 2 | Parágrafo quebrado: clique, Home, End na linha visual certa | `layout::tests::*` | umbra-core | escrito |
| 2b | Mesmo com shaping real (fonte do sistema), não só medida fixa | teste com `WrappedLine` do GPUI | umbra-gpui | pendente |
| 3 | Live preview: marcador só na linha do cursor | `tests/live_preview.rs` (negrito, título, link, código, riscado) | umbra-md | escrito |
| 3b | O que o modelo decide é de fato desenhado/escondido | captura de tela / inspeção de elementos | umbra-gpui | pendente |
| 4 | Tabela e imagem inline | `tabela_*`, `imagem_inline_*` | umbra-md | escrito |
| 5 | Undo/redo e documento de ~5 mil linhas | `buffer::tests`, `tests/perf.rs`, `documento_de_5000_linhas_*` | core + md | escrito (teto folgado em debug; medir em release) |
| 6 | RAM e tempo de abertura vs. Umbra atual | `scripts/measure.ps1` (manual, app aberto) | scripts | escrito |

## Limites honestos dos testes

- Tecla morta de verdade depende do layout ABNT2 do Windows e do IME. Os
  testes de unidade validam a **lógica de composição** (a sequência de
  `set_marked`/`commit_marked` que o SO envia); só um teste manual no
  protótipo confirma o teclado físico.
- Os testes de `layout` usam medida injetada (monoespaçada / CJK). Validam a
  lógica de linhas visuais e hit-test; o shaping real entra no 2b.
- Os tetos de tempo são folgados de propósito (build de debug). Eles pegam
  regressões grandes, não substituem benchmark em release.

## Como rodar

```bash
cd prototype
cargo test            # umbra-core + umbra-md (sem GPUI, rápido e leve)
```
