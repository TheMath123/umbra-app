# PRD — Busca no arquivo e busca global no estilo do Zed (Fases 2 e 3)

Status: **especificação para aprovação** · Data: 2026-10-26
Complementa `PRD-BUSCA-E-MULTICURSOR.md` (a Fase 1, multi-cursor, já está no código, commit `0a93fe0`). Este documento substitui as seções "Fase 2" e "Fase 3" daquele PRD com a especificação detalhada.
Fontes: código do Zed (`crates/search`, keymap Windows, `default.json`) lido via `gh`; fontes instaladas do `@codemirror/search` 6.7.2, `view` 6.43.12, `state` 6.7.5; metadados de crates Rust via `cargo info`; Microsoft Learn (WebView2). Marcação: **[FATO]** lido no código/doc; **[INF]** inferência a validar em spike.

## 1. Situação e objetivo

`Ctrl+F` e `Ctrl+Shift+F` **não existem** no Umbra hoje (só o multi-cursor da Fase 1). Objetivo: reproduzir fielmente a experiência do Zed — barra de busca/substituição acima do editor e busca global em uma aba — dentro das regras do produto (teclado primeiro, tokens do tema, arquivo no disco é a fonte da verdade, nada de dados perdidos).

## 2. Pré-requisito: Fase 0 — corrigir riscos de salvamento (antes de qualquer substituição)

Achados da análise que afetam diretamente a substituição segura:
1. **`destroyEditor` descarta o autosave pendente** (`MarkdownView.svelte` ≈ l.1358) **[FATO]**: fechar a aba dentro dos 500 ms de debounce perde a última edição. Com busca/substituição isso fica mais provável. Correção: gravar (flush) ao destruir.
2. **`doc.toString()` converte CRLF em LF ao salvar** **[INF, confirmar no spike S4]**: abrir e salvar um arquivo CRLF pode reescrever as quebras de linha. A busca global precisa preservar EOL byte a byte; o editor precisa de uma política explícita (detectar EOL ao abrir e gravar com o mesmo).
3. Expor em `MarkdownView` um **`flushSave()`** (e `getText()`) para o fluxo de busca global.

## 3. Busca no arquivo — `Ctrl+F` / `Ctrl+H` (Fase 2)

### 3.1 Layout (igual ao Zed) **[FATO]**
- Barra numa **linha própria acima do editor, empurrando o conteúdo** (não é overlay), dentro de `.view` e **fora do `.doc-host`** (para não sofrer o zoom CSS da aba).
- Linha 1: `[campo de busca com 3 toggles dentro da borda: Aa (maiúsc/minúsc), palavra inteira, regex]` · `[substituir (alterna a linha 2)] [buscar na seleção] [selecionar todas]` · `|` · `[anterior] [próximo]` · `contador "N/M"` · `[X]`.
- Linha 2 (substituição): `[campo de substituição] [substituir próximo] [substituir tudo]`.
- Altura de controle ~32px, ícones fantasma (ghost) do app, tokens: fundo = `surface`, borda = `border`, toggle ativo = fundo `accent` (texto `accentText`), erro = `danger` (borda e texto do campo), destaque de match = `accent` a ~22%, match ativo = `accent` a ~50% (sem cor nova, "No Pill Rule": raio pequeno).
- Estados: sem resultado → contador `0/0` e texto do campo em `danger`; regex inválido → borda `danger` + uma linha de erro curta abaixo (nunca exceção).

### 3.2 Atalhos (mapa Zed-Windows → Umbra) **[FATO: keymap do Zed]**
| Ação | Atalho | Observação |
|---|---|---|
| Abrir busca | `Ctrl+F` | foca o campo com o texto preenchido |
| Abrir busca com substituição | `Ctrl+H` | foco vai para o campo de substituição se houve preenchimento |
| Próximo / anterior | `Enter` / `Shift+Enter` no campo; `F3` / `Shift+F3` no editor | `F3` tratado antes do `return` sem Ctrl em `+page.svelte` |
| Selecionar todas as ocorrências | `Alt+Enter` | vira multi-cursor (reaproveita a Fase 1) |
| Alternar substituição | `Ctrl+H` dentro da barra | |
| Alternar Aa / palavra / regex | `Alt+C` / `Alt+W` / `Alt+R` | `preventDefault` obrigatório |
| Buscar na seleção | `Alt+L` | no Zed é `Ctrl+L`, que no Umbra é "selecionar linha" (conflito) |
| Substituir próximo / tudo | `Enter` no campo de substituição / `Ctrl+Enter` | |
| Histórico | `↑` / `↓` no campo (só nas pontas do texto) | 50 itens |
| Ciclar foco | `Tab`: busca → substituição → editor | |
| Fechar | `Esc` | **primeiro colapsa multi-cursor, depois fecha a barra**; devolve o foco ao editor |

Todos entram em `SHORTCUT_DEFS`/i18n e ficam personalizáveis (exceto `Esc`). **Não** registrar o `searchKeymap` do CodeMirror (`Mod-f`, `F3`, `Mod-g`, `Mod-d`, `Mod-Shift-l`, `Escape`… colidem com a Fase 1); seguir o padrão `editorShortcuts` + `matchesShortcut`.

### 3.3 Comportamento **[FATO: Zed]**
- Ao abrir: preenche com a **seleção; sem seleção, a palavra sob o cursor** (`seed_search_query_from_cursor = always`). Em regex, o texto é escapado.
- **Busca incremental:** a seleção pula para o match enquanto se digita; todos os matches visíveis realçados, o atual com realce forte. Rolagem mínima necessária (não centraliza); `wrap` ligado.
- Contador com o **total exato** (sem "1000+"); calculado de forma incremental em fatias, com teto de segurança (10 mil) e aviso "10000+" apenas ao estourar.
- Sem smartcase.

### 3.4 Implementação sobre o CodeMirror **[FATO: fontes instaladas]**
- Usar **`SearchQuery` + comandos** (`findNext/Previous`, `replaceNext/All`, `selectMatches`) com **painel e destaque próprios**: o realce nativo (`cm-searchMatch`) só funciona com o painel nativo aberto, então o Umbra desenha o destaque (decoration própria) e o contador a partir de `SearchQuery.getCursor`. `findNext` com query inválida abre o painel padrão → proteger (validar `query.valid` antes).
- **Filtro `precise` obrigatório:** o CM busca em NFKD, então "a" casa "á" no realce/contador, mas `replaceAll`/`replaceNext` ignoram esses casos; o contador e o realce devem contar só matches precisos, senão "3/12" mente.
- **Palavra inteira:** usa o categorizador do estado (`\p{Alphabetic}\p{Number}_` + as marcas combinantes já injetadas na Fase 1): aceita `ação`, `João`, sem `\b`.
- **Regex:** flags `gm`+`u`(+`i`), sem `s`; `\s`, `\n`, `[^…]` viram busca multilinha em pedaços.
- **Substituição:** texto literal aceita `\n \r \t \\`; regex aceita `$$`, `$&`, `$N`. **Não** existe `${nome}`/`$<nome>`/`$0` — documentar a diferença para o modo regex.
- `replaceAll` = **uma transação** (um `Ctrl+Z`).
- **Buscar na seleção:** não é nativo; implementar com `SearchQuery.test` sobre a faixa selecionada (mapeada pelas mudanças).
- **Live preview:** `Decoration.replace` consome o range, então o realce não aparece em tabela renderizada, imagem, marcadores `**` nem cercas escondidas. Ao navegar, a seleção do match **revela o nó** (regra do cursor) e o realce passa a existir; risco de salto de scroll ao revelar → rolagem em 2 passos (spike S10). Os matches nesses trechos **contam** no total.
- Componente Svelte 5 montado com `mount`/`unmount`; barra com `role="search"`, `aria-live` no contador, foco visível.

## 4. Busca global — `Ctrl+Shift+F` / `Ctrl+Shift+H` (Fase 3)

### 4.1 UI (igual ao Zed, adaptada) **[FATO: Zed]**
- Abre como uma **aba "Busca"** (ícone de lupa), instância única reutilizada; `Ctrl+Shift+H` abre com a linha de substituição.
- Campos: busca (com Aa/palavra/regex), substituição, e filtros **incluir/excluir** (globs separados por vírgula) atrás de um botão "Filtros" (`Alt+F`); toggle "incluir ignorados" nos filtros.
- **Busca ao digitar** com debounce de 250 ms; `Enter` confirma, grava no histórico (500 itens) e leva o foco aos resultados; mudar um toggle refaz a busca. `Esc` alterna foco entre campo e resultados. `Tab` cicla busca → substituição → incluir → excluir.
- **Resultados:** agrupados por arquivo (cabeçalho com caminho relativo e contagem), cada match com **2 linhas de contexto** e o trecho destacado; navegação `↑/↓` e `Enter` abre o arquivo na aba e **seleciona o match exato**. Cabeçalho de status "i/total" (com "+" e dica quando bate o limite de 5000 arquivos / 10000 matches) e spinner durante a busca em streaming.
- **Diferença deliberada em relação ao Zed:** resultados são **somente leitura** (o Zed usa multibuffer editável, inviável no CM6); o trecho é texto puro, **nunca** `{@html}`.
- Lista virtualizada (linhas de altura fixa, sem biblioteca) para milhares de resultados.

### 4.2 Backend Rust (Tauri 2) **[FATO: cargo info / fontes]**
- Dependências novas: `ignore` 0.4.x, `fancy-regex` 0.20.x; `regex` e `tempfile` já estão no lock; sem `grep-*`. `fancy-regex` delega ao `regex` em padrões simples, oferece `backtrack_limit` (proteção contra regex catastrófico), lookaround e Unicode.
- Comando `async fn search_workspace(root, opts, search_id, on_event: Channel<SearchEvent>, State<SearchRegistry>) -> Result<(), String>` com `spawn_blocking`, resultados em **lotes de 100 hits ou 50 ms**, cancelamento por `AtomicBool` por `search_id` (nova digitação cancela a anterior; o frontend descarta lotes antigos). Comandos de app **não** exigem entrada em `capabilities/default.json`.
- Mesmo escopo de arquivos da árvore (`IGNORED_DIRS`, ocultos fora), `.md`/`.markdown` na v1.
- Offsets enviados como **linha + coluna em UTF-16** (nunca byte absoluto; o CM normaliza CRLF), com atalho para linhas ASCII.
- **Um só expansor de `$`:** o backend devolve `replacement` já expandido por match.
- Contrato JSON (`SearchOptions`, `SearchHit {path, line, colUtf16, lenUtf16, preview, matchRangeInPreview, replacement?}`, `FileHits`, `SearchEvent`, `ReplaceRequest`, `ReplaceResult`; `mtimeNs` como string) definido na seção 4.2 da pesquisa de implementação e será copiado para o PRD temporário de cada fase.

### 4.3 Substituição na pasta — regras de segurança (inegociáveis)
1. Arquivo **aberto em aba** → substituição **pelo editor** (`view.dispatch`, com undo) conferindo que o trecho ainda é igual ao do match; nunca grava em disco por baixo do editor.
2. **Antes de buscar**, `flushSave()` de todas as abas (o disco passa a refletir o que está nas abas).
3. Arquivo **fechado** → o backend confere `mtime`+tamanho e **reexecuta o regex** antes de gravar; escrita atômica `NamedTempFile::new_in(dir)` + `sync_all` + `persist` (no Windows o rename sobrescreve); preserva **BOM e EOL byte a byte**; pula somente leitura, bloqueado e não-UTF-8 (com aviso; **nunca** `from_utf8_lossy` ao gravar).
4. **Replace All global pede confirmação** ("N ocorrências em M arquivos; não é possível desfazer nos arquivos fechados") — o Zed não pede (edita buffers); aqui grava em disco. Antes, os resultados podem ser revisados (desmarcar por arquivo/match).
5. Abas sem título ficam fora da busca (v1). Arquivo aberto em outra janela: aviso na confirmação.

### 4.4 Atalhos globais
`Ctrl+Shift+F` busca global · `Ctrl+Shift+H` com substituição · `Ctrl+Alt+Enter` substituir tudo (global) · `Alt+F` filtros. Conflitos: nenhum com os existentes do Umbra além do `Ctrl+L`/`Alt+L` já tratado. Tratar `F3` e `Ctrl+Shift+F` **antes** do `return` sem Ctrl/Meta em `+page.svelte:472` e antes do bloqueio `tabs.length === 0` (l.496).

## 5. Interceptar atalhos no WebView2 **[FATO/INF]**
`AreBrowserAcceleratorKeysEnabled` do WebView2 cobre `Ctrl+F`/`F3`; `Ctrl+H` não está listado ("não se limita a"). O Tauri 2.11.5 **não expõe** essa setting (só o `wry`). O app já usa `preventDefault` em outros atalhos do navegador, então o caminho barato (`preventDefault` no `keydown`) deve bastar; confirmar no spike S5. Plano B (só se falhar): `with_webview` para desligar as accelerator keys — pede sua aprovação antes.

## 6. Arquitetura do frontend
- `src/lib/search.svelte.ts` (estado/runas) + `src/lib/searchCore.ts` (**lógica pura testável com `bun test`**: normalização de query, filtro `precise`, expansão de replace, mapeamento UTF-16, estado do contador).
- `MarkdownView` ganha handle por aba (`markdownViewRefs`, como `imageViewRefs`) com `flushSave`, `revealRange`, `applyReplacements`; `pendingReveal` porque `openPath` retorna antes de o editor montar.
- Novo tipo de aba `search` (instância única) no `TabBar`, reaproveitando a navegação por teclado (`role="tree"`/`listbox` para resultados).
- i18n `search.*` em pt-BR/en; i18n do backend permanece em português (limitação documentada).

## 7. Plano de testes
- **`bun test`** (nativo, sem vitest) em `.ts` de lógica pura: query, `precise`, borda de palavra Unicode, expansão `$1`/`$&`, UTF-16, contador.
- **`cargo test`** no módulo Rust de busca, com diretórios temporários: CRLF, BOM, não-UTF-8, acentos NFC/NFD, nomes com hash do Notion, regex inválido e catastrófico, cancelamento, `mtime` alterado, limites.
- **Paridade JS↔Rust** (spike S9): mesma lista de padrões nos dois motores, comparando matches.
- **Manual (roteiro):** ABNT2, zoom 50–200 %, parágrafo quebrado, tabela/imagem/cerca escondidas com match, pasta real do RPG, substituição em aberto e fechado, duas janelas.
- Regras de execução: um comando por vez, limite de 5 min.

## 8. Spikes antes de implementar (≈1 h cada, o chat principal aprova cada um)
Prioridade alta: **S4** (CRLF/BOM no salvamento), **S5** (`Ctrl+F`/`Ctrl+H` no WebView2), **S1** (custo do contador em fatias), **S6** (`fancy-regex` com `\b`/Unicode/backtrack), **S9** (paridade JS↔Rust). Os demais (barra vs painel nativo, visual sobre replace, `Channel`, `persist` no Windows, scroll) entram conforme a fase.

## 9. Entrega
1. **Fase 0** — salvamento (flush ao destruir, EOL).
2. **Fase 2** — barra `Ctrl+F`/`Ctrl+H`.
3. **Fase 3a** — busca global só leitura (streaming + aba + abrir no match).
4. **Fase 3b** — substituição na pasta (abertos pelo editor, fechados atômico, confirmação).
Cada fase vira um PRD temporário entregue a subagentes Sonnet, uma por vez, com `bun run check` e os testes de cada fase (um comando por vez) rodados por mim.

## 10. Decisões pendentes
| # | Pergunta | Recomendação |
|---|---|---|
| 1 | Adicionar `fancy-regex` e `ignore` ao Cargo.toml (e `tempfile` como dependência normal)? | Sim |
| 2 | A busca global ignora `.gitignore` e symlinks, como a árvore atual? | Sim, mesmo comportamento da árvore |
| 3 | Resultados numa **aba** (como o Zed) ou num painel da barra lateral? | Aba, para ter largura e contexto |
| 4 | Se `preventDefault` não bastar no WebView2, autorizar `with_webview`? | Decidir só se o spike S5 falhar |
| 5 | Política de EOL do editor: preservar o da origem? | Sim |
